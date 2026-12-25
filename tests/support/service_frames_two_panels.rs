//! Two panels share one increasing resource id space; only one frame is refused.
use super::{
    super::session::{Control, GRANT, assert_next_identity},
    *,
};
use crate::service::tests::files_peer::Message;
use sophia_shell_client::IMAGE_CAPABILITY_OWNED_RING;
use sophia_shell_protocol::*;
use std::{collections::BTreeMap, os::unix::net::UnixListener, sync::mpsc};

const WIDTH: u32 = 1920;
const HEIGHT: u32 = 24;

enum Seen {
    Refused(u64, u64),
    Admitted(u64, u64),
}

fn output(id: u64) -> ContentOutputId {
    ContentOutputId { id, generation: 3 }
}

fn allocate(request: &ContentAllocationRequest) -> ContentAllocationResult {
    ContentAllocationResult {
        grant: GRANT,
        allocation_request_id: request.allocation_request_id,
        status: 1,
        reason: 0,
        output: request.output,
        allocation: ContentAllocationId {
            id: request.output.id + 10,
            generation: 1,
        },
        parent: ContentAllocationId::default(),
        scale_generation: 5,
        logical: ContentLogicalRect {
            x: 0,
            y: 0,
            width: WIDTH,
            height: HEIGHT,
        },
        pixel: full_rect(WIDTH, HEIGHT),
        scale_numerator: 1,
        scale_denominator: 1,
        allowed_reservation_extent: HEIGHT,
        margins: ContentMargins::default(),
        acknowledged_anchor: ContentPixelRect::default(),
    }
}

/// Refuse the first frame, admit the other panel's image, and only then let the
/// refused panel finish draining its stream.
fn serve(listener: &UnixListener, controls: &mpsc::Receiver<Control>, seen: &mpsc::Sender<Seen>) {
    let peer = Peer::new(
        listener.accept().unwrap().0,
        SOPHIA_SHELL_CAPABILITY_CONTENT_SURFACE
            | SOPHIA_SHELL_CAPABILITY_DESCRIPTOR_SWITCHER
            | SOPHIA_SHELL_CAPABILITY_VIEW_INDICATORS
            | SOPHIA_SHELL_CAPABILITY_CONTENT_DISCRETE_INPUT
            | IMAGE_CAPABILITY_OWNED_RING
            | SHELL_FRAME_CAPABILITY,
    );
    peer.refuse_next_frame(false);
    peer.content(
        TransactionId::from_raw(2),
        ShellContentRecord::OutputFacts(ContentOutputFacts {
            grant: GRANT,
            facts_generation: 4,
            outputs: [2, 3]
                .map(|id| ContentOutputFactsEntry {
                    output: output(id),
                    local_width: WIDTH,
                    local_height: HEIGHT,
                    scale_numerator: 1,
                    scale_denominator: 1,
                    scale_generation: 5,
                })
                .into(),
        }),
    );
    let mut admitted = false;
    let mut draining = None;
    loop {
        if controls.try_iter().any(|c| matches!(c, Control::Stop)) {
            return;
        }
        if admitted && let Some((transaction, key)) = draining.take() {
            peer.frame(ShellFrameRecord::Closed {
                transaction,
                key,
                reason: ContentReason::Stale as u16,
            });
        }
        match peer.try_receive(Duration::from_millis(1)) {
            None => {}
            Some(Message::RefusedImage(offer, _)) => seen
                .send(Seen::Refused(offer.resource, offer.resource_generation))
                .unwrap(),
            Some(Message::Image(image, _)) => {
                admitted = true;
                seen.send(Seen::Admitted(image.resource, image.resource_generation))
                    .unwrap();
            }
            Some(Message::Frame(record)) => match *record {
                ShellFrameRecord::Open { transaction, key } => {
                    peer.frame(ShellFrameRecord::Opened {
                        transaction,
                        key,
                        ttl_millis: 250,
                    });
                }
                ShellFrameRecord::Close { transaction, key } => draining = Some((transaction, key)),
                // The other panel's image is admitted; its presentation is not needed.
                ShellFrameRecord::Commit(_) => {}
                record => panic!("client sent {record:?}"),
            },
            Some(Message::Content(tx, record)) => match *record {
                ShellContentRecord::AllocationRequest(request) => {
                    peer.content(tx, ShellContentRecord::AllocationResult(allocate(&request)));
                }
                ShellContentRecord::FrameDemand(_) => {}
                record => panic!("unexpected {record:?}"),
            },
            Some(Message::Activation(..)) => panic!("no input in this test"),
        }
    }
}

/// t409: a refused first use leaves its id unadmitted. Once the other panel's
/// higher id is admitted, Sophia accepts neither generation of the lower one.
#[test]
fn sft_refused_first_use_takes_a_new_id_after_the_other_panel_is_admitted() {
    retry_after_refused_first_use(4096);
}

/// Sophia limits distinct admitted ids, so the refused one must not use up room.
#[test]
fn sft_refused_first_use_does_not_spend_the_id_budget() {
    retry_after_refused_first_use(2);
}

fn retry_after_refused_first_use(max_resource_ids: u32) {
    let (send, seen) = mpsc::channel();
    let mut session = Session::with_server(
        (WIDTH, HEIGHT, crate::config::Position::Top),
        crate::render::RendererWorker::start_cpu().unwrap(),
        13,
        move |listener, controls, _, _| serve(&listener, &controls, &send),
    );
    session.service.renderer.regions = false;
    session.service.limits.max_resource_ids = max_resource_ids;
    assert_eq!(session.service.panels.len(), 2);
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut next = || loop {
        if let Ok(seen) = seen.try_recv() {
            break seen;
        }
        assert!(Instant::now() < deadline, "two-panel service stalled");
        session.service.step().unwrap();
        std::thread::yield_now();
    };
    let Seen::Refused(1, 1) = next() else {
        panic!("the first frame is refused at its first use");
    };
    let Seen::Admitted(2, 1) = next() else {
        panic!("the other panel's higher id is admitted");
    };
    let Seen::Admitted(id, generation) = next() else {
        panic!("the refused panel uploads again");
    };
    assert_next_identity((id, generation), &BTreeMap::from([(2, 1)]), 2);
}
