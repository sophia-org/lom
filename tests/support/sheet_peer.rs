//! r17 role over Lom's existing scripted 9P transport.
use super::files_wire as wire;
use sophia_shell_client::{ShellConnection, panel_sheet};
use sophia_shell_protocol::{shell_files::*, *};
use std::{
    os::unix::net::UnixListener,
    time::{Duration, Instant},
};
pub use wire::Wire as Peer;

pub const WAIT: Duration = Duration::from_secs(2);

pub fn connect(path: &std::path::Path) -> (ShellConnection, Peer) {
    let listener = UnixListener::bind(path).unwrap();
    let options = panel_sheet::options(WAIT);
    let required = options.required_capabilities;
    let (done, ready) = std::sync::mpsc::channel();
    let host = std::thread::spawn(move || {
        let mut peer = Peer::new(listener.accept().unwrap().0);
        peer.revision = SOPHIA_SHELL_INDICATOR_REVISION;
        peer.object(
            "limits",
            42,
            encode_shell_file_limits(
                ShellFileHeader {
                    kind: ShellFileKind::Limits,
                    connection_epoch: wire::EPOCH,
                    submission_id: 0,
                    sequence: 0,
                },
                ContentLimits::prototype(GRANT),
            )
            .unwrap(),
        );
        let until = Instant::now() + WAIT;
        while ready.try_recv().is_err() {
            assert!(Instant::now() < until && peer.pump());
            if let Some(submission) = peer.submissions.pop_front() {
                let hello = decode_shell_file_negotiate(&submission.bytes).unwrap();
                assert_eq!(
                    (
                        hello.minimum_revision,
                        hello.maximum_revision,
                        hello.required_capabilities
                    ),
                    (17, 17, required)
                );
                peer.accept(&submission, ShellFileKind::Negotiate);
                let body = encode_shell_file_negotiated_body(ShellFileNegotiated {
                    welcome: ShellV1ServerWelcome {
                        selected_revision: 17,
                        connection_epoch: wire::EPOCH,
                        capabilities: required | SOPHIA_SHELL_CAPABILITY_WORK_AREA_RESERVATION,
                        max_descriptors: 16,
                        max_label_bytes: 128,
                        max_pending_activations: 16,
                    },
                    limits_published: true,
                })
                .unwrap();
                peer.event(ShellFileKind::Negotiated, &body);
            }
        }
        assert_eq!(peer.submitted, 1);
        peer.submitted = 0;
        peer
    });
    let role = ShellConnection::connect_files(path, options).unwrap();
    done.send(()).unwrap();
    (role, host.join().unwrap())
}

pub const GRANT: ContentGrant = ContentGrant {
    connection_epoch: 41,
    content_grant_epoch: 9,
};
pub const OUTPUT: ContentOutputId = ContentOutputId {
    id: 21,
    generation: 5,
};

pub fn publish(p: &mut Peer) {
    let facts = ContentOutputFacts {
        grant: GRANT,
        facts_generation: 41,
        outputs: vec![ContentOutputFactsEntry {
            output: OUTPUT,
            local_width: 320,
            local_height: 240,
            scale_generation: 71,
            scale_numerator: 1,
            scale_denominator: 1,
        }],
    };
    let bytes = encode_shell_file_outputs(
        ShellFileHeader {
            kind: ShellFileKind::Outputs,
            connection_epoch: 41,
            submission_id: 0,
            sequence: 0,
        },
        &ShellFileTransactionRecord {
            transaction: TransactionId::from_raw(80),
            record: ShellContentRecord::OutputFacts(facts),
        },
    )
    .unwrap();
    p.object("outputs", 50, bytes);
    p.announce(ShellFileKind::Outputs, 41, 50);
}
pub fn allocate(p: &mut Peer) {
    let allocation = ContentAllocationResult {
        grant: GRANT,
        output: OUTPUT,
        allocation: ContentAllocationId {
            id: 11,
            generation: 1,
        },
        allocation_request_id: 1,
        status: 1,
        reason: 0,
        parent: Default::default(),
        scale_generation: 71,
        scale_numerator: 1,
        scale_denominator: 1,
        logical: ContentLogicalRect {
            x: 0,
            y: 0,
            width: 320,
            height: 32,
        },
        pixel: ContentPixelRect {
            x: 0,
            y: 0,
            width: 320,
            height: 32,
        },
        allowed_reservation_extent: 32,
        margins: Default::default(),
        acknowledged_anchor: Default::default(),
    };
    let body = encode_shell_file_allocation_result_body(&ShellFileTransactionRecord {
        transaction: TransactionId::from_raw(1),
        record: ShellContentRecord::AllocationResult(allocation),
    })
    .unwrap();
    p.event(ShellFileKind::AllocationResult, &body);
    let mut bytes = b"SS1D".to_vec();
    bytes.extend(128u32.to_le_bytes());
    for n in [
        41u64, 9, 41, 21, 5, 11, 1, 71, 320, 32, 226, 128, 1280, 40960, 0x34325258,
    ] {
        bytes.extend(n.to_le_bytes())
    }
    p.object("sheet", 51, bytes);
}
