//! Drawing primitives for a 32-bpp RGB linear framebuffer.
//!
//! GEMINI-OS 0.1 supports the format the Limine boot protocol provides on
//! x86_64 PCs: 32 bits per pixel, RGB memory model, three 8-bit channels in
//! arbitrary channel order. Every pixel write is volatile and bounds-checked,
//! so a mis-sized framebuffer cannot corrupt memory outside the surface.

#![no_std]
#![forbid(unsafe_op_in_unsafe_fn)]

#[cfg(test)]
extern crate std;

mod font;
pub mod text;

use core::fmt;
use font::FONT;
pub use text::{Cell, TextGrid};

/// Width of one glyph cell in font pixels.
pub const GLYPH_WIDTH: usize = 8;
/// Height of one glyph cell in font pixels.
pub const GLYPH_HEIGHT: usize = 8;

/// 8-bit RGB colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    /// Red channel.
    pub r: u8,
    /// Green channel.
    pub g: u8,
    /// Blue channel.
    pub b: u8,
}

impl Color {
    /// Build a colour from 8-bit red, green and blue channels.
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

/// Parameters needed to map a linear framebuffer.
#[derive(Debug, Clone, Copy)]
pub struct FramebufferConfig {
    /// Address of the first pixel. Must point to mapped, writable memory.
    pub address: *mut u8,
    /// Visible width in pixels.
    pub width: usize,
    /// Visible height in pixels.
    pub height: usize,
    /// Distance in bytes between the start of two consecutive rows.
    pub pitch: usize,
    /// Bits per pixel. Only 32 is supported.
    pub bpp: u16,
    /// Framebuffer memory model. Only `1` (RGB) is supported.
    pub memory_model: u8,
    /// Bit width of the red channel.
    pub red_mask_size: u8,
    /// Bit position of the red channel.
    pub red_mask_shift: u8,
    /// Bit width of the green channel.
    pub green_mask_size: u8,
    /// Bit position of the green channel.
    pub green_mask_shift: u8,
    /// Bit width of the blue channel.
    pub blue_mask_size: u8,
    /// Bit position of the blue channel.
    pub blue_mask_shift: u8,
}

/// Reasons why a framebuffer cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FramebufferError {
    /// The pixel address is null or not 4-byte aligned.
    InvalidAddress,
    /// The geometry is empty, too large or overflows.
    InvalidGeometry,
    /// Only 32 bits per pixel are supported.
    UnsupportedBpp(u16),
    /// Only the RGB memory model (`1`) is supported.
    UnsupportedMemoryModel(u8),
    /// Channels must be 8-bit, non-overlapping and inside the pixel.
    InvalidChannelLayout,
    /// Pitch is not a 4-byte multiple of at least `width * 4`.
    InvalidPitch,
}

impl fmt::Display for FramebufferError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidAddress => write!(f, "invalid framebuffer address"),
            Self::InvalidGeometry => write!(f, "invalid framebuffer geometry"),
            Self::UnsupportedBpp(bpp) => write!(f, "unsupported colour depth: {bpp} bpp"),
            Self::UnsupportedMemoryModel(model) => {
                write!(f, "unsupported memory model: {model}")
            }
            Self::InvalidChannelLayout => write!(f, "unsupported channel layout"),
            Self::InvalidPitch => write!(f, "invalid framebuffer pitch"),
        }
    }
}

/// Maximum width or height accepted by the driver.
const MAX_DIMENSION: usize = 16_384;

/// A mapped 32-bpp RGB linear framebuffer.
#[derive(Clone, Copy)]
pub struct Framebuffer {
    base: *mut u8,
    width: usize,
    height: usize,
    pitch: usize,
    red_shift: u32,
    green_shift: u32,
    blue_shift: u32,
}

impl fmt::Debug for Framebuffer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Framebuffer")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("pitch", &self.pitch)
            .finish()
    }
}

