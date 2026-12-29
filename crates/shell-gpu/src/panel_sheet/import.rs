//! Capability checks only. The caller supplies results from the admitted device.
use super::CheckedSheet;
use crate::dma::{EXTENSIONS, FORMAT, HANDLE, LINEAR};
use ash::vk;
use std::ffi::CStr;

/// Enabled device state and results for the exact import format query.
#[derive(Clone, Copy)]
pub struct Support<'a> {
    /// Vulkan instance API version.
    pub instance_api: u32,
    /// Selected physical device API version.
    pub device_api: u32,
    /// Actually enabled device extensions.
    pub enabled: &'a [&'a CStr],
    /// Format used for both capability queries.
    pub format: vk::Format,
    /// DRM modifier properties for B8G8R8A8_UNORM.
    pub modifiers: &'a [vk::DrmFormatModifierPropertiesEXT],
    /// Limits for this external image.
    pub limits: vk::ImageFormatProperties,
    /// External memory properties for the same query.
    pub external: vk::ExternalMemoryProperties,
}

/// Image selection bound to the checked sheet.
pub struct Image<'a> {
    sheet: &'a CheckedSheet<'a>,
    plane: [vk::SubresourceLayout; 1],
    dedicated: bool,
}

/// Allocation choices for importing this image at offset zero.
pub struct Memory {
    /// Memory type supported by both the descriptor and image.
    pub index: u32,
    /// Whether the allocation must name the image.
    pub dedicated: bool,
}

/// Exact query for the image limits and external memory properties in [Support].
pub fn format_query<'a>(
    external: &'a mut vk::PhysicalDeviceExternalImageFormatInfo<'a>,
    modifier: &'a mut vk::PhysicalDeviceImageDrmFormatModifierInfoEXT<'a>,
) -> vk::PhysicalDeviceImageFormatInfo2<'a> {
    *external = vk::PhysicalDeviceExternalImageFormatInfo::default().handle_type(HANDLE);
    *modifier = vk::PhysicalDeviceImageDrmFormatModifierInfoEXT::default()
        .drm_format_modifier(LINEAR)
        .sharing_mode(vk::SharingMode::EXCLUSIVE);
    vk::PhysicalDeviceImageFormatInfo2::default()
        .format(FORMAT)
        .ty(vk::ImageType::TYPE_2D)
        .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
        .usage(vk::ImageUsageFlags::TRANSFER_DST)
        .push_next(external)
        .push_next(modifier)
}

pub(super) fn check_device(
    instance_api: u32,
    device_api: u32,
    enabled: &[&CStr],
) -> Result<(), &'static str> {
    if instance_api < vk::API_VERSION_1_1
        || device_api < vk::API_VERSION_1_2
        || !EXTENSIONS.iter().all(|name| enabled.contains(name))
    {
        return Err("missing Vulkan API or enabled DMA-BUF/FOREIGN extensions");
    }
    Ok(())
}

impl<'a> CheckedSheet<'a> {
    /// Select a transfer destination on the non-CPU Vulkan device checked at admission.
    pub fn select_image(&'a self, support: &Support<'_>) -> Result<Image<'a>, &'static str> {
        check_device(support.instance_api, support.device_api, support.enabled)?;
        if support.format != FORMAT
            || !support.modifiers.iter().any(|m| {
                m.drm_format_modifier == LINEAR
                    && m.drm_format_modifier_plane_count == 1
                    && m.drm_format_modifier_tiling_features
                        .contains(vk::FormatFeatureFlags::TRANSFER_DST)
            })
        {
            return Err("no single-plane LINEAR BGRA transfer destination");
        }
        let features = support.external.external_memory_features;
        if !features.contains(vk::ExternalMemoryFeatureFlags::IMPORTABLE)
            || !support.external.compatible_handle_types.contains(HANDLE)
        {
            return Err("image cannot import DMA-BUF memory");
        }
        let (width, height) = self.layout.pixels;
        let limits = support.limits;
        if limits.max_extent.width < width
            || limits.max_extent.height < height
            || limits.max_extent.depth == 0
            || limits.max_mip_levels == 0
            || limits.max_array_layers == 0
            || !limits.sample_counts.contains(vk::SampleCountFlags::TYPE_1)
            || limits.max_resource_size < self.layout.bytes
        {
            return Err("panel exceeds Vulkan image limits");
        }
        Ok(Image {
            sheet: self,
            plane: [vk::SubresourceLayout::default()
                .offset(self.layout.offset)
                .row_pitch(self.layout.pitch)],
            dedicated: features.contains(vk::ExternalMemoryFeatureFlags::DEDICATED_ONLY),
        })
    }
}

impl Image<'_> {
    /// Build the explicit single-plane create chain without calling the driver.
    pub fn create_info<'a>(
        &'a self,
        external: &'a mut vk::ExternalMemoryImageCreateInfo<'a>,
        modifier: &'a mut vk::ImageDrmFormatModifierExplicitCreateInfoEXT<'a>,
    ) -> vk::ImageCreateInfo<'a> {
        *external = vk::ExternalMemoryImageCreateInfo::default().handle_types(HANDLE);
        *modifier = vk::ImageDrmFormatModifierExplicitCreateInfoEXT::default()
            .drm_format_modifier(LINEAR)
            .plane_layouts(&self.plane);
        let (width, height) = self.sheet.layout.pixels;
        vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(FORMAT)
            .extent(vk::Extent3D {
                width,
                height,
                depth: 1,
            })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
            .usage(vk::ImageUsageFlags::TRANSFER_DST)
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .push_next(external)
            .push_next(modifier)
    }

    /// Intersect the external FD and image requirements on the same device.
    pub fn memory(
        &self,
        req: vk::MemoryRequirements,
        dedicated: &vk::MemoryDedicatedRequirements<'_>,
        fd: &vk::MemoryFdPropertiesKHR<'_>,
        types: &vk::PhysicalDeviceMemoryProperties,
    ) -> Result<Memory, &'static str> {
        if req.size == 0 || req.size > self.sheet.layout.bytes {
            return Err("image requirements do not fit the sheet");
        }
        let mask = req.memory_type_bits & fd.memory_type_bits;
        let available = types
            .memory_types
            .get(..types.memory_type_count as usize)
            .ok_or("invalid memory type count")?;
        let index = available
            .iter()
            .enumerate()
            .position(|(i, ty)| {
                mask & (1u32 << i) != 0
                    && !ty.property_flags.intersects(
                        vk::MemoryPropertyFlags::PROTECTED
                            | vk::MemoryPropertyFlags::LAZILY_ALLOCATED,
                    )
            })
            .ok_or("no common memory type for sheet and image")?;
        Ok(Memory {
            index: index as u32,
            dedicated: self.dedicated || dedicated.requires_dedicated_allocation != vk::FALSE,
        })
    }
}
