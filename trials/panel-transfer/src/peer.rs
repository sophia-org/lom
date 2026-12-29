//! Separate, supplied test peer. stdin is the 9P connection. stdout is
//! a byte socket. No real shell component sees this trial's file.
use super::ContentPixels;
use sophia_pixel_transfer::{Area, Key, Outcome, Producer, Progress, Scope, Target};

#[derive(Debug)]
pub struct Readback(pub ContentPixels);
impl AsRef<[u8]> for Readback {
    fn as_ref(&self) -> &[u8] {
        self.0.bytes()
    }
}

use sophia_9p_client::pipeline::{Pipeline, PipelineLimits, Reply};
use sophia_9p_client::records::Fid;
use sophia_shell_protocol::{
    ShellContentRecord,
    shell_files::{ShellFileAck, decode_shell_file_resource_status, encode_shell_file_ack},
};
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

fn word(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}
struct Link {
    c: Pipeline,
    end: Instant,
}
impl Link {
    fn open(&mut self, root: Fid, name: &[u8], mode: u32) -> Fid {
        let (t, f) = self.c.walk(root, &[name]).unwrap();
        assert!(matches!(self.c.wait(t,self.end).unwrap(),Reply::Walk(q) if q.len()==1));
        let t = self.c.lopen(f, mode).unwrap();
        assert!(matches!(
            self.c.wait(t, self.end).unwrap(),
            Reply::Lopen { .. }
        ));
        f
    }
    fn read(&mut self, f: Fid, offset: u64, n: u32) -> Vec<u8> {
        let t = self.c.read(f, offset, n).unwrap();
        match self.c.wait(t, self.end).unwrap() {
            Reply::Read(b) if b.len() == n as usize => b,
            other => panic!("offset {offset} expected {n}, got {other:?}"),
        }
    }
    fn write(&mut self, f: Fid, b: &[u8]) {
        let t = self.c.write(f, 0, b).unwrap();
        let answer = self.c.wait(t, self.end).unwrap();
        assert!(
            matches!(answer,Reply::Write(n) if n==b.len() as u32),
            "{answer:?}"
        );
    }
}