impl Framebuffer {
    /// Validate `config` and create a framebuffer handle.
    ///
    /// # Safety
    ///
    /// The memory starting at `config.address` must stay mapped and writable
    /// for at least `pitch * height` bytes for as long as the returned value
    /// (or a copy of it) is used.
    pub unsafe fn new(config: FramebufferConfig) -> Result<Self, FramebufferError> {
        if config.address.is_null() || (config.address as usize) % 4 != 0 {
            return Err(FramebufferError::InvalidAddress);
        }
        if config.bpp != 32 {
            return Err(FramebufferError::UnsupportedBpp(config.bpp));
        }
        if config.memory_model != 1 {
            return Err(FramebufferError::UnsupportedMemoryModel(
                config.memory_model,
            ));
        }
        if config.width == 0
            || config.height == 0
            || config.width > MAX_DIMENSION
            || config.height > MAX_DIMENSION
        {
            return Err(FramebufferError::InvalidGeometry);
        }

        let shifts = [
            config.red_mask_shift,
            config.green_mask_shift,
            config.blue_mask_shift,
        ];
        let sizes = [
            config.red_mask_size,
            config.green_mask_size,
            config.blue_mask_size,
        ];
        let channels_ok = sizes.iter().all(|&size| size == 8)
            && shifts.iter().all(|&shift| shift <= 24 && shift % 8 == 0)
            && shifts[0] != shifts[1]
            && shifts[0] != shifts[2]
            && shifts[1] != shifts[2];
        if !channels_ok {
            return Err(FramebufferError::InvalidChannelLayout);
        }

        let row_bytes = config
            .width
            .checked_mul(4)
            .ok_or(FramebufferError::InvalidGeometry)?;
        if config.pitch % 4 != 0 || config.pitch < row_bytes {
            return Err(FramebufferError::InvalidPitch);
        }
        config
            .pitch
            .checked_mul(config.height)
            .ok_or(FramebufferError::InvalidGeometry)?;

        Ok(Self {
            base: config.address,
            width: config.width,
            height: config.height,
            pitch: config.pitch,
            red_shift: u32::from(config.red_mask_shift),
            green_shift: u32::from(config.green_mask_shift),
            blue_shift: u32::from(config.blue_mask_shift),
        })
    }

    /// Visible width in pixels.
    pub const fn width(&self) -> usize {
        self.width
    }

    /// Visible height in pixels.
    pub const fn height(&self) -> usize {
        self.height
    }

    /// Row stride in bytes.
    pub const fn pitch(&self) -> usize {
        self.pitch
    }

    #[inline]
    fn pack(&self, color: Color) -> u32 {
        (u32::from(color.g) << self.green_shift)
            | (u32::from(color.r) << self.red_shift)
            | (u32::from(color.b) << self.blue_shift)
    }

    #[inline]
    fn write_pixel(&self, x: usize, y: usize, packed: u32) {
        debug_assert!(x < self.width && y < self.height);
        let offset = y * self.pitch + x * 4;
        let ptr = self.base.wrapping_add(offset).cast::<u32>();
        // SAFETY: `new` validated that `pitch * height` bytes are mapped at
        // `base`; callers pass coordinates inside `width` x `height` and the
        // pitch is at least `width * 4`. Alignment and bounds were checked.
        unsafe {
            core::ptr::write_volatile(ptr, packed);
        }
    }

    /// Write one pixel. Out-of-bounds coordinates are ignored.
    pub fn put_pixel(&self, x: usize, y: usize, color: Color) {
        if x < self.width && y < self.height {
            self.write_pixel(x, y, self.pack(color));
        }
    }

    /// Fill the whole visible area with one colour.
    pub fn clear(&self, color: Color) {
        self.fill_rect(0, 0, self.width, self.height, color);
    }

    /// Fill an axis-aligned rectangle, clipping it to the visible area.
    pub fn fill_rect(&self, x: isize, y: isize, width: usize, height: usize, color: Color) {
        let max_x = isize::try_from(self.width).unwrap_or(isize::MAX);
        let max_y = isize::try_from(self.height).unwrap_or(isize::MAX);
        let w = isize::try_from(width).unwrap_or(isize::MAX);
        let h = isize::try_from(height).unwrap_or(isize::MAX);

        let x0 = x.clamp(0, max_x) as usize;
        let y0 = y.clamp(0, max_y) as usize;
        let x1 = x.saturating_add(w).clamp(0, max_x) as usize;
        let y1 = y.saturating_add(h).clamp(0, max_y) as usize;
        if x0 >= x1 || y0 >= y1 {
            return;
        }

        let packed = self.pack(color);
        for py in y0..y1 {
            for px in x0..x1 {
                self.write_pixel(px, py, packed);
            }
        }
    }

