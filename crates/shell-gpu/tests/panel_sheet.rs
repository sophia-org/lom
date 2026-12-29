//! Device-free controls with sized, empty marker objects.
#[cfg(all(target_os = "linux", feature = "experimental-panel-sheet"))]
mod tests {
    use rustix::fs::{MemfdFlags, ftruncate, memfd_create};
    use sophia_shell_gpu::{
        GpuAdmissionEvidence,
        panel_sheet::{CheckedSheet, SheetLayout},
    };

    const PANEL: (u32, u32) = (3, 2);
    const LIMIT: u64 = 4 * 1024 * 1024;
    const SHEET: SheetLayout = SheetLayout {
        render: (226, 128),
        pixels: PANEL,
        fourcc: u32::from_le_bytes(*b"XR24"),
        modifier: 0,
        planes: 1,
        offset: 0,
        pitch: 16,
        bytes: 32,
    };

    fn evidence() -> GpuAdmissionEvidence {
        GpuAdmissionEvidence {
            grant_epoch: 7,
            render_node: Default::default(),
            device_major: 226,
            device_minor: 128,
            pci_bus_id: None,
            pci_vendor_id: None,
            pci_device_id: None,
            adapter_render_major: 226,
            adapter_render_minor: 128,
            visible_dri_entries: vec![],
            adapter: wgpu::AdapterInfo {
                name: String::new(),
                vendor: 0,
                device: 0,
                device_type: wgpu::DeviceType::IntegratedGpu,
                device_pci_bus_id: String::new(),
                driver: String::new(),
                driver_info: String::new(),
                backend: wgpu::Backend::Vulkan,
                subgroup_min_size: 1,
                subgroup_max_size: 1,
                transient_saves_memory: false,
            },
        }
    }