fn event(
    b: &[u8],
    magic: &[u8; 4],
    id: [u64; 3],
    sequence: u64,
    number: u64,
    resource: u64,
    frame: u64,
) {
    assert_eq!(&b[..4], magic);
    assert_eq!(b[4..8], 96u32.to_le_bytes());
    assert_eq!([word(b, 8), word(b, 16), word(b, 24)], id);
    assert_eq!(
        [word(b, 32), word(b, 40), word(b, 48), word(b, 56)],
        [sequence, number, resource, frame]
    );
    assert_eq!(word(b, 88), 0);
}
pub fn run(
    mut draw: impl FnMut(u32, u32, usize, u64) -> (Readback, Area),
    rendered: bool,
    break_before_read: bool,
) {
    let control = UnixStream::from(std::io::stdin().as_fd().try_clone_to_owned().unwrap());
    let data = UnixStream::from(std::io::stdout().as_fd().try_clone_to_owned().unwrap());

    let timeout = Duration::from_secs(8);
    let end = Instant::now() + timeout;
    let mut c = Pipeline::over(control, PipelineLimits::default(), timeout).unwrap();
    let (t, afid) = c.auth(b"shell", b"bar").unwrap();
    assert!(matches!(c.wait(t, end).unwrap(), Reply::Auth(_)));
    let (t, root) = c.attach_with_afid(afid, b"shell", b"bar").unwrap();
    assert!(matches!(c.wait(t, end).unwrap(), Reply::Attach(_)));
    let t = c.clunk(afid).unwrap();
    assert!(matches!(c.wait(t, end).unwrap(), Reply::Clunk));
    let mut link = Link { c, end };
    let file = link.open(root, b"pixel-trial", 2);
    let events = link.open(root, b"events", 0);
    let ack = link.open(root, b"ack", 1);
    let d = link.read(file, 0, 136);
    assert_eq!(&d[..4], b"PT3D");
    assert_eq!(d[4..8], 136u32.to_le_bytes());
    let ids = [word(&d, 8), word(&d, 16), word(&d, 24)];
    assert!(!ids.contains(&0));
    let scope = Scope {
        connection: ids[0],
        grant: ids[1],
        channel: ids[2],
    };
    let targets = [40, 88].map(|at| Target {
        id: word(&d, at),
        generation: word(&d, at + 8),
        width: u32::try_from(word(&d, at + 32)).unwrap(),
        height: u32::try_from(word(&d, at + 40)).unwrap(),
    });
    let mut sender = Producer::new(scope, &targets, data).unwrap();
    let mut pending = [None; 2];
    let mut offset = 0;
    let mut order = Vec::new();
    let rounds = if rendered { 2 } else { 6 };
    for round in 0u64..rounds {
        // Offer both independently and retain each source until release.
        for number in (round * 2 + 1)..=(round * 2 + 2) {
            let i = ((number - 1) % 2) as usize;
            let frame = number.div_ceil(2);
            let at = 40 + i * 48;
            let w = u32::try_from(word(&d, at + 32)).unwrap();
            let h = u32::try_from(word(&d, at + 40)).unwrap();
            assert_eq!([w, h], [[1920, 24], [2560, 24]][i]);
            let (readback, damage) = draw(w, h, i, frame);
            let resource = 9 + i as u64;
            let key = Key {
                scope,
                number,
                target: targets[i],
                resource,
                generation: frame,
            };
            let pointer = readback.0.bytes().as_ptr();
            sender.offer(key, damage, readback).unwrap();
            assert!(pending[i].replace((key, pointer)).is_none());
            let mut offer = b"PT3O".to_vec();
            offer.extend(128u32.to_le_bytes());
            for n in ids.into_iter().chain([number, resource, frame]) {
                offer.extend(n.to_le_bytes());
            }
            offer.extend(&d[at..at + 32]);
            offer.extend(&d[32..40]);
            for n in [
                w,
                h,
                w * 4,
                1,
                damage.x,
                damage.y,
                damage.width,
                damage.height,
            ] {
                offer.extend(n.to_le_bytes());
            }
            link.write(file, &offer);
        }

        for pos in 0..2 {
            let seq = 3 * (round * 2 + pos) + 1;
            let q = link.read(events, offset, 96);
            let number = word(&q, 40);
            assert!((round * 2 + 1..=round * 2 + 2).contains(&number));
            let i = ((number - 1) % 2) as usize;
            let (key, ptr) = pending[i].take().unwrap();
            assert_eq!(key.number, number);
            order.push(number);
            let frame = round + 1;
            let resource = 9 + i as u64;
            let at = 40 + i * 48;
            let w = word(&d, at + 32) as u32;
            let h = word(&d, at + 40) as u32;
            let bytes = u64::from(w) * u64::from(h) * 4;
            event(&q, b"PT3Q", ids, seq, number, resource, frame);
            let n = word(&q, 80);
            match frame {
                1 | 2 => assert_eq!(n, bytes),
                3 | 4 => assert!(n > 0 && n < 4096),
                6 => assert_eq!(n, 4),
                _ => assert_eq!(n, 0),
            }
            let field = |at| u32::from_le_bytes(q[at..at + 4].try_into().unwrap());
            let area = Area {
                x: field(64),
                y: field(68),
                width: field(72),
                height: field(76),
            };
            sender.request(key, area, n).unwrap();
            // Have the journal read outstanding *before* serving any
            // byte. Poll both sockets, so a slow receiver cannot starve
            // the control path. The live owner also watches input.
            let tag = link.c.read(events, offset + 96, 88).unwrap();
            if break_before_read {
                assert_eq!(number, 1);
                link.c.poll().unwrap();
                write_first(&mut sender, key, end);
                return;
            }
            let status = loop {
                use rustix::event::{PollFd, PollFlags, Timespec, poll};
                assert!(Instant::now() < end);
                link.c.poll().unwrap();
                if let Some((t, r)) = link.c.take_reply() {
                    assert_eq!(t, tag);
                    let Reply::Read(bytes) = r else {
                        panic!("unexpected status {r:?}")
                    };
                    break bytes;
                }
                match sender.turn().unwrap() {
                    Progress::Sent(done) => {
                        assert_eq!(done, key);
                        continue;
                    }
                    Progress::More => continue,
                    Progress::Idle | Progress::Waiting => {}
                }
                let interest = link.c.io_interest().unwrap();
                if interest.immediate {
                    continue;
                }
                let mut flags = PollFlags::IN;
                if interest.writable {
                    flags |= PollFlags::OUT;
                }
                let mut wait = vec![PollFd::new(&link.c, flags)];
                if let Some(fd) = sender.writable() {
                    wait.push(PollFd::from_borrowed_fd(fd, PollFlags::OUT));
                }
                let left =
                    Timespec::try_from(end.saturating_duration_since(Instant::now())).unwrap();
                match poll(&mut wait, Some(&left)) {
                    Ok(_) | Err(rustix::io::Errno::INTR) => {}
                    Err(e) => panic!("poll {e}"),
                }
            };
            assert_eq!(word(&status, 24), seq + 1);
            let record = decode_shell_file_resource_status(&status).unwrap();
            assert_eq!(record.transaction.raw(), number);
            let ShellContentRecord::ResourceStatus(s) = record.record else {
                panic!("missing status")
            };
            assert_eq!(
                [
                    s.grant.connection_epoch,
                    s.grant.content_grant_epoch,
                    s.resource.id,
                    s.resource.generation
                ],
                [ids[0], ids[1], resource, frame]
            );
            assert_eq!((s.status, s.reason, s.admitted_bytes), (2, 0, bytes));
            sender
                .status(key, Outcome::Accepted, s.admitted_bytes)
                .unwrap();
            let r = link.read(events, offset + 184, 96);
            event(&r, b"PT3R", ids, seq + 2, number, resource, frame);
            assert_eq!(r[64..88], [0; 24]);
            let held = sender.release(key, Outcome::Accepted).unwrap();
            assert_eq!(held.0.bytes().as_ptr(), ptr);
            link.write(
                ack,
                &encode_shell_file_ack(ShellFileAck {
                    connection_epoch: ids[0],
                    sequence: seq + 2,
                })
                .unwrap(),
            );
            offset += 280;
        }
        assert!(pending.iter().all(Option::is_none));
    }
    if rendered {
        assert_eq!(order, [1, 2, 3, 4]);
    } else {
        assert_eq!(order, [1, 2, 3, 4, 6, 5, 7, 8, 9, 10, 11, 12]);
    }
    let t = link.c.clunk(file).unwrap();
    assert!(matches!(link.c.wait(t, end).unwrap(), Reply::Clunk));
}

