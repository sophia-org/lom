//! Trusted handoff from the private Session owner to a single GPU worker.
use super::{CheckedSheet, ImportedSheet, SheetLayout, SheetLoan};
use crate::{GpuGrant, GpuPreview};
use imaging::record::Scene;
use std::os::fd::OwnedFd;

/// One-use input for a worker. No safe conversion from an arbitrary descriptor.
pub struct SessionSheet {
    object: OwnedFd,
    layout: SheetLayout,
    grant: GpuGrant,
}

/// The worker owns both the renderer and its only target.
pub struct WorkerPanel {
    gpu: GpuPreview,
    sheet: ImportedSheet,
}

impl SessionSheet {
    /// Bind the Session object to its authenticated connection.
    ///
    /// # Safety
    /// The issuer must supply the fixed direct grant for this exact launch.
    /// The trusted owner must uphold [GpuPreview::import_panel_sheet]'s
    /// provenance and exclusivity requirements for this immutable allocation.
    /// Foreign access may start only after a completed draw. The owner must
    /// end all such access and prevent replay before returning the matching
    /// loan to [WorkerPanel::release]. On uncertainty retire the worker.
    pub(super) unsafe fn from_session(
        object: OwnedFd,
        layout: SheetLayout,
        grant: GpuGrant,
    ) -> Self {
        Self {
            object,
            layout,
            grant,
        }
    }

    fn check(&self, epoch: u64, pixels: (u32, u32)) -> Result<(), String> {
        if epoch == 0 || epoch != self.grant.epoch || pixels != self.layout.pixels {
            return Err("sheet connection or extent changed".into());
        }
        if self.layout.render != (self.grant.device_major, self.grant.device_minor) {
            return Err("sheet and startup grant name different devices".into());
        }
        Ok(())
    }

    /// Consume the lease on the GPU thread. Only the direct startup grant is accepted.
    pub fn open(self, epoch: u64, pixels: (u32, u32)) -> Result<WorkerPanel, String> {
        self.check(epoch, pixels)?;
        let grant = &self.grant;
        crate::admission::check_node(&grant.render_node, grant.device_major, grant.device_minor)?;
        let gpu = GpuPreview::new(grant)?;
        let evidence = gpu.evidence(grant)?;
        let checked = CheckedSheet::new(self.object, self.layout, &evidence, epoch, pixels)?;
        // SAFETY: from_session establishes exclusive provenance. The lease is consumed once.
        let sheet = unsafe { gpu.import_panel_sheet(checked) }?;
        Ok(WorkerPanel { gpu, sheet })
    }
}

impl WorkerPanel {
    /// Submit on the worker's own queue and wait for the exact completion.
    pub fn render(&mut self, scene: &mut Scene) -> Result<SheetLoan, String> {
        self.gpu.render_panel_sheet(scene, &mut self.sheet)
    }
    /// Return only the exact loan after the trusted owner's foreign completion check.
    pub fn release(&mut self, loan: &SheetLoan) -> Result<(), String> {
        // SAFETY: the SessionSheet owner controls foreign use under from_session's
        // contract. ImportedSheet also checks the exact outstanding token.
        unsafe { self.sheet.release(loan) }
    }
}

#[cfg(test)]
#[path = "../../tests/support/panel_grant.rs"]
mod tests;
