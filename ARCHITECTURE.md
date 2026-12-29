# Lom Architecture

**Role:** intended client architecture and implementation constraints.
**Status:** client design with a tested local Minimal UI, persistent content
lifecycle, implemented direct-GPU grant consumer, and presented workspace
and calendar actions. Native GPU and input acceptance remain open. See
[implementation evidence](docs/minimal-port.md).

Implementation must follow the [style guide](docs/style-guide.md), including
source-layout checks, test placement, logging, and warning discipline.

The client-side `crates/shell-gpu` library now owns exact DRM grant selection,
Vello GPU initialization and bounded readback, shared with Provlita. It contains
no Sophia server or shell protocol dependency. Lom retains its scene/pixel
facade, retained Xilem hosts and protocol worker. The extracted admission and
deadline controls run as workspace tests. This is reuse of the rendering owner,
not a new GPU permission, native transport or server rendering dependency.

Lom is an original native shell for Sophia. Ironbar inspires the product:
configurable panels, useful modules, flexible styling, and rich popouts. Lom
aims to preserve familiar ironbar appearance, features and configuration
concepts through an incremental port. Its configuration and themes use KDL; it
does not interpret GTK CSS or promise drop-in compatibility or source parity.

The chosen stack is Rust, Xilem's reactive layer through `xilem_masonry`,
Masonry widgets, Parley/Fontique text support, and Vello GPU rendering through
`wgpu`. A direct Sophia driver replaces the conventional window-system runner.
GTK, a private Wayland bridge, and an X11 application window are not part of
this native-shell path.

This document governs Lom's implementation choices. Sophia's admission,
graphics, content, and input contracts govern what the client may do. A Lom
configuration or library API cannot expand that authority. In particular,
Sophia's implemented CPU-byte content lifecycle does not itself grant a GPU.
The accepted [presentation/execution decision](docs/notes/decisions/1qikt1av-use-explicit-gpu-permission-with-renderer-neutral-sophia-presentation.md)
selects explicit direct GPU permission on stock Linux, with no custom kernel,
mandatory GPU bridge or Vello dependency in Sophia. The production grant remains
closed until the [paired critical path](docs/notes/plans/pf4er77j-lom-daily-driver-critical-path.md)
meets its launch and resource-accounting gates.

## 1. Ownership boundaries

The [protected GPU panel](docs/gpu-panel-sheet.md) moves presentation and release handling into the optional panel role. Its worker owns the imported drawing sheet. Session owns the separate displayed image.

The default-off [SFT producer](docs/native-frame-transactions.md) preserves
these owners and the retained CPU region plan. It changes whole-frame admission
on an explicitly selected r13 connection; the normal CLI still selects r10.
The default-off feature also exposes `--frame-protocol sft` for owned-ring
rendering, including full-panel GPU readback; the owner must separately permit that negotiation.

| Owner | Responsibilities |
| --- | --- |
| Lom application model | Module values, desired panel composition, selection, popout intent, configuration, and reduced lifecycle observations |
| Xilem and Masonry adapter | View reconciliation, widget tree, layout, private widget state, and candidate-specific interaction bindings |
| Lom runtime | Ordered intake, effects, timers, authorized service adapters, shell transport, and cancellation |
| Lom renderer | Vello scenes, GPU resources, rendering work, and local completion observations |
| Sophia session and brokers | Admission, supervision, capability grants, permitted facts, and issuer-scoped service actions |
| Sophia Engine | Authoritative placement, clipping, stacking, composition, presentation, physical target selection, capture, and revocation |
| Sophia WM | Application layout policy, including layout in the resulting work area |

Lom is one admitted shell client. Descriptor features, content, and indicator
feeds share that client's negotiated connection where supported. Modules are
not additional shell clients. Narthex remains an independent reference client;
it is a rollback option in a separate session, not a second shell beside Lom.
Lom must preserve required launcher/switcher behavior through its own admitted
descriptor capabilities before daily-driver promotion.