// A deterministic schedule only for the separate failure test. First
// write part of a full image, then let the owner end the byte stream
// before giving the SDK a chance to read the outstanding journal reply.
fn write_first(sender: &mut Producer<Readback>, key: Key, end: Instant) {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    use sophia_pixel_transfer::Error;
    assert_eq!(sender.turn(), Ok(Progress::More));
    let fd = sender.writable().unwrap();
    let mut wait = [PollFd::from_borrowed_fd(fd, PollFlags::IN)];
    loop {
        let left = Timespec::try_from(end.saturating_duration_since(Instant::now())).unwrap();
        match poll(&mut wait, Some(&left)) {
            Ok(1) => break,
            Err(rustix::io::Errno::INTR) if Instant::now() < end => continue,
            other => panic!("expected byte socket close, got {other:?}"),
        }
    }
    assert!(
        wait[0]
            .revents()
            .intersects(PollFlags::HUP | PollFlags::ERR)
    );
    assert_eq!(
        sender.turn(),
        Err(Error::Io(std::io::ErrorKind::BrokenPipe))
    );
    assert!(sender.writable().is_none());
    assert!(matches!(
        sender.release(key, Outcome::Accepted),
        Err(Error::Closed)
    ));
    assert_eq!(sender.turn(), Err(Error::Closed));
}
