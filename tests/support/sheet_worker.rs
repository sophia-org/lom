use super::super::tests::model;
use super::*;
use std::{sync::atomic::AtomicUsize, time::Duration};

fn panel() -> Model {
    let mut m = model();
    m.config.renderer = Renderer::Gpu;
    m.epoch = scripted::GRANT.connection_epoch;
    m.output = scripted::OUTPUT.id;
    m
}
fn binding() -> Binding {
    Binding {
        identity: RenderIdentity {
            grant: scripted::GRANT,
            output: scripted::OUTPUT,
            allocation: sophia_shell_protocol::ContentAllocationId {
                id: 11,
                generation: 1,
            },
            scale_generation: 71,
        },
        topology: 41,
        pixels: (320, 32),
        scale: 1.0,
    }
}
fn key(number: u64) -> Key {
    Key {
        identity: binding().identity,
        topology: binding().topology,
        freshness: 0,
        number,
    }
}

struct Fake {
    draws: Arc<AtomicUsize>,
    fail: bool,
}
impl Panel for Fake {
    type Loan = usize;
    fn render(&mut self, scene: &mut PreviewScene) -> Result<usize, String> {
        assert_eq!(std::thread::current().name(), Some("lom-sheet"));
        assert_eq!((scene.width, scene.height), (320, 32));
        let token = self.draws.fetch_add(1, Ordering::Relaxed) + 1;
        if self.fail {
            return Err("ambiguous".into());
        }
        Ok(token)
    }
    fn release(&mut self, token: &usize) -> Result<(), String> {
        assert_eq!(*token, self.draws.load(Ordering::Relaxed));
        Ok(())
    }
}

fn wait(w: &SheetWorker) {
    let mut fds = [crate::wake::interest(w.completion_fd(), libc::POLLIN)];
    crate::wake::wait(&mut fds, Some(Duration::from_secs(3))).unwrap();
    assert_ne!(fds[0].revents, 0);
}

#[test]
fn no_cpu_no_retry_and_no_implicit_grant() {
    let once = AtomicBool::new(false);
    let mut config = panel().config;
    config.renderer = Renderer::Cpu;
    assert!(SheetWorker::spawn::<Fake>(&config, binding(), &once, || panic!()).is_err());
    config.renderer = Renderer::Gpu;
    let mut worker =
        SheetWorker::spawn::<Fake>(&config, binding(), &once, || Err("grant denied".into()))
            .unwrap();
    wait(&worker);
    assert!(worker.poll_ready().is_err());
    assert!(worker.draw(key(1), panel()).is_err());
    drop(worker);
    assert!(SheetWorker::spawn::<Fake>(&config, binding(), &once, || panic!()).is_err());
}

fn start(fail: bool) -> (SheetWorker, Arc<AtomicUsize>) {
    let draws = Arc::new(AtomicUsize::new(0));
    let seen = draws.clone();
    let mut w = SheetWorker::spawn(
        &panel().config,
        binding(),
        &AtomicBool::new(false),
        move || Ok(Fake { draws: seen, fail }),
    )
    .unwrap();
    assert!(w.draw(key(1), panel()).is_err());
    wait(&w);
    assert!(w.poll_ready().unwrap());
    (w, draws)
}

#[test]
fn keyed_loan_excludes_other_draws_and_stale_releases() {
    let (mut w, draws) = start(false);
    let mut cpu = panel();
    cpu.config.renderer = Renderer::Cpu;
    assert!(w.draw(key(1), cpu).is_err());
    let mut stale = key(1);
    stale.identity.allocation.generation += 1;
    assert!(w.draw(stale, panel()).is_err());
    assert!(w.draw(key(0), panel()).is_err());
    let mut wrong = panel();
    wrong.epoch += 1;
    assert!(w.draw(key(1), wrong).is_err());
    let mut wrong = panel();
    wrong.output += 1;
    assert!(w.draw(key(1), wrong).is_err());
    w.draw(key(1), panel()).unwrap();
    assert!(w.release_key(key(1)).is_err());
    wait(&w);
    assert_eq!(w.poll_draw().unwrap().unwrap().0, key(1));
    assert!(w.draw(key(2), panel()).is_err());
    assert!(w.release_key(stale).is_err());
    assert!(
        w.release_key(Key {
            topology: 6,
            ..key(1)
        })
        .is_err()
    );
    w.release_key(key(1)).unwrap();
    assert!(w.release_key(key(1)).is_err());
    assert!(w.draw(key(2), panel()).is_err());
    wait(&w);
    assert!(w.poll_release().unwrap());
    assert!(w.draw(key(1), panel()).is_err());
    w.draw(key(2), panel()).unwrap();
    wait(&w);
    assert_eq!(w.poll_draw().unwrap().unwrap().0, key(2));
    assert!(w.release_key(key(1)).is_err());
    w.release_key(key(2)).unwrap();
    wait(&w);
    assert!(w.poll_release().unwrap());
    assert_eq!(draws.load(Ordering::Relaxed), 2);
}

#[test]
fn ambiguous_or_late_result_cannot_be_offered_or_retried() {
    for fail in [true, false] {
        let (mut w, draws) = start(fail);
        w.draw(key(1), panel()).unwrap();
        wait(&w);
        if !fail {
            w.deadline = Some(Instant::now());
        }
        assert!(w.poll_draw().is_err());
        assert!(w.poll_draw().is_err());
        assert!(w.release_key(key(1)).is_err());
        assert!(w.draw(key(2), panel()).is_err());
        assert_eq!(draws.load(Ordering::Relaxed), 1);
    }
}

