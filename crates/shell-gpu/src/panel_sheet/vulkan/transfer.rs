//! Vello RGBA -> BGRA blit -> raw Vulkan copy on the same wgpu queue.
use super::{Device, ImportedSheet, Resources};
use crate::{
    GpuPreview,
    dma::{COLOR, EXPORT_TIMEOUT, remaining},
};
use ash::vk;
use imaging::record::Scene;
use masonry_imaging::TextureRenderer;
use std::{sync::Arc, time::Instant};
use wgpu::hal::api::Vulkan;

/// Local identity of one completed write. Keep it with the exact offer until release.
#[must_use]
pub struct SheetLoan(Arc<()>);

#[derive(Default)]
pub(super) enum Loans {
    #[default]
    Idle,
    Uncertain,
    Outstanding(SheetLoan),
}

impl Loans {
    fn ready(&self, same_device: bool) -> Result<(), String> {
        if !same_device {
            return Err("sheet belongs to another Vulkan device".into());
        }
        if !matches!(self, Self::Idle) {
            return Err("sheet still in use".into());
        }
        Ok(())
    }
    fn release(&mut self, token: &SheetLoan) -> Result<(), String> {
        if !matches!(self, Self::Outstanding(current) if Arc::ptr_eq(&current.0, &token.0)) {
            return Err("wrong or stale sheet release".into());
        }
        *self = Self::Idle;
        Ok(())
    }
}

impl ImportedSheet {
    /// Allow the next draw after the consumer has finished this exact loan.
    ///
    /// # Safety
    /// The caller must verify the corresponding foreign release, including
    /// completion of all reads and absence of any queued or replayable offer.
    pub unsafe fn release(&mut self, loan: &SheetLoan) -> Result<(), String> {
        self.loans.release(loan)
    }
}

// Raw commands do not register their resources with wgpu. Pin both images,
// the source and the queue (the import owns its device) before submission.
pub(crate) struct Retained {
    _sheet: Arc<Resources<Device>>,
    _source: wgpu::Texture,
    _bgra: wgpu::Texture,
    _queue: wgpu::Queue,
}
pub(crate) type SheetFlight = Flight<Retained>;

pub(crate) struct Flight<T>(Option<T>);
impl<T> Default for Flight<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T> Drop for Flight<T> {
    fn drop(&mut self) {
        // A failed wait or panic cannot prove the GPU stopped. Retain until exit.
        if let Some(keep) = self.0.take() {
            std::mem::forget(keep);
        }
    }
}

impl<T> Flight<T> {
    pub(crate) fn pending(&self) -> bool {
        self.0.is_some()
    }

    fn run<I>(
        &mut self,
        loans: &mut Loans,
        keep: T,
        submit: impl FnOnce() -> Result<I, String>,
        wait: impl FnOnce(I) -> Result<wgpu::PollStatus, String>,
    ) -> Result<SheetLoan, String> {
        if self.0.is_some() || !matches!(loans, Loans::Idle) {
            return Err("sheet transfer still pending".into());
        }
        *loans = Loans::Uncertain;
        self.0 = Some(keep);
        let ticket = submit()?;
        if !wait(ticket)?.wait_finished() {
            return Err("sheet completion unconfirmed".into());
        }
        self.0 = None;
        let token = Arc::new(());
        *loans = Loans::Outstanding(SheetLoan(token.clone()));
        Ok(SheetLoan(token))
    }
}

