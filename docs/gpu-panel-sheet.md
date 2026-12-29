# The protected GPU bar

A paired Sophia desktop can select `lom-panel-sheet` for one active
output. The normal `lom` executable remains the independent recovery bar.
The desktop selects the executable before it offers the role. Launching
the sheet executable by hand cannot grant it access.

## Build and selection

The Linux package builds the `lom-panel-role` target with
`experimental-panel-sheet`. The desktop supplies the login owner's
public verification key through `SOPHIA_PANEL_OWNER_PUBLIC_KEY` **at
build time**. It pins the final executable digest in Session after all
packaging steps. Only the owner service holds the signing key.

The entry takes no arguments. Session supplies its protected launch
relay and configuration, a direct render grant and the bar endpoint.
The entry checks that the relay and role belong to the same live Session.
A separate owner connection confirms that the registered source object
is the one the panel received. Missing approval, late confirmation and
peer loss stop the attempt before the source can be reused.

## One update

1. Negotiate exactly the sheet profile on revision 17. Read the output
   facts and request the top allocation. Match its layout against the
   one drawing sheet passed by Session. The 9P connection carries the
   layout and the journal. The separate socket carries the DMA-BUF once.
2. The render worker imports a LINEAR XR24 plane. It renders the retained
   scene and copies the BGRA result into the sheet, completing the GPU
   submission and foreign ownership transfer before offering a draw.
   There is no per-frame CPU readback on this path.
3. Keep the draw's identity, offer number and freshness. Preserve the
   SDK's original offer token until the exact release arrives. A write
   reply alone leaves the sheet in use. A redraw request while it is
   held cannot relabel that draw.
4. A copied outcome gives the next generation of resource 1. Use the
   normal frame permit and candidate path to submit the picture and
   its interaction targets. A late outcome retries after 100 ms once
   the worker has the sheet back. A withdrawn picture creates no
   resource. Unlock and destination availability request a fresh draw.
5. Activate targets only after a matching presentation. Retire the
   replaced or rejected generation and service the journal until its
   exact release. A missing release has a five-second service deadline.
   An idle displayed panel with no outstanding work has no such deadline.

A panel action refers to the displayed snapshot, even if a replacement
is waiting. This profile supports indicator activation and the clock.
It has no calendar popout allocation. A lock hides the panel until a
new picture is accepted and shown.

## Verify the result

Check Session's managed log for the same bar connection negotiating
revision 17 in direct mode and reaching `status=shown`. A running
process or completed draw alone does not show that the output changed.
See [Sophia's panel guide](https://github.com/sophia-org/sophia/blob/master/docs/panel-sheet.md)
for records, time limits, storage accounting and recovery.

The [earlier revision 16 trial](session-owned-panel-trial.md) uses a
separate byte transfer. The lean revision 13 recovery bar uses the
ordinary executable. These are separate launches with their own grants.
