---
id: pf4er77j
date: 2026-09-13
kind: plan
status: active
tags: [plan, daily-driver, shell]
---
# Lom daily-driver critical path

## Scope and exit

The first daily-driver milestone is one protected Lom shell process presenting
the ironbar-inspired Minimal panel on every admitted output: workspace state,
active output, clock and an anchored calendar popout. Workspace pills invoke
the exact presented action. Preserve launcher/switcher access on the same
admitted connection and retain Narthex as a separate-session rollback client.
The earlier wording promising simultaneous Narthex coexistence was incorrect:
Sophia has one native shell slot.

The [accepted GPU decision](../decisions/1qikt1av-use-explicit-gpu-permission-with-renderer-neutral-sophia-presentation.md)
keeps GPU rendering under explicit startup permission, without requiring a
custom kernel, hard GPU quota, Waybridge, GTK, private display or Vello inside
Sophia. Direct GPU access accepts driver/resource-availability risk. It grants
no foreign pixels or general pointer stream. Engine owns placement,
composition, target selection and revocation; Lom owns its TEA model,
Xilem/Masonry views and Vello renderer. KDL preserves supported ironbar concepts
without promising drop-in CSS or complete feature compatibility.

Daily-driver status requires deterministic checks and attended native evidence
from the exact installed release. Software snapshots, offscreen renders,
private-socket fixtures and Prepared are not native retirement or visible UI.
Retain historical evidence with its original identities; none validates the new
launch policy automatically. This plan does not authorize install or live tests.

Focused title, battery/system, tray, hot reload and wider ironbar parity remain
parallel work. New image transport, content deltas and a GPU bridge remain
candidates. The first useful panel must not wait for those architectures.

## Ordering and paired ownership

