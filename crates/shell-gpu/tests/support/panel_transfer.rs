use super::*;
use ash::vk::Handle;
use std::{
    cell::RefCell,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
};

fn draw(loans: &mut Loans) -> Result<SheetLoan, String> {
    loans.ready(true)?;
    Flight(None).run(loans, (), || Ok(()), |()| Ok(wgpu::PollStatus::QueueEmpty))
}

#[test]
fn wrong_sheet_duplicate_and_previous_exact_release_do_not_unlock() {
    let mut first = Loans::default();
    let mut other = Loans::default();
    let old = draw(&mut first).unwrap();
    let wrong = draw(&mut other).unwrap();
    assert!(first.release(&wrong).is_err());
    assert!(draw(&mut first).is_err());
    first.release(&old).unwrap();
    assert!(first.release(&old).is_err());
    let current = draw(&mut first).unwrap();
    assert!(first.release(&old).is_err());
    assert!(draw(&mut first).is_err());
    first.release(&current).unwrap();
    other.release(&wrong).unwrap();
    assert!(first.ready(false).is_err());
}

struct Held(Rc<RefCell<Vec<&'static str>>>);
impl Drop for Held {
    fn drop(&mut self) {
        self.0.borrow_mut().push("drop");
    }
}

#[test]
fn offer_only_after_exact_fence() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut loans = Loans::default();
    let mut flight = Flight(None);
    let token = flight
        .run(
            &mut loans,
            Held(log.clone()),
            || {
                log.borrow_mut().push("submit");
                Ok(71)
            },
            |index| {
                assert_eq!(index, 71);
                log.borrow_mut().push("fence");
                Ok(wgpu::PollStatus::WaitSucceeded)
            },
        )
        .unwrap();
    log.borrow_mut().push("offer");
    assert_eq!(*log.borrow(), ["submit", "fence", "drop", "offer"]);
    loans.release(&token).unwrap();
}

#[test]
fn ambiguous_submit_wait_or_unwind_retains_and_refuses_all_retries() {
    for failure in ["submit", "wait", "poll", "panic"] {
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut loans = Loans::default();
        let mut flight = Flight(None);
        let result = catch_unwind(AssertUnwindSafe(|| {
            flight.run(
                &mut loans,
                Held(log.clone()),
                || {
                    log.borrow_mut().push("submit");
                    match failure {
                        "submit" => Err("unknown submit".into()),
                        "panic" => panic!("submission panicked"),
                        _ => Ok(71),
                    }
                },
                |_| {
                    if failure == "poll" {
                        Ok(wgpu::PollStatus::Poll)
                    } else {
                        Err("timeout".into())
                    }
                },
            )
        }));
        assert!(matches!(result, Err(_) | Ok(Err(_))));
        assert!(matches!(loans, Loans::Uncertain));
        assert!(loans.ready(true).is_err());
        let mut second = Loans::default();
        assert!(
            flight
                .run(
                    &mut second,
                    Held(Rc::default()),
                    || panic!("second submission"),
                    |_: ()| Ok(wgpu::PollStatus::QueueEmpty)
                )
                .is_err()
        );
        drop(flight);
        assert_eq!(*log.borrow(), ["submit"]);
    }
}

#[test]
fn foreign_transfer_round_trip() {
    let image = vk::Image::from_raw(11);
    let [take, give] = barriers(image, 3);
    for b in [take, give] {
        assert_eq!(b.image.as_raw(), 11);
        assert!(b.subresource_range.aspect_mask == vk::ImageAspectFlags::COLOR);
        assert_eq!(
            (
                b.subresource_range.level_count,
                b.subresource_range.layer_count
            ),
            (1, 1)
        );
    }
    assert_eq!(
        (take.src_queue_family_index, take.dst_queue_family_index),
        (vk::QUEUE_FAMILY_FOREIGN_EXT, 3)
    );
    assert_eq!(
        (give.src_queue_family_index, give.dst_queue_family_index),
        (3, vk::QUEUE_FAMILY_FOREIGN_EXT)
    );
    assert!(
        take.old_layout == vk::ImageLayout::GENERAL && give.new_layout == vk::ImageLayout::GENERAL
    );
    assert!(
        take.new_layout == vk::ImageLayout::TRANSFER_DST_OPTIMAL
            && give.old_layout == take.new_layout
    );
    assert!(
        take.dst_access_mask == vk::AccessFlags::TRANSFER_WRITE
            && give.src_access_mask == take.dst_access_mask
    );
    assert!(take.src_access_mask.is_empty() && give.dst_access_mask.is_empty());
}

#[test]
fn whole_bgra_panel_without_row_padding_or_channel_reinterpretation() {
    let source = copy_source(301, 23);
    assert_eq!(source.format, wgpu::TextureFormat::Bgra8Unorm);
    assert_eq!(
        source.usage,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC
    );
    let copy = copy_region(301, 23);
    assert_eq!(
        (copy.extent.width, copy.extent.height, copy.extent.depth),
        (301, 23, 1)
    );
    assert_eq!(
        (source.size.width, source.size.height),
        (copy.extent.width, copy.extent.height)
    );
    for sub in [copy.src_subresource, copy.dst_subresource] {
        assert!(sub.aspect_mask == vk::ImageAspectFlags::COLOR);
        assert_eq!(
            (sub.layer_count, sub.base_array_layer, sub.mip_level),
            (1, 0, 0)
        );
    }
}