impl GpuPreview {
    /// Draw the complete panel and return a loan only after the release fence.
    /// An unconfirmed submission permanently blocks the worker and the sheet.
    ///
    /// # Panics
    /// wgpu's uncaptured errors may panic. A panic during submission or
    /// the fence wait leaves the same resources pinned as a timeout.
    pub fn render_panel_sheet(
        &mut self,
        scene: &mut Scene,
        sheet: &mut ImportedSheet,
    ) -> Result<SheetLoan, String> {
        let (width, height) = sheet.pixels;
        self.admit(width, height)?;
        let target = &sheet.resources;
        sheet.loans.ready(self.device == target.device._owner)?;
        let deadline = Instant::now() + EXPORT_TIMEOUT;
        // SAFETY: only the family index is read. This device owns both images.
        let family = unsafe { self.device.as_hal::<Vulkan>() }
            .ok_or("no Vulkan HAL")?
            .queue_family_index();
        let source = self
            .renderer
            .render_source_texture(scene, width, height)
            .map_err(|e| e.to_string())?;
        let bgra = self.device.create_texture(&copy_source(width, height));
        let mut draw = self.device.create_command_encoder(&Default::default());
        self.blitter
            .get_or_insert_with(|| {
                wgpu::util::TextureBlitter::new(&self.device, wgpu::TextureFormat::Bgra8Unorm)
            })
            .copy(
                &self.device,
                &mut draw,
                &source.create_view(&Default::default()),
                &bgra.create_view(&Default::default()),
            );
        draw.transition_resources(
            std::iter::empty(),
            std::iter::once(wgpu::TextureTransition {
                texture: &bgra,
                selector: None,
                state: wgpu::TextureUses::COPY_SRC,
            }),
        );
        let draw = draw.finish();
        let mut transfer = self.device.create_command_encoder(&Default::default());
        // SAFETY: bgra is retained until the copy completes. wgpu 28 maps
        // COPY_SRC to TRANSFER_SRC_OPTIMAL and the copy leaves it there.
        let src = unsafe {
            bgra.as_hal::<Vulkan>()
                .ok_or("no Vulkan copy source")?
                .raw_handle()
        };
        let [take, give] = barriers(target.image, family);
        let raw = &target.device.raw;
        let region = copy_region(width, height);
        // SAFETY: separate raw-only encoder. The preceding draw transitions
        // the source. The idle sheet is exclusively ours until hand-off.
        unsafe {
            transfer.as_hal_mut::<Vulkan, _, _>(|hal| {
                let cmd = hal?.raw_handle();
                raw.cmd_pipeline_barrier(
                    cmd,
                    vk::PipelineStageFlags::TOP_OF_PIPE,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &[take],
                );
                raw.cmd_copy_image(
                    cmd,
                    src,
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    target.image,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &[region],
                );
                raw.cmd_pipeline_barrier(
                    cmd,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &[give],
                );
                Some(())
            })
        }
        .ok_or("no Vulkan transfer encoder")?;
        let commands = [draw, transfer.finish()];
        let keep = Retained {
            _sheet: target.clone(),
            _source: source,
            _bgra: bgra,
            _queue: self.queue.clone(),
        };
        // One ordered submit through wgpu, never a concurrent raw vkQueueSubmit.
        self.sheet_flight.run(
            &mut sheet.loans,
            keep,
            || Ok(self.queue.submit(commands)),
            |index| {
                self.device
                    .poll(wgpu::PollType::Wait {
                        submission_index: Some(index),
                        timeout: Some(remaining(deadline)),
                    })
                    .map_err(|e| format!("sheet completion: {e}"))
            },
        )
    }
}

fn copy_source(width: u32, height: u32) -> wgpu::TextureDescriptor<'static> {
    wgpu::TextureDescriptor {
        label: Some("Panel BGRA copy source"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Bgra8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    }
}

fn copy_region(width: u32, height: u32) -> vk::ImageCopy {
    let layer = vk::ImageSubresourceLayers::default()
        .aspect_mask(vk::ImageAspectFlags::COLOR)
        .layer_count(1);
    vk::ImageCopy::default()
        .src_subresource(layer)
        .dst_subresource(layer)
        .extent(vk::Extent3D {
            width,
            height,
            depth: 1,
        })
}

fn barriers(image: vk::Image, family: u32) -> [vk::ImageMemoryBarrier<'static>; 2] {
    let base = vk::ImageMemoryBarrier::default()
        .image(image)
        .subresource_range(COLOR);
    [
        base.src_queue_family_index(vk::QUEUE_FAMILY_FOREIGN_EXT)
            .dst_queue_family_index(family)
            .old_layout(vk::ImageLayout::GENERAL)
            .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
            .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE),
        base.src_queue_family_index(family)
            .dst_queue_family_index(vk::QUEUE_FAMILY_FOREIGN_EXT)
            .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
            .new_layout(vk::ImageLayout::GENERAL)
            .src_access_mask(vk::AccessFlags::TRANSFER_WRITE),
    ]
}

#[cfg(test)]
#[path = "../../../tests/support/panel_transfer.rs"]
mod tests;
