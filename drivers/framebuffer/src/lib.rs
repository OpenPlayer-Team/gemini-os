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
    clip_x0: usize,
    clip_y0: usize,
    clip_x1: usize,
    clip_y1: usize,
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
            clip_x0: 0,
            clip_y0: 0,
            clip_x1: config.width,
            clip_y1: config.height,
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

    /// Raw backing pointer (framebuffer or RAM back buffer).
    pub const fn base_ptr(&self) -> *mut u8 {
        self.base
    }

    /// Read one packed pixel. Out-of-bounds returns 0.
    #[inline]
    pub fn read_pixel(&self, x: usize, y: usize) -> u32 {
        if x >= self.width || y >= self.height {
            return 0;
        }
        let offset = y * self.pitch + x * 4;
        let ptr = self.base.wrapping_add(offset).cast::<u32>();
        // SAFETY: bounds checked against width/height; pitch validated in `new`.
        unsafe { core::ptr::read_volatile(ptr) }
    }

    #[inline]
    fn pack(&self, color: Color) -> u32 {
        (u32::from(color.g) << self.green_shift)
            | (u32::from(color.r) << self.red_shift)
            | (u32::from(color.b) << self.blue_shift)
    }

    /// Return a copy of this handle whose drawing is clipped to the given
    /// rectangle (intersected with the current clip and the visible area).
    pub fn with_clip(&self, x: isize, y: isize, width: usize, height: usize) -> Self {
        let mut copy = *self;
        let w = self.width as isize;
        let h = self.height as isize;
        let nx0 = copy.clip_x0.max(x.clamp(0, w) as usize);
        let ny0 = copy.clip_y0.max(y.clamp(0, h) as usize);
        let nx1 = copy.clip_x1.min((x + width as isize).clamp(0, w) as usize);
        let ny1 = copy.clip_y1.min((y + height as isize).clamp(0, h) as usize);
        copy.clip_x0 = nx0.min(self.width);
        copy.clip_x1 = nx1.max(copy.clip_x0);
        copy.clip_y0 = ny0.min(self.height);
        copy.clip_y1 = ny1.max(copy.clip_y0);
        copy
    }

    /// Clipped pixel rectangle `(x0, y0, x1, y1)` for a requested region.
    fn visible_rect(
        &self,
        x: isize,
        y: isize,
        width: usize,
        height: usize,
    ) -> (usize, usize, usize, usize) {
        let x0 = x.max(self.clip_x0 as isize).max(0) as usize;
        let y0 = y.max(self.clip_y0 as isize).max(0) as usize;
        let x1 = (x + width as isize)
            .min(self.clip_x1 as isize)
            .min(self.width as isize)
            .max(0) as usize;
        let y1 = (y + height as isize)
            .min(self.clip_y1 as isize)
            .min(self.height as isize)
            .max(0) as usize;
        (x0.min(self.width), y0.min(self.height), x1, y1)
    }

    #[inline]
    fn write_pixel(&self, x: usize, y: usize, packed: u32) {
        debug_assert!(x < self.width && y < self.height);
        if x < self.clip_x0 || x >= self.clip_x1 || y < self.clip_y0 || y >= self.clip_y1 {
            return;
        }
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
    #[inline]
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
        if self.width > MAX_DIMENSION || self.height > MAX_DIMENSION {
            panic!("FB_BAD_GEOMETRY w={} h={}", self.width, self.height);
        }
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
        let x0c = x0.max(self.clip_x0);
        let x1c = x1.min(self.clip_x1);
        let y0c = y0.max(self.clip_y0);
        let y1c = y1.min(self.clip_y1);
        if x0c >= x1c || y0c >= y1c {
            return;
        }
        for py in y0c..y1c {
            let row = self
                .base
                .wrapping_add(py * self.pitch + x0c * 4)
                .cast::<u32>();
            for i in 0..(x1c - x0c) {
                // SAFETY: row and column ranges were clamped to the visible
                // area and the active clip rectangle.
                unsafe {
                    core::ptr::write_volatile(row.add(i), packed);
                }
            }
        }
    }

    /// Fill a rectangle with rounded corners of radius `r` (in pixels).
    /// Corners are anti-aliased and clipped to half the rect width/height.
    pub fn fill_round_rect(
        &self,
        x: isize,
        y: isize,
        width: usize,
        height: usize,
        radius: usize,
        color: Color,
    ) {
        self.paint_round_rect(x, y, width, height, radius, |_, _| (color, 255));
    }

    /// Fill a rounded rectangle with `color` at `alpha` (0..=255).
    /// Corners are anti-aliased with 4x4 sub-pixel coverage.
    #[expect(
        clippy::too_many_arguments,
        reason = "Framebuffer primitives take explicit geometry and paint parameters."
    )]
    pub fn fill_round_rect_alpha(
        &self,
        x: isize,
        y: isize,
        width: usize,
        height: usize,
        radius: usize,
        color: Color,
        alpha: u8,
    ) {
        if alpha == 0 {
            return;
        }
        self.paint_round_rect(x, y, width, height, radius, |_, _| (color, alpha));
    }

    /// Fill a rounded rectangle with a vertical gradient from `top` to
    /// `bottom`, optionally translucent, with anti-aliased corners.
    #[expect(
        clippy::too_many_arguments,
        reason = "Framebuffer primitives take explicit geometry and paint parameters."
    )]
    pub fn fill_round_rect_gradient(
        &self,
        x: isize,
        y: isize,
        width: usize,
        height: usize,
        radius: usize,
        top: Color,
        bottom: Color,
        alpha: u8,
    ) {
        if width == 0 || height == 0 || alpha == 0 {
            return;
        }
        let span = height.saturating_sub(1).max(1) as u32;
        self.paint_round_rect(x, y, width, height, radius, |_, py| {
            let row = (py as isize - y).clamp(0, height as isize - 1) as u32;
            let t = row * 255 / span;
            (mix_color(top, bottom, t), alpha)
        });
    }

    fn paint_round_rect(
        &self,
        x: isize,
        y: isize,
        width: usize,
        height: usize,
        radius: usize,
        paint: impl Fn(usize, usize) -> (Color, u8),
    ) {
        if width == 0 || height == 0 {
            return;
        }
        let (sx0, sy0, sx1, sy1) = self.visible_rect(x, y, width, height);
        if sx0 >= sx1 || sy0 >= sy1 {
            return;
        }
        let r = radius.min(width / 2).min(height / 2);
        let r_i = isize::try_from(r).unwrap_or(isize::MAX);
        let bottom_start = y + isize::try_from(height).unwrap_or(isize::MAX) - r_i;
        let right_start = x + isize::try_from(width).unwrap_or(isize::MAX) - r_i;
        let corner_x0 = x + r_i;

        for py in sy0..sy1 {
            let pi = py as isize;
            let band_y = r > 0 && (pi < y + r_i || pi >= bottom_start);
            for px in sx0..sx1 {
                let pi_x = px as isize;
                let cov256: u32 = if !band_y || (pi_x >= corner_x0 && pi_x < right_start) {
                    256
                } else {
                    round_rect_coverage256(pi_x, pi, x, y, width, height, radius)
                };
                if cov256 == 0 {
                    continue;
                }
                let (color, alpha) = paint(px, py);
                if alpha == 0 {
                    continue;
                }
                let a = (u32::from(alpha) * cov256 + 128) >> 8;
                if a == 0 {
                    continue;
                }
                if a >= 255 {
                    self.write_pixel(px, py, self.pack(color));
                } else {
                    self.blend_pixel(px, py, color, a as u8);
                }
            }
        }
    }

    /// Draw a rounded rectangle outline of `thickness` pixels with
    /// anti-aliased inner and outer edges, blended at `alpha`.
    #[expect(
        clippy::too_many_arguments,
        reason = "Framebuffer primitives take explicit geometry and paint parameters."
    )]
    pub fn stroke_round_rect(
        &self,
        x: isize,
        y: isize,
        width: usize,
        height: usize,
        radius: usize,
        thickness: usize,
        color: Color,
        alpha: u8,
    ) {
        if width == 0 || height == 0 || thickness == 0 || alpha == 0 {
            return;
        }
        let w_i = isize::try_from(width).unwrap_or(isize::MAX);
        let h_i = isize::try_from(height).unwrap_or(isize::MAX);
        let t_i = isize::try_from(thickness).unwrap_or(isize::MAX);
        // All geometry in 1/16-pixel units; integer-only per-pixel SDF.
        let ox0 = x as i64 * 16;
        let oy0 = y as i64 * 16;
        let ox1 = ox0 + w_i as i64 * 16;
        let oy1 = oy0 + h_i as i64 * 16;
        let r16 = radius.min(width / 2).min(height / 2) as i64 * 16;
        let t16 = t_i as i64 * 16;
        let inner = w_i > 2 * t_i && h_i > 2 * t_i;
        let ix0 = ox0 + t16;
        let iy0 = oy0 + t16;
        let ix1 = ox1 - t16;
        let iy1 = oy1 - t16;
        let ir16 = (r16 - t16).max(0);

        let paint = |px: isize, py: isize| {
            let fx = px as i64 * 16 + 8;
            let fy = py as i64 * 16 + 8;
            let outer = (8 - sdf16(fx, fy, ox0, oy0, ox1, oy1, r16)).clamp(0, 16);
            if outer == 0 {
                return;
            }
            let cover_inner = if inner {
                (8 - sdf16(fx, fy, ix0, iy0, ix1, iy1, ir16)).clamp(0, 16)
            } else {
                0
            };
            let a = (outer * (16 - cover_inner) * i64::from(alpha) + 128) >> 8;
            if a == 0 {
                return;
            }
            let (ux, uy) = (px as usize, py as usize);
            if a >= 255 {
                self.write_pixel(ux, uy, self.pack(color));
            } else {
                self.blend_pixel(ux, uy, color, a as u8);
            }
        };

        let band = t_i + 1;
        let (sx0, sy0, sx1, sy1) = self.visible_rect(x - 1, y - 1, width + 2, height + 2);
        if sx0 >= sx1 || sy0 >= sy1 {
            return;
        }
        if 2 * t_i >= w_i.min(h_i) {
            for py in sy0..sy1 {
                for px in sx0..sx1 {
                    paint(px as isize, py as isize);
                }
            }
            return;
        }
        let top_end = (y + band).clamp(sy0 as isize, sy1 as isize) as usize;
        let bottom_start = (y + h_i - band).clamp(sy0 as isize, sy1 as isize) as usize;
        for py in sy0..top_end {
            for px in sx0..sx1 {
                paint(px as isize, py as isize);
            }
        }
        for py in bottom_start..sy1 {
            for px in sx0..sx1 {
                paint(px as isize, py as isize);
            }
        }
        let mid0 = top_end.max(sy0);
        let mid1 = bottom_start.min(sy1);
        if mid0 < mid1 {
            let left_end = (x + band).clamp(sx0 as isize, sx1 as isize) as usize;
            let right_start = (x + w_i - band).clamp(sx0 as isize, sx1 as isize) as usize;
            for py in mid0..mid1 {
                for px in sx0..left_end {
                    paint(px as isize, py as isize);
                }
                for px in right_start..sx1 {
                    paint(px as isize, py as isize);
                }
            }
        }
    }

    /// Fill a circle centered at `(cx, cy)` (pixel coordinates, pixel centers
    /// at `x + 0.5`) with an anti-aliased edge.
    pub fn fill_circle(&self, cx: f32, cy: f32, radius: f32, color: Color, alpha: u8) {
        if radius <= 0.0 || alpha == 0 {
            return;
        }
        // Integer fixed point: 1/8-pixel units.
        let cx8 = (cx * 8.0) as i64;
        let cy8 = (cy * 8.0) as i64;
        let r8 = (radius * 8.0 + 0.5) as i64;
        if r8 <= 0 {
            return;
        }
        let pad = (r8 / 8) as isize + 2;
        let bx = cx as isize - pad;
        let by = cy as isize - pad;
        let side = (pad * 2) as usize;
        let (sx0, sy0, sx1, sy1) = self.visible_rect(bx, by, side, side);
        let limit = (r8 + 4) * (r8 + 4);
        for py in sy0..sy1 {
            let dy = py as i64 * 8 + 4 - cy8;
            for px in sx0..sx1 {
                let dx = px as i64 * 8 + 4 - cx8;
                let d2 = dx * dx + dy * dy;
                if d2 >= limit {
                    continue;
                }
                let dist = isqrt_u64(d2 as u64) as i64;
                let cov = (r8 + 4 - dist).clamp(0, 8) as u32;
                let a = (u32::from(alpha) * cov + 4) / 8;
                if a == 0 {
                    continue;
                }
                if a >= 255 {
                    self.write_pixel(px, py, self.pack(color));
                } else {
                    self.blend_pixel(px, py, color, a as u8);
                }
            }
        }
    }

    /// Draw an anti-aliased circle outline.
    pub fn stroke_circle(
        &self,
        cx: f32,
        cy: f32,
        radius: f32,
        thickness: f32,
        color: Color,
        alpha: u8,
    ) {
        if radius <= 0.0 || thickness <= 0.0 || alpha == 0 {
            return;
        }
        // Integer fixed point: 1/8-pixel units for the radius, 1/8-pixel for
        // the half thickness (thickness/2 * 8 = thickness * 4).
        let cx8 = (cx * 8.0) as i64;
        let cy8 = (cy * 8.0) as i64;
        let r8 = (radius * 8.0 + 0.5) as i64;
        let half8 = ((thickness * 4.0) as i64).max(1);
        let outer = (r8 + half8) / 8 + 2;
        let bx = cx as isize - outer as isize;
        let by = cy as isize - outer as isize;
        let side = outer as usize * 2;
        let (sx0, sy0, sx1, sy1) = self.visible_rect(bx, by, side, side);
        let limit = (r8 + half8 + 4) * (r8 + half8 + 4);
        for py in sy0..sy1 {
            let dy = py as i64 * 8 + 4 - cy8;
            for px in sx0..sx1 {
                let dx = px as i64 * 8 + 4 - cx8;
                let d2 = dx * dx + dy * dy;
                if d2 >= limit {
                    continue;
                }
                let dist = isqrt_u64(d2 as u64) as i64;
                let cov = (half8 + 4 - (dist - r8).abs()).clamp(0, 8) as u32;
                let a = (u32::from(alpha) * cov + 4) / 8;
                if a == 0 {
                    continue;
                }
                if a >= 255 {
                    self.write_pixel(px, py, self.pack(color));
                } else {
                    self.blend_pixel(px, py, color, a as u8);
                }
            }
        }
    }

    /// Draw an anti-aliased line segment with round caps.
    #[expect(
        clippy::too_many_arguments,
        reason = "Framebuffer primitives take explicit geometry and paint parameters."
    )]
    pub fn draw_line(
        &self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        thickness: f32,
        color: Color,
        alpha: u8,
    ) {
        if thickness <= 0.0 || alpha == 0 {
            return;
        }
        // Integer fixed point: 1/256-pixel units.
        let ax = (x0 * 256.0) as i64;
        let ay = (y0 * 256.0) as i64;
        let bx = (x1 * 256.0) as i64;
        let by = (y1 * 256.0) as i64;
        let half = ((thickness * 128.0) as i64).max(1);
        let pad = (half / 256) as isize + 2;
        let min_x = x0.min(x1) as isize;
        let min_y = y0.min(y1) as isize;
        let span_x = ((x0.max(x1) as isize) - min_x).max(0) as usize;
        let span_y = ((y0.max(y1) as isize) - min_y).max(0) as usize;
        let (sx0, sy0, sx1, sy1) = self.visible_rect(
            min_x - pad,
            min_y - pad,
            span_x + (pad * 2) as usize,
            span_y + (pad * 2) as usize,
        );
        let dx = bx - ax;
        let dy = by - ay;
        let len2 = dx * dx + dy * dy;
        let limit = (half + 128) * (half + 128);
        for py in sy0..sy1 {
            let fy = py as i64 * 256 + 128;
            for px in sx0..sx1 {
                let fx = px as i64 * 256 + 128;
                let (qx, qy) = if len2 > 0 {
                    let t = (((fx - ax) * dx + (fy - ay) * dy) * 1024 / len2).clamp(0, 1024);
                    (ax + (dx * t) / 1024 - fx, ay + (dy * t) / 1024 - fy)
                } else {
                    (ax - fx, ay - fy)
                };
                let d2 = qx * qx + qy * qy;
                if d2 >= limit {
                    continue;
                }
                let dist = isqrt_u64(d2 as u64) as i64;
                let cov = (half + 128 - dist).clamp(0, 256);
                let a = (cov * i64::from(alpha) + 128) >> 8;
                if a == 0 {
                    continue;
                }
                if a >= 255 {
                    self.write_pixel(px, py, self.pack(color));
                } else {
                    self.blend_pixel(px, py, color, a as u8);
                }
            }
        }
    }

    /// Pack a colour into the native pixel layout of this framebuffer.
    #[inline]
    pub fn pack_color(&self, color: Color) -> u32 {
        self.pack(color)
    }

    /// Unpack a native pixel value into RGB channels.
    #[inline]
    pub fn unpack_color(&self, packed: u32) -> Color {
        Color {
            r: ((packed >> self.red_shift) & 0xFF) as u8,
            g: ((packed >> self.green_shift) & 0xFF) as u8,
            b: ((packed >> self.blue_shift) & 0xFF) as u8,
        }
    }

    /// Fast row blit of native packed pixels, honoring the active clip.
    pub fn blit_span(&self, x: usize, y: usize, packed: &[u32]) {
        if y < self.clip_y0 || y >= self.clip_y1 || y >= self.height || x >= self.width {
            return;
        }
        let start = x.max(self.clip_x0);
        let end = (x + packed.len()).min(self.width).min(self.clip_x1);
        if start >= end {
            return;
        }
        let src = &packed[start - x..end - x];
        let offset = y * self.pitch + start * 4;
        let dst = self.base.wrapping_add(offset).cast::<u32>();
        // SAFETY: the destination range lies inside the visible, clipped row
        // and the source slice has exactly the same number of pixels.
        unsafe {
            core::ptr::copy_nonoverlapping(src.as_ptr(), dst, src.len());
        }
    }

    /// Build a framebuffer view with the same geometry and channel layout
    /// backed by `address` (pitch = width * 4). Used for double-buffered
    /// composition: the frame is rendered off-screen and presented at once.
    pub fn with_backing(&self, address: *mut u8) -> Self {
        Self {
            base: address,
            width: self.width,
            height: self.height,
            pitch: self.width * 4,
            red_shift: self.red_shift,
            green_shift: self.green_shift,
            blue_shift: self.blue_shift,
            clip_x0: 0,
            clip_y0: 0,
            clip_x1: self.width,
            clip_y1: self.height,
        }
    }

    /// Present `src` (same geometry) into this framebuffer row by row.
    /// The copy is the only write to display memory for a composed frame,
    /// so a frame is never visible half-drawn.
    pub fn present_from(&self, src: &Framebuffer) {
        if src.width != self.width || src.height != self.height {
            return;
        }
        let row_bytes = self.width * 4;
        for y in 0..self.height {
            let s = src.base.wrapping_add(y * src.pitch);
            let d = self.base.wrapping_add(y * self.pitch);
            // SAFETY: both buffers hold `height` rows of `width * 4` bytes
            // and are distinct allocations (RAM back buffer vs. display).
            unsafe {
                core::ptr::copy_nonoverlapping(s, d, row_bytes);
            }
        }
    }

    /// Draw a soft drop shadow behind a rounded rectangle.
    ///
    /// The shadow is painted outside the shape only (a ring of `spread`
    /// pixels) with a quadratic falloff, so translucent surfaces keep their
    /// depth without extra cost inside the window body.
    #[allow(clippy::too_many_arguments)]
    pub fn soft_shadow(
        &self,
        x: isize,
        y: isize,
        width: usize,
        height: usize,
        radius: usize,
        spread: f32,
        offset_y: f32,
        strength: u8,
    ) {
        if width == 0 || height == 0 || spread <= 0.0 || strength == 0 {
            return;
        }
        // Integer fixed point: 1/16-pixel units (conversion happens once).
        let spread16 = ((spread * 16.0) as i64).max(1);
        let off16 = (offset_y * 16.0) as i64;
        let x0 = x as i64 * 16;
        let y0 = y as i64 * 16 + off16;
        let x1 = x0 + width as i64 * 16;
        let y1 = y0 + height as i64 * 16;
        let r16 = radius.min(width / 2).min(height / 2) as i64 * 16;
        let pad = ((spread16 + 15) / 16) as isize + 2;
        let oy_px = (off16 / 16) as isize;
        let (sx0, sy0, sx1, sy1) = self.visible_rect(
            x - pad,
            y - pad + oy_px,
            width + (pad as usize) * 2,
            height + (pad as usize) * 2,
        );
        let shadow = Color::rgb(0, 0, 0);
        // Unshifted panel body rect, in the same fixed-point units.
        let bx0 = x as i64 * 16 + 8;
        let by0 = y as i64 * 16 + 8;
        let bx1 = (x + width as isize) as i64 * 16 + 8;
        let by1 = (y + height as isize) as i64 * 16 + 8;
        for py in sy0..sy1 {
            let fy = py as i64 * 16 + 8;
            // Skip only pixels covered by the panel body (unshifted rect): the
            // shadow shape is shifted down by `offset_y`, so its strip below
            // the panel must still be shaded.
            let inner_y = fy > by0 && fy < by1;
            for px in sx0..sx1 {
                let fx = px as i64 * 16 + 8;
                if inner_y && fx > bx0 && fx < bx1 {
                    continue;
                }
                let d = sdf16(fx, fy, x0, y0, x1, y1, r16);
                if d >= spread16 {
                    continue;
                }
                // Inside the offset shadow shape the intensity fades with the
                // distance from the real panel edge, so the visible strip right
                // under the panel continues the gradient without a step.
                let fade = if d <= 0 {
                    sdf16(fx, fy, bx0, by0, bx1, by1, r16)
                } else {
                    d
                };
                let t = ((spread16 - fade) * 256 / spread16).clamp(0, 256); // 0..256
                let alpha = (i64::from(strength) * t * t) >> 16;
                if alpha > 0 {
                    self.blend_pixel(px, py, shadow, alpha.min(255) as u8);
                }
            }
        }
    }

    /// Read the visible pixel at `(x, y)` in its original channel order.
    pub fn pixel(&self, x: usize, y: usize) -> Option<Color> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let offset = y * self.pitch + x * 4;
        let packed =
            unsafe { core::ptr::read_volatile(self.base.wrapping_add(offset).cast::<u32>()) };
        Some(Color {
            r: ((packed >> self.red_shift) & 0xFF) as u8,
            g: ((packed >> self.green_shift) & 0xFF) as u8,
            b: ((packed >> self.blue_shift) & 0xFF) as u8,
        })
    }

    /// Fill a rectangle with a vertical gradient from `top` to `bottom`.
    pub fn fill_gradient_rect(
        &self,
        x: isize,
        y: isize,
        width: usize,
        height: usize,
        top: Color,
        bottom: Color,
    ) {
        if width == 0 || height == 0 {
            return;
        }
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

        let tr = u32::from(top.r);
        let tg = u32::from(top.g);
        let tb = u32::from(top.b);
        let br = u32::from(bottom.r);
        let bg = u32::from(bottom.g);
        let bb = u32::from(bottom.b);
        let hf = (y1 - y0) as i32;

        for py in y0..y1 {
            let t = (py - y0) as i32 * 255 / hf.max(1);
            let r = (tr as i32 + ((br as i32 - tr as i32) * t) / 255) as u8;
            let g = (tg as i32 + ((bg as i32 - tg as i32) * t) / 255) as u8;
            let b = (tb as i32 + ((bb as i32 - tb as i32) * t) / 255) as u8;
            let packed = self.pack(Color { r, g, b });
            for px in x0..x1 {
                self.write_pixel(px, py, packed);
            }
        }
    }

    /// Read the pixel at `(x, y)` through the configured channel layout.
    #[inline]
    fn read_color(&self, x: usize, y: usize) -> Color {
        let offset = y * self.pitch + x * 4;
        // SAFETY: `x`/`y` are inside the visible area validated by `new`.
        let packed =
            unsafe { core::ptr::read_volatile(self.base.wrapping_add(offset).cast::<u32>()) };
        Color {
            r: ((packed >> self.red_shift) & 0xFF) as u8,
            g: ((packed >> self.green_shift) & 0xFF) as u8,
            b: ((packed >> self.blue_shift) & 0xFF) as u8,
        }
    }

    /// Halve the brightness of a rectangle in place (fast modal backdrop).
    /// Works for any channel layout and keeps the alpha/unused byte intact.
    pub fn dim_area(&self, x: usize, y: usize, width: usize, height: usize) {
        let x0 = x.max(self.clip_x0);
        let x1 = (x + width).min(self.clip_x1).min(self.width);
        let y0 = y.max(self.clip_y0);
        let y1 = (y + height).min(self.clip_y1).min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let rs = self.red_shift;
        let gs = self.green_shift;
        let bs = self.blue_shift;
        let keep = !(((0xFFu32 << rs) | (0xFFu32 << gs) | (0xFFu32 << bs)) & 0x00FF_FFFF);
        let unused = keep & 0xFF00_0000;
        for py in y0..y1 {
            let row = self
                .base
                .wrapping_add(py * self.pitch + x0 * 4)
                .cast::<u32>();
            for i in 0..(x1 - x0) {
                // SAFETY: coordinates are clamped to the visible, clipped area.
                let p = unsafe { core::ptr::read_volatile(row.add(i)) };
                let r = ((p >> rs) & 0xFF) >> 1;
                let g = ((p >> gs) & 0xFF) >> 1;
                let b = ((p >> bs) & 0xFF) >> 1;
                let out = (r << rs) | (g << gs) | (b << bs) | (p & unused);
                // SAFETY: same pixel, still inside the visible area.
                unsafe { core::ptr::write_volatile(row.add(i), out) };
            }
        }
    }

    /// Alpha-blend `color` (alpha 0..=255) over the existing pixel at `(x, y)`.
    /// Out-of-bounds coordinates are ignored. Channel order is honoured.
    #[inline]
    pub fn blend_pixel(&self, x: usize, y: usize, color: Color, alpha: u8) {
        if x >= self.width || y >= self.height || alpha == 0 {
            return;
        }
        if x < self.clip_x0 || x >= self.clip_x1 || y < self.clip_y0 || y >= self.clip_y1 {
            return;
        }
        let existing = self.read_color(x, y);
        let a = u32::from(alpha);
        let inv = 255u32 - a;
        let mix =
            |new: u8, old: u8| -> u8 { ((u32::from(new) * a + u32::from(old) * inv) / 255) as u8 };
        let out = Color {
            r: mix(color.r, existing.r),
            g: mix(color.g, existing.g),
            b: mix(color.b, existing.b),
        };
        let offset = y * self.pitch + x * 4;
        let ptr = self.base.wrapping_add(offset).cast::<u32>();
        // SAFETY: coordinates are in bounds; layout was validated by `new`.
        unsafe {
            core::ptr::write_volatile(ptr, self.pack(out));
        }
    }

    /// Fill a rounded rectangle with translucent color (glass effect).
    /// `alpha` is 0..=255 where 255 is opaque.
    #[expect(
        clippy::too_many_arguments,
        reason = "Framebuffer primitives take explicit geometry and paint parameters."
    )]
    pub fn fill_glass_rect(
        &self,
        x: isize,
        y: isize,
        width: usize,
        height: usize,
        radius: usize,
        color: Color,
        alpha: u8,
    ) {
        self.fill_round_rect_alpha(x, y, width, height, radius, color, alpha);
    }

    /// Fill a rounded rectangle with a vertical translucent gradient.
    ///
    /// `alpha_top`/`alpha_bottom` are 0..=255. The gradient is blended over the
    /// existing content when alpha is below 255. Corners are anti-aliased.
    #[allow(clippy::too_many_arguments)]
    pub fn fill_round_gradient(
        &self,
        x: isize,
        y: isize,
        width: usize,
        height: usize,
        radius: usize,
        top: Color,
        bottom: Color,
        alpha_top: u8,
        alpha_bottom: u8,
    ) {
        if width == 0 || height == 0 {
            return;
        }
        let span = height.saturating_sub(1).max(1) as u32;
        self.paint_round_rect(x, y, width, height, radius, |_, py| {
            let row = (py as isize - y).clamp(0, height as isize - 1) as u32;
            let t = row * 255 / span;
            let alpha = ((u32::from(alpha_top) * (255 - t) + u32::from(alpha_bottom) * t + 127)
                / 255) as u8;
            (mix_color(top, bottom, t), alpha)
        });
    }

    /// Paint a soft radial glow with integer-only falloff.
    ///
    /// The alpha falls off quadratically from `strength` at the centre to
    /// zero at `radius`. No floating point or square roots are used, so it is
    /// fast on emulated CPUs as well.
    pub fn fill_radial_glow(
        &self,
        cx: isize,
        cy: isize,
        radius: usize,
        color: Color,
        strength: u8,
    ) {
        if radius == 0 || strength == 0 {
            return;
        }
        let r = radius as i64;
        let r2 = r * r;
        let x0 = (cx - r as isize).max(0) as usize;
        let y0 = (cy - r as isize).max(0) as usize;
        let x1 = ((cx + r as isize).min(self.width as isize - 1).max(-1) + 1) as usize;
        let y1 = ((cy + r as isize).min(self.height as isize - 1).max(-1) + 1) as usize;
        let x0 = x0.min(self.width);
        let y0 = y0.min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let peak = i64::from(strength);
        for py in y0..y1 {
            let dy = py as i64 - cy as i64;
            let dy2 = dy * dy;
            if dy2 >= r2 {
                continue;
            }
            for px in x0..x1 {
                let dx = px as i64 - cx as i64;
                let d2 = dx * dx + dy2;
                if d2 >= r2 {
                    continue;
                }
                let t = (r2 - d2) * 1000 / r2;
                let alpha = (peak * t * t / 1_000_000) as u8;
                if alpha > 0 {
                    self.blend_pixel(px, py, color, alpha);
                }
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
            let bits = u32::from(*bits);
            let py = y.saturating_add(isize::try_from(row).unwrap_or(0).saturating_mul(step));
            let mut col = 0usize;
            while col < GLYPH_WIDTH {
                if bits & (1 << col) != 0 {
                    let start = col;
                    while col < GLYPH_WIDTH && bits & (1 << col) != 0 {
                        col += 1;
                    }
                    let run = col - start;
                    let px =
                        x.saturating_add(isize::try_from(start).unwrap_or(0).saturating_mul(step));
                    self.fill_rect(px, py, run * scale, scale, color);
                } else {
                    col += 1;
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

/// Anti-aliased coverage (0.0..=1.0) of pixel `(px, py)` by the rounded
/// rectangle at `(x, y)` with `width` x `height` and corner `radius`.
pub fn round_rect_coverage(
    px: isize,
    py: isize,
    x: isize,
    y: isize,
    width: usize,
    height: usize,
    radius: usize,
) -> f32 {
    round_rect_coverage256(px, py, x, y, width, height, radius) as f32 / 256.0
}

/// Anti-aliased coverage (0..=256) of pixel `(px, py)` by the rounded
/// rectangle at `(x, y)`. Integer-only: 4x4 sub-pixel grid in 1/8-pixel units.
pub fn round_rect_coverage256(
    px: isize,
    py: isize,
    x: isize,
    y: isize,
    width: usize,
    height: usize,
    radius: usize,
) -> u32 {
    if width == 0 || height == 0 {
        return 0;
    }
    let x0 = x as i64 * 8;
    let y0 = y as i64 * 8;
    let x1 = (x + width as isize) as i64 * 8;
    let y1 = (y + height as isize) as i64 * 8;
    let r = radius.min(width / 2).min(height / 2) as i64 * 8;
    let bx = px as i64 * 8;
    let by = py as i64 * 8;
    let mut hits = 0u32;
    for sy in 0..4i64 {
        let fy = by + sy * 2 + 1;
        for sx in 0..4i64 {
            let fx = bx + sx * 2 + 1;
            if inside_round_rect8(fx, fy, x0, y0, x1, y1, r) {
                hits += 1;
            }
        }
    }
    hits * 16
}

/// Floor of the integer square root of `n`.
fn isqrt_u64(n: u64) -> u64 {
    if n < 2 {
        return n;
    }
    let mut num = n;
    let mut res = 0u64;
    let mut bit = 1u64 << 62;
    while bit > num {
        bit >>= 2;
    }
    while bit != 0 {
        if num >= res + bit {
            num -= res + bit;
            res = (res >> 1) + bit;
        } else {
            res >>= 1;
        }
        bit >>= 2;
    }
    res
}

/// Signed distance to a rounded rectangle in the same (1/16-pixel) integer
/// units as its arguments; negative inside.
#[inline]
fn sdf16(px: i64, py: i64, x0: i64, y0: i64, x1: i64, y1: i64, r: i64) -> i64 {
    let cx = x0 + (x1 - x0) / 2;
    let cy = y0 + (y1 - y0) / 2;
    let hx = (x1 - x0) / 2 - r;
    let hy = (y1 - y0) / 2 - r;
    let qx = (px - cx).abs() - hx;
    let qy = (py - cy).abs() - hy;
    let ax = qx.max(0);
    let ay = qy.max(0);
    let dist = if ax == 0 {
        ay
    } else if ay == 0 {
        ax
    } else {
        isqrt_u64((ax * ax + ay * ay) as u64) as i64
    };
    dist + qx.max(qy).min(0) - r
}

/// True when a point is inside the rounded rectangle (1/8-pixel units).
#[inline]
fn inside_round_rect8(px: i64, py: i64, x0: i64, y0: i64, x1: i64, y1: i64, r: i64) -> bool {
    if px < x0 || px >= x1 || py < y0 || py >= y1 {
        return false;
    }
    let cx = if px < x0 + r {
        x0 + r
    } else if px > x1 - r {
        x1 - r
    } else {
        px
    };
    let cy = if py < y0 + r {
        y0 + r
    } else if py > y1 - r {
        y1 - r
    } else {
        py
    };
    let dx = px - cx;
    let dy = py - cy;
    dx * dx + dy * dy <= r * r
}

/// Linear blend between two colours; `t` is 0..=255 (0 = `a`, 255 = `b`).
fn mix_color(a: Color, b: Color, t: u32) -> Color {
    let inv = 255 - t;
    let ch = |x: u8, y: u8| ((u32::from(x) * inv + u32::from(y) * t + 127) / 255) as u8;
    Color {
        r: ch(a.r, b.r),
        g: ch(a.g, b.g),
        b: ch(a.b, b.b),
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

    #[test]
    fn blend_pixel_honours_channel_order() {
        let mut pixels = vec![0u32; 4];
        let mut cfg = config_for(&mut pixels, 2, 2, 8);
        cfg.red_mask_shift = 0;
        cfg.green_mask_shift = 8;
        cfg.blue_mask_shift = 16;
        // SAFETY: buffer is large enough.
        let fb = unsafe { Framebuffer::new(cfg) }.unwrap();
        fb.put_pixel(0, 0, Color::rgb(0, 0, 0));
        fb.blend_pixel(0, 0, Color::rgb(200, 100, 50), 255);
        assert_eq!(pixels[0] & 0x00FF_FFFF, 0x0032_64C8);
        fb.blend_pixel(1, 0, Color::rgb(255, 255, 255), 128);
        assert_eq!(pixels[1] & 0x00FF_FFFF, 0x0080_8080);
    }

    #[test]
    fn glass_gradient_blends_and_clips() {
        let mut pixels = vec![0u32; 16 * 16];
        let cfg = config_for(&mut pixels, 16, 16, 64);
        // SAFETY: buffer is large enough.
        let fb = unsafe { Framebuffer::new(cfg) }.unwrap();
        fb.clear(Color::rgb(0, 0, 0));
        fb.fill_round_gradient(
            0,
            0,
            16,
            16,
            6,
            Color::rgb(100, 100, 100),
            Color::rgb(100, 100, 100),
            128,
            128,
        );
        // Corners stay untouched because of the radius.
        assert_eq!(pixels[0], 0);
        // Centre is blended to about half.
        let centre = pixels[8 * 16 + 8];
        assert!((49..=51).contains(&(centre & 0xFF)));
        // Negative coordinates and oversized rects are clipped safely.
        fb.fill_round_gradient(
            -8,
            -8,
            100,
            100,
            4,
            Color::rgb(255, 0, 0),
            Color::rgb(0, 0, 255),
            255,
            255,
        );
        assert_ne!(pixels[15 * 16 + 15], 0);
    }

    #[test]
    fn stroke_round_rect_keeps_interior() {
        let mut pixels = vec![0u32; 20 * 20];
        let cfg = config_for(&mut pixels, 20, 20, 80);
        // SAFETY: buffer is large enough.
        let fb = unsafe { Framebuffer::new(cfg) }.unwrap();
        fb.clear(Color::rgb(0, 0, 0));
        fb.stroke_round_rect(2, 2, 16, 16, 4, 2, Color::rgb(255, 255, 255), 255);
        // Top edge painted, interior untouched, outer corner clipped.
        assert_eq!(pixels[2 * 20 + 10], 0x00FF_FFFF);
        assert_eq!(pixels[10 * 20 + 10], 0);
        assert_eq!(pixels[2 * 20 + 2], 0);
        assert_eq!(pixels[4 * 20 + 3], 0x00FF_FFFF);
    }

    #[test]
    fn rounded_corners_are_antialiased_and_clipped() {
        let mut pixels = vec![0u32; 24 * 24];
        let cfg = config_for(&mut pixels, 24, 24, 96);
        // SAFETY: buffer is large enough.
        let fb = unsafe { Framebuffer::new(cfg) }.unwrap();
        fb.clear(Color::rgb(0, 0, 0));
        fb.fill_round_rect(0, 0, 24, 24, 8, Color::rgb(255, 255, 255));
        // Corner is fully clipped, centre is fully opaque.
        assert_eq!(pixels[0], 0);
        assert_eq!(pixels[12 * 24 + 12], 0x00FF_FFFF);
        // Corner arc has partial coverage pixels.
        let partial = pixels
            .iter()
            .filter(|&&p| (p & 0xFF) > 8 && (p & 0xFF) < 247)
            .count();
        assert!(
            partial > 4,
            "expected anti-aliased corner pixels, got {partial}"
        );
        // Straight edges stay crisp.
        assert_eq!(pixels[12], 0x00FF_FFFF);

        // Clip limits drawing to the given region only.
        fb.clear(Color::rgb(0, 0, 0));
        let clipped = fb.with_clip(4, 4, 4, 4);
        clipped.fill_rect(0, 0, 24, 24, Color::rgb(0, 255, 0));
        assert_eq!(pixels[4 * 24 + 4], 0x0000_FF00);
        assert_eq!(pixels[8 * 24 + 8], 0);
        assert_eq!(pixels[3 * 24 + 4], 0);
    }

    #[test]
    fn glass_rect_blends_in_native_channel_order() {
        let mut pixels = vec![0u32; 8 * 8];
        let mut cfg = config_for(&mut pixels, 8, 8, 32);
        cfg.red_mask_shift = 0;
        cfg.green_mask_shift = 8;
        cfg.blue_mask_shift = 16;
        // SAFETY: buffer is large enough.
        let fb = unsafe { Framebuffer::new(cfg) }.unwrap();
        fb.clear(Color::rgb(0, 0, 0));
        fb.fill_glass_rect(0, 0, 8, 8, 4, Color::rgb(255, 0, 0), 128);
        let centre = fb.pixel(4, 4).unwrap();
        assert_eq!(centre.r, 128);
        assert_eq!(centre.g, 0);
        // The unused top byte must stay clear.
        assert_eq!(pixels[4 * 8 + 4] & 0xFF00_0000, 0);
        // Corners are clipped.
        assert_eq!(fb.pixel(0, 0).unwrap(), Color::rgb(0, 0, 0));
    }

    #[test]
    fn circles_and_lines_are_drawn() {
        let mut pixels = vec![0u32; 32 * 32];
        let cfg = config_for(&mut pixels, 32, 32, 128);
        // SAFETY: buffer is large enough.
        let fb = unsafe { Framebuffer::new(cfg) }.unwrap();
        fb.clear(Color::rgb(0, 0, 0));
        fb.fill_circle(16.0, 16.0, 8.0, Color::rgb(255, 255, 255), 255);
        assert_eq!(fb.pixel(16, 16).unwrap(), Color::rgb(255, 255, 255));
        assert_eq!(fb.pixel(26, 16).unwrap(), Color::rgb(0, 0, 0));
        fb.clear(Color::rgb(0, 0, 0));
        fb.stroke_circle(16.0, 16.0, 10.0, 2.0, Color::rgb(0, 255, 255), 255);
        assert_eq!(fb.pixel(16, 6).unwrap(), Color::rgb(0, 255, 255));
        assert_eq!(fb.pixel(16, 16).unwrap(), Color::rgb(0, 0, 0));
        fb.clear(Color::rgb(0, 0, 0));
        fb.draw_line(4.0, 4.0, 28.0, 28.0, 2.0, Color::rgb(255, 0, 0), 255);
        assert_eq!(fb.pixel(16, 16).unwrap().r, 255);
        assert_eq!(fb.pixel(2, 28).unwrap(), Color::rgb(0, 0, 0));
    }
}
