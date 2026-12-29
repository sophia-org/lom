//! File-contract peer for the service assertions. Only 9P bytes cross the
//! socket. Whole candidates are split into the SDK's neutral records for the
//! existing lifecycle assertions; upload bytes come from actual slot writes.

use super::files_wire::{EPOCH, Wire};
use sophia_shell_protocol::{shell_files::*, *};
use std::{
    os::unix::net::UnixStream,
    sync::mpsc,
    time::{Duration, Instant},
};

pub enum Message {
    #[cfg(feature = "experimental-frame-transactions")]
    /// Refused before admission; true when the stream had already expired.
    RefusedImage(RingOffer, bool),
    #[cfg(feature = "experimental-frame-transactions")]
    Frame(Box<ShellFrameRecord>),
    Content(TransactionId, Box<ShellContentRecord>),
    Activation(TransactionId, ShellIndicatorActivation),
    /// One ring offer verified by the peer, with the slot bytes it read.
    Image(ShellImageMetadata, Vec<u8>),
}

enum Command {
    // This shared peer is also compiled by the r10-only integration suite.
    #[allow(dead_code)]
    #[cfg(feature = "experimental-frame-transactions")]
    RefuseNextFrame {
        expired: bool,
    },
    #[allow(dead_code)]
    #[cfg(feature = "experimental-frame-transactions")]
    Frame(ShellFrameRecord),
    Content(TransactionId, ShellContentRecord),
    Indicators(TransactionId, ShellIndicatorSnapshot),
    Activation(TransactionId, ShellIndicatorActivationOutcome),
    /// Withhold SlotReleased (Accepted still goes out); false sends the held ones.
    HoldSlotReleases(bool),
    Barrier(mpsc::Sender<()>),
    Stop,
}