```mermaid
flowchart TD
    Sophia["Sophia Engine / session / authorized brokers"]
    Driver["Direct Sophia driver and protocol lifecycle"]
    Update["Lom model + Msg → update → effects"]
    Executor["Effect executors / authorized module sources"]
    Views["Xilem views and reconciliation"]
    Widgets["Masonry layout and widgets / Parley text"]
    GPU["Vello GPU / wgpu"]
    Candidate["Matching content + interaction candidate"]

    Sophia -->|"authorized facts and outcomes"| Driver
    Driver -->|"validated messages"| Update
    Update -->|"effect descriptions"| Executor
    Executor -->|"correlated results"| Update
    Update -->|"model projection"| Views
    Views --> Widgets
    Widgets -->|"scene"| GPU
    Widgets -->|"layout-bound targets"| Candidate
    GPU -->|"content handle and completion"| Candidate
    Candidate --> Driver
    Driver -->|"requests and candidates"| Sophia
```

Arrows carry records, snapshots, commands, or typed handles. They do not grant
access to another owner's mutable state. The standalone Rust desktop SDK owns
the 9P file connection and its bounded custody ledger. The driver observes
admitted tickets and presentation outcomes; model observations are projections
of those outcomes.

The service continues after bounded local progress and otherwise waits on SDK
socket, image-channel, renderer-completion and shutdown readiness. Protocol,
release and GPU-job deadlines bound that wait. A configured clock adds the next
whole-second deadline; a panel without a clock adds none. Only injected renderers
without a completion descriptor retain a four-millisecond pending-job fallback.

The serve entry installs SIGTERM and SIGINT handlers before startup. Handlers
set a cancellation flag and wake the owner's signal pipe. Normal code stops service turns, closes the 9P
connection and drops local owners, including when Lom is sandbox PID 1. Server
disconnect handling owns retirement; shutdown never replays an uncertain action
or claims that resources are already retired. Initial content waits also check
cancellation. The SDK handshake remains bounded by five seconds and renderer
startup by two seconds. Renderer startup also watches the shutdown pipe; the SDK
handshake remains bounded and checks cancellation when it returns.
Process exit reclaims any renderer worker still inside a driver operation; this
is not a GPU completion or device recovery guarantee.

## 2. Data-oriented application state

Use plain records and indexed tables for panels, modules, popouts, actions,
requests, and observed presentations. Separate desired state from acknowledged
state: requesting a popout does not mean an allocation exists or its pixels are
visible. Changed module data need not copy every panel's state.

Local identities are typed and generational where asynchronous or retained
references can outlive an entry. A module instance cannot inherit results from
its predecessor. Wire output, allocation, resource, action, and epoch identities
remain distinct from local widget IDs. Equal integers, labels, or geometry do
not establish identity or permission.

One owner mutates the application model. It contains no widgets, sockets,
Vello scenes, GPU objects, or callback closures. External effects return data;
they do not receive an `Arc<Mutex<Model>>` to mutate from worker tasks.

Xilem's view objects and Masonry's widget tree remain private presentation
structures. Data-oriented design does not require rewriting those libraries
as flat tables, removing all internal state, or introducing an ECS. Dense
storage and cached projections should follow actual traversal and update needs.

## 3. TEA application flow

The application follows the Elm Architecture:

```text
Model + Msg        → update → Model + Effects
Model              → view   → Xilem view tree
Effect + executor  → later Msg
```

These are ownership and determinism rules, not literal public Rust signatures
or a requirement to clone the model. The single owner may update its tables in
place. Given the same model and ordered message sequence, updates produce the
same semantic state and effects.

Messages include authorized facts and activations, module results, timer
observations, configuration results, and rendering/protocol outcomes. A reducer
does not read the clock, poll sockets, load fonts, render, or call host services.
View construction derives UI from state and performs no external side effects.

Components emit typed application messages through Xilem's action facilities.
The root routes them into the same reducer discipline used for external events.
Application actions do not mutate semantic state in arbitrary callbacks or
start I/O from a widget handler. Xilem and Masonry may still manage their own
internal update passes and presentation bookkeeping.

Effects are descriptions such as requesting an allocation, scheduling a timer,
requesting an authorized module operation, or cancelling a subscription. Each
asynchronous operation has a correlation identity and the relevant module,
request, or connection generation. Results for replaced or cancelled owners
cannot update their successors. Cancellation does not prove that an external
operation never executed; ambiguous actions are not blindly retried.

