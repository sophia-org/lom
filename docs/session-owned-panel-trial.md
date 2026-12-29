# Lom panel trial with Session-owned pixels

This page records the revision 16 CPU transfer rehearsal. See [the GPU bar](gpu-panel-sheet.md) for revision 17.

Private working note for Sophia t533 and t461. The trial starts from
Lom `aac8b67c059c7d69185c92f63ae44fe8f885045b`. This base includes t409.
The earlier installed build at
`2338b8ab9834aff2d6f466e939346943134fdcde` predates its retry rules.
Neither revision contains this entry. The owner approved the route and scope.
Installation, grants and physical runs require separate approval.

## What changes for the panel

Keep the retained scene, renderer, workspace actions, clock, theme and
the allocation for each output. The pilot takes the ordinary GPU readback
that already reaches `RenderImage::Cpu` as premultiplied BGRA. This enum
variant describes bytes after readback. It does not select the CPU renderer.
Session never maps those bytes. The SDK sends the rows that Session
requests into a second local channel. The source remains in Lom until the
exact release. Session receives directly into an unused private image.
After validation, only trusted display readers share it.

All control remains on the existing authenticated 9P connection. Use
the same shell journal with its ordering and credits. A write reply
cannot release storage, a release cannot install an action and only
the applicable presentation can install the corresponding targets.

## Private integration points

1. In `src/cli/serve.rs`, give the trial its own build entry. Leave
   `Entry::Ordinary` and its exact revision 10 requirements alone.
   Keep the descriptor switcher, content surface, discrete input, view
   indicators and indicator activation. Require the new transfer
   capability explicitly. No claim of an owned ring, descriptor handoff,
   frame transaction, lean acknowledgement or control ring. Refuse DMA
   import, CPU fill, unknown profiles and an incompatible welcome.
2. Use the existing authentication path in `src/cli/authentication.rs`.
   The current launch identity, component and epoch must authorize both
   streams. No second login and no discovery from an ambient socket.
3. In `src/service.rs`, after the first ContentLimits, the SDK must
   bind the byte channel before accepting work. Preserve the order of
   output facts, allocations and role limits. A restart cannot resume a
   previous epoch. Charge all pending work before granting it.
4. In `src/service/presentation.rs`, branch at the CPU byte upload in
   `advance_resource_start`. Offer metadata only. Keep the rendered
   image in the pending presentation. The SDK owns framing and cursor
   progress. The requested rows can be larger than the declared damage
   when Session needs to repair an older destination. Validate the
   resource, generation, extent and output before sending. Keep polling
   input, shutdown and the journal while blocked. Do not pack a second
   image. Reject a stale completion before publishing it.
5. In `advance_image_offered`, check the exact resource status and
   source release. Leave the nontransactional demand, permit, candidate,
   retirement and presentation steps in place. No special clock path
   or second scheduler. A failed transfer cannot assign a new action
   to an old picture. Keep t409's retry rule.
   A refusal spends no resource generation. If the first attempt at
   a new id is refused, retire that provisional id so a later admission
   cannot put the retry below the highest id. Count admitted identities
   rather than the largest number. The isolated readback test supplies
   ids and does not exercise the service allocator.

Do not assign a public bit or reuse the trial fixture's file, prefix,
receipt or supplied grant. The production SDK needs a role-bound method
and the matching Session implementation before this entry can launch.
The old ring remains the default throughout the pilot.

## Who records a broken transfer

Keep Rust's normal ignored SIGPIPE disposition. A closed byte socket
can make the next write fail while the journal still holds the reason.
Stop sending and abandon the local sources. Never wait for that record
to decide whether to recover. Session records the first transfer failure
for this launch before it settles the journal or closes the channel.
The supervisor consumes that report once, even if the client has gone.
A cancellation on the other output and a later client exit cannot
replace it or trigger a second restart. Normal logout and the end of a
grant must not start a replacement panel.

## Disposable desktop acceptance

Use a top panel on each display, 1920 by 24 and 2560 by 24 pixels. Check
the first image, clock ticks, workspace changes and action mapping.
A quiet panel on one output must not wait for an update on the other.
Exercise a changed scale, output removal, stale render, hidden panel,
busy reader, shutdown, and a fresh launch after close.

Test a deliberate failure before the first usable picture and another
after a successful update. The supervisor owns a single trial attempt.
It must withdraw the trial's input rights and grant, close both streams,
and use a fresh launch of the known good panel. Where the old picture
may remain visible, retain the image actually used until replacement.
Do not infer it from the latest submitted or accepted number. Recovery
must not reenable the trial or restart other components. Check that one
reason is recorded and retry stops if recovery itself fails.

A passing synthetic transfer proves neither this rollout nor host
qualification. Require the four guarantees, the approved comparison,
the real shell journal and the supervisor rehearsal before a live trial.
