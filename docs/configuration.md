# Configuration and ironbar migration

Lom accepts KDL **v2** documents with `version 1` naming Lom's configuration
schema. Production receives one supervisor-mounted file containing exactly a
panel followed by its theme; `examples/minimal/shell.kdl` is the complete
example. The display-free `check-config` and `preview` diagnostics retain
separate `--config` and `--theme` inputs so each parser remains independently
inspectable. No legacy format importer, XDG discovery or live file watcher
exists yet.

The complete starting point is `examples/minimal/`. Module names are required,
nonempty and unique. A document contains exactly one named panel, with optional
`start`, `center` and `end` groups. Modules remain in configured group order.

```kdl
version 1
panel "main" {
    position "top"
    height 24
    margin 0 0 0 0
    popup-gap 5
    start {
        workspaces "views" {
            name-map {
                name "1" "web"
            }
            hidden "scratch"
            all-monitors #false
        }
    }
    center {
        label "greeting" {
            text "Привет — Lom"
        }
    }
    end {
        clock "time" {
            format "%d/%m/%Y %H:%M"
            format-popup "%H:%M:%S"
            show-week-numbers #true
        }
    }
}
```

## Supported settings

| Ironbar concept | Lom KDL | Behavior/default |
| --- | --- | --- |
| `position` | `position "top"` | top/bottom/left/right; default bottom |
| `height` | `height 24` | Logical thickness, 1–512; default 42 |
| margin object | `margin TOP RIGHT BOTTOM LEFT` | Signed logical values −512…512; default zero |
| `popup_gap` | `popup-gap 5` | Desired logical gap, 0–512; default 5 |
| icons | `icons #true` | Built-in icons in place of the words CPU, RAM, SWAP, BAT, VOL and NET; default false |
| module arrays | `start`, `center`, `end` blocks | Ordered named module nodes; default empty |
| label content | `label "id" { text "..."; }` | Plain UTF-8; no Pango markup or dynamic script |
| `truncate` | `truncate "end" 30` | On `label`, `focused` and `workspaces`: at most 1–256 characters, with `…` for the `start`, `middle` or `end`; default is no limit |
| workspace `name_map` | `name-map { name "old" "new"; }` | Display names only; action identity does not change |
| `hidden`, `all_monitors` | `hidden "name"`, `all-monitors #true` | Names omitted; current output only by default |
| workspace sort | implicit | Numeric displayed labels first, then lexical labels; stable ID tie-break |
| clock formats | `format`, `format-popup` | Chrono/strftime; defaults `%d/%m/%Y %H:%M`, `%H:%M:%S` |
| `show_week_numbers` | `show-week-numbers #true` | ISO week numbers; default false; Monday-first calendar |
| battery `show_if` script | `visible-when "available"` | Hide absent observation; never executes a command |
| `sys_info` | `sys-info` | CPU, memory and swap use from Sophia's [`system` service](https://github.com/sophia-org/sophia/blob/master/docs/sophia-service-files.md) |
| `battery` | `battery` | Charge, power state and time left from Sophia's [`battery` service](https://github.com/sophia-org/sophia/blob/master/docs/sophia-service-files.md) |
| `volume` | `volume` | Speaker level from Sophia's [`volume` service](https://github.com/sophia-org/sophia/blob/master/docs/sophia-service-files.md), with a popout to change it |
| none | `network` | Main connection and its speed from Sophia's [`network` service](https://github.com/sophia-org/sophia/blob/master/docs/sophia-service-files.md) |
| none | `control-center` | A button for one popout with system use, network, battery, sound and a calendar |
| `focused`, `tray` | `focused`, `tray` | Text presentations from explicit fixtures only |

`sys-info` needs `services "system"` on this shell component in Sophia's
profile, and a provider for it. Without both, or during a lock, it shows
`sys-info unavailable`, or nothing with `visible-when "available"`. It leaves
out any figure the host cannot measure. Lom reads no host files itself.

`battery` works the same way with `services "battery"`. A component that shows
both names both: `services "system" "battery"`. It reads `62% BAT charging 1:30`,
where the time is hours and minutes until full, or until empty on battery power.
Only the host's own estimate is shown, and many Linux laptops have none.

`volume` needs `services "volume"`, and `service-actions "volume"` as well to
change anything. It reads `45% VOL` or `muted VOL`. A click opens a popout with
the speakers and the microphone. Click a point on a level bar to set that level,
in steps of 5%, or of 10% when there are more than six devices to list. The
popout also mutes and chooses the default devices. It offers only what the host
allows, and shows a change once Sophia reports it. Without the action grant the
controls still appear, but a click does nothing.

`network` reads `wifi NET ↓  1MB/s ↑ 38kB/s`, `wired NET`, or `NET` when the host
cannot tell the kind, as with Wi-Fi 7 on Linux. `offline NET` means that no running
interface leads out of this computer. Being connected does not prove that the
internet can be reached. A speed that is not known yet is left out. **Sophia cannot
grant this service yet**: `services "network"` is refused until its part is built,
so for now the module shows `network unavailable`.

`control-center` takes no settings. Its button reads `MENU`, or shows an icon. The
popout has the date, system use, network, battery, sound levels with mute, and a
calendar.
Grant the same services as for the separate modules: `services "system" "battery"
"volume"`, and `service-actions "volume"` to change the sound. Those modules need
not be on the panel. A missing battery is left out, and other missing parts say
that they are unavailable. Choose devices in the `volume` popout. If a part appears
or goes away while the popout is open, it closes, because its size is fixed.