The runtime serializes observations before reduction and records enough
ordering information for deterministic fixtures. Preserve protocol ordering
within each connection. Apply known security revocations before dispatching
dependent queued effects; revalidate authority at execution rather than relying
only on the state when an effect was created.

Intake, pending effects, and frame work are bounded. Latest-value observations
may coalesce only when intermediate values have no contractual meaning. Actions,
terminal outcomes, cancellations, and release obligations are not replaceable
telemetry. Reserve capacity or apply explicit backpressure before accepting
work; exhaustion must have a visible bounded failure path.

TEA coordinates application behavior. It does not turn every GPU command or
Masonry layout operation into an application message, impose a global TEA loop
on Sophia Engine, or make an unbounded worker task safe. Workers cannot mutate
the UI owner, and in-process modules do not acquire crash isolation by using
messages.

## 4. Xilem and Masonry integration

Use `xilem_masonry` with `xilem_core` and Masonry. The top-level `xilem` wrapper
adds `masonry_winit`; Lom supplies a direct Sophia driver instead. Xilem owns
view construction and reconciliation. There is no separate Lom `ViewSpec`
language or replacement reconciliation framework.

The model owns semantic state: current values, selections, enabled modules, and
requested popouts. Masonry owns widget mechanics and layout caches. Temporary
widget editing state is permitted, but durable application changes cross back
as messages; it must not silently become a second authoritative module model.

The adapter projects the current model into Xilem views and uses acknowledged
allocation and scale facts to run Masonry layout. That resolved layout produces
both visual content and interaction records. A candidate binds them to the same
revision, allocation generation, and resource identities. Reusing static artwork
does not authorize mixing new pixels with old target meaning.

Masonry's alternative-driver boundary makes this integration plausible; it does
not establish compatibility with Sophia's input contract. Ordinary widget event
APIs and test harness mouse events are not automatically valid production input
routes. Exact action registration, delivery, and lifecycle behavior must be
proved with the chosen library revision.

## 5. Presented actions and popouts

Engine selects targets from the applicable presented snapshot, after clipping,
occlusion, and security precedence. Lom does not choose a target by hit-testing
newer local geometry or request a general input stream to satisfy a toolkit.

Retain an immutable binding from each candidate's target/action identity to its
semantic message and generational owner. Do not resolve a late activation by
invoking whichever callback currently occupies the same Xilem view path or
Masonry widget position. Retain the exact meaning, validate current authority
and owner lifetime, and reject stale owners without redirecting the action.
Resource-release and action-binding lifetimes are separate obligations.

Normal UI replacement does not invalidate an older binding merely because a
new local view exists: the old candidate may still be presented. Security
revocation invalidates dependent action rights immediately. Neither event
permits premature GPU storage reuse. Unknown, duplicate, or revoked activations
follow the negotiated rejection/acknowledgement rules rather than being replayed
into a replacement tree or connection.

A scripted Session exercises the panel and calendar over real sockets.
Workspace buttons emit one authorized indicator activation. Calendar actions
stay in Lom. Opening requests a separate 340 × 280 logical allocation at the
presented clock button’s physical rectangle. The renderer uses the granted
pixel size and scale. Both surfaces travel in one complete candidate.
The calendar takes no work area. A revision 13 bar drains its frame stream
before the two uploads and keeps ordinary pacing for that output binding.

An explicit close releases the allocation after a panel-only replacement.
For an outside click, Session owns withdrawal and sends an invalidation.
The SDK matches only target invocations, so Lom checks a targetless
dismissal against the presented output, candidate, epoch and allocation.
The acknowledgement and resource releases remain separate. These tests
supply presentation outcomes. Native acceptance still requires the live host.

