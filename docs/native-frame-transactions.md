# Sophia Frame Transactions in Lom

The default service negotiates revision 10. A build with
`experimental-frame-transactions` can explicitly request revision 13 with
`lom --serve --image-source owned-ring --frame-protocol sft`. CPU workers
may render directly into an owned-ring loan. GPU readback workers render with
their existing GPU grant and copy the completed full-panel pixels into one
loan. Both paths keep the loan across a busy submission and release it
through the same source-custody rules. The frame entry refuses DMA-BUF.

This experimental branch pins Rust SDK
`7760c34130d4cc9903808dbb032232c81bf17e6a` for mapped control discovery.
The host must separately authorize the bar, image source and frame protocol.

Lom keeps its existing retained region plan, resource owners and immutable
candidate-specific input bindings. The region-capable worker establishes its retained layout before opening
a stream. A full-panel worker can submit its first image on the stream. An eligible update uses one whole FrameCommit: retained resources,
zero or one new owned-ring image, and at most one excluded predecessor. It
does not flatten a multi-layer scene or drop retained resources to fit SFT.

The SDK owns one credit per stream and two source slots. A successful local
enqueue spends that credit; Prepared does not return it. Presented activates
the exact new targets and permits the embedded predecessor retirement, while
source-slot reuse still waits for its own exact release. Predecessor resources
also remain unavailable until ResourceReleased. The service consumes frame
outcomes and input actions in the same journal order.

An update needing multiple uploads or predecessor retirements closes and drains
an existing stream before continuing with the ordinary image/demand/candidate
path on the same connection. This fallback stays selected for that binding.
An explicit unadmitted FrameRefused spends the attempted candidate identity,
keeps the displayed scene, settles source refusal, and renders the update again
after draining. Unknown custody or transport failure fails closed.

The real CPU worker and socket client tests compare peer-composed pixels with
the full renderer across establishment, copied/retained frames and fallback.
They withhold source and resource releases independently and send actions on
both sides of Presented. This peer is a scripted protocol owner, not Sophia's
runtime or native renderer; these tests do not establish host interoperation,
tear-free scanout or performance.

Evidence: `~/.local/state/sophia-lom-frame-producer-01`. The complete locked
repository gate passes with the published SDK. Five focused controls cover the
region path, a full-panel worker at heights 24/512, explicit unadmitted refusal,
independent releases and input ordering. Removing the source-release guard or
skipping the new Presented target installation makes the corresponding test
fail; the guards were restored before the final gate.

Entry tests exercise owned-ring selection for CPU and GPU renderers and DMA-BUF
refusal before connecting. The copy test compares two full generations with
the independently rendered pixels and observes replacement of the resource.

The explicit `--frame-protocol lean` mode requires the terminal-only and lean
capabilities together with revision 13. Lom keeps eager event reads because its
owner sleeps on shell, worker and stop descriptors together.