    /// Draw one ASCII character with its top-left corner at `(x, y)`.
    ///
    /// `scale` multiplies every font pixel; values below 1 are treated as 1.
    /// Characters outside printable ASCII are rendered as `?`.
    pub fn draw_char(&self, x: isize, y: isize, ch: char, color: Color, scale: usize) {
        let scale = scale.max(1);
        let glyph = if ch.is_ascii_graphic() || ch == ' ' {
            ch as u8
        } else {
            b'?'
        };
        let rows = FONT[usize::from(glyph)];
        let step = isize::try_from(scale).unwrap_or(isize::MAX);
        for (row, bits) in rows.iter().enumerate() {
            for col in 0..GLYPH_WIDTH {
                if bits & (1 << col) != 0 {
                    let px =
                        x.saturating_add(isize::try_from(col).unwrap_or(0).saturating_mul(step));
                    let py =
                        y.saturating_add(isize::try_from(row).unwrap_or(0).saturating_mul(step));
                    self.fill_rect(px, py, scale, scale, color);
                }
            }
        }
    }

    /// Draw a single-line string and return the x coordinate after the text.
    pub fn draw_text(&self, x: isize, y: isize, text: &str, color: Color, scale: usize) -> isize {
        let scale = scale.max(1);
        let advance = isize::try_from(GLYPH_WIDTH * scale).unwrap_or(isize::MAX);
        let mut cursor = x;
        for ch in text.chars() {
            self.draw_char(cursor, y, ch, color, scale);
            cursor = cursor.saturating_add(advance);
        }
        cursor
    }
}

/// Pixel width of `text` when drawn at `scale`.
pub fn text_width(text: &str, scale: usize) -> usize {
    text.chars().count() * GLYPH_WIDTH * scale.max(1)
}

