use super::*;
use crate::service::regions::tests::session::{Control, Session};

#[test]
fn a_delayed_ordinary_permit_waits_for_timeout_before_reissuing_the_demand() {
    delayed_permit(Session::new(24));
}

#[cfg(feature = "experimental-frame-transactions")]
#[test]
fn a_delayed_r13_establishment_permit_does_not_submit_a_stale_candidate() {
    delayed_permit(Session::sft(24));
}

fn delayed_permit(mut session: Session) {
    let model = session.service.panels[0].model.clone();
    let end = await_expiry(&mut session);
    let deadline = session.service.presentations[0].deadline;
    send_timeout(&mut session, end);
    session.until(|s| s.next_demand == 3);
    assert_eq!(session.service.presentations[0].deadline, deadline);
    let frame = session.frame(&model);
    assert_eq!((frame.generation, frame.uploads), (1, 1));
    assert_eq!(session.service.next_demand, 3);
}

fn await_expiry(session: &mut Session) -> ContentFramePermit {
    session.until(|s| {
        s.presentations
            .first()
            .is_some_and(|p| p.phase == PresentationPhase::DemandSent)
    });
    let pending = &mut session.service.presentations[0];
    let deadline = pending.deadline;
    // Age the local send without sleeping or changing the peer's clock.
    *pending.demand_sent_at.as_mut().unwrap() -= Duration::from_secs(1);
    session.until(|s| s.presentations[0].phase != PresentationPhase::DemandSent);
    let pending = &session.service.presentations[0];
    assert_eq!(pending.phase, PresentationPhase::AwaitPermitExpiry);
    assert_eq!(pending.deadline, deadline);
    assert_eq!(session.service.next_candidate_generation, 1);
    assert_eq!(session.service.next_demand, pending.demand_id + 1);
    pending.permit.clone().unwrap()
}

fn send_timeout(session: &mut Session, mut end: ContentFramePermit) {
    end.state = 2;
    end.reason = ContentReason::Timeout as u16;
    end.ttl_ms = 0;
    end.max_candidate_bytes = 0;
    session.service.pending_content.push_back((
        TransactionId::from_raw(91),
        ShellContentRecord::FramePermit(end),
    ));
}

#[test]
fn another_permit_timeout_cannot_restart_the_demand() {
    let mut session = Session::new(24);
    let mut end = await_expiry(&mut session);
    end.permit_id += 1;
    send_timeout(&mut session, end);
    assert_eq!(
        session.service.step().unwrap_err(),
        "frame permit ended unexpectedly"
    );
    assert_eq!(session.service.next_candidate_generation, 1);
    assert_eq!(session.service.next_demand, 2);
}

#[test]
fn replacement_permits_share_the_original_response_budget() {
    let mut session = Session::new(24);
    let end = await_expiry(&mut session);
    let deadline = session.service.presentations[0].deadline;
    send_timeout(&mut session, end);
    let end = await_expiry(&mut session);
    assert_eq!(session.service.presentations[0].deadline, deadline);
    session.service.presentations[0].deadline = Instant::now();
    send_timeout(&mut session, end);
    assert_eq!(
        session.service.step().unwrap_err(),
        "content AwaitPermitExpiry response timed out"
    );
    assert_eq!(session.service.next_candidate_generation, 1);
    assert_eq!(session.service.next_demand, 3);
}

#[test]
fn an_early_permit_waits_for_slot_settlement_and_for_its_exact_expiry() {
    for expired in [false, true] {
        let mut session = Session::new(24);
        let model = session.service.panels[0].model.clone();
        session.control(Control::HoldSlots(true));
        session.until(|service| service.presentations.iter().any(|p| p.accepted));
        // The scripted file peer has no mapped control channel. Issue the same
        // demand at the held image boundary and drive the ordinary service.
        let mut pending = session.service.presentations.pop().unwrap();
        assert_eq!(pending.phase, PresentationPhase::ImageOffered);
        assert!(session.service.enqueue_frame_demand(&mut pending).unwrap());
        pending.demand_sent_at = Some(if expired {
            Instant::now() - Duration::from_secs(1)
        } else {
            Instant::now()
        });
        session.service.presentations.push(pending);
        session.until(|s| {
            s.pending_content
                .iter()
                .any(|(_, record)| matches!(record, ShellContentRecord::FramePermit(_)))
        });
        assert_eq!(session.service.next_candidate_generation, 1);
        assert_eq!(session.service.next_demand, 2);
        session.control(Control::HoldSlots(false));
        if expired {
            session.until(|s| s.presentations[0].phase == PresentationPhase::AwaitPermitExpiry);
            assert_eq!(session.service.next_candidate_generation, 1);
            assert_eq!(session.service.next_demand, 2);
            let end = session.service.presentations[0].permit.clone().unwrap();
            send_timeout(&mut session, end);
        }
        let frame = session.frame(&model);
        assert_eq!((frame.generation, frame.uploads), (1, 1));
        assert_eq!(session.service.next_demand, if expired { 3 } else { 2 });
    }
}

#[test]
fn a_refused_image_cannot_consume_an_early_permit() {
    use sophia_shell_protocol::ContentResourceStatus;

    let mut session = Session::new(24);
    session.control(Control::HoldSlots(true));
    session.until(|s| {
        s.presentations
            .first()
            .is_some_and(|p| p.phase == PresentationPhase::ImageOffered)
    });
    let mut pending = session.service.presentations.pop().unwrap();
    let service = &mut session.service;
    assert!(service.enqueue_frame_demand(&mut pending).unwrap());
    let grant = service.limits.grant;
    let permit = ShellContentRecord::FramePermit(ContentFramePermit {
        grant,
        output: service.panels[0].output.output,
        demand_id: pending.demand_id,
        permit_id: 21,
        state: PERMIT_GRANTED,
        reason: 0,
        ttl_ms: 250,
        max_candidate_bytes: 8192,
    });
    let refusal = ShellContentRecord::ResourceStatus(ContentResourceStatus {
        grant,
        resource: pending.resource,
        status: 3,
        reason: ContentReason::Cancelled as u16,
        next_ordinal: 0,
        admitted_bytes: 0,
    });
    let tx = TransactionId::from_raw(91);
    service.pending_content.push_back((tx, permit));
    service.pending_content.push_back((tx, refusal));
    assert!(
        service
            .advance_presentation(pending)
            .unwrap_err()
            .contains("image resource was rejected")
    );
    assert_eq!(service.next_candidate_generation, 1);
    assert!(service.panels[0].presented.is_none());
}
