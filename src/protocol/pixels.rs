//! Owned CPU wire pixels from GPU readback or the explicit CPU renderer, never a fallback.

/// One immutable r5 resource. No padding, compression or hidden delta base.
#[derive(Debug, Eq, PartialEq)]
pub struct ContentPixels {
    width: u32,
    height: u32,
    bytes: Vec<u8>,
}

/// A canonical whole-row chunk borrowed from its resource.
pub struct PixelChunk<'a> {
    /// Dense ordinal starting at zero.
    pub ordinal: u32,
    /// Byte offset in the immutable resource.
    pub offset: u64,
    /// No transport prefix is included in these pixel bytes.
    pub bytes: &'a [u8],
}

/// Borrowed iterator: producing upload records does not duplicate the image.
pub struct PixelChunks<'a> {
    bytes: &'a [u8],
    chunk_bytes: usize,
    offset: usize,
    ordinal: u32,
}

impl ContentPixels {
    /// The initial content ADR caps each resource at 4 MiB, even when both
    /// dimension limits would individually admit a larger image.
    pub const MAX_BYTES: u64 = 4 * 1024 * 1024;

    /// Validate before rendering or allocating a readback target.
    pub fn byte_len(width: u32, height: u32) -> Result<usize, String> {
        if width == 0 || height == 0 || width > 8192 || height > 4096 {
            return Err("content dimensions exceed the r5 resource limits".into());
        }
        let bytes = u64::from(width) * u64::from(height) * 4;
        if bytes > Self::MAX_BYTES {
            return Err("content resource exceeds 4 MiB".into());
        }
        usize::try_from(bytes).map_err(|_| "content byte length is not representable".into())
    }

    /// Consume straight-alpha RGBA8 from the pinned Vello readback path.
    /// Convert in place to B,G,R,A with round-to-nearest premultiplication in
    /// sRGB non-linear channel space. There is no second full-image CPU copy.
    /// Alpha zero becomes canonical transparent black.
    pub fn from_rgba8(width: u32, height: u32, mut bytes: Vec<u8>) -> Result<Self, String> {
        if bytes.len() != Self::byte_len(width, height)? {
            return Err("RGBA readback length does not equal width * height * 4".into());
        }
        rgba8_to_premultiplied_bgra(&mut bytes);
        Ok(Self {
            width,
            height,
            bytes,
        })
    }

    /// Physical pixel width; stride is implicitly this value times four.
    pub fn width(&self) -> u32 {
        self.width
    }
    /// Physical pixel height.
    pub fn height(&self) -> u32 {
        self.height
    }
    /// Transfer ownership of the existing packed raster to the private sender.
    #[cfg(feature = "experimental-panel-transfer")]
    pub(crate) fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
    /// Immutable wire bytes. Local ownership does not imply Engine acceptance.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Split into upload chunks of whole rows within the negotiated
    /// `max_chunk_bytes`, the file wire's canonical upload chunk. Non-final
    /// chunks fill every available whole row; an arbitrarily fragmented row is
    /// never produced. The SDK validates the Limits object this comes from.
    pub fn chunks(&self, max_chunk_bytes: u32) -> Result<PixelChunks<'_>, String> {
        let row = self.width * 4;
        let rows = max_chunk_bytes / row;
        if rows == 0 {
            return Err("content chunk cannot hold one complete row".into());
        }
        Ok(PixelChunks {
            bytes: &self.bytes,
            chunk_bytes: (rows * row) as usize,
            offset: 0,
            ordinal: 0,
        })
    }
}

/// The single straight-RGBA8 to premultiplied-BGRA8 conversion, shared by
/// readback pixels and CPU fills written directly into an owned ring slot.
pub(crate) fn rgba8_to_premultiplied_bgra(bytes: &mut [u8]) {
    rgba8_to_premultiplied_bgra_opaque(bytes);
}

/// Report opacity while converting the pixels.
pub(crate) fn rgba8_to_premultiplied_bgra_opaque(bytes: &mut [u8]) -> bool {
    const BLOCK_BYTES: usize = 64 * 4;
    let mut converted = 0;
    for block in bytes.chunks_exact_mut(BLOCK_BYTES) {
        let pixels = block.as_chunks_mut::<4>().0;
        let common = pixels
            .iter()
            .fold(u32::MAX, |bits, pixel| bits & u32::from_le_bytes(*pixel));
        if common >> 24 != 255 {
            break;
        }
        // All alphas are 255. Exchange red and blue while preserving green and alpha.
        for pixel in pixels {
            let rgba = u32::from_le_bytes(*pixel);
            *pixel = ((rgba & 0xff00_ff00) | (rgba.rotate_left(16) & 0x00ff_00ff)).to_le_bytes();
        }
        converted += BLOCK_BYTES;
    }
    let mut opaque = bytes.len().is_multiple_of(4);
    for pixel in bytes[converted..].chunks_exact_mut(4) {
        // Premultiplication is the identity for an opaque pixel.
        if pixel[3] == 255 {
            pixel.swap(0, 2);
            continue;
        }
        opaque = false;
        let alpha = u16::from(pixel[3]);
        let premultiply = |channel: u8| ((u16::from(channel) * alpha + 127) / 255) as u8;
        let red = premultiply(pixel[0]);
        pixel[0] = premultiply(pixel[2]);
        pixel[1] = premultiply(pixel[1]);
        pixel[2] = red;
    }
    opaque
}

#[cfg(test)]
#[path = "../../tests/support/pixel_conversion.rs"]
mod tests;

impl<'a> Iterator for PixelChunks<'a> {
    type Item = PixelChunk<'a>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.offset == self.bytes.len() {
            return None;
        }
        let end = self.bytes.len().min(self.offset + self.chunk_bytes);
        let result = PixelChunk {
            ordinal: self.ordinal,
            offset: self.offset as u64,
            bytes: &self.bytes[self.offset..end],
        };
        self.offset = end;
        self.ordinal += 1;
        Some(result)
    }
}