Sophia owns the [server critical path](https://github.com/sophia-org/sophia/blob/master/docs/notes/plans/1m3z9q0j-lom-and-sophia-portable-gpu-shell-critical-path.md).
Task IDs are repository-local: `depends:` names local tasks and
`peer:sophia/tNNN` names paired work. A peer's completion does not close this
repository's task. Both sides may cite one exact integration evidence record
when it proves their distinct exits.

| Step | Lom task | Sophia task | Shared exit |
| --- | --- | --- | --- |
| 1 | t003: admitted device and asynchronous renderer | t097: direct launch grant and backing charges | A protected stock-Linux GPU render can prove or refuse the exact permission |
| 2 | t004: candidate-bound actions and acknowledgement | t098: presented target dispatch | One exact presented workspace action; stale and unpresented cases refused |
| 3 | t005: calendar popout | t099: placement, composition and dismissal | Coherent panel/popout lifecycle and consumed outside dismissal |
| 4 | t006: per-output and reconnect recovery | t100: topology, epoch and retirement owners | Fresh state and drained obligations through loss/replacement |
| 5 | t020: descriptor workflows; t007: package | t101: shared workflow support and verifier | One shell retains desktop controls and an exact rollback |
| 6 | t008: attended matrix; t009: soak; t010: promotion | t081: native-shell acceptance | Both ledgers and product claims match the exact installed evidence |

Steps 1 and 2 can be developed independently under contained tests. Popouts
need input. Recovery tests and descriptor integration can begin early but must
validate the combined path before packaging. Package identity includes both
accepted repository tips; keep Lom's Sophia dependency pin explicit. Coordinate
owners before shared library/transport edits and integrate clean, checked tips.
Do not import unfinished input work merely to obtain a documentation change.

## Task details

### t003

Consume the new explicit launch permission from Sophia t097; verify the actual
Vulkan/wgpu adapter against the admitted kernel device identity. Refuse missing,
ambiguous, unsupported, old-epoch or mismatched devices. Do not discover an
ambient display or select software rendering when permission is denied.
Sophia implements policy/device exposure; Lom does not provision cgroups or
claim aggregate driver-memory accounting.

Separate the synchronous GPU renderer from the protocol owner with bounded
messages and one outstanding job. Actions, revocations, permit expiry and
disconnect remain serviceable while render/readback is delayed. Keep the
existing 2000 ms readback recovery deadline, exact resource dimensions and
known CPU/readback allocation checks. Timeout retains unsafe-to-reuse work and
prevents new jobs; a worker/watchdog is not proof of cancellation of a kernel
operation. Retain the no-silent-CPU-fallback behavior.

Exit: deterministic adapter/queue/recovery tests pass, including delayed GPU
completion with ongoing control progress. A separately authorized isolated GPU
run proves the actual selected device inside the launch domain on a stock
kernel, records its capabilities/driver and image result, and verifies the
changed readback path. Mocked selection and the old preview cannot close that
hardware part; no ordinary Sophia desktop startup is needed for it.

Implementation checkpoint: Lom validates the connection-scoped grant, private
render-node character-device identity, and an exact unique non-CPU Vulkan
adapter through `VK_EXT_physical_device_drm` render major/minor identity. PCI
facts are diagnostics and cannot authorize or rescue an adapter. Production rendering
runs on a capacity-one worker with a 2000 ms recovery deadline while the service
continues protocol observation. Deterministic tests cover denied and stale
grants, ambiguous and CPU adapters, one-job ownership, quarantine after expiry,
and an indicator update arriving while rendering is outstanding. This does not
close t003: the paired contained GPU/device-exclusion proof and native retirement
evidence remain separately authorized and unrun.

The next candidate records the admitted Vulkan adapter and complete private
`/dev/dri` inventory, emits checksums for content the Engine reports Presented,
and provides a tracked Minimal live configuration with workspace pills and a
seconds clock. Sophia's paired isolated runner and tty4 gate are materialized,
but neither is hardware evidence until it is actually run and retained. t003
therefore remains active.

The first protected hardware preflight on Sophia `61c37741` and Lom `1225b12`
stopped before display takeover because no enumerated Vulkan adapter passed the
grant selector. The aggregate client error does not reveal whether enumeration
was empty or whether wgpu omitted or disagreed on the optional PCI-bus string.
The successor candidate validates Sophia's PCI vendor/device fallback within
the single-render-node domain and reports bounded adapter counts on failure.
This is a portable selection repair with deterministic coverage, not proof that
it caused the observed refusal; t003 still requires a retained hardware result.

The next protected result on Sophia `bb97c561` and Lom `6e274bd` reported one
enumerated adapter and zero non-CPU Vulkan adapters. Sophia had mounted the
render node but no `/sys`; inspected RADV/libdrm discovery requires the render
minor's DRM and PCI sysfs identity and therefore discarded the physical device
before Lom's selector ran. The repair consumes Sophia's immutable one-device
sysfs projection, preserves the actual render-minor basename and selects only an
exact DRM `dev_t` match. No CPU or PCI fallback remains. This explains the
observed enumeration failure but does not establish later RADV initialization,
rendering or native presentation; those remain hardware gates.

### t004

Export a target table with each complete view candidate. Retain the exact
mapping from candidate/interaction/target identity to TEA meaning and the
authorized indicator action token. Resolve an activation against the presented
binding, not the latest widget position or module index. Do not widen metadata,
application actions or pointer disclosure to make toolkit input convenient.

Use Sophia t098's action/acknowledgement path with bounded deduplication and
terminal outcomes. Unknown, stale, duplicate, revoked, wrong-output and
old-epoch events cannot activate replacement meaning. Prepared does not make a
target active. Cancellation and timeout must settle without keeping a widget
pressed forever, and driver work must not block the response.

Implemented in the t004 source tranche: Lom requests the discrete-input and
indicator-activation capabilities, derives non-overlapping physical targets and
retained TEA messages from the same Masonry layout as each frame, and runs a
nonblocking resource/candidate presentation ledger. An exact content action is
acknowledged before the retained message is reduced and its authorized
indicator action is emitted. Real-socket tests cover that chain. Native pointer
selection and observation remain t008 evidence.

Exit: reducer, model/trace mappings where required, and real private-socket
tests prove one valid activation plus all refusal and teardown cases. Keep
backend-queued, socket-routed and client-observed outcomes distinct. Native
physical targeting remains t008.

### t005

Implement the calendar as a separate allocation and part of a complete coherent
panel/popout candidate using Sophia t099. Bind a parent-allocation-local
physical anchor to the acknowledged allocation and parent presentation epoch;
never reconstruct a logical anchor from rounded widget coordinates. Honor the
Engine's returned physical extents, scale, coverage and no-reservation rules.

Route calendar actions through exact candidate bindings. Engine consumes
outside dismissal without exposing the outside location or replaying a click
into an application. Parent loss, output loss, replacement and revocation
withdraw dependent intent and settle resources without confusing cancellation
with final GPU or Engine release.

Exit: deterministic tests cover open, navigation/action, replacement,
dismissal/timeout, placement rejection, parent/epoch loss and retirement,
including fractional scaling. No local popup intent is recorded as visibility.

On December 25, `2338b8a` implemented this lifecycle. The private-socket
tests in `tests/support/service_calendar.rs` exercise a 5/4 scale, exact
anchor, coherent replacement, stale dismissal, forced invalidation,
timeout, refusal, retirement and release. Both frame-stream tests switch
to ordinary candidates on the same binding. Test revision `11ca48c`
also invalidates the parent of a presented calendar and checks that
the service stops using that binding. The full `tools/check.sh` passed
on that test revision, including all three runs of this regression.

Guest `captures/boot2` on `niltempus-18350509e9db410207ef` used
Sophia `d9a0ab32e` and Lom `2338b8a` on two 1280×800 outputs. Both
clock edges opened the calendar, previous and next restored the original
month, and close allowed reopening. An outside click dismissed it.
Only the following click switched workspaces. The journal recorded
actions and the capture recipe reported colour summaries. Evidence on
Crunch is under `~/.local/state/t331/t081-guest-captures`, bound by
`COMPONENTS.SHA256SUMS` in `~/.local/state/t331/t407-calendar.p67oITE8`.

The guest denied direct GPU access and failed the strict installed check
on that permission. Lom reported PeerClosed after logout in this boot.
Session recorded completed logout and exited zero. Installed GPU,
hardware and soak acceptance remain with t008 and t009.

### t006

On December 18 the panel began measuring a permit's usable time from
the demand it enqueued. An ordinary revision 10 or 13 demand now waits
for the matching timeout if the reply arrives too late. Its replacement
keeps the accepted image, candidate generation and original response
deadline. An unexpected termination still fails the presentation.

In six two-head software boots the diagnostic panel paused for 355 ms
after reading permit 4 and before acting on it. The permit lasted 250 ms.
All three runs of `302c1f0` lost bar grant 1 and recovered on grant 3.
The revised client submitted generation 4 on permit 5 and kept grant 1
in all three repeats. Each head recorded four presentations. The delay
was confined to the experiment. These runs do not cover a stall after
enqueue or physical scanout. See `~/.local/state/t331/t100-replay-3q58rliu/`
and `~/.local/state/t331/t100-lom-stale-AWGrkDMw/` on crunch.

Rust SDK `613abd0` closes a stale journal through the same path as a
revoked submit. It retains a final Submitted event and leaves a refused
ACK unconfirmed. This pin also includes the SDK's mapped poll change
at `dc7c3b5`. No producer performance comparison was made.

The device-hidden check passed. In software guest run 02, the panel
kept its original presentation through unlock and the WM committed
the first workspace click. Monitor removal and return replaced bar
grant 1 with 3 and then 5. All seven presentations matched Session.
The earlier unexpected events reply did not recur. See
`~/.local/state/t331/t100-revoke-ygBz89w0/` on crunch. The SDK still
reports a closed peer to callers. A stale stream alone cannot identify
why the grant ended.

On December 17, `787ac34` paired with Sophia `8815626cb` kept the
presented panel and its targets on candidate cancellation. Each output
coalesces dirty work for one second before retry. Private-socket tests
cover ordinary uploads and a bundled copy released before its source
settles. The previous client exited on reason 11 or rejected the copy's
release. Other rejections remain fatal.

In a two-output software guest both panels resumed on grant 1 after
unlock. Removing a monitor under lock retired the old grant and both
panels resumed on grant 3 after unlock. The two runs matched all 221
presentations. See `~/.local/state/t331/t100-cover-t29BRcxS/` on crunch
and the [paired investigation](https://github.com/sophia-org/sophia/blob/master/docs/notes/investigations/vup982br-retained-panel-pixels-can-block-fresh-component-admission-after-disconnect.md#panel-cancellation-under-lock-december-17).
Physical acceptance and uninterrupted progress of previously submitted
work under prolonged coverage remain open.

The September 15 lifecycle checkpoint retains one Xilem/Masonry host per exact
grant/output/allocation/scale generation. Reconciliation keeps the widget tree;
clock updates dirty a panel only when its configured visible text changes.
A capacity-one GPU worker feeds independent output presentation state machines.
Resource release, permits and candidate outcomes no longer impose a global
wait. Two lazy resource slots per output remain subject to advertised aggregate
byte/resource/candidate limits; upload service admits at most four chunks per
turn. Presented installs the originating model and targets through the generic
ordered client lifecycle, independently of retiring the preceding resource.

The client pins published Sophia `2e569301` directly, with no local Cargo patch.
Device-hidden `tools/check.sh` passes 50 Rust tests, 16 tooling tests, dependency
and layout checks and strict Clippy. A compiled global-retirement-wait mutant
fails the two-output private-socket control. Retained-tree controls inspect
actual Masonry widget identities; rendering in the socket fixture is simulated.
These checks do not establish GPU/driver latency, compositor owner-loop/policy
causality, or attended acceptance. Source and logs are retained in Sophia's
`.artifacts/lom-lifecycle-dev`; the failed private-cache setup precedes tests and
is not counted as a pass. Reconnect/topology, complete action latency evidence
and the paired native workload remain open.

Maintain per-output state, dirty work and generations through output addition,
removal, scale/allocation changes and content-grant replacement. Replace the
current exit-on-facts-change path with explicit bounded recovery; if the
transport/domain must restart, invalidate old work and reconstruct complete
state at the fresh epoch. Pair with Sophia t100.

Use Engine permits to schedule dirty outputs fairly and reuse unchanged
resources; a blocked render/output must not starve control traffic. Keep one
protocol owner and bounded queues. Supervisor/configuration replacement must
discard stale effects and bindings. This is restart recovery, not the optional
atomic hot-reload feature in t014.

Exit: reducer/private-socket tests exercise topology, every disconnect phase,
revocation, retained old storage and restart. Show fresh allocations and
presentations, exact terminal outcomes, no stale activation/reuse, and bounded
metadata/backlog. Add measurable idle wakeup and dirty-output scheduling checks.

The attended `20260913T221559Z` run on Sophia `826cff1b` and Lom `4340aa0`
rendered the panel and workspace pills on output 1, while output 2 stayed empty.
Sophia published both outputs, then each fresh grant prepared and presented
candidate generation 1 on output 1 before Lom exited and reconnected. The client
had incorrectly restarted candidate generations for every panel; r5 requires a
single grant-wide increasing sequence because CandidateChunk and CandidateEnd
omit output. Output 2 therefore repeated generation 1 and was rejected stale.
The repair moves generation ownership to ShellService and pins two distinct
outputs to generations 1 then 2 through a real-socket lifecycle test. This is
deterministic multi-output recovery evidence, not native acceptance; a later
attended run must still show stable panels on both outputs without reconnects.

The attended `20260914T011705Z` run on Sophia `56fc17a2` and Lom `d09e100`
removed the native content-ownership fatal and presented both outputs for the
full 20-second window. It did not establish a stable shell: 21 GPU grants and 20
`ResourceBegin` stale rejections show that each first dirty update restarted
Lom. Resource slots were interleaved per output (`[1,2]`, then `[3,4]`), so first
use followed `1,3,2`; after admitting 3, Sophia correctly refused the previously
unseen 2 below the grant-wide resource-ID high-water. Lom now assigns all
primary slots `1..N` and all alternates `N+1..2N`, making first use `1,2,3,4`
before later exact generation reuse. The real-socket two-output lifecycle pins
that order and the complete project gate passes. A new attended run must still
show one stable grant, repeated updates on both outputs, and an accepted
presented-content action; this source repair does not supply those observations.

### t020

Preserve the descriptor switcher/launcher and any other capabilities the client
negotiates within Lom's single native connection. Use existing sanitized
descriptors, complete candidates, Engine rendering/input and issuer-scoped
actions; this task does not authorize a custom raster application launcher.
Coordinate bounded demultiplexing APIs with Sophia t101 rather than leaving
unconsumed descriptor records to fill a queue. Keep their controller state out
of the GPU renderer.

Exit: real protocol fixtures show launcher/switcher operation while panels
update, including unknown/old records, acknowledgements, reconnect and content
failure. Required ordinary desktop controls remain accessible with one shell
slot. Narthex is an independently verified fallback, not a simultaneous client.

### t007

Package the paired, accepted Sophia/Lom commits after t003 through t006 and
t020. Supply protected panel/theme KDL and a desktop-profile selection with the
new explicit GPU permission, content/input grant and panel allowance. Record
dependency lock, hashes, policy-client identity, driver/device prerequisites
and the effective profile. Keep the known Narthex artifact/profile for rollback
under the existing supervisor; no second shell slot is assumed.

Exit: offline package verification with Sophia t101 accepts the exact inputs and
refuses old quota syntax, missing resources, changed identities and inadequate
permissions. Document the operator-authorized install, foreground acceptance,
stop and rollback procedure. Packaging does not install or accept the candidate.

### t008

Run the attended matrix on the exact installed package and every admitted
output (both outputs on the current acceptance machine). Verify actual pixels,
reservation, scale/placement, an empty focused output, workspace activation,
clock update, calendar open/action/dismissal, no click-through, descriptor
launcher/switcher, stop/relaunch and topology/reconnect recovery. Observe
rollback to Narthex in a separate session. Pair results with Sophia t081.

Exit: retained evidence binds each action to the correct candidate's actual
native retirement, source/binary/profile/grant/device identities and observed
behavior. A fixture-reported Presented is insufficient. Failed or unexecuted
cases remain open and cannot be replaced by older evidence.

### t009

Define a daily workload and its refresh-relative latency/resource acceptance
budgets before testing. Exercise idle, repeated workspace/popout/descriptor
actions, output transitions, VT suspend/resume, config/shell restart and normal
logout/login. Retain duration and exact identities. Measure render/readback,
IPC copies/bytes, Engine upload/composition and native retirement separately;
report action/frame p50/p95/p99, idle wakeups, queue depth, warmed storage and
retirement counts. Averages or local render time alone cannot prove responsiveness.

Exit: the declared workload meets its budgets, old generations drain, there is
no sustained storage growth or lost accepted obligation, and failures/recovery
have evidence. Device incidents remain visible; direct GPU mode promises no
hard driver VRAM isolation. Fixes require a new exact-candidate acceptance record.


The causal-evidence follow-up adds exact connection/grant and presentation epoch
to the existing `lom_panel_candidate` record. Its indicator generation remains
the render job's captured revision, not the latest snapshot at logging time.
Sophia's new workload verifier joins that origin to host-owned action, policy
and native completion records; client output cannot replace host evidence.
This diagnostic remains evidence preparation, not native acceptance. Sophia
`82342681` now wires the operator-only `lom-test` launcher to a 90-second normal
exit with a 110-second failure watchdog. Its checked-in candidate budget declares
10 seconds of warmup, 40 state-changing workspace clicks (20 per output) within
60 seconds, validated ACK p95/max 50/100 ms and exact native retirement p95/max
150/300 ms. Those are predeclared workload gates, not recovered historical
numerical approval or driver guarantees.

The launcher hashes the copied budget, profiles and exact binaries before GPU
preflight, refuses changed inputs and existing evidence directories, and runs
strict native-health/recovery plus causal workload verification after normal
exit. Host samples bracket the workload on the existing bounded five-second
cadence. Protocol/storage checks bound four reusable resource slots, bytes by
twice the two exact panel sizes, warmed resource-ID growth, candidate/allocation
and queue ownership. The final same-grant record must confirm current renderer
workers joined and every actual content/transport credit is zero. These are not
RSS or GPU residency measurements; the retained-cache 1000-cycle controls and
broader daily-driver matrix retain their separate scopes.

This next attended test covers stable two-output workspace/clock interaction
and normal cleanup, not calendar/descriptor/topology acceptance or all of t008
and t009. No native run, install or task closure is inferred from the launcher
and verifier controls. The existing `lom-test` command is the foreground entry
on tty4 after ending the graphical session; the operator must still confirm
appearance, placement and pointer behavior and retain any failure unchanged.

### t010

Promote only after t003 through t009 and t020 meet their exits and Sophia t081
agrees on the shared native evidence. Update README/architecture product claims,
record accepted configuration and rollback, and create a zk milestone linked
from the milestone index. Preserve parallel/candidate work without implying
feature parity with ironbar or universal driver compatibility.

Exit: installed identity, product claims, milestone and both task ledgers agree.

### t011 through t015

Authorized focused-title, battery/system, tray, atomic KDL reload and wider
Minimal appearance/configuration parity remain parallel scopes. Each provider
needs its own authority and bounded lifecycle. They must not expand the
critical-path contract or turn fixture values into purported live data.

### Interface steps: t015 and t024 through t029

Mason accepted these steps on 2026-12-30, with working modules ahead of looks.
They follow a comparison of Lom's documentation with ironbar `e2910c7`. The
accepted order is t011 with shortened text, the `network` module (Sophia t110),
t014, t013 with basic icons, the rest of t015, then t024, t025 and t026.

Mason added t027 through t029 later that day, after a look at Noctalia
`1da7c408f`. They take its ideas and none of its code. t027 follows `network`,
then t028 and t029. Waiting tasks join as Sophia allows them.

t011 waits for Sophia t043. Its contract allows an application's class and never
a window title, no profile setting grants it, and the running Session does not
publish it. t014 needed Sophia to supply the files again after login, which its
services role has done since `959f1ae7f`.

**t014 follows edits while Lom runs, from `d812e438b`.** One QEMU guest on
2026-12-30 ran that commit as a bar on the CPU renderer, with Session from
`c5ebb270f`. Lom started once. Screenshots after each edit showed:

| Edit | Panel |
| --- | --- |
| The shared theme replaced | New background and larger text |
| A theme that is not valid KDL | No pixel changed, and the log gave line and column |
| `config` with a different module | The new module, still in the shared theme |
| `config` with another height | No pixel changed, and the log said that it needs a new login |
| The shared theme deleted | No pixel changed |

That is one boot with one output. It shows no lock, no popout open during an edit,
no GPU renderer, no edit through a link and no physical desktop. Unit tests cover
the closed popout.

| Task | Adds | Exit |
| --- | --- | --- |
| t015 | Icons and images, font choice, rounded corners, borders, shadows, and shortening for long text | Each setting is parsed, bounded, documented and shown in a reviewed snapshot, and Minimal's default look does not change |
| t024 | Hover and pressed styles, tooltips, wheel steps, and dragging a slider | Each works from real pointer events in a guest session, and stops cleanly when the pointer leaves or the popout closes |
| t025 | Buttons, labels, sliders and popouts that a user writes in KDL | An example file builds one of each, and an action outside the grant is refused |
| t026 | Show and hide animations, and bar auto-hide | The extra redraw cost is measured and accepted, and an idle bar draws nothing |
| t027 | A control center: one popout with volume, network, battery, system use and the calendar | A button opens it, each part shows live facts or says that it has none, except a missing battery, which is left out, its controls work in a guest session, and it fits every allowed output size |
| t028 | A session menu: lock, log out, restart and shut down | Only actions Sophia grants are offered, Sophia asks before each destructive one, and a refusal is shown |
| t029 | A short overlay when the volume changes | It appears for a change made anywhere, leaves by itself, takes no input, and never appears during a lock |

- t028 waits for Sophia. From a reading of `2f3a7c962`, with nothing run, a bar has
  no way to ask for a lock, and log out works only through a window manager that
  offers it. Restart and shut down do not exist in Sophia. Mason accepted
  Sophia's design for all four on 2026-12-30 (decision `k7r2wmze`). Sophia asks
  "are you sure?", so Lom must not ask as well. Lock and log out come first.
- t029 waits for Sophia too. The same reading found that a bar may open a popout
  without a click, but an open popout swallows the next click elsewhere on its
  output. It needs a popout that ignores the pointer. Lom must also treat the first
  volume after an unlock as a starting point, not as a change.
- Themes and settings stay in KDL. CSS is out of scope.
- No click, scroll or timer runs a shell command. A custom control uses an action
  that Sophia already grants.
- Icons come from a small font built into Lom, so no icon file is read and every
  platform shows the same ones. A user's own icon or font file still needs a
  bounded source, which t015 must name first.
- t015 progress, 2026-12-30: `icons`, `truncate`, borders and rounded corners are
  built, with reviewed snapshots. Font choice, shadows and images remain. None of
  it has been seen on a native panel. Sophia mounts only the configuration file for
  a bar, so a font other than the bundled one needs a grant from Sophia first.
- t024 begins by recording which pointer events Sophia gives a bar on each
  platform. A missing event is a Sophia contract change, agreed there first.
- t027 progress, 2026-12-30: built with system use, battery, sound and the
  calendar, tested without a session, with a reviewed snapshot. `network`
  has its line and its own module, tested without a session. Sophia cannot grant
  that service until its stage 2, so neither has shown live figures. The guest session run is still open. Device choice
  stays in the volume popout, because Sophia allows 64 click targets for the
  panel and its popout together, and long lists would not fit a small screen.
- A different bar for each screen needs a stable output name from Sophia. No task
  covers it yet.

#### What the comparisons set aside

From ironbar `e2910c7`:

| Feature | Decision |
| --- | --- |
| CSS, JSON, YAML, TOML and Corn | Out. Configuration and themes are KDL v2 |
| Scripts, `show_if` commands and shell commands on a click | Out. A bar must not run arbitrary programs |
| Icon themes and image files | Later. The built-in icon font needs no file access |
| Media | Later, on Linux and FreeBSD. macOS does not tell ordinary programs what others play |
| Bluetooth, brightness, keyboard layout, notifications | Later. Each needs a Sophia service first |

From Noctalia `1da7c408f`, by reading its documentation and source layout, not by
running it:

| Feature | Decision |
| --- | --- |
| Control center, session menu, volume overlay | Accepted as t027, t028 and t029 |
| Brightness overlay | After a brightness service |
| Launcher calculator, emoji and window search | After the launcher work in t020. Window search needs Sophia |
| Notifications with history; microphone and camera in use | Wanted, each after a new Sophia service |
| Light and dark colour themes; a settings window | Later. The window needs t014 |
| Dock, clipboard history | Undecided. Both need more access from Sophia |
| Weather, wallpaper, desktop widgets, plugins, scripts | Out. They need network access or run code inside the bar |

### t016 through t018

Pair t016 with Sophia t102: measure the CPU-byte path before admitting shared
memory or DMA-BUF. A new transport must prove immutable acceptance, finite
overlap accounting, synchronization, cross-device behavior and final release.
No zero-copy claim follows from an imported handle.

t017 first measures reuse of the existing immutable resource/placement tables
for static panels and small clock updates. It is promoted to the critical path
with t022 on 2026-10-30, as its changed-region gate. Tiles already exist in the content
contract; the [bounded dirty-update implementation](../../retained-regions.md)
now uses them on eligible CPU panels. The native sequence pixel gate and matched
CPU comparison passed their integrity gates; h512 shows a combined reduction,
while h24 stays inconclusive. Mason accepted promotion with that limit on
2026-10-31. See the [audited result](../../region-cadence.md#audited-native-result-2026-10-31).
A new delta
contract, if needed, must name its base and pass a separate design gate.

The 2026-10-30 read-only t017 trace (Lom `3fe206dc`, SDK `99b05e34`,
Sophia `647fc6f85`) confirms that a changed region can be a new immutable
resource beside retained placements. The contract permits 32 placements and
8 surfaces; each placement names a resource and destination offset. Session's
`metadata_shell/content/projection.rs` retains each resource lease and checks
its bounds. Lom already re-places a resident resource without upload for
interaction-only changes (`src/service/presentation.rs`). A tiled bar does not
require Sophia t335's proposed writes into a retained resource.

Keep staging custody separate from resident lifetime. SDK ring admission has
at most four staging slots, but that is not a two-slots-per-tile limit. Host
`shell_transport/owned_copy.rs::publish_releases` releases the staging slot
after its exact finished source read and ordered status publication; candidate
placement leases retain the accepted resource independently. A tile design
must budget staging slots, live resources and resident/retiring bytes separately.
The owner controls and native fixture gates cover stale-tile and alternating-slot
correctness, full-frame pixel equivalence, placement order/alpha, and the
Session cost of more placements in the measured workloads. Broader content,
geometry and ordinary-rate costs remain open. Resource id/generation keys the texture
handle, but the follow-up trace found that unchanged CPU placements still incur
composition and EGL upload work. Retention saves client redraw and Session
ingestion work only; extra placement cost must be measured.

t018 covers ironbar parity beyond the tasks above. It remains deferred to a user-prioritized compatibility
list after daily-driver acceptance.

### t019

Pair with Sophia t103. A GPU bridge is a candidate only when a named isolation
or measured performance need justifies mediation. Evaluate trusted renderer
adapters, bounded job identity/queues, enforceable allocation ownership,
failure/restart behavior and a second independent implementation. A helper
executing opaque jobs is not a hard GPU quota. No new kernel, Vello requirement
in Sophia, private display or mandatory shell API is implied by this task.

### t022

Mason restored CPU redraw cost to the near-term critical path on 2026-10-30,
after direct fill landed. Sophia's
[continuous-frame CPU plan](https://github.com/sophia-org/sophia/blob/master/docs/notes/plans/4rifczhw-reduce-continuous-frame-cpu-without-weakening-custody.md)
owns the order and gates; this section records Lom's share.

Lom already skips unchanged frames (`same_panel_pixels`, raster reuse). At the
original attribution checkpoint every render was full-surface:
`src/render/cpu.rs` rasterized all width×height pixels and converted the whole
frame to premultiplied BGRA. At that
attribution checkpoint, `src/render/worker.rs` also checksummed every frame;
the qualified changes below remove that ordinary-path pass and simplify
opaque conversion. The diagnostic cadence
driver redirties after every presentation; its accounting is per reported
scanout-start interval, not causal CPU per render job:
Session+Lom+Hagia about 1600 µs per interval at 1920×24 (Lom 670–725) and about
7900 at 1920×512 (Lom 5830–6330). Direct fill against the copy reference moved
the h512 combined bound by −285 to −185 µs, and h24 stayed inconclusive. In
ordinary clock use the production smoke measured Lom at 0.500–1.167 ms/s
against a combined 9.833–11.833 ms/s. That combined row includes Session,
Provlita and Hagia as well as Lom; it motivates investigating the rest of the
process set, but does not isolate Session cost or measure ordinary redraw cost.

1. Attribute one redraw device-free at h24 and h512 with the signed `3fe206dc`
   scene and saved checksums: preparation, rasterization, conversion, checksum
   and the actual mapped-loan commit, worker and owner thread CPU separately.
2. Choose one mechanism from that split: checksum policy first if its pass
   dominates; damage-region rendering only after
   t017 shows the existing tiles and placements can carry it with exact slot
   custody, or direct premultiplied-BGRA output if conversion is material.
3. Device-free pixel and custody controls, then a fresh native comparison. A
   damage candidate also needs a changing-region workload; the cadence scene
   has no real damage.

Keep the default-off copy reference as the comparison baseline.

Step 1 completed device-free on 2026-10-30 with signed harness `8c31f95`
(production code unchanged). The [attribution report](../../redraw-attribution.md)
records 120 warmups and 200 measured renders per size, exact saved checksum
matches and real mapped loans. Mean worker CPU at h24/h512 was 156/2795 µs
for checksum, 75/1324 for conversion, and 64/552 for raster plus RGBA output.
Checksum is the first follow-up: trace its diagnostic consumers and preserve
exact pixel qualification before proposing an ordinary-path policy change.
This is not a native saving, a whole-process split or completion of t022.

On 2026-10-31, candidate branch `cpu/diagnostic-checksum` (`91e792d` source,
`332ab39` report) makes ordinary CPU hashing optional while the explicit
diagnostic entries retain exact hashes. It passed 245 Rust tests, both Clippy
configurations, pixel/custody controls and deliberate entry-policy mutations.
One offscreen hash-on/off/off/on sequence measured mean render-call CPU of
302 → 161 µs at h24 and 4811 → 1924 µs at h512; block variation is retained
in the [candidate report](https://github.com/sophia-org/lom/blob/cpu/diagnostic-checksum/docs/redraw-attribution.md).
Receipt: `~/.local/state/lom-cpu-diagnostic-checksum-01/RECEIPT.json`, SHA256
`a557db4f70093591fe3bea9ad8595244a6173c49e5fa645ec5b850635703d68b`.
At that stage this was unmerged runtime work, with no native gain or adoption claim. Ordinary
CPU logs would become schema 2 with `checksum=unavailable`; diagnostics keep
schema 1. The existing hashed cadence cannot qualify the change unchanged:
the next native design must separate pixel qualification from measuring the
no-hash path and state the observability difference. t022 remains open.

The follow-up `cpu/checksum-cadence` at `7e74dd7` subsequently passed both
native gates and independent saved-data audits, qualifying this merge.
Static ordinary-off and reference-on opaque strips were byte-equal at h24
and h512; the off arm has no producer checksum. The fixed on/off/off/on
cadence comparison measured off-minus-on accounting bounds of
−222.5..−122.5 µs at h24 and −3272.5..−3172.5 µs at h512 per reported DRM
scanout-start interval, summed over Session, Lom and Hagia, with zero missed
refreshes in all eight runs. These are accounting bounds for instrumented
executables, not confidence intervals, isolated FNV cost or production savings.
The cadence-off executable was not captured; its pixel coverage comes from
the ordinary-entry static gate and shared signed source. Qualification receipt:
`~/.local/state/lom-cpu-checksum-qualification-01/RECEIPT.json`, SHA256
`b06647759bb7bdbb4f080ce46c917a0a4a9c2a0f025aecf5d06c86177c4b967e`.
Ordinary CPU candidates now use schema 2 with `checksum=unavailable`;
diagnostic entries retain schema 1 hashes. Conversion remains unchanged,
and t022 remains open for further per-redraw work.

The separate opaque-conversion candidate `6ecf79e` then passed both native
gates and independent audits. Every actual alpha-255 pixel takes an exact
red/blue swap; all other alphas retain the existing premultiply rounding.
The new ordinary/reference static strips at h24 and h512 match the prior
authenticated captures. Both performance arms use checksum-off cadence,
baseline `7e74dd7` versus candidate `6ecf79e`, in fixed B/C/C/B order per size.
Candidate-minus-baseline bounds are −132.5..−32.5 µs at h24 and
−1225..−1122.5 µs at h512 per reported scanout-start interval, with zero
missed refreshes in all eight runs and clean cleanup. No production saving,
isolated conversion cost or cadence-entry capture is claimed. The
[full result](../../redraw-attribution.md#native-opaque-conversion-result-2026-10-31)
preserves means, limits and the pre-native CPU01 launcher refusal.
Qualification receipt: `~/.local/state/lom-cpu-opaque-qualification-01/RECEIPT.json`,
SHA256 `cfc1a12cda29dbbb777b167a662582dc57b46502675f4a0805db95b9a68004d7`.

The paired Session marginal-cost investigation qualified the opaque validation
shortcut, now on Sophia master `abe9b2fd`. S1 remains parked. The t017
[retained CPU region owner](../../retained-regions.md) now has bounded custody,
full-frame fallback, native fixture pixel equality and matched cadence evidence.
Regions minus full is −85…+15 µs at h24 (inconclusive) and −1390…−1285 µs at h512
(reduction), per reported interval; both audits reproduced the result with zero
missed refreshes. The [full result](../../region-cadence.md#audited-native-result-2026-10-31)
records per-process bounds and Mason's promotion decision. Retention still does
not avoid Session composition or EGL upload of unchanged placements. This closes
the bounded t017 investigation, not t022's broader redraw-cost work or the
CPU/GPU comparison. Ordinary-rate costs and unmeasured content/geometry remain
open; no Wayland or production saving follows from this fixture result.

## Connections

[Architecture](../../../ARCHITECTURE.md), the
[adoption ADR](../decisions/1qikt1av-use-explicit-gpu-permission-with-renderer-neutral-sophia-presentation.md)
and [configuration](../../configuration.md) own client constraints.
[Minimal evidence](../../minimal-port.md) preserves existing results.
[Sophia's paired plan](https://github.com/sophia-org/sophia/blob/master/docs/notes/plans/1m3z9q0j-lom-and-sophia-portable-gpu-shell-critical-path.md)
owns server exits; [its decision](https://github.com/sophia-org/sophia/blob/master/docs/notes/decisions/mn4mzcnf-separate-shell-presentation-from-gpu-execution-permission.md)
owns GPU/presentation policy. [Active tasks](../../../todo.md) own local status.

## 2026-09-16 workspace ownership repair

The DP-2 incident is being repaired in Sophia's explicit WM action target and
Hagia's configured workspace ownership. Lom remains a generic consumer of
published output/indicator/label/action records. Numbering belongs to the WM
profile: DP-1 1–3, DP-2 4–6; Super+number selects the current owning output.
No monitor-number table or special DP-2 selection behavior belongs in Lom.

The next attended t008/t009 run must check both disjoint labels and the exact
output that changes, steady per-output indicators, the reported DP-2 flashing,
keyboard selection, workload latency and clean shutdown. Headless policy/socket
regressions cannot close those observations. The Sophia launcher builds and
records the exact clean signed Hagia source alongside Lom/Sophia identities.
No native acceptance, installation or release claim follows from this repair.

## 2026-09-16: bar continuity and interaction-only updates

Operator evidence from Sophia capture `20260916T114128Z` confirms correct
per-output labels and mouse/keyboard switching. Both bars flashed on switching.
Sophia found a policy-cycle composition path omitting shell pixels, then
restoring them when Lom republished. That generic composition repair is separate
from this client's unnecessary rendering; reducing redraws alone could prolong
the missing bar.

Lom now separates visual invalidation from interaction revision changes. The
comparison uses the same filtered labels and colors as the view, along with
widget shape, styles, allocation-local model and formatted clocks. Unchanged
pixels reuse the resident resource in a new candidate with refreshed targets;
no GPU work/upload/retire occurs for that candidate. Geometry is reused only
when the resolved view agrees. Presented, not local rebinding or Prepared,
installs the new model/targets. In-flight render origins remain immutable and
new observations coalesce independently per output.

The private socket control verifies three renders/uploads for two initial bars
and one changed bar, followed by interaction-only candidates on both outputs.
An old resource release stays withheld while both outputs' exact actions
complete. An action before replacement Presented still uses the old targets.
CPU-raster controls compare actual Xilem/Masonry pixels, target geometry and
messages across revision-only updates and foreign-output changes. This evidence
uses supplied renderer/native outcomes at the socket boundary, not a GPU/VT run.
Candidate diagnostics distinguish `raster_source=rendered` from `reused`.

Native continuity, the full 40-action workload, latency and daily-driver
acceptance remain pending under t008/t009; no task is closed by offline checks.


### Click continuity follow-up (2026-09-16)

After bar-flash repair, an attended run reported occasional second clicks. Sophia
was cancelling the press when clock rendering replaced the candidate before
release. The shared presentation boundary now preserves only continuous equivalent
button authority, with exact-current-candidate Actions. Lom keeps a bounded target
lifetime registry independent of indicator snapshot revision; the exact retained
message supplies activation.snapshot_generation. Redraw and interaction-only
candidates use the same registry, and enqueue retries retain prepared identities.

Service tests retain old resource release while both outputs process refreshes
and exact actions; target generations stay 1 across publication revisions 1..3,
while activation messages carry their own correct publication revisions. Private
registry controls cover rename/removal/reappearance/geometry and negotiated bounds.
No GPU/native acceptance is inferred. t008/t009 remain open for 40 intended clicks,
20 per output, including clock-crossing holds, and separate clean shutdown. Sophia's
`window allocation frontend disconnected` in the retained capture remains distinct.
