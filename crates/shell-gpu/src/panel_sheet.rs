//! Device-free validation of a Session panel sheet before Vulkan import.
use super::GpuAdmissionEvidence;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};

/// Unchecked allocation and DRM plane metadata for one panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SheetLayout {
    /// DRM render device major and minor.
    pub render: (u32, u32),
    /// Panel width and height in pixels.
    pub pixels: (u32, u32),
    /// DRM format code.
    pub fourcc: u32,
    /// Explicit DRM format modifier.
    pub modifier: u64,
    /// Number of DRM planes.
    pub planes: u32,
    /// Byte offset of plane zero.
    pub offset: u64,
    /// Row pitch in bytes.
    pub pitch: u64,
    /// Declared allocation length in bytes.
    pub bytes: u64,
}

/// One owned allocation checked against the current GPU worker and panel.
/// Layout checks alone do not establish Vulkan importability.
pub struct CheckedSheet<'a> {
    object: OwnedFd,
    layout: SheetLayout,
    admission: &'a GpuAdmissionEvidence,
}

impl<'a> CheckedSheet<'a> {
    /// Validate against the current connection and the expected panel dimensions.
    pub fn new(
        object: OwnedFd,
        layout: SheetLayout,
        admission: &'a GpuAdmissionEvidence,
        connection_epoch: u64,
        expected_pixels: (u32, u32),
    ) -> Result<Self, String> {
        if connection_epoch == 0
            || admission.grant_epoch != connection_epoch
            || layout.render != (admission.device_major, admission.device_minor)
            || layout.render
                != (
                    admission.adapter_render_major,
                    admission.adapter_render_minor,
                )
            || admission.adapter.backend != wgpu::Backend::Vulkan
            || admission.adapter.device_type == wgpu::DeviceType::Cpu
        {
            return Err("panel sheet does not match current Vulkan admission".into());
        }
        if layout.pixels != expected_pixels
            || layout.fourcc != u32::from_le_bytes(*b"XR24")
            || layout.modifier != 0
            || layout.planes != 1
            || layout.offset != 0
            || !layout.pitch.is_multiple_of(4)
        {
            return Err("expected one LINEAR XRGB8888 plane at panel size".into());
        }
        let (width, height) = layout.pixels;
        let plane = super::dma_layout::checked_layout(
            width,
            height,
            layout.offset,
            layout.pitch,
            layout.bytes,
        )?;
        // Import needs the entire final pitch. Both factors are bounded to u32.
        if u64::from(plane.stride) * u64::from(height) > layout.bytes
            || layout.bytes > 4 * 1024 * 1024
        {
            return Err("panel sheet allocation outside size bounds".into());
        }
        let actual = rustix::fs::seek(&object, rustix::fs::SeekFrom::End(0))
            .map_err(|error| format!("panel sheet size: {error}"))?;
        if actual != layout.bytes {
            return Err("panel sheet length differs from allocation".into());
        }
        Ok(Self {
            object,
            layout,
            admission,
        })
    }

    /// Borrow the checked allocation.
    pub fn object(&self) -> BorrowedFd<'_> {
        self.object.as_fd()
    }

    /// Validated plane metadata.
    pub fn layout(&self) -> &SheetLayout {
        &self.layout
    }

    /// Admission against which the allocation was checked.
    pub fn admission(&self) -> &GpuAdmissionEvidence {
        self.admission
    }
}

/// Pure Vulkan format and allocation selection.
pub mod import;

mod vulkan;
pub use vulkan::ImportedSheet;
pub(crate) use vulkan::transfer::SheetFlight;
pub use vulkan::transfer::SheetLoan;

mod issuer;
pub use issuer::{OwnerKey, SessionIssuer};
mod worker;
pub use worker::{SessionSheet, WorkerPanel};