    fn check(
        e: &GpuAdmissionEvidence,
        epoch: u64,
        pixels: (u32, u32),
        layout: SheetLayout,
        actual: u64,
    ) -> Result<CheckedSheet<'_>, String> {
        let fd = memfd_create("marker", MemfdFlags::CLOEXEC).unwrap();
        ftruncate(&fd, actual).unwrap();
        CheckedSheet::new(fd, layout, e, epoch, pixels)
    }

    #[test]
    fn tight_padded_and_exact_maximum() {
        let e = evidence();
        for layout in [
            SHEET,
            SheetLayout {
                pitch: 12,
                bytes: 24,
                ..SHEET
            },
            SheetLayout {
                pixels: (1024, 1024),
                pitch: 4096,
                bytes: LIMIT,
                ..SHEET
            },
        ] {
            let checked = check(&e, 7, layout.pixels, layout, layout.bytes).unwrap();
            assert_eq!(checked.layout(), &layout);
            assert!(std::ptr::eq(checked.admission(), &e));
            assert_eq!(
                rustix::fs::fstat(checked.object()).unwrap().st_size as u64,
                layout.bytes
            );
        }
    }

    #[test]
    fn current_epoch_and_exact_non_cpu_vulkan_device() {
        let e = evidence();
        assert!(check(&e, 8, PANEL, SHEET, 32).is_err());
        assert!(
            check(
                &GpuAdmissionEvidence {
                    grant_epoch: 0,
                    ..e.clone()
                },
                0,
                PANEL,
                SHEET,
                32
            )
            .is_err()
        );
        for mutate in [
            (|e: &mut GpuAdmissionEvidence| e.device_major += 1) as fn(&mut GpuAdmissionEvidence),
            |e| e.device_minor += 1,
            |e| e.adapter_render_major += 1,
            |e| e.adapter_render_minor += 1,
            |e| e.adapter.backend = wgpu::Backend::Gl,
            |e| e.adapter.device_type = wgpu::DeviceType::Cpu,
        ] {
            let mut wrong = e.clone();
            mutate(&mut wrong);
            assert!(check(&wrong, 7, PANEL, SHEET, 32).is_err());
        }
    }

    #[test]
    fn exact_panel_and_explicit_single_linear_xrgb_plane() {
        let e = evidence();
        for pixels in [(2, 2), (3, 1)] {
            assert!(check(&e, 7, pixels, SHEET, 32).is_err());
        }
        for layout in [
            SheetLayout {
                render: (226, 129),
                ..SHEET
            },
            SheetLayout {
                fourcc: u32::from_le_bytes(*b"AR24"),
                ..SHEET
            },
            SheetLayout { planes: 0, ..SHEET },
            SheetLayout { planes: 2, ..SHEET },
            SheetLayout {
                modifier: 1,
                ..SHEET
            },
            SheetLayout { offset: 4, ..SHEET },
            SheetLayout { pitch: 0, ..SHEET },
            SheetLayout { pitch: 8, ..SHEET },
            SheetLayout { pitch: 13, ..SHEET },
            SheetLayout {
                pitch: 1 << 63,
                ..SHEET
            },
        ] {
            assert!(check(&e, 7, PANEL, layout, 32).is_err(), "{layout:?}");
        }
        for pixels in [(0, 2), (3, 0), (1 << 30, 2), (3, u32::MAX)] {
            assert!(check(&e, 7, pixels, SheetLayout { pixels, ..SHEET }, 32).is_err());
        }
    }

    #[test]
    fn full_last_pitch_and_exact_object_length() {
        let e = evidence();
        for bytes in [31, LIMIT + 1] {
            assert!(check(&e, 7, PANEL, SheetLayout { bytes, ..SHEET }, bytes).is_err());
        }
        for actual in [31, 33] {
            assert!(check(&e, 7, PANEL, SHEET, actual).is_err());
        }
    }

    use ash::vk;
    use sophia_shell_gpu::panel_sheet::import::Support;
    const ENABLED: [&std::ffi::CStr; 4] = [
        ash::ext::queue_family_foreign::NAME,
        ash::ext::image_drm_format_modifier::NAME,
        ash::khr::external_memory_fd::NAME,
        ash::ext::external_memory_dma_buf::NAME,
    ];
    const LINEAR: vk::DrmFormatModifierPropertiesEXT = vk::DrmFormatModifierPropertiesEXT {
        drm_format_modifier: 0,
        drm_format_modifier_plane_count: 1,
        drm_format_modifier_tiling_features: vk::FormatFeatureFlags::TRANSFER_DST,
    };
    fn support() -> Support<'static> {
        Support {
            format: vk::Format::B8G8R8A8_UNORM,
            instance_api: vk::API_VERSION_1_1,
            device_api: vk::API_VERSION_1_2,
            enabled: &ENABLED,
            modifiers: &[LINEAR],
            limits: vk::ImageFormatProperties {
                max_extent: vk::Extent3D {
                    width: 3,
                    height: 2,
                    depth: 1,
                },
                max_mip_levels: 1,
                max_array_layers: 1,
                sample_counts: vk::SampleCountFlags::TYPE_1,
                max_resource_size: 32,
            },
            external: vk::ExternalMemoryProperties::default()
                .external_memory_features(vk::ExternalMemoryFeatureFlags::IMPORTABLE)
                .compatible_handle_types(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT),
        }
    }

    #[test]
    fn requires_enabled_extensions_and_single_linear_transfer_plane() {
        let e = evidence();
        let sheet = check(&e, 7, PANEL, SHEET, 32).unwrap();
        for i in 0..ENABLED.len() {
            let mut enabled = ENABLED.to_vec();
            enabled.remove(i);
            assert!(
                sheet
                    .select_image(&Support {
                        enabled: &enabled,
                        ..support()
                    })
                    .is_err()
            );
        }
        for modifier in [
            vk::DrmFormatModifierPropertiesEXT {
                drm_format_modifier: 1,
                ..LINEAR
            },
            vk::DrmFormatModifierPropertiesEXT {
                drm_format_modifier_plane_count: 2,
                ..LINEAR
            },
            vk::DrmFormatModifierPropertiesEXT {
                drm_format_modifier_tiling_features: vk::FormatFeatureFlags::COLOR_ATTACHMENT,
                ..LINEAR
            },
        ] {
            assert!(
                sheet
                    .select_image(&Support {
                        modifiers: &[modifier],
                        ..support()
                    })
                    .is_err()
            );
        }
    }

    #[test]
    fn exact_external_format_and_limits() {
        let e = evidence();
        let sheet = check(&e, 7, PANEL, SHEET, 32).unwrap();
        let mutations: &[fn(&mut Support<'_>)] = &[
            |s| s.format = vk::Format::R8G8B8A8_UNORM,
            |s| s.instance_api = vk::API_VERSION_1_0,
            |s| s.device_api = vk::API_VERSION_1_1,
            |s| s.external.external_memory_features = vk::ExternalMemoryFeatureFlags::EXPORTABLE,
            |s| s.external.compatible_handle_types = vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD,
            |s| s.limits.max_extent.width = 2,
            |s| s.limits.max_extent.height = 1,
            |s| s.limits.max_extent.depth = 0,
            |s| s.limits.max_mip_levels = 0,
            |s| s.limits.max_array_layers = 0,
            |s| s.limits.sample_counts = vk::SampleCountFlags::TYPE_2,
            |s| s.limits.max_resource_size = 31,
        ];
        for mutate in mutations {
            let mut caps = support();
            mutate(&mut caps);
            assert!(sheet.select_image(&caps).is_err());
        }
    }

    #[test]
    fn memory_intersection_and_dedicated_requirements() {
        let e = evidence();
        let sheet = check(&e, 7, PANEL, SHEET, 32).unwrap();
        let mut caps = support();
        let req = vk::MemoryRequirements {
            size: 32,
            alignment: 4,
            memory_type_bits: 0b110,
        };
        let fd = vk::MemoryFdPropertiesKHR::default().memory_type_bits(0b101);
        let types = vk::PhysicalDeviceMemoryProperties {
            memory_type_count: 3,
            ..Default::default()
        };
        let mut dedicated = vk::MemoryDedicatedRequirements::default();
        let image = sheet.select_image(&caps).unwrap();
        let memory = image.memory(req, &dedicated, &fd, &types).unwrap();
        assert_eq!(memory.index, 2);
        assert!(!memory.dedicated);
        for wrong in [
            vk::MemoryRequirements { size: 33, ..req },
            vk::MemoryRequirements {
                memory_type_bits: 2,
                ..req
            },
            vk::MemoryRequirements { size: 0, ..req },
        ] {
            assert!(image.memory(wrong, &dedicated, &fd, &types).is_err());
        }
        for count in [2, 33] {
            let invalid = vk::PhysicalDeviceMemoryProperties {
                memory_type_count: count,
                ..types
            };
            assert!(image.memory(req, &dedicated, &fd, &invalid).is_err());
        }
        for flags in [
            vk::MemoryPropertyFlags::PROTECTED,
            vk::MemoryPropertyFlags::LAZILY_ALLOCATED,
        ] {
            let mut invalid = types;
            invalid.memory_types[2].property_flags = flags;
            assert!(image.memory(req, &dedicated, &fd, &invalid).is_err());
        }
        caps.external.external_memory_features |= vk::ExternalMemoryFeatureFlags::DEDICATED_ONLY;
        assert!(
            sheet
                .select_image(&caps)
                .unwrap()
                .memory(req, &dedicated, &fd, &types)
                .unwrap()
                .dedicated
        );
        dedicated.requires_dedicated_allocation = vk::TRUE;
        assert!(
            image
                .memory(req, &dedicated, &fd, &types)
                .unwrap()
                .dedicated
        );
    }

    #[test]
    fn query_matches_explicit_image() {
        let e = evidence();
        let sheet = check(&e, 7, PANEL, SHEET, 32).unwrap();
        let image = sheet.select_image(&support()).unwrap();
        let mut handle = Default::default();
        let mut modifier = Default::default();
        let query = sophia_shell_gpu::panel_sheet::import::format_query(&mut handle, &mut modifier);
        let mut external = Default::default();
        let mut explicit = Default::default();
        let info = image.create_info(&mut external, &mut explicit);
        assert!(query.format == info.format && info.format == vk::Format::B8G8R8A8_UNORM);
        assert!(query.ty == info.image_type && info.image_type == vk::ImageType::TYPE_2D);
        assert!(query.usage == info.usage && info.usage == vk::ImageUsageFlags::TRANSFER_DST);
        assert!(
            query.tiling == info.tiling && info.tiling == vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT
        );
        assert_eq!(
            (info.extent.width, info.extent.height, info.extent.depth),
            (3, 2, 1)
        );
        assert_eq!((info.mip_levels, info.array_layers), (1, 1));
        assert!(info.samples == vk::SampleCountFlags::TYPE_1);
        assert!(!info.p_next.is_null() && !query.p_next.is_null());
    }
}
