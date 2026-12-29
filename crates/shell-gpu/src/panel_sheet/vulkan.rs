//! A dedicated transfer destination, never submitted or exposed to wgpu.
use super::{
    CheckedSheet,
    import::{self, Support},
};
use crate::{
    GpuPreview,
    dma::{FORMAT, HANDLE, LINEAR},
};
use ash::vk;
use std::os::fd::{AsRawFd, IntoRawFd, OwnedFd};

trait Backend {
    fn allocate(&self, info: &vk::MemoryAllocateInfo<'_>) -> Result<vk::DeviceMemory, String>;
    fn bind(&self, image: vk::Image, memory: vk::DeviceMemory) -> Result<(), String>;
    fn destroy(&self, image: vk::Image);
    fn free(&self, memory: vk::DeviceMemory);
}

struct Resources<B: Backend> {
    device: B,
    image: vk::Image,
    memory: Option<vk::DeviceMemory>,
}

impl<B: Backend> Resources<B> {
    fn bind(mut self, fd: OwnedFd, bytes: u64, index: u32) -> Result<Self, String> {
        let mut import = vk::ImportMemoryFdInfoKHR::default()
            .handle_type(HANDLE)
            .fd(fd.as_raw_fd());
        let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(self.image);
        let info = vk::MemoryAllocateInfo::default()
            .allocation_size(bytes)
            .memory_type_index(index)
            .push_next(&mut import)
            .push_next(&mut dedicated);
        let memory = self.device.allocate(&info)?;
        let _ = fd.into_raw_fd(); // Vulkan consumes the FD only on successful allocation.
        self.memory = Some(memory);
        self.device.bind(self.image, memory)?;
        Ok(self)
    }
}

impl<B: Backend> Drop for Resources<B> {
    fn drop(&mut self) {
        self.device.destroy(self.image);
        if let Some(memory) = self.memory {
            self.device.free(memory);
        }
    }
}

/// A dedicated import, writable only after the previous loan has ended.
pub struct ImportedSheet {
    resources: std::sync::Arc<Resources<Device>>,
    pixels: (u32, u32),
    loans: transfer::Loans,
}

struct Device {
    raw: ash::Device,
    // An ash dispatch table alone does not keep the Vulkan device alive.
    _owner: wgpu::Device,
}

impl Backend for Device {
    fn allocate(&self, info: &vk::MemoryAllocateInfo<'_>) -> Result<vk::DeviceMemory, String> {
        // SAFETY: the FD and dedicated image are live and their memory masks intersect.
        unsafe { self.raw.allocate_memory(info, None) }
            .map_err(|e| format!("sheet allocation: {e}"))
    }
    fn bind(&self, image: vk::Image, memory: vk::DeviceMemory) -> Result<(), String> {
        // SAFETY: fresh image and its compatible, dedicated allocation on this device.
        unsafe { self.raw.bind_image_memory(image, memory, 0) }
            .map_err(|e| format!("sheet bind: {e}"))
    }
    fn destroy(&self, image: vk::Image) {
        // SAFETY: the guard owns the image and no commands reference it.
        unsafe { self.raw.destroy_image(image, None) }
    }
    fn free(&self, memory: vk::DeviceMemory) {
        // SAFETY: the only image using the allocation was destroyed first.
        unsafe { self.raw.free_memory(memory, None) }
    }
}

fn modifiers(
    instance: &ash::Instance,
    physical: vk::PhysicalDevice,
) -> Result<Vec<vk::DrmFormatModifierPropertiesEXT>, String> {
    let query = |list: &mut vk::DrmFormatModifierPropertiesListEXT<'_>| {
        let mut props = vk::FormatProperties2::default().push_next(list);
        // SAFETY: the physical device belongs to this instance, with live output storage.
        unsafe { instance.get_physical_device_format_properties2(physical, FORMAT, &mut props) };
    };
    let mut count = vk::DrmFormatModifierPropertiesListEXT::default();
    query(&mut count);
    let mut values = Vec::new();
    let n = count.drm_format_modifier_count as usize;
    if n == 0 {
        return Err("no sheet DRM modifiers".into());
    }
    values.try_reserve_exact(n).map_err(|e| e.to_string())?;
    values.resize(n, vk::DrmFormatModifierPropertiesEXT::default());
    let mut list = vk::DrmFormatModifierPropertiesListEXT::default()
        .drm_format_modifier_properties(&mut values);
    query(&mut list);
    if list.drm_format_modifier_count != count.drm_format_modifier_count {
        return Err("sheet DRM modifier count changed".into());
    }
    Ok(values)
}