```mermaid
sequenceDiagram
    participant E as Sophia Engine
    participant D as Sophia driver
    participant U as Lom TEA owner
    participant X as Xilem / Masonry
    participant G as Vello GPU

    E->>D: Activate exact presented panel target
    D->>U: Validated message with retained action meaning
    U->>U: Update popout intent
    U->>D: Request anchored allocation
    D->>E: Allocation request under current grant
    E-->>D: Allocation result and exact extent
    D-->>U: Acknowledged allocation fact
    U->>X: Derive views for that allocation
    X->>G: Render resolved scene when scheduled
    X->>D: Matching interaction snapshot
    G-->>D: Content readiness for the same candidate
    D->>E: Submit complete candidate under pacing permit
    E-->>D: Prepared
    E-->>D: Presented after native retirement
    D-->>U: Presentation observation
    E->>D: Outside-dismiss request; outside event consumed
    D->>U: Dismiss message without outside coordinates
    U->>D: Withdraw popout through candidate lifecycle
    D->>E: Complete replacement excluding popout
    E-->>D: Replacement presented; resources released when safe
    D-->>U: Correlated lifecycle observations
```

The popout is anchored to authorized parent presentation/allocation facts. A
rejected request cannot publish interactive content. Parent loss, output loss,
or revocation invalidates dependent work. Engine consumes outside dismissal
input, preventing click-through without disclosing the outside target or
location to Lom.

## 6. GPU rendering and resource lifetimes

The default shell transport remains the owned ring. The protected panel's
`image-source "dma-buf"` setting requests Sophia's experimental r10
capture path and fails if that capability is unavailable. `shell-gpu` exports
producer-completed LINEAR (modifier 0) XRGB8888 DMA-BUFs after a fenced release
to `VK_QUEUE_FAMILY_FOREIGN_EXT`. Lom retains each frame until the SDK observes
Accepted and SourceReleased(CaptureComplete); it performs no CPU readback in
this mode. The first phase supports opaque content and one output/device.
Candidate diagnostics use schema 2 and `checksum=unavailable` for DMA frames
and ordinary CPU ring fills; checksum-enabled paths use schema 1. Render-node export and
Vulkan-to-EGL pixel controls have passed; full Session presentation and matched
performance qualification remain open.

Use Vello GPU through `wgpu`, with Parley/Fontique for text. Fonts and assets
must be explicitly available within the admitted environment. Toolkit defaults
do not grant host filesystem, service, GPU-device, or display access.

The renderer owns its explicitly admitted device, queues, scenes, textures,
caches, and local completion tracking. Device selection verifies the actual
adapter against Session's granted kernel identity; it never derives permission
from inherited display variables or an arbitrary first enumerated adapter. The driver owns protocol resource and candidate records.
They exchange handles and observations instead of sharing mutable ownership.
Shell invalidation requests work; it does not establish an independent,
unbounded presentation clock. Use negotiated pacing and a bounded renderer
schedule. The runtime has one capacity-one GPU worker separate from
protocol/control progress; it exchanges owned requests and completions with the
TEA runtime. Dirty work is coalesced per output and unchanged resources are
reused. Visual invalidation uses the same module filtering, labels and colors
as the view. A new interaction revision with identical visual/layout inputs
reuses the resident immutable raster in a new paced candidate, without GPU
rendering or pixel upload. Its target meanings become current only at that
candidate's Presented; the previous presented bindings remain unchanged until
then. Resource retirement follows replacement of the raster, not merely a
change in the candidate identity. GPU completion is polled without blocking protocol intake. An expired
job remains quarantined and fails the service rather than allowing its resources
to be silently reused.

| Fact | What it proves |
| --- | --- |
| Allocation acknowledged | The client may propose content within those exact authorized bounds |
| Local rendering complete | The renderer's specified work completed; no desktop visibility is implied |
| Resource accepted | Content was accepted under its resource contract; targets are not activated |
| Candidate prepared | Engine accepted the candidate for rendering; it is not yet presented |
| Candidate presented | That exact candidate retired on its applicable output |
| Candidate rejected or superseded | No new presentation authority follows; separate references may still exist |
| Resource released | The protocol's consumers no longer reference it; local owners must also finish before reuse |

Sophia's initial content ADR specifies immutable CPU pixel bytes. The accepted
execution design grants direct GPU access independently of that contract,
default denied. It exposes only the selected render node under its real kernel
basename and a bounded read-only sysfs discovery projection for that node, not
host `/sys`, an application display or a host-service endpoint. Lom authorizes
the Vulkan adapter by its exact DRM render `dev_t`. Direct access
accepts driver and GPU-resource availability risk; it does not promise a hard
aggregate VRAM quota or immunity from desktop-wide device loss. No custom
kernel or particular GPU accounting controller is a prerequisite.

