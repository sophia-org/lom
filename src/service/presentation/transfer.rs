//! Whole Vello rasters on a single authenticated shell connection.
//! Leaving this arm is terminal. Only Session can start a fresh known bar.
use super::*;
use sophia_shell_client::panel_trial::{Area, Outcome};

impl<R: ContentRenderer> ShellService<R> {
    pub(super) fn start_panel_transfer(
        &mut self,
        p: &mut PendingPresentation,
    ) -> Result<bool, String> {
        let Some(sites) = self.connection.panel_sites() else {
            return Ok(false);
        };
        let panel = &self.panels[p.panel];
        let a = &panel.allocation;
        let site = sites
            .iter()
            .copied()
            .find(|s| s.output == a.output)
            .ok_or("unknown panel output")?;
        let t = site.target;
        if (t.id, t.generation, t.width, t.height)
            != (
                a.allocation.id,
                a.allocation.generation,
                a.pixel.width,
                a.pixel.height,
            )
            || p.update.tiled
            || p.update.jobs.len() != 1
            || panel.resources[p.slot_index].popout
        {
            return Err("transfer does not match the full panel allocation".into());
        }
        let Some(RenderedContent {
            pixels: RenderImage::Cpu(pixels),
            ..
        }) = p.content.take()
        else {
            return Err("panel transfer requires a CPU raster".into());
        };
        if (pixels.width(), pixels.height()) != (t.width, t.height) {
            return Err("private panel geometry changed".into());
        }
        let resource = ContentResourceId {
            id: if p.resource.id == 0 {
                self.next_resource
            } else {
                p.resource.id
            },
            generation: p.resource.generation,
        };
        let area = Area {
            x: 0,
            y: 0,
            width: t.width,
            height: t.height,
        };
        let n = self.transaction()?.raw();
        let bytes = pixels.into_bytes();
        let length = bytes.len();
        self.connection
            .offer_panel(n, site, resource, area, bytes)
            .map_err(|e| format!("panel offer {n} failed: {e}"))?;
        crate::panel_evidence::record(format_args!(
            "event=offer output={} number={n} resource={} generation={} width={} height={} bytes={length}",
            site.output.id, resource.id, resource.generation, t.width, t.height
        ));
        self.record_image_offer(p, resource, n, length)
    }

    pub(super) fn complete_panel_transfer(
        &mut self,
        p: &mut PendingPresentation,
        n: u64,
    ) -> Result<bool, String> {
        let Some(result) = self.connection.take_panel_release_for(n) else {
            return Ok(false);
        };
        let k = result.key;
        let panel = &mut self.panels[p.panel];
        if result.outcome != Outcome::Accepted
            || (k.resource, k.generation) != (p.resource.id, p.resource.generation)
            || (k.target.id, k.target.generation)
                != (
                    panel.allocation.allocation.id,
                    panel.allocation.allocation.generation,
                )
            || result.bytes.len() as u64 != panel.resources[p.slot_index].bytes
        {
            return Err("unmatched panel source release".into());
        }
        crate::panel_evidence::record(format_args!(
            "event=released output={} number={n} bytes={}",
            panel.output.output.id,
            result.bytes.len()
        ));
        if !p.discard {
            panel.resources[p.slot_index].state = ResourceState::Accepted;
        }
        self.after_source_release(p)
    }
}