/// Pixel height of one text line at `scale`.
pub fn text_height(scale: usize) -> usize {
    GLYPH_HEIGHT * scale.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec;

    fn config_for(
        pixels: &mut [u32],
        width: usize,
        height: usize,
        pitch: usize,
    ) -> FramebufferConfig {
        FramebufferConfig {
            address: pixels.as_mut_ptr().cast::<u8>(),
            width,
            height,
            pitch,
            bpp: 32,
            memory_model: 1,
            red_mask_size: 8,
            red_mask_shift: 16,
            green_mask_size: 8,
            green_mask_shift: 8,
            blue_mask_size: 8,
            blue_mask_shift: 0,
        }
    }

    #[test]
    fn accepts_standard_32bpp_layout() {
        let mut pixels = vec![0u32; 8 * 4];
        let cfg = config_for(&mut pixels, 8, 4, 8 * 4);
        // SAFETY: `pixels` is alive and large enough for the whole surface.
        let fb = unsafe { Framebuffer::new(cfg) }.expect("valid framebuffer");
        assert_eq!(fb.width(), 8);
        assert_eq!(fb.height(), 4);
        assert_eq!(fb.pitch(), 32);
    }

    #[test]
    fn rejects_invalid_configurations() {
        let mut pixels = vec![0u32; 16];
        let base = config_for(&mut pixels, 4, 2, 16);

        let mut cfg = base;
        cfg.address = core::ptr::null_mut();
        // SAFETY: the constructor does not dereference the pointer.
        assert_eq!(
            unsafe { Framebuffer::new(cfg) }.unwrap_err(),
            FramebufferError::InvalidAddress
        );

        let mut cfg = base;
        cfg.bpp = 24;
        assert_eq!(
            unsafe { Framebuffer::new(cfg) }.unwrap_err(),
            FramebufferError::UnsupportedBpp(24)
        );

        let mut cfg = base;
        cfg.memory_model = 0;
        assert_eq!(
            unsafe { Framebuffer::new(cfg) }.unwrap_err(),
            FramebufferError::UnsupportedMemoryModel(0)
        );

        let mut cfg = base;
        cfg.pitch = 12;
        assert_eq!(
            unsafe { Framebuffer::new(cfg) }.unwrap_err(),
            FramebufferError::InvalidPitch
        );

        let mut cfg = base;
        cfg.blue_mask_shift = 16;
        assert_eq!(
            unsafe { Framebuffer::new(cfg) }.unwrap_err(),
            FramebufferError::InvalidChannelLayout
        );

        let mut cfg = base;
        cfg.width = 0;
        assert_eq!(
            unsafe { Framebuffer::new(cfg) }.unwrap_err(),
            FramebufferError::InvalidGeometry
        );
    }

    #[test]
    fn packs_channels_in_both_orders() {
        let mut pixels = vec![0u32; 4];
        let mut cfg = config_for(&mut pixels, 2, 2, 8);
        // SAFETY: buffer is large enough.
        let fb = unsafe { Framebuffer::new(cfg) }.unwrap();
        fb.put_pixel(0, 0, Color::rgb(0x12, 0x34, 0x56));
        assert_eq!(pixels[0], 0x0012_3456);

        cfg.red_mask_shift = 0;
        cfg.green_mask_shift = 8;
        cfg.blue_mask_shift = 16;
        // SAFETY: buffer is large enough.
        let fb = unsafe { Framebuffer::new(cfg) }.unwrap();
        fb.put_pixel(1, 1, Color::rgb(0x12, 0x34, 0x56));
        assert_eq!(pixels[3], 0x0056_3412);
    }

    #[test]
    fn fill_rect_clips_to_visible_area() {
        let mut pixels = vec![0u32; 16];
        let cfg = config_for(&mut pixels, 4, 4, 16);
        // SAFETY: buffer is large enough.
        let fb = unsafe { Framebuffer::new(cfg) }.unwrap();
        fb.fill_rect(-2, -2, 3, 3, Color::rgb(0, 0, 255));
        assert_eq!(pixels[0], 0x0000_00FF);
        assert_eq!(pixels[1], 0);
        assert_eq!(pixels[4], 0);

        fb.fill_rect(2, 2, 100, 100, Color::rgb(0, 255, 0));
        for y in 0..4 {
            for x in 0..4 {
                let expected = match (x, y) {
                    (0, 0) => 0x0000_00FF,
                    (2 | 3, 2 | 3) => 0x0000_FF00,
                    _ => 0,
                };
                assert_eq!(pixels[y * 4 + x], expected, "pixel ({x}, {y})");
            }
        }

        fb.fill_rect(10, 10, 2, 2, Color::rgb(255, 0, 0));
        assert_eq!(pixels.iter().filter(|&&p| p == 0x00FF_0000).count(), 0);
    }

    #[test]
    fn put_pixel_ignores_out_of_bounds() {
        let mut pixels = vec![0u32; 4];
        let cfg = config_for(&mut pixels, 2, 2, 8);
        // SAFETY: buffer is large enough.
        let fb = unsafe { Framebuffer::new(cfg) }.unwrap();
        fb.put_pixel(2, 0, Color::rgb(255, 255, 255));
        fb.put_pixel(0, 2, Color::rgb(255, 255, 255));
        assert!(pixels.iter().all(|&p| p == 0));
    }

    #[test]
    fn draws_ascii_glyphs_and_advances_cursor() {
        let mut pixels = vec![0u32; 40 * 16];
        let cfg = config_for(&mut pixels, 40, 16, 40 * 4);
        // SAFETY: buffer is large enough.
        let fb = unsafe { Framebuffer::new(cfg) }.unwrap();
        let end = fb.draw_text(0, 0, "A", Color::rgb(255, 255, 255), 2);
        assert_eq!(end, 16);
        let lit = pixels.iter().filter(|&&p| p == 0x00FF_FFFF).count();
        assert!(
            lit > 20,
            "glyph 'A' should light a reasonable number of pixels"
        );
        assert!(pixels[0] == 0, "top-left pixel of 'A' stays empty");

        let end = fb.draw_text(0, 0, "AB", Color::rgb(255, 255, 255), 1);
        assert_eq!(end, 16);
        assert_eq!(text_width("GEMINI", 2), 96);
        assert_eq!(text_height(3), 24);
    }

    #[test]
    fn non_ascii_characters_render_as_question_mark() {
        let mut pixels = vec![0u32; 8 * 8];
        let cfg = config_for(&mut pixels, 8, 8, 32);
        // SAFETY: buffer is large enough.
        let fb = unsafe { Framebuffer::new(cfg) }.unwrap();
        fb.draw_char(0, 0, '\u{00B7}', Color::rgb(255, 255, 255), 1);
        let mut reference = vec![0u32; 8 * 8];
        let ref_cfg = config_for(&mut reference, 8, 8, 32);
        // SAFETY: buffer is large enough.
        let ref_fb = unsafe { Framebuffer::new(ref_cfg) }.unwrap();
        ref_fb.draw_char(0, 0, '?', Color::rgb(255, 255, 255), 1);
        assert_eq!(pixels, reference);
    }
}