pub struct Peer {
    command: mpsc::Sender<Command>,
    messages: mpsc::Receiver<Message>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Peer {
    // SFT scenarios live in the in-crate region suite; r10 integration reuses this peer.
    #[allow(dead_code)]
    #[cfg(feature = "experimental-frame-transactions")]
    pub fn refuse_next_frame(&self, expired: bool) {
        self.command
            .send(Command::RefuseNextFrame { expired })
            .unwrap();
    }
    #[allow(dead_code)]
    #[cfg(feature = "experimental-frame-transactions")]
    pub fn frame(&self, record: ShellFrameRecord) {
        self.command.send(Command::Frame(record)).unwrap();
    }
    pub fn new(stream: UnixStream, capabilities: u64) -> Self {
        Self::with_refusal(stream, capabilities, None)
    }

    pub fn with_refusal(
        stream: UnixStream,
        capabilities: u64,
        refuse: Option<ShellFileKind>,
    ) -> Self {
        Self::spawn(stream, capabilities, refuse, false)
    }

    /// A capture-granted Session: discovery, limits, one format row and
    /// ChannelReady all name owned-ring plus DMA-BUF (source kinds 6).
    /// Only the in-crate handshake test uses it.
    #[allow(dead_code)]
    pub fn with_dma(stream: UnixStream, capabilities: u64) -> Self {
        Self::spawn(stream, capabilities, None, true)
    }

    fn spawn(
        stream: UnixStream,
        capabilities: u64,
        refuse: Option<ShellFileKind>,
        dma: bool,
    ) -> Self {
        let (command, commands) = mpsc::channel();
        let (messages, received) = mpsc::channel();
        let worker =
            std::thread::spawn(move || run(stream, capabilities, refuse, dma, commands, messages));
        Self {
            command,
            messages: received,
            worker: Some(worker),
        }
    }

    pub fn content(&self, tx: TransactionId, record: ShellContentRecord) {
        self.command.send(Command::Content(tx, record)).unwrap();
    }

    pub fn indicators(&self, tx: TransactionId, snapshot: ShellIndicatorSnapshot) {
        self.command
            .send(Command::Indicators(tx, snapshot))
            .unwrap();
    }

    pub fn activation(&self, tx: TransactionId, outcome: ShellIndicatorActivationOutcome) {
        self.command.send(Command::Activation(tx, outcome)).unwrap();
    }

    /// Only the CPU direct-fill Accepted-only test holds releases.
    #[allow(dead_code)]
    pub fn hold_slot_releases(&self, hold: bool) {
        self.command.send(Command::HoldSlotReleases(hold)).unwrap();
    }

    #[allow(dead_code)]
    pub fn synchronize(&self) {
        let (send, receive) = mpsc::channel();
        self.command.send(Command::Barrier(send)).unwrap();
        receive.recv_timeout(Duration::from_secs(2)).unwrap();
    }

    pub fn receive(&self) -> Message {
        self.messages.recv_timeout(Duration::from_secs(3)).unwrap()
    }

    /// A bounded wait that lets a scenario stop when the client goes away.
    #[allow(dead_code)]
    pub fn try_receive(&self, timeout: Duration) -> Option<Message> {
        self.messages.recv_timeout(timeout).ok()
    }

    pub fn no_message(&self) {
        assert!(matches!(
            self.messages.recv_timeout(Duration::from_millis(50)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
    }
}

impl Drop for Peer {
    fn drop(&mut self) {
        let _ = self.command.send(Command::Stop);
        if let Some(worker) = self.worker.take() {
            let result = worker.join();
            if !std::thread::panicking() {
                result.unwrap();
            }
        }
    }
}

fn object_header(kind: ShellFileKind) -> ShellFileHeader {
    ShellFileHeader {
        kind,
        connection_epoch: EPOCH,
        submission_id: 0,
        sequence: 0,
    }
}

fn run(
    stream: UnixStream,
    capabilities: u64,
    refuse: Option<ShellFileKind>,
    dma: bool,
    commands: mpsc::Receiver<Command>,
    messages: mpsc::Sender<Message>,
) {
    let mut wire = Wire::new(stream);
    let revision = if capabilities & SHELL_FRAME_CAPABILITY != 0 {
        13
    } else {
        10
    };
    wire.revision = revision;
    #[cfg(feature = "experimental-frame-transactions")]
    let mut frame_submissions = Vec::new();
    #[cfg(feature = "experimental-frame-transactions")]
    let mut refuse_next_frame = None;
    #[cfg(feature = "experimental-frame-transactions")]
    let mut opened = None;
    let limits = ContentLimits::prototype(super::GRANT);
    wire.object(
        "limits",
        15,
        encode_shell_file_limits(object_header(ShellFileKind::Limits), limits.clone()).unwrap(),
    );
    static ENDPOINT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    // The clock keeps a reused PID from meeting an earlier run's endpoint.
    let endpoint_name = format!(
        "lom-image-{}-{}-{}.sock",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
        ENDPOINT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    let endpoint_path = std::env::temp_dir().join(&endpoint_name);
    let image_listener = seqpacket_listener(&endpoint_path);
    let source_kinds = if dma { 6 } else { 4 };
    wire.object(
        "image-channel",
        41,
        discovery_text(&endpoint_name, source_kinds),
    );
    wire.object("image-limits", 42, image_limits_record(dma));
    wire.object("image-formats", 43, image_formats_record(dma));
    let mut image_socket: Option<std::os::fd::OwnedFd> = None;
    let mut hello_seen = false;
    let mut ring: Option<(RingIdentity, u64, std::os::fd::OwnedFd)> = None;
    let mut pending_ring: Option<RingRegistration> = None;
    let mut held_releases: Option<Vec<RingEvent>> = None;
    let mut negotiated = false;
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        assert!(Instant::now() < deadline, "scripted file peer deadline");
        while negotiated && let Ok(command) = commands.try_recv() {
            match command {
                #[cfg(feature = "experimental-frame-transactions")]
                Command::RefuseNextFrame { expired } => refuse_next_frame = Some(expired),
                #[cfg(feature = "experimental-frame-transactions")]
                Command::Frame(record) => emit_frame(&mut wire, &record),
                Command::Stop => return,
                Command::Barrier(done) => done.send(()).unwrap(),
                Command::HoldSlotReleases(true) => {
                    held_releases.get_or_insert_with(Vec::new);
                }
                Command::HoldSlotReleases(false) => {
                    for mut event in held_releases.take().unwrap_or_default() {
                        event.sequence = wire.next_sequence();
                        wire.event_raw(&event.encode());
                    }
                }
                Command::Content(_, ShellContentRecord::Limits(value)) => assert_eq!(value, limits),
                Command::Content(tx, record) => emit(&mut wire, tx, record),
                Command::Indicators(transaction, snapshot) => {
                    let generation = snapshot.generation;
                    let bytes = encode_shell_file_indicators(
                        object_header(ShellFileKind::Indicators),
                        &ShellFileIndicators {
                            transaction,
                            snapshot,
                        },
                    )
                    .unwrap();
                    wire.object("indicators", 100 + generation, bytes);
                    wire.announce(ShellFileKind::Indicators, generation, 100 + generation);
                }
                Command::Activation(transaction, outcome) => {
                    let body = encode_shell_file_indicator_activation_outcome_body(
                        &ShellFileIndicatorActivationOutcome {
                            transaction,
                            outcome,
                        },
                    )
                    .unwrap();
                    wire.event(ShellFileKind::IndicatorActivationOutcome, &body);
                }
            }
        }
        if !wire.pump() {
            return;
        }
        while let Some(submission) = wire.submissions.pop_front() {
            let bytes = &submission.bytes;
            let kind =
                decode_shell_file_record_at_revision(bytes, ShellFileClass::Candidate, revision)
                    .unwrap()
                    .header
                    .kind;
            if Some(kind) == refuse {
                wire.refuse(&submission);
                continue;
            }
            wire.accept(&submission, kind);
            #[cfg(feature = "experimental-frame-transactions")]
            if matches!(
                kind,
                ShellFileKind::FrameStreamOpen
                    | ShellFileKind::FrameStreamClose
                    | ShellFileKind::FrameCommit
            ) {
                let record =
                    decode_shell_frame_record(bytes, ShellFileClass::Candidate, 13, 8192).unwrap();
                if let ShellFrameRecord::Open { transaction, key } = &record {
                    opened = Some((*transaction, *key));
                }
                if let ShellFrameRecord::Commit(frame) = &record
                    && let Some(expired) = refuse_next_frame.take()
                {
                    if let Some(offer) = frame.image {
                        messages
                            .send(Message::RefusedImage(offer, expired))
                            .unwrap();
                    }
                    if expired {
                        let (transaction, key) = opened.expect("commit on an open stream");
                        let closed = ShellFrameRecord::Closed {
                            transaction,
                            key,
                            reason: ContentReason::Timeout as u16,
                        };
                        emit_frame(&mut wire, &closed);
                    }
                    let refusal = ShellFrameRecord::Refused {
                        transaction: frame.transaction,
                        grant: frame.candidate.grant,
                        output: frame.candidate.output,
                        stream_id: frame.candidate.pacing_permit,
                        candidate_generation: frame.candidate.candidate_generation,
                        request_kind: ShellFileKind::FrameCommit,
                        reason: if expired {
                            ContentReason::Stale
                        } else {
                            ContentReason::Budget
                        } as u16,
                    };
                    emit_frame(&mut wire, &refusal);
                    continue;
                }
                if let ShellFrameRecord::Commit(frame) = &record
                    && let Some(offer) = frame.image
                {
                    wire.ring_writes.push_back(offer.encode());
                }
                frame_submissions.push(record);
                continue;
            }
            let value = match kind {
                ShellFileKind::Negotiate => {
                    let hello = decode_shell_file_negotiate(bytes).unwrap();
                    assert_eq!(
                        (
                            hello.minimum_revision,
                            hello.maximum_revision,
                            hello.required_capabilities
                        ),
                        (revision, revision, capabilities)
                    );
                    let body = encode_shell_file_negotiated_body(ShellFileNegotiated {
                        welcome: ShellV1ServerWelcome {
                            selected_revision: revision,
                            connection_epoch: EPOCH,
                            capabilities,
                            max_descriptors: 16,
                            max_label_bytes: 32,
                            max_pending_activations: 16,
                        },
                        limits_published: true,
                    })
                    .unwrap();
                    wire.event(ShellFileKind::Negotiated, &body);
                    negotiated = true;
                    continue;
                }
                ShellFileKind::AllocationRequest => {
                    decode_shell_file_allocation_request(bytes).unwrap()
                }
                ShellFileKind::ResourceRetire => decode_shell_file_resource_retire(bytes).unwrap(),
                ShellFileKind::FrameDemand | ShellFileKind::ActionAck => {
                    decode_shell_file_transaction(bytes, kind).unwrap()
                }
                ShellFileKind::Candidate => {
                    let v = decode_shell_file_candidate(bytes).unwrap();
                    for record in v.candidate.parts() {
                        messages
                            .send(Message::Content(v.transaction, Box::new(record)))
                            .unwrap();
                    }
                    continue;
                }
                ShellFileKind::IndicatorActivate => {
                    let v = decode_shell_file_indicator_activate(bytes).unwrap();
                    messages
                        .send(Message::Activation(v.transaction, v.activation))
                        .unwrap();
                    continue;
                }
                _ => panic!("unexpected transaction {kind:?}"),
            };
            messages
                .send(Message::Content(value.transaction, Box::new(value.record)))
                .unwrap();
        }
        // Drive the owned-ring endpoint: Hello, ChannelReady(4),
        // Register -> RingAdmitted, D4F1 + fd -> RingReady, then
        // verify each offered slot before Accepted + SlotReleased.
        {
            use std::os::fd::{AsFd, AsRawFd, FromRawFd};
            if image_socket.is_none() && fd_ready(image_listener.as_raw_fd()) {
                let fd = unsafe {
                    libc::accept4(
                        image_listener.as_raw_fd(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        libc::SOCK_CLOEXEC,
                    )
                };
                assert!(fd >= 0, "image endpoint accept");
                image_socket = Some(unsafe { std::os::fd::OwnedFd::from_raw_fd(fd) });
            }
            if let Some(socket) = &image_socket {
                let raw = socket.as_raw_fd();
                if !hello_seen {
                    if let Some((packet, fds)) = recv_packet(raw) {
                        assert_eq!(packet.len(), ShellImagePacket::HELLO_BYTES);
                        assert!(fds.is_empty(), "Hello carries no descriptors");
                        hello_seen = true;
                        let body = ShellChannelReady {
                            channel_generation: 3,
                            granted_source_kinds: source_kinds,
                        }
                        .encode()
                        .unwrap();
                        wire.event_image(ShellFileKind::ChannelReady, &body);
                    }
                } else {
                    while let Some(bytes) = wire.ring_writes.pop_front() {
                        match RingControl::decode(&bytes).unwrap() {
                            RingControl::Register(registration) => {
                                assert!(ring.is_none(), "one ring registration");
                                let sequence = wire.next_sequence();
                                let event = RingEvent {
                                    kind: RingEventKind::RingAdmitted,
                                    identity: registration.identity,
                                    sequence,
                                    offer_id: 0,
                                    slot: 0,
                                    slot_generation: 0,
                                    resource: 0,
                                    resource_generation: 0,
                                    reason: 0,
                                    changed_generation: false,
                                };
                                wire.event_raw(&event.encode());
                                pending_ring = Some(registration);
                            }
                            RingControl::Offer(offer) => {
                                let (identity, capacity, fd) =
                                    ring.as_ref().expect("offer before RingReady");
                                assert_eq!(offer.identity, *identity);
                                let extent = 4096 + ((capacity + 4095) & !4095);
                                let base = u64::from(offer.slot) * extent;
                                let mut word = [0u8; 8];
                                let read = unsafe {
                                    libc::pread(
                                        fd.as_fd().as_raw_fd(),
                                        word.as_mut_ptr() as *mut libc::c_void,
                                        8,
                                        base as libc::off_t,
                                    )
                                };
                                assert_eq!(read, 8, "slot generation readable");
                                assert_eq!(
                                    u64::from_le_bytes(word),
                                    offer.slot_generation,
                                    "slot generation word precedes the offer"
                                );
                                let declared = u64::from(offer.width) * u64::from(offer.height) * 4;
                                let mut pixels = vec![0u8; declared as usize];
                                let read = unsafe {
                                    libc::pread(
                                        fd.as_fd().as_raw_fd(),
                                        pixels.as_mut_ptr() as *mut libc::c_void,
                                        pixels.len(),
                                        (base + 4096) as libc::off_t,
                                    )
                                };
                                assert_eq!(read as usize, pixels.len(), "ring pixels readable");
                                let metadata = ShellImageMetadata {
                                    offer_id: offer.offer_id,
                                    resource: offer.resource,
                                    resource_generation: offer.resource_generation,
                                    admission_epoch: super::GRANT.content_grant_epoch,
                                    output_id: offer.output,
                                    allocation_id: offer.allocation,
                                    topology_generation: offer.topology_generation,
                                    source_kind: 4,
                                    source_format: 1,
                                    width: offer.width,
                                    height: offer.height,
                                    stride: offer.width * 4,
                                    plane_count: 1,
                                    descriptor_count: 1,
                                    declared_bytes: declared,
                                    modifier: 0,
                                };
                                messages.send(Message::Image(metadata, pixels)).unwrap();
                                emit(
                                    &mut wire,
                                    TransactionId::from_raw(offer.offer_id),
                                    ShellContentRecord::ResourceStatus(ContentResourceStatus {
                                        grant: super::GRANT,
                                        resource: ContentResourceId {
                                            id: offer.resource,
                                            generation: offer.resource_generation,
                                        },
                                        status: 2,
                                        reason: 0,
                                        next_ordinal: 0,
                                        admitted_bytes: declared,
                                    }),
                                );
                                let mut event = RingEvent {
                                    kind: RingEventKind::SlotReleased,
                                    identity: *identity,
                                    sequence: 0,
                                    offer_id: offer.offer_id,
                                    slot: offer.slot,
                                    slot_generation: offer.slot_generation,
                                    resource: offer.resource,
                                    resource_generation: offer.resource_generation,
                                    reason: 0,
                                    changed_generation: false,
                                };
                                if let Some(held) = &mut held_releases {
                                    held.push(event);
                                } else {
                                    event.sequence = wire.next_sequence();
                                    wire.event_raw(&event.encode());
                                }
                            }
                        }
                    }
                    if ring.is_none()
                        && let Some((packet, fds)) = recv_packet(raw)
                    {
                        assert_eq!(packet.len(), 72, "ring source packet size");
                        assert_eq!(fds.len(), 1, "ring source carries one descriptor");
                        let registration = pending_ring.take().expect("source before Register");
                        let mut fds = fds;
                        let source_fd = fds.remove(0);
                        let size = unsafe {
                            let mut stat: libc::stat = std::mem::zeroed();
                            assert_eq!(libc::fstat(source_fd.as_raw_fd(), &mut stat), 0);
                            stat.st_size
                        };
                        let extent = 4096 + ((registration.capacity + 4095) & !4095);
                        assert_eq!(
                            size,
                            i64::from(registration.slots) * extent as i64,
                            "ring source size is slots times slot extent"
                        );
                        let sequence = wire.next_sequence();
                        let event = RingEvent {
                            kind: RingEventKind::RingReady,
                            identity: registration.identity,
                            sequence,
                            offer_id: 0,
                            slot: 0,
                            slot_generation: 0,
                            resource: 0,
                            resource_generation: 0,
                            reason: 0,
                            changed_generation: false,
                        };
                        wire.event_raw(&event.encode());
                        ring = Some((registration.identity, registration.capacity, source_fd));
                    }
                }
            }
        }
        #[cfg(feature = "experimental-frame-transactions")]
        for record in frame_submissions.drain(..) {
            messages.send(Message::Frame(Box::new(record))).unwrap();
        }
        std::thread::sleep(Duration::from_micros(100));
    }
}

/// Bind a SEQPACKET listener for the sealed image endpoint.
fn seqpacket_listener(path: &std::path::Path) -> std::os::fd::OwnedFd {
    use std::os::fd::FromRawFd;
    let c_path = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).unwrap();
    unsafe {
        let fd = libc::socket(libc::AF_UNIX, libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC, 0);
        assert!(fd >= 0, "seqpacket socket");
        let mut addr: libc::sockaddr_un = std::mem::zeroed();
        addr.sun_family = libc::AF_UNIX as libc::sa_family_t;
        let bytes = c_path.as_bytes();
        assert!(bytes.len() < addr.sun_path.len());
        std::ptr::copy_nonoverlapping(
            bytes.as_ptr(),
            addr.sun_path.as_mut_ptr().cast::<u8>(),
            bytes.len(),
        );
        let len = (std::mem::offset_of!(libc::sockaddr_un, sun_path) + bytes.len()) as u32;
        assert_eq!(
            libc::bind(fd, &addr as *const _ as *const libc::sockaddr, len),
            0,
            "seqpacket bind"
        );
        assert_eq!(libc::listen(fd, 4), 0, "seqpacket listen");
        std::os::fd::OwnedFd::from_raw_fd(fd)
    }
}

fn fd_ready(fd: std::os::fd::RawFd) -> bool {
    let mut pfd = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    unsafe { libc::poll(&mut pfd, 1, 0) > 0 && pfd.revents & libc::POLLIN != 0 }
}

/// Receive one packet plus any descriptors; `None` when none is ready.
fn recv_packet(fd: std::os::fd::RawFd) -> Option<(Vec<u8>, Vec<std::os::fd::OwnedFd>)> {
    use std::os::fd::FromRawFd;
    if !fd_ready(fd) {
        return None;
    }
    let mut buf = [0u8; 512];
    let mut control = [0u8; 128];
    let mut iov = libc::iovec {
        iov_base: buf.as_mut_ptr() as *mut libc::c_void,
        iov_len: buf.len(),
    };
    let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
    msg.msg_iov = &mut iov;
    msg.msg_iovlen = 1;
    msg.msg_control = control.as_mut_ptr() as *mut libc::c_void;
    msg.msg_controllen = control.len();
    let n = unsafe { libc::recvmsg(fd, &mut msg, libc::MSG_CMSG_CLOEXEC) };
    if n <= 0 {
        return None;
    }
    let mut fds = Vec::new();
    unsafe {
        let mut cmsg = libc::CMSG_FIRSTHDR(&msg);
        while !cmsg.is_null() {
            if (*cmsg).cmsg_level == libc::SOL_SOCKET && (*cmsg).cmsg_type == libc::SCM_RIGHTS {
                let count = ((*cmsg).cmsg_len - libc::CMSG_LEN(0) as usize) / 4;
                let data = libc::CMSG_DATA(cmsg) as *const i32;
                for i in 0..count {
                    fds.push(std::os::fd::OwnedFd::from_raw_fd(*data.add(i)));
                }
            }
            cmsg = libc::CMSG_NXTHDR(&msg, cmsg);
        }
    }
    Some((buf[..n as usize].to_vec(), fds))
}

fn discovery_text(endpoint: &str, source_kinds: u32) -> Vec<u8> {
    ShellImageDiscovery {
        connection_epoch: EPOCH,
        channel_generation: 3,
        endpoint: endpoint.to_owned(),
        source_kinds,
        max_offers: 4,
        max_packets_per_turn: 1,
        hello_timeout_ms: 250,
        validation_timeout_ms: 2_000,
        validation_chunk_bytes: 65_536,
        capture_interest_timeout_ms: 500,
        formats_generation: 11,
        limits_generation: 9,
    }
    .encode()
    .unwrap()
    .into_bytes()
}

fn image_limits_record(dma: bool) -> Vec<u8> {
    // The DMA reservation group is all zero or all positive.
    let dma_reservation = |value| if dma { value } else { 0 };
    let body = ShellImageLimits {
        channel_generation: 3,
        limits_generation: 9,
        max_resource_bytes: 4_194_304,
        max_sealed_backing_bytes: 16_777_216,
        max_dma_source_bytes: dma_reservation(4_194_304),
        max_renderer_allocation_bytes: dma_reservation(16_777_216),
        max_renderer_entries: dma_reservation(4) as u32,
        max_offers: 4,
        max_validation_jobs: 4,
        max_capture_jobs: dma_reservation(4) as u32,
        max_admitted_outputs: 16,
        max_format_rows_per_output: 1,
        max_width: 8192,
        max_height: 4096,
        validation_timeout_ms: 2_000,
        capture_interest_timeout_ms: 500,
        validation_chunk_bytes: 65_536,
        max_packets_per_turn: 1,
    }
    .encode()
    .unwrap();
    encode_shell_file_record_at_revision(object_header(ShellFileKind::ImageLimits), &body, 10)
        .unwrap()
}

fn image_formats_record(dma: bool) -> Vec<u8> {
    // One LINEAR XRGB row on the render node, as Session publishes for capture.
    let rows = dma
        .then_some(ShellImageFormatRow {
            output: super::OUTPUT.id,
            device_major: 226,
            device_minor: 128,
            fourcc: u32::from_le_bytes(*b"XR24"),
            flags: SHELL_IMAGE_FORMAT_FLAG_OPAQUE,
            modifier: 0,
            max_width: 8192,
            max_height: 4096,
        })
        .into_iter()
        .collect();
    let body = ShellImageFormats {
        channel_generation: 3,
        formats_generation: 11,
        limits_generation: 9,
        rows,
    }
    .encode()
    .unwrap();
    encode_shell_file_record_at_revision(object_header(ShellFileKind::ImageFormats), &body, 10)
        .unwrap()
}

#[cfg(feature = "experimental-frame-transactions")]
fn emit_frame(wire: &mut Wire, record: &ShellFrameRecord) {
    let header = ShellFileHeader {
        kind: record.kind(),
        connection_epoch: EPOCH,
        submission_id: 0,
        sequence: wire.next_sequence(),
    };
    wire.event_raw(&encode_shell_frame_record(header, record, 13).unwrap());
}

fn emit(wire: &mut Wire, transaction: TransactionId, record: ShellContentRecord) {
    if let ShellContentRecord::OutputFacts(facts) = &record {
        let generation = facts.facts_generation;
        let bytes = encode_shell_file_outputs(
            object_header(ShellFileKind::Outputs),
            &ShellFileTransactionRecord {
                transaction,
                record,
            },
        )
        .unwrap();
        wire.object("outputs", 200 + generation, bytes);
        wire.announce(ShellFileKind::Outputs, generation, 200 + generation);
        return;
    }
    let record = ShellFileTransactionRecord {
        transaction,
        record,
    };
    let (kind, body) = match &record.record {
        ShellContentRecord::AllocationResult(_) => (
            ShellFileKind::AllocationResult,
            encode_shell_file_allocation_result_body(&record).unwrap(),
        ),
        ShellContentRecord::ResourceStatus(_) => (
            ShellFileKind::ResourceStatus,
            encode_shell_file_resource_status_body(&record).unwrap(),
        ),
        ShellContentRecord::ResourceReleased(_) => (
            ShellFileKind::ResourceReleased,
            encode_shell_file_resource_released_body(&record).unwrap(),
        ),
        _ => encode_shell_file_transaction_body(&record).unwrap(),
    };
    wire.event(kind, &body);
}