Any later image transport must specify formats, synchronization, import
validation, immutable acceptance, peak copy overlap, recipient ownership and
release across disconnect or device loss. An acquire fence alone does not
prevent later producer writes; a DMA-BUF alone does not establish zero-copy.

Do not assign new wire kinds, capabilities, or file-descriptor semantics here.
The operator retained GPU rendering followed by bounded readback and CPU-byte
transfer for the first native path. Measure readback, copies, Engine upload and
actual native retirement before promoting direct GPU-buffer handoff. A future
GPU bridge is optional execution work, not a shell protocol requirement or
Vello server inside Sophia. CPU rendering is not a silent production fallback.

The protected panel's `renderer "cpu"` setting, or an overriding `lom --serve
--renderer cpu`, selects an explicit, opt-in Vello CPU mode; GPU remains the
default and neither mode falls back to the other. Arguments override the panel
the same way for `renderer` and `image-source`, and the resolved CPU and DMA-BUF
pair is refused before connecting. It reads no GPU grant and requires the owned
ring (`dma-buf` is refused). The service acquires the connection's single SDK
ring loan before queueing the sole render job, keeps polling while the same
capacity-one worker renders the retained scene into the exact slot payload and
converts it in place with the readback path's premultiplied-BGRA conversion. At
acquire the owner snapshots the render identity, scale fraction, current and
target slot, target resource ID and generation, and the exact `RingUpload`
(topology, dimensions and peeked resource ID); it compares that snapshot field
for field, and the worker's reported identity and geometry against it, at
completion and again immediately before commit, and commits the snapshot's
metadata. A result stale at completion is aborted with no Offer, resource ID or
slot generation spent and the panel is rendered again. Once staged, a stale
snapshot, a refused commit or the presentation deadline is terminal like every
other service error, and the caller must drop and restart the service. Before a
successful Offer the loan is aborted before the error returns, so nothing is
published or spent and the slot is not restored. After a successful Offer a
timeout stays terminal without rolling back IDs or reclaiming settlement
custody. Accepted plus the exact SlotReleased still precede reuse. A worker
error or panic drops the loan, faulting the ring before the completion wake; a
timed out job keeps its storage and the service ends. Its startup record
(`gpu=not-used`) names the source-selected renderer and is not admission
evidence. This removes the client-side copy into the slot only; native
presentation, default adoption and performance are unqualified.

The default-off `diagnostic-cpu-reference` feature builds a separate
`lom-cpu-reference` binary that accepts exactly `--serve`. Its protected panel
selects `renderer "cpu"` for the direct fill above or the feature-only
`renderer "cpu-copy-reference"`, which renders the same retained scene with the
same Vello CPU renderer into an owned image, applies the readback conversion and
uses the existing slice upload. After arguments and the panel are merged, and
before any connection, the ordinary binary refuses the copy reference, the
diagnostic binary refuses GPU, and both refuse CPU with DMA-BUF. Its startup
records add `diagnostic=cpu-reference`. The feature-on ordinary `check-config`
still parses that panel; a default build refuses the spelling. The reference
exists to compare the two CPU arms and is never a production mode or fallback.

Pixel FNV64 is diagnostic evidence, not content admission or release evidence.
Ordinary CPU ring fills omit the checksum pass and report
`lom_panel_candidate schema=2 ... checksum=unavailable`; `RingFill.checksum`
is `None`. The reference and original cadence entries explicitly request the full converted-byte
hash, preserving schema 1 and the exact existing FNV64 values. Enabling the
feature alone does not enable hashes in ordinary `lom`. No environment or
config switch selects this policy. GPU readback and DMA behavior are unchanged.

For a matched checksum-policy measurement, the same feature also builds
`lom-cpu-cadence-no-checksum`. This entry accepts exactly `--serve` and only
the protected `renderer "cpu"`; GPU, copy-reference, DMA-BUF and any
`SOPHIA_SHELL_WORK_STATS` are refused before connecting. It uses the ordinary
CPU worker policy, the direct diagnostic renderer record, and adds exactly
`lom_checksum_policy schema=1 checksum=unavailable diagnostic=cpu-cadence`.
It runs the same cadence loop, quota, counters and timing writer below, with
schema-2 candidates. It provides no producer checksum or per-frame pixel
equality evidence. Pixel qualification and native CPU qualification are
separate gates described in [redraw attribution](docs/redraw-attribution.md).

The same feature builds `lom-cpu-cadence`, which also accepts exactly
`--serve`. It admits and refuses renderers as `lom-cpu-reference` does, starts
the same arms with the same renderer record, and also refuses any
`SOPHIA_SHELL_WORK_STATS` before connecting. It requires one output panel, owns
the work counters from zero, and prints
`lom_cadence schema=1 mode=redirty-after-presented quota=2120 diagnostic=cpu-reference`.
After each exact Presented of a rendered candidate it prints
`lom_cadence_sample` after `lom_panel_candidate` and, until 2120 candidates,
redirties the static panel. The next render still waits for the unchanged
release and `render_ready` checks. The cadence then stops redirtying and stays
connected until shutdown, when `lom_cadence_final` reports `status=complete`
only for exactly 2120 rendered candidates with no reuse, extra work or work in
flight. An extra, reused or post-quota presented candidate, or lost counters,
ends the service with a refusal instead of a sample. Sample times are
owner-thread CLOCK_MONOTONIC nanoseconds:
- `eligible_render_attempt`: after `render_ready` and the model clone, before
  the fill acquire or job submit, kept through Busy retries;
- `ring_commit_and_offer_queued`: the upload or fill commit returned its
  Offer;
- `presented_observed`: the first validated exact Presented.

None of these is a host receipt or pure raster time. The quota is not
configurable, and the cadence is a diagnostic workload, never a production mode.

Deadlines initiate recovery; they never authorize reuse of storage still held
by GPU or Engine consumers. Budget reservations and terminal-response capacity
must precede accepting obligations. Bound known allocations and retain the
one-job/2000 ms readback recovery limits; do not present them as driver-memory
or hard GPU-time enforcement. A deadline cannot guarantee a kernel operation
returns. Sophia owns its finite content and compositor-backing charges through
retirement. Measure latency distributions, retained bytes and idle wakeups on a
defined workload before claiming daily-driver performance.

## 7. Modules, styling, and permissions

A module contributes model records, message variants, reducer behavior, effects,
and Xilem views. Use compiled Rust modules initially. Dynamic plugins,
scripting, and third-party code isolation require later designs.

Modules use authorized facts and service actions through runtime adapters.
Content permission grants no arbitrary execution, application focus, clipboard,
screen capture, or ambient desktop-service access. Configuration requests
behavior within existing permissions; it does not issue grants. Unsupported
capabilities produce explicit unavailable states, not substitute application
connections or broader access.

Ironbar informs layout flexibility, useful module combinations, theming, and
popout behavior. Its host integrations are not inherited permissions. Lom owns
its KDL v2 configuration and typed KDL theme data. The implemented subset and
migration mappings are documented in [configuration](docs/configuration.md);
unknown options are rejected instead of implying compatibility. Validated style
or configuration changes become model updates and use the same presentation lifecycle.

Labels and buttons form the first workflow. Text entry, general keyboard input,
continuous controls, exceptional local coordinates, and accessibility delivery
need supported and admitted Sophia contracts. Masonry's corresponding features
are useful implementation components, not proof that these external paths exist.

## 8. Reusable developer boundary

Keep three concerns separable: Lom's module/application code, the Xilem/Masonry
Sophia adapter, and toolkit-independent shell protocol lifecycle support. Future
clients should be able to reuse transport, framing, resource accounting, pacing,
and epoch handling without adopting Lom's widget choices.

Conceptual interfaces exchange model messages, effect requests/results,
authorized allocation facts, opaque content handles, and candidate outcomes.
Toolkit trees, closures, Vello scenes, and public shader programs do not enter
`sophia_shell_v1`. Wire compatibility remains independently testable.

This is a logical dependency map, not a requirement to create a crate for every
box immediately. Exact dependency versions, Rust toolchain, and public adapter
APIs are selected and recorded during the feasibility gate. Do not add unused
framework layers in advance of that evidence.

## 9. Validation and implementation gates

No row below is satisfied by this architecture document alone.

| Gate | Required evidence |
| --- | --- |
| Library integration | Pin source revisions/toolchain; exercise `xilem_masonry` with a direct driver and establish the actual renderer boundary without the Winit runner |
| TEA determinism | Replay identical model/message fixtures; compare state and effects; reject cancelled, replaced, and previous-epoch asynchronous results |
| Presented actions | Change local view, widget order, geometry, and action meaning while an older candidate is presented; route only the exact authorized action, with duplicate/stale-owner rejection |
| Panel and popout | Exercise a label, button, anchored popout, rejection, dismissal, and parent loss; test that outside dismissal does not click through |
| Topology and authority | Scale change, output removal, disconnect, and immediate revocation invalidate dependent work without granting unpresented input or replaying actions |
| Resource and queue bounds | Saturation, delayed rendering, stalled consumers, and device loss produce bounded outcomes without losing accepted obligations or reusing referenced storage |
| Offscreen GPU | Render the first workflow without an X11 or Wayland application connection in an explicitly authorized GPU test environment; retain source, binary, device, timing, memory, and image evidence |
| Sophia GPU execution and handoff | Implement the accepted explicit grant on stock Linux, check its lifecycle and refusal paths, verify the admitted adapter, and retain the existing CPU-byte presentation contract; no hard VRAM quota claim |
| Native acceptance | Use the available Sophia content implementation to demonstrate real presentation and input, distinct from local GPU completion or simulated widget events |

Use reducer fixtures, Masonry's test facilities, and renderer image checks at
their respective boundaries. Simulated mouse events can test widget behavior;
they cannot establish Sophia routing, disclosure, or presented-action safety.
Keep an independent protocol client/conformance path so sharing the Lom driver
does not make every test share its assumptions.

Test traces identify source and binary versions and distinguish local, protocol,
and native outcomes. Avoid sensitive module payloads in routine diagnostics.
Native runs require explicit authorization and do not follow automatically from
an offline passing test.

## References

Sophia authority and lifecycle contracts:

- [Data-oriented design](https://github.com/sophia-org/sophia/blob/master/docs/dod.md)
- [Content shells](https://github.com/sophia-org/sophia/blob/master/docs/content-shell.md)
- [Target-resolved input](https://github.com/sophia-org/sophia/blob/master/docs/target-resolved-input.md)
- [Compositor graphics](https://github.com/sophia-org/sophia/blob/master/docs/compositor-graphics.md)
- [Accepted presentation/execution decision](https://github.com/sophia-org/sophia/blob/master/docs/notes/decisions/mn4mzcnf-separate-shell-presentation-from-gpu-execution-permission.md)
- [Initial CPU content ADR](https://github.com/sophia-org/sophia/blob/master/docs/notes/decisions/6ndjwffd-content-capability-design-for-sophia_shell_v1.md)

Library boundaries inspected for this design on 2026-09-12 (these links track
upstream branches; they are not dependency pins):

- [Xilem crate architecture](https://github.com/linebender/xilem/blob/main/ARCHITECTURE.md)
- [Non-Winit embedding through xilem_masonry](https://github.com/linebender/xilem/blob/main/xilem_masonry/src/lib.rs)
- [Xilem Elm-style messages example](https://github.com/linebender/xilem/blob/main/xilem/examples/elm.rs)
- [Masonry](https://github.com/linebender/xilem/tree/main/masonry)
- [Parley text stack](https://github.com/linebender/parley)
- [Vello GPU](https://github.com/linebender/vello)
- [Ironbar product inspiration](https://github.com/JakeStanger/ironbar)


### Button continuity across presentation (2026-09-16)

The content service assigns bounded per-panel target generations independently
of indicator publication revisions. Equivalent layouts keep button lifetimes;
changed label, semantic owner/action or geometry and removal/reappearance consume
fresh generations. The acknowledged allocation/scale owns the registry. A pending
candidate retains its assigned identities across enqueue retries; only Presented
installs its immutable messages. The exact message supplies the WM snapshot
revision, while ContentAction/ACK use the button generation. Sophia owns capture
continuity and still names the exact current presented candidate on the wire.