#[test]
fn opening_is_nonblocking_and_an_expired_start_cannot_recover() {
    let (ready, go) = mpsc::sync_channel(1);
    let mut w = SheetWorker::spawn(
        &panel().config,
        binding(),
        &AtomicBool::new(false),
        move || {
            assert_eq!(std::thread::current().name(), Some("lom-sheet"));
            go.recv().unwrap();
            Ok(Fake {
                draws: Arc::default(),
                fail: false,
            })
        },
    )
    .unwrap();
    assert!(!w.poll_ready().unwrap());
    assert!(w.deadline().is_some());
    w.deadline = Some(Instant::now());
    assert!(w.poll_ready().is_err());
    ready.send(()).unwrap();
    wait(&w);
    assert!(w.poll_ready().is_err());
    assert!(w.draw(key(1), panel()).is_err());
}

#[test]
fn a_number_alone_cannot_return_a_completed_draw() {
    let (mut worker, _) = start(false);
    worker.draw(key(1), panel()).unwrap();
    wait(&worker);
    worker.poll_draw().unwrap().unwrap();
    assert!(worker.outstanding.is_none());
    assert!(worker.poll_release().is_err());
    assert!(worker.draw(key(2), panel()).is_err());
}

use crate::service::tests::files_wire;
#[path = "sheet_peer.rs"]
mod scripted;
use scripted::{Peer, WAIT};
fn drive(
    c: &mut ShellConnection,
    p: &mut Peer,
    mut done: impl FnMut(&mut ShellConnection, &Peer) -> bool,
) {
    let until = Instant::now() + WAIT;
    loop {
        assert!(Instant::now() < until);
        p.pump();
        c.poll_io().unwrap();
        if done(c, p) {
            return;
        }
    }
}
fn opened(name: &str) -> (ShellConnection, Peer) {
    let path = std::env::temp_dir().join(format!("lom-{}-{name}", std::process::id()));
    let (mut c, mut p) = scripted::connect(&path);
    std::fs::remove_file(path).unwrap();
    c.take_content().unwrap().unwrap();
    scripted::publish(&mut p);
    drive(&mut c, &mut p, |c, _| c.take_content().unwrap().is_some());
    scripted::allocate(&mut p);
    drive(&mut c, &mut p, |c, _| c.take_content().unwrap().is_some());
    c.begin_panel_sheet().unwrap();
    drive(&mut c, &mut p, |c, _| {
        c.take_panel_sheet_layout().unwrap().is_some()
    });
    (c, p)
}

fn notice(
    c: &mut ShellConnection,
    p: &mut Peer,
    magic: &[u8; 4],
    number: u64,
    freshness: u64,
    status: u64,
) {
    let seq = p.next_sequence();
    let mut bytes = magic.to_vec();
    bytes.extend(96u32.to_le_bytes());
    for n in [41, 9, 41, seq, number, 11, 1, 21, 5, freshness, status] {
        bytes.extend(n.to_le_bytes())
    }
    p.event_raw(&bytes);
    drive(c, p, |_, p| p.acked == seq)
}

fn settle(c: &mut ShellConnection, p: &mut Peer, status: u64) -> Release {
    drive(c, p, |_, p| !p.offers.is_empty());
    let (tag, bytes) = p.offers.pop_front().unwrap();
    assert_eq!(&bytes[80..88], &0u64.to_le_bytes());
    notice(c, p, b"SS1R", 1, 0, status);
    assert!(c.take_panel_sheet_release().is_none());
    p.write_reply(tag, 96);
    drive(c, p, |c, _| c.io_interest().unwrap().immediate);
    c.take_panel_sheet_release().unwrap()
}

#[test]
fn same_number_from_a_different_role_never_releases() {
    let (mut w, _) = start(false);
    let (mut c, _p) = opened("owner");
    let (mut other, mut peer) = opened("foreign");
    w.draw(key(1), panel()).unwrap();
    wait(&w);
    w.poll_draw().unwrap().unwrap();
    w.offer(&mut c, key(1)).unwrap();
    other.offer_panel_sheet(1, 0).unwrap();
    assert!(w.release(settle(&mut other, &mut peer, 1)).is_err());
    assert!(w.draw(key(2), panel()).is_err());
}

#[test]
fn redraw_during_drawing_requires_old_freshness_and_withdrawal() {
    let (mut w, _) = start(false);
    let (mut c, mut p) = opened("redraw");
    let freshness = c.panel_sheet_freshness().unwrap();
    w.draw(key(1), panel()).unwrap();
    notice(&mut c, &mut p, b"SS1N", 0, 1, 0);
    assert_eq!(c.take_panel_sheet_redraw(), Some(1));
    wait(&w);
    let (completed, _) = w.poll_draw().unwrap().unwrap();
    assert_eq!(completed.freshness, freshness);
    assert!(
        w.offer(
            &mut c,
            Key {
                freshness: 1,
                ..completed
            }
        )
        .is_err()
    );
    w.offer(&mut c, completed).unwrap();
    assert!(w.draw(key(2), panel()).is_err());
    assert_eq!(
        w.release(settle(&mut c, &mut p, 2)).unwrap(),
        Status::Withdrawn
    );
    assert!(w.draw(key(2), panel()).is_err());
    wait(&w);
    assert!(w.poll_release().unwrap());
    w.draw(key(2), panel()).unwrap();
}
