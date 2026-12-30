# lom

An original native desktop shell for [Sophia](https://github.com/sophia-org/sophia).
**Лом** (*lom*) is Russian for a crowbar or heavy iron bar.

Lom brings ironbar-inspired panels, modules and popouts to a Rust UI built from
Xilem, Masonry, Parley and Vello GPU. Its application model follows explicit
TEA messages, reducers and effects. Configuration **and themes use KDL**.

See [the protected GPU bar](docs/gpu-panel-sheet.md) for the paired desktop build, its 9P control path and ordinary recovery.

## Minimal, the first port

The first components preserve ironbar Minimal's compact panel, palette,
monospace text, workspace states and clock/calendar. The bundled configuration
retains its start/center/end arrangement. Compatibility is incremental;
Lom is an original project, not a drop-in GTK/CSS replacement.

![Minimal panel with synthetic data](tests/snapshots/minimal.png)

![Clock/calendar fixture](tests/snapshots/calendar.png)

These images come from the real Xilem/Masonry view path, rendered with a
**software test renderer** for repeatable snapshots. They show synthetic fixture
data, not an admitted shell or proof of the GPU path.

| Component | Current evidence |
| --- | --- |
| KDL panel/theme configuration | Validated with positioned diagnostics and explicit availability reporting |
| Labels and workspaces | Actual views plus revision-6 indicator intake, naming, filtering, ordering and state styling |
| Clock/calendar | Clock targets, anchored allocation, previous and next month, week numbers and dismissal tested over a scripted 9P connection. Native acceptance pending |
| System info, battery | Live text from Sophia's `system` and `battery` services, if granted |
| Volume | Live level from Sophia's `volume` service, if granted. A popout sets levels and mute and chooses devices. No drag: Sophia reports only clicks to a shell. Clicked in a guest with simulated sound, and its provider checked on a real Linux sound card; not yet used on a real desktop |
| Network | Main connection and its speed. Tested without a session. Sophia cannot grant its `network` service yet |
| Control center | One popout with system use, network, battery, sound and a calendar, from the same Sophia services. Tested without a session; not yet used on a real desktop |
| Focused title, tray | Fixture-backed text presentations only; authorized integrations and full features pending |
| Xilem/Masonry host | Windowless construction, rebuild, paint and teardown tested |
| GPU preview | Vello/Vulkan command implemented and compiled; GPU execution not yet accepted |
| Native Sophia shell | Persistent allocation/upload/pacing/presentation/retirement client passes a real-socket fixture; production GPU admission and native acceptance remain open |

The current preview uses three equally sized regions with independent clipping.
Its center stays centered; narrow layouts may clip module content. Sizes in KDL
are desired logical placement. A PNG does not acknowledge an Engine allocation.

## Try the configuration

```sh
cargo run --locked -- check-config \
  --config examples/minimal/config.kdl \
  --theme examples/minimal/theme.kdl
```

This requires no display, GPU or Sophia connection. See
[configuration and migration](docs/configuration.md) for the supported KDL subset,
style precedence, fixture grammar and intentional compatibility limits.

For an **explicitly authorized offscreen GPU run**, the separate command is:

```sh
cargo run --locked -- preview \
  --config examples/minimal/config.kdl \
  --theme examples/minimal/theme.kdl \
  --fixture examples/minimal/fixture.kdl \
  --output /tmp/lom-minimal-preview --width 1280 --scale 1
```

The output directory must not exist. The command initializes a Vulkan GPU,
writes `panel.png`, `calendar.png` when a clock is configured, and `evidence.txt`.
It refuses a reported CPU adapter. GPU failures return a nonzero exit and retain
`failure.txt`; no CPU fallback is selected. Readback is diagnostic output,
not an admitted Sophia transport. No X11, Wayland or Sophia connection is opened.

The production service uses one protected, supervisor-mounted document containing
the panel followed by its theme:

```sh
lom --serve
```

The separate Linux x86-64 review build uses the same pinned Rust SDK. Build
it with
`cargo build --locked --release --bin lom-pull --features experimental-panel-pull`.
Only the protected launcher invokes `lom-pull --serve`. Alongside the usual
role socket, launch relay, panel configuration and thickness, it must supply
`SOPHIA_PIXEL_SOURCE_FD` naming a distinct, exclusively writable, initialized
4 MiB memfd with fixed size seals. The producer needs procfs. Never give
another writer access, read while it paints or fork the producer.

This entry selects Vello CPU, revision 19 and retained frames only. It
paints one full surface into that source per update: the top bar or its one
open popout, by turns when both change. Session must offer the exact
two-surface profile; there is no fallback. A popout that does not fit the
grant has no button. The bar's allocation cannot be rebound. Topology changes, upload refusal or
uncertain custody require a fresh protected launch. Source release allows
repainting. Only Presented installs action targets, and only ResourceReleased
allows the retiring resource identity to advance. The usual signal stop
closes the connection and leaves outstanding readers with Session.

The default image source is the owned ring. Put `image-source "dma-buf"` inside
the `panel` node of the protected shell configuration to opt into opaque,
producer-completed GPU buffers. The supervisor still launches `lom --serve`.
An explicit `--image-source owned-ring|dma-buf` argument overrides the config
when the caller controls the arguments. DMA requires Sophia's r10 capture grant
and currently one output/device; an unavailable grant fails startup. It does
not silently fall back. Native export and EGL import controls have passed;
full Session presentation and performance qualification are still pending.

The default renderer is the GPU. Put `renderer "cpu"` inside the `panel` node to
select Vello CPU rendering into owned-ring slots without a GPU grant; it is an
explicit choice, never a fallback, and refuses the `dma-buf` image source. An
explicit `--renderer gpu|cpu` argument overrides the config. Native CPU
presentation and performance are not yet qualified.

`--serve` is a supervisor entry point, not a command to run from an ordinary
terminal. It requires `SOPHIA_SHELL_9P_SOCKET`, `SOPHIA_SHELL_CONFIG` and
`SOPHIA_SHELL_BAR_THICKNESS`, negotiates revision 6, allocates one panel per
published output, renders with Vello, and waits for actual `Presented` outcomes
before retiring replaced resources. Production content and its discrete workspace actions remain default-denied in
the Sophia profile. The accepted
[replacement decision](docs/notes/decisions/1qikt1av-use-explicit-gpu-permission-with-renderer-neutral-sophia-presentation.md)
uses explicit direct GPU permission on stock Linux, with no custom kernel or
hard aggregate VRAM guarantee. The launch integration and exact DRM adapter check are implemented, as are
Masonry-derived workspace targets and the action acknowledgement path. Hardware
and native pointer acceptance remain open. This documentation does not enable
the grant or an ambient display fallback. Running `lom`
without a command exits with status 2. Nothing here installs or changes the
current desktop.

Both service and diagnostic connections use the standalone Rust desktop SDK,
pinned in Cargo.lock. There is no IPC transport dependency. The service refuses
`SOPHIA_SHELL_SOCKET`, including when a 9P endpoint is also supplied. It emits
`lom_shell_transport schema=1 wire=9p2000.L revision=6 epoch=...` before GPU
admission. The SDK owns object fetches, submission acknowledgement and paced
retry; Lom observes custody for every admitted upload and record. A refused or
ambiguous submission terminates the service without replay.

With `SOPHIA_LAUNCH_AUTH_FD` present, both entry points adopt the provisioned
generation channel, mark it close-on-exec, and use the SDK's bounded launch
conversation for the `shell` / `bar` claim. Session selects authority; these
strings do not grant it. The shell client continues on the authenticated root
without another attach, and retains the generation channel through shutdown.
Malformed descriptors and authentication errors fail startup without a plain
attach retry. Supplied standalone conformance sockets without that variable
retain their existing plain-attach path. The development SDK pin is signed
`9b9e9bf1b0c7ad194f507dfdb383d25ddc1553ce`; this is not a release or native
acceptance claim.

`lom content-proof --socket PATH` requires an explicitly admitted 9P file-export
socket. It requests one panel allocation, uploads canonical pixels, raises a frame
demand and submits one complete candidate under the returned permit. The
diagnostic expects a renderer-failure outcome and resource release; it
does not claim native presentation. A legacy IPC conformance host cannot run it.

## Architecture and development

Read [ARCHITECTURE.md](ARCHITECTURE.md), [the style guide](docs/style-guide.md),
[the implementation evidence](docs/minimal-port.md), and the
[daily-driver queue](todo.md). Lom tracks work with repository-local todo.txt
and `zk`; the [tracking contract](docs/work-tracking.md) defines task identity,
ordering, completion, and evidence.

- Xilem owns reconciliation; the application model contains no widgets or GPU objects.
- The runtime serializes observations and owns effects. Widgets emit semantic messages.
- Sophia owns placement, admission, composition, target selection and revocation.
- Modules acquire no ambient host-service or execution rights from configuration.
- GPU permission is independent of immutable presentation and exact native input.
- No custom kernel or mandatory GPU bridge is on the critical path; Vello remains a Lom dependency.
- The [paired implementation plan](docs/notes/plans/pf4er77j-lom-daily-driver-critical-path.md) names Lom and Sophia owners, dependencies and acceptance exits.

Lom also compiles on macOS, where it can check a configuration. It cannot show a
panel there yet: the shared memory that carries its pixels to Sophia exists only
on Linux.

Linux builds need a C toolchain, `pkg-config`, and Fontconfig development files
(`libfontconfig1-dev` on Debian/Ubuntu; `fontconfig-devel` on Void), required by
upstream Fontique. This build dependency does not enable system-font discovery
in the preview host.

```sh
sh tools/check.sh
```

The same display-free, GPU-free gate runs in CI: source-length checks, formatting,
configuration/reducer/widget/image/CLI tests, doc tests, dependency-boundary audit
and strict Clippy. Sources are reviewed at 800 lines and rejected above 1,000.
Xilem packages are pinned together; the Rust toolchain and dependency lockfile
are committed. The gate fetches locked dependencies before offline graph inspection;
use `CARGO_NET_OFFLINE=true` with an already populated cache for a disconnected run.
Do not treat software snapshots as GPU or native acceptance.

## License

Lom code is BSD-3-Clause. Adapted ironbar material and bundled fonts retain their
licenses; see [THIRD_PARTY.md](THIRD_PARTY.md) and [LICENSE](LICENSE).

### Optional service work counters

`SOPHIA_SHELL_WORK_STATS=1 lom serve ...` emits cumulative
`sophia_shell_work_stats schema=1 client=lom` records every five seconds and at
service exit (`final=1`). Counters cover service turns, readiness waits and
expirations, renders started/completed, uploads and their declared image bytes,
and candidates reusing a resident raster. `monotonic_usec` uses CLOCK_MONOTONIC.
The default is off, with no reporting timer. These counters describe client work;
they do not establish CPU savings or presentation latency. The diagnostic
`lom-cpu-cadence` refuses the variable and owns these counters itself.
