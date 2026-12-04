//! Completed render storage held until the protocol releases the source.
use crate::protocol::ContentPixels;

/// One immutable image from the renderer, before Sophia takes a snapshot.
pub enum RenderImage {
    /// Packed pixels for the existing owned-ring path.
    Cpu(ContentPixels),
    /// Producer-completed GPU storage, retained through SourceReleased.
    Dma(sophia_shell_gpu::DmaFrame),
    /// Premultiplied BGRA rendered directly into an owner-acquired ring loan.
    /// The owner rechecks `identity` before committing or aborting the loan.
    RingFill {
        /// The exact payload loan; dropping it live faults the ring.
        fill: sophia_shell_client::OwnedRingSlotFill,
        /// Allocation identity the job was rendered for.
        identity: super::RenderIdentity,
        /// Rendered pixel width.
        width: u32,
        /// Rendered pixel height.
        height: u32,
        /// Diagnostic checksum of the converted wire bytes, when requested.
        checksum: Option<u64>,
        /// Exact physical region requested, or None for the legacy full path.
        region: Option<sophia_shell_protocol::ContentPixelRect>,
        /// Actual output alpha was checked and every pixel was opaque.
        opaque: bool,
    },
}

impl std::fmt::Debug for RenderImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cpu(pixels) => f.debug_tuple("Cpu").field(pixels).finish(),
            Self::Dma(frame) => f
                .debug_struct("Dma")
                .field("width", &frame.width())
                .field("height", &frame.height())
                .finish(),
            Self::RingFill {
                identity,
                width,
                height,
                ..
            } => f
                .debug_struct("RingFill")
                .field("identity", identity)
                .field("width", width)
                .field("height", height)
                .finish(),
        }
    }
}

impl From<ContentPixels> for RenderImage {
    fn from(pixels: ContentPixels) -> Self {
        Self::Cpu(pixels)
    }
}

impl RenderImage {
    /// Logical pixel width.
    pub fn width(&self) -> u32 {
        match self {
            Self::Cpu(pixels) => pixels.width(),
            Self::Dma(frame) => frame.width(),
            Self::RingFill { width, .. } => *width,
        }
    }

    /// Logical pixel height.
    pub fn height(&self) -> u32 {
        match self {
            Self::Cpu(pixels) => pixels.height(),
            Self::Dma(frame) => frame.height(),
            Self::RingFill { height, .. } => *height,
        }
    }

    pub(super) fn byte_len(&self) -> usize {
        self.width() as usize * self.height() as usize * 4
    }

    pub(super) fn checksum(&self) -> Option<u64> {
        match self {
            Self::Cpu(pixels) => Some(pixel_checksum(pixels.bytes())),
            Self::Dma(_) => None,
            Self::RingFill { checksum, .. } => *checksum,
        }
    }
}

pub(crate) fn pixel_checksum(bytes: &[u8]) -> u64 {
    const PRIME: u64 = 0x100000001b3;
    const BLOCK: usize = 128;
    let fold_bytes = |hash: u64, bytes: &[u8]| {
        bytes
            .iter()
            .fold(hash, |h, &byte| (h ^ u64::from(byte)).wrapping_mul(PRIME))
    };
    let (blocks, tail) = bytes.as_chunks::<BLOCK>();
    let mut hash = 0xcbf29ce484222325_u64;
    let mut previous = None;
    let mut delta = 0_u64;
    for block in blocks {
        // XOR of a byte preserves the difference of hashes with equal low
        // bytes. Each multiply scales that difference once more by PRIME.
        let next = if delta as u8 == 0 && previous == Some(block) {
            hash.wrapping_add(delta.wrapping_mul(PRIME.wrapping_pow(BLOCK as u32)))
        } else {
            fold_bytes(hash, block)
        };
        delta = next.wrapping_sub(hash);
        hash = next;
        previous = Some(block);
    }
    fold_bytes(hash, tail)
}

#[cfg(test)]
#[path = "../../tests/support/pixel_checksum.rs"]
mod checksum_tests;
