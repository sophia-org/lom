use super::*;
use ash::vk::Handle;
use std::{
    cell::RefCell,
    io::{ErrorKind, Read},
    os::unix::net::UnixStream,
};

struct Fake<'a> {
    fail: &'a str,
    expected_fd: i32,
    log: &'a RefCell<Vec<&'static str>>,
}

impl Backend for Fake<'_> {
    fn allocate(&self, info: &vk::MemoryAllocateInfo<'_>) -> Result<vk::DeviceMemory, String> {
        self.log.borrow_mut().push("allocate");
        assert_eq!((info.allocation_size, info.memory_type_index), (4096, 2));
        // SAFETY: bind supplies live ash chain nodes. Check each header before its payload.
        unsafe {
            assert!(!info.p_next.is_null());
            assert!(
                (*info.p_next.cast::<vk::BaseInStructure>()).s_type
                    == vk::StructureType::MEMORY_DEDICATED_ALLOCATE_INFO
            );
            let dedicated = &*info.p_next.cast::<vk::MemoryDedicatedAllocateInfo>();
            assert_eq!(dedicated.image.as_raw(), 1);
            assert!(dedicated.buffer.is_null());
            assert!(!dedicated.p_next.is_null());
            assert!(
                (*dedicated.p_next.cast::<vk::BaseInStructure>()).s_type
                    == vk::StructureType::IMPORT_MEMORY_FD_INFO_KHR
            );
            let import = &*dedicated.p_next.cast::<vk::ImportMemoryFdInfoKHR>();
            assert!(import.handle_type == vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
            assert_eq!(import.fd, self.expected_fd);
            assert!(import.p_next.is_null());
        }
        if self.fail == "allocate" {
            return Err("allocate".into());
        }
        Ok(vk::DeviceMemory::from_raw(2))
    }
    fn bind(&self, _: vk::Image, _: vk::DeviceMemory) -> Result<(), String> {
        self.log.borrow_mut().push("bind");
        if self.fail == "bind" {
            return Err("bind".into());
        }
        Ok(())
    }
    fn destroy(&self, _: vk::Image) {
        self.log.borrow_mut().push("destroy")
    }
    fn free(&self, _: vk::DeviceMemory) {
        self.log.borrow_mut().push("free")
    }
}
impl Drop for Fake<'_> {
    fn drop(&mut self) {
        self.log.borrow_mut().push("device")
    }
}

#[test]
fn image_guard_covers_failure_before_allocation() {
    let log = RefCell::default();
    drop(Resources {
        device: Fake {
            fail: "query",
            expected_fd: -1,
            log: &log,
        },
        image: vk::Image::from_raw(1),
        memory: None,
    });
    assert_eq!(*log.borrow(), ["destroy", "device"]);
}

#[test]
fn import_transfers_fd_only_on_allocation_success() {
    use std::os::fd::FromRawFd;
    for fail in ["allocate", "bind", "success"] {
        let log = RefCell::default();
        let (marker, mut observer) = UnixStream::pair().unwrap();
        observer.set_nonblocking(true).unwrap();
        let raw = marker.as_raw_fd();
        let resource = Resources {
            device: Fake {
                fail,
                expected_fd: raw,
                log: &log,
            },
            image: vk::Image::from_raw(1),
            memory: None,
        };
        let result = resource.bind(marker.into(), 4096, 2);
        assert_eq!(result.is_ok(), fail == "success");
        if fail == "success" {
            assert_eq!(*log.borrow(), ["allocate", "bind"]);
        }
        drop(result);
        if fail == "allocate" {
            assert_eq!(*log.borrow(), ["allocate", "destroy", "device"]);
        } else {
            assert_eq!(
                *log.borrow(),
                ["allocate", "bind", "destroy", "free", "device"]
            );
            assert_eq!(
                observer.read(&mut [0]).unwrap_err().kind(),
                ErrorKind::WouldBlock
            );
            // SAFETY: the fake allocator received sole ownership and kept the descriptor open.
            drop(unsafe { OwnedFd::from_raw_fd(raw) });
        }
        observer.set_nonblocking(false).unwrap();
        observer
            .set_read_timeout(Some(std::time::Duration::from_secs(2)))
            .unwrap();
        assert_eq!(observer.read(&mut [0]).unwrap(), 0);
    }
}