impl GpuPreview {
    /// Import a Session allocation as an idle Vulkan transfer destination.
    ///
    /// # Safety
    /// The caller must supply a live Session DMA-BUF valid for external import
    /// on this device, with the declared immutable layout and allocation size.
    /// The sheet must be idle in foreign ownership, with no outstanding
    /// access or other producer. Do not reimport it to bypass a pending loan.
    /// A checked length alone cannot establish descriptor provenance.
    pub unsafe fn import_panel_sheet(
        &self,
        sheet: CheckedSheet<'_>,
    ) -> Result<ImportedSheet, String> {
        let (width, height) = sheet.layout.pixels;
        self.admit(width, height)?;
        let drm = self
            .adapter_drm
            .ok_or("diagnostic renderer cannot import a sheet")?;
        if self.grant_epoch != Some(sheet.admission.grant_epoch)
            || self.adapter != sheet.admission.adapter
            || !drm.has_render
            || (drm.major, drm.minor) != sheet.layout.render
        {
            return Err("sheet belongs to another GPU admission".into());
        }
        // SAFETY: we only query the HAL and manage our own raw objects on its device.
        let hal =
            unsafe { self.device.as_hal::<wgpu::hal::api::Vulkan>() }.ok_or("no Vulkan HAL")?;
        let shared = hal.shared_instance();
        let instance = shared.raw_instance();
        let physical = hal.raw_physical_device();
        let raw = hal.raw_device();
        let instance_api = shared.instance_api_version();
        // SAFETY: this physical device belongs to the held HAL instance.
        let device_api = unsafe { instance.get_physical_device_properties(physical) }.api_version;
        let enabled = hal.enabled_device_extensions();
        import::check_device(instance_api, device_api, enabled)?;
        let modifiers = modifiers(instance, physical)?;
        let mut handle = Default::default();
        let mut modifier = Default::default();
        let query = import::format_query(&mut handle, &mut modifier);
        let mut external = vk::ExternalImageFormatProperties::default();
        let mut props = vk::ImageFormatProperties2::default().push_next(&mut external);
        // SAFETY: supported query extensions and live input/output chains.
        unsafe {
            instance.get_physical_device_image_format_properties2(physical, &query, &mut props)
        }
        .map_err(|e| format!("sheet format: {e}"))?;
        let selected = sheet.select_image(&Support {
            instance_api,
            device_api,
            enabled,
            format: query.format,
            modifiers: &modifiers,
            limits: props.image_format_properties,
            external: external.external_memory_properties,
        })?;

        let mut fd_props = vk::MemoryFdPropertiesKHR::default();
        let fds = ash::khr::external_memory_fd::Device::new(instance, raw);
        // SAFETY: the caller guarantees a live DMA-BUF, still owned by the sheet.
        unsafe { fds.get_memory_fd_properties(HANDLE, sheet.object.as_raw_fd(), &mut fd_props) }
            .map_err(|e| format!("sheet FD properties: {e}"))?;
        let mut external = Default::default();
        let mut explicit = Default::default();
        let info = selected.create_info(&mut external, &mut explicit);
        let device = Device {
            raw: raw.clone(),
            _owner: self.device.clone(),
        };
        // SAFETY: preflight covered this precise format, layout and external handle.
        let image =
            unsafe { raw.create_image(&info, None) }.map_err(|e| format!("sheet image: {e}"))?;
        let resources = Resources {
            device,
            image,
            memory: None,
        };
        let mut dedicated = vk::MemoryDedicatedRequirements::default();
        let mut requirements = vk::MemoryRequirements2::default().push_next(&mut dedicated);
        // SAFETY: read-only queries of this device's new image and physical memory types.
        let types = unsafe {
            raw.get_image_memory_requirements2(
                &vk::ImageMemoryRequirementsInfo2::default().image(image),
                &mut requirements,
            );
            instance.get_physical_device_memory_properties(physical)
        };
        let memory = selected.memory(
            requirements.memory_requirements,
            &dedicated,
            &fd_props,
            &types,
        )?;
        // Always dedicate this allocation even when the driver makes it optional.
        let resources = resources.bind(sheet.object, sheet.layout.bytes, memory.index)?;
        let mut chosen = vk::ImageDrmFormatModifierPropertiesEXT::default();
        // SAFETY: the bound image uses DRM modifier tiling with a single memory plane.
        let layout = unsafe {
            ash::ext::image_drm_format_modifier::Device::new(instance, raw)
                .get_image_drm_format_modifier_properties(image, &mut chosen)
                .map_err(|e| format!("sheet modifier: {e}"))?;
            raw.get_image_subresource_layout(
                image,
                vk::ImageSubresource::default()
                    .aspect_mask(vk::ImageAspectFlags::MEMORY_PLANE_0_EXT),
            )
        };
        if chosen.drm_format_modifier != LINEAR
            || layout.offset != sheet.layout.offset
            || layout.row_pitch != sheet.layout.pitch
        {
            return Err("imported sheet layout changed".into());
        }
        Ok(ImportedSheet {
            resources: std::sync::Arc::new(resources),
            pixels: sheet.layout.pixels,
            loans: Default::default(),
        })
    }
}

#[cfg(test)]
#[path = "../../tests/support/panel_import.rs"]
mod tests;

pub(super) mod transfer;