With `icons #true` on the panel, these four modules show an icon first and leave
the words out: `sys-info` has one for each figure, `battery` shows its level in
quarters and whether it is charging or plugged in, `volume` shows muted, quiet or
loud, and `network` shows wired, Wi-Fi, connected or not connected. If the host does not report a charge, no battery level is drawn. Lom draws
the icons itself from a small font built into the program, so it reads no icon
theme or image file. An icon takes the module's text colour and size. The popouts
still use words.

The current clock consumes explicit offset-bearing time observations. Locale
and timezone discovery, real-time scheduling and locale-sensitive calendars are
not integrated yet; the calendar uses Chrono's English month/day presentation.
Opening resets the calendar to the observed month. Ticks preserve navigation.
Navigation across year/leap-day boundaries and dismissal are reducer-tested.

KDL position and margins express **desired placement**. The protected service
submits them in an Engine allocation request, then renders only the acknowledged
physical rectangle and scale. It caps reservation at the smaller of the admitted
allowance and the rendered panel thickness. `popup-gap` remains local popout
intent because native popouts are not implemented. The diagnostic panel PNG does
not draw a screen or simulate reservation, margin placement or native anchoring.
For `preview`, `--width` means physical long-axis extent (height for a vertical
panel); thickness is `ceil(height × scale)`.

Unknown or unsupported settings are errors, not ignored compatibility promises.
This includes scripts, favorites, profiles, automatic hiding, tooltips, images,
custom widgets, icon themes, CSS, layer-shell `layer`, connector selectors, reservations and
service actions. Native output facts do not currently supply ironbar's connector
names, so monitor mapping cannot be inferred from a name. `icon_size`, battery
formatting and per-service options remain work for their actual module adapters.
Documents are bounded to 256 KiB and panels to 64 modules. These are **local
parser and client limits**, not advertised Sophia capability limits.

## KDL themes

```kdl
version 1
theme "minimal" {
    defaults {
        background "#1c1c1c"
        foreground "#ffffff"
        selected "#2d2d2d"
        active "#6699cc"
        urgent "#8f0a0a"
        font-size 13
        gap 13
        padding 7
    }
    module "clock" {
        bold #true
    }
    instance "time" {
        foreground "#aaddff"
    }
}
```

Resolution is defaults → module kind → configured instance, independent of
source order. Duplicate fields/overrides, unknown kinds, invalid colors and
instance names absent from the panel are rejected. Colors use `#rrggbb` only.
`border-width` (0–8), `border-color` and `corner-radius` (0–64) put a module in its
own box, in logical pixels. Width and radius are zero by default, which leaves
the look unchanged. A box is as tall as the panel and adds `padding` at both ends
of the text, and `gap` then also separates modules in `start` and `center`. Each
workspace gets its own box. Popouts keep square corners. Each group still has one
third of the panel, so wide boxes can be cut off on a narrow screen.

Font sizes are 6–96 logical pixels, gaps/padding 0–128. `bold` is a KDL boolean.
The regular and bold DejaVu Sans Mono faces are explicitly bundled and registered;
preview layout does not discover system fonts. The supplied fixture's musical
note and diamond are glyphs from that font, not fetched tray icons.

`selected` colors an active workspace's background, `active` its bottom strip
and the calendar's today cell; visible workspaces have a foreground-colored
strip; urgent fill takes precedence over the selected fill. By default,
square corners and no decorative border/shadow match Minimal. This tranche does not yet implement
GTK's hover/pressed selector cascade, transitions, arbitrary font selection or
all of ironbar's typography options. Fixture styling is not evidence of an
admitted pointer/hover stream.

## Changing the look and modules while Lom runs

Lom can follow its `config` file and one theme shared by the whole session. Grant
both in the Sophia profile:

```kdl
session {
    theme "/absolute/path/to/theme.kdl"
    shell-component "panel" "bar" {
        executable "/absolute/path/to/lom"
        config "/absolute/path/to/shell.kdl"
        services "theme" "settings"
    }
}
```

- `settings` lets Lom see later edits to `config`. The modules, icons, theme and
  `popup-gap` change at once.
- `renderer`, the image source, `position`, `height` and `margins` are fixed at
  login. Lom refuses the whole file if one of them differs.
- `theme` is a theme file as described above. It replaces the whole theme in
  `config`. An `instance` that this panel does not have is ignored, because it may
  belong to another panel.
- A file with an error changes nothing. Lom keeps the last good version and writes
  a `lom_config` line with the reason to its log.
- An open popout closes when something changes.
- Without these grants, Lom reads `config` once, at login.

On Linux a saved change arrives by itself, unless the path in the profile is a link
and you edit the file it points to. Then, and on other hosts, run Sophia's
`reload-profile`. A change made while the screen is locked waits for the unlock.

Lom connects to Sophia's services whenever Sophia offers them, even if the panel
shows no figures. A service that is granted but not shown is therefore still
sampled, so grant only what the panel uses.

## Explicit fixture input

`preview` requires a separate fixture file. This input never executes a command,
queries `/sys`, opens a bus or substitutes for admission.

```kdl
version 1
output 1
active-output 2
time "2026-09-12T18:35:42-04:00"
workspace 1 1 "1" {
    active #true
    action 11
}
value "focused" "Example title"
```

`output` and `time` are required. `active-output` is optional and may name an
output with no indicators. Workspace arguments are positive indicator ID,
positive output ID and name. Optional child fields are `active`, `visible`,
`urgent` and positive `action`; no action means no activation control. IDs are
unique and entries are bounded to 256. `value` supplies plain text to a configured
focused/battery/network/sys-info/tray/volume instance; unknown or duplicate names fail.
Missing data is shown as unavailable unless `visible-when "available"` requests
hiding. Workspace and time fixture observations use the same reducer as other
observations; the model carries an explicit fixture marker.

A diagnostic calendar image is rendered separately using local popout intent.
Neither opening it nor issuing an activation effect executes a native action.
