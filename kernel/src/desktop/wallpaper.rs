//! Wallpaper generator with a real frosted-glass backdrop cache.
//!
//! At desktop start the wallpaper (deep graphite gradient with soft aurora
//! light blobs) is rendered and blurred in a quarter-resolution buffer: a
//! real separable box-blur backdrop, then both layers are bilinearly

#![allow(clippy::too_many_arguments)]
//! upsampled once into two native-format caches:
//!
//! * `WALL` — the sharp wallpaper, blitted to the screen row by row.
//! * `BLUR` — the blurred backdrop that glass panels sample per pixel.
//!
//! Everything here is integer fixed-point math: on emulated CPUs (QEMU TCG)
//! floating point is interpreted in software and is very slow, while integer
//! code runs at native speed.

use core::sync::atomic::{AtomicBool, Ordering};

use gemini_framebuffer::{Color, Framebuffer};

use crate::design::{BG_BOTTOM, BG_TOP, CYAN, VIOLET};
use crate::sync::SyncUnsafeCell;

/// Largest cached framebuffer size (the standard 1280x800 desktop fits).
pub const MAX_W: usize = 1280;
pub const MAX_H: usize = 800;
const QW: usize = MAX_W / 4;
const QH: usize = MAX_H / 4;

static WALL: SyncUnsafeCell<[u32; MAX_W * MAX_H]> = SyncUnsafeCell::new([0; MAX_W * MAX_H]);
static BLUR: SyncUnsafeCell<[u32; MAX_W * MAX_H]> = SyncUnsafeCell::new([0; MAX_W * MAX_H]);
static QSRC: SyncUnsafeCell<[u32; QW * QH]> = SyncUnsafeCell::new([0; QW * QH]);
static QTMP: SyncUnsafeCell<[u32; QW * QH]> = SyncUnsafeCell::new([0; QW * QH]);
static QBLUR: SyncUnsafeCell<[u32; QW * QH]> = SyncUnsafeCell::new([0; QW * QH]);
static DIMS: SyncUnsafeCell<(usize, usize)> = SyncUnsafeCell::new((0, 0));
static READY: AtomicBool = AtomicBool::new(false);

/// One aurora light blob, defined in normalised coordinates (vertical axis
/// 1.0, horizontal axis scaled by the aspect ratio at init time).
struct Blob {
    cx: f32,
    cy: f32,
    radius: f32,
    r: f32,
    g: f32,
    b: f32,
    strength: f32,
}

const BLOBS: [Blob; 6] = [
    // Violet aurora, upper left.
    Blob {
        cx: 0.14,
        cy: 0.20,
        radius: 0.68,
        r: 86.0,
        g: 58.0,
        b: 196.0,
        strength: 0.72,
    },
    // Cyan aurora, lower right.
    Blob {
        cx: 0.90,
        cy: 0.80,
        radius: 0.62,
        r: 26.0,
        g: 126.0,
        b: 158.0,
        strength: 0.62,
    },
    // Lime glow, top right.
    Blob {
        cx: 0.70,
        cy: 0.02,
        radius: 0.44,
        r: 74.0,
        g: 150.0,
        b: 50.0,
        strength: 0.40,
    },
    // Magenta wash, bottom center.
    Blob {
        cx: 0.42,
        cy: 1.04,
        radius: 0.56,
        r: 132.0,
        g: 52.0,
        b: 152.0,
        strength: 0.44,
    },
    // Deep blue core glow, center.
    Blob {
        cx: 0.52,
        cy: 0.44,
        radius: 0.50,
        r: 44.0,
        g: 74.0,
        b: 150.0,
        strength: 0.22,
    },
    // Warm amber hint, middle right.
    Blob {
        cx: 1.04,
        cy: 0.34,
        radius: 0.34,
        r: 150.0,
        g: 92.0,
        b: 40.0,
        strength: 0.18,
    },
];

#[inline]
fn clamp_u8(value: i64) -> u8 {
    if value <= 0 {
        0
    } else if value >= 255 {
        255
    } else {
        value as u8
    }
}

#[inline]
fn pack_rgb(color: Color) -> u32 {
    (u32::from(color.g) << 16) | (u32::from(color.r) << 8) | u32::from(color.b)
}

#[inline]
fn unpack_rgb(packed: u32) -> Color {
    Color {
        r: ((packed >> 8) & 0xFF) as u8,
        g: ((packed >> 16) & 0xFF) as u8,
        b: (packed & 0xFF) as u8,
    }
}

#[inline]
fn mix_u32(a: u32, b: u32, w: u32) -> u32 {
    (a * (256 - w) + b * w) >> 8
}

fn bilerp(
    src: &[u32],
    stride: usize,
    x0: usize,
    x1: usize,
    y0: usize,
    y1: usize,
    wx: u32,
    wy: u32,
) -> Color {
    let p00 = unpack_rgb(src[y0 * stride + x0]);
    let p10 = unpack_rgb(src[y0 * stride + x1]);
    let p01 = unpack_rgb(src[y1 * stride + x0]);
    let p11 = unpack_rgb(src[y1 * stride + x1]);
    let ch = |a: u8, b: u8, c: u8, d: u8| -> u8 {
        let top = mix_u32(u32::from(a), u32::from(b), wx);
        let bot = mix_u32(u32::from(c), u32::from(d), wx);
        (mix_u32(top, bot, wy) & 0xFF) as u8
    };
    Color {
        r: ch(p00.r, p10.r, p01.r, p11.r),
        g: ch(p00.g, p10.g, p01.g, p11.g),
        b: ch(p00.b, p10.b, p01.b, p11.b),
    }
}

/// Build the wallpaper and blurred backdrop caches for `fb`.
pub fn init(fb: &Framebuffer) {
    let w = fb.width();
    let h = fb.height();
    if w == 0 || h == 0 || w > MAX_W || h > MAX_H {
        READY.store(false, Ordering::Relaxed);
        return;
    }
    let qw = w.div_ceil(4);
    let qh = h.div_ceil(4);
    if qw > QW || qh > QH {
        READY.store(false, Ordering::Relaxed);
        return;
    }

    // Fixed-point blob table (one-time float conversion, 6 blobs).
    let aspect = w as f32 / h as f32;
    let mut bcx = [0i64; 6];
    let mut bcy = [0i64; 6];
    let mut br = [0i64; 6];
    let mut bcr = [0i64; 6];
    let mut bcg = [0i64; 6];
    let mut bcb = [0i64; 6];
    let mut bstr = [0i64; 6];
    for (index, blob) in BLOBS.iter().enumerate() {
        bcx[index] = (blob.cx * aspect * 256.0) as i64;
        bcy[index] = (blob.cy * 256.0) as i64;
        br[index] = (blob.radius * 256.0) as i64;
        bcr[index] = (blob.r * 256.0) as i64;
        bcg[index] = (blob.g * 256.0) as i64;
        bcb[index] = (blob.b * 256.0) as i64;
        bstr[index] = (blob.strength * 1024.0) as i64;
    }

    // SAFETY: single boot CPU; the desktop owns these caches during its run.
    unsafe {
        let src = &mut *QSRC.get();
        let tmp = &mut *QTMP.get();
        let blur = &mut *QBLUR.get();
        let wall = &mut *WALL.get();
        let full_blur = &mut *BLUR.get();

        // 1. Quarter-resolution source. Coordinates in height-normalised
        //    256-units: x in 0..256*w/h, y in 0..256.
        let w64 = w as i64;
        let h64 = h as i64;
        for qy in 0..qh {
            for qx in 0..qw {
                let fx = (qx * 4 + 2).min(w - 1) as i64;
                let fy = (qy * 4 + 2).min(h - 1) as i64;
                let x = fx * 256 / h64;
                let y = fy * 256 / h64;
                let nx = fx * 256 / w64;
                let ny = fy * 256 / h64;
                let t = (ny * 82 + nx * 18) / 100;
                let mut r256: i64 = 13 * 256 + (4 - 13) * t;
                let mut g256: i64 = 19 * 256 + (7 - 19) * t;
                let mut b256: i64 = 34 * 256 + (15 - 34) * t;
                for i in 0..6 {
                    let dx = x - bcx[i];
                    let dy = y - bcy[i];
                    let d2 = dx * dx + dy * dy;
                    let r2 = br[i] * br[i];
                    if d2 < r2 {
                        let f = (r2 - d2) * 1024 / r2;
                        let a = (((f * f) >> 10) * bstr[i]) >> 10;
                        r256 += bcr[i] * a / 1024;
                        g256 += bcg[i] * a / 1024;
                        b256 += bcb[i] * a / 1024;
                    }
                }
                // Fine dither breaks 8-bit gradient banding.
                let hash = (fx as u32)
                    .wrapping_mul(374_761_393)
                    .wrapping_add((fy as u32).wrapping_mul(668_265_263));
                let hash = (hash ^ (hash >> 13)).wrapping_mul(1_274_126_177);
                let dither = ((hash >> 24) % 5) as i64 - 2;
                src[qy * QW + qx] = pack_rgb(Color {
                    r: clamp_u8((r256 >> 8) + dither),
                    g: clamp_u8((g256 >> 8) + dither),
                    b: clamp_u8((b256 >> 8) + dither),
                });
            }
        }

        // 2. Real blur at quarter resolution: separable box blur, radius 2.
        for qy in 0..qh {
            for qx in 0..qw {
                let mut acc = [0u32; 3];
                for dx in -2i32..=2 {
                    let sx = (qx as i32 + dx).clamp(0, qw as i32 - 1) as usize;
                    let packed = src[qy * QW + sx];
                    acc[0] += (packed >> 16) & 0xFF;
                    acc[1] += (packed >> 8) & 0xFF;
                    acc[2] += packed & 0xFF;
                }
                tmp[qy * QW + qx] = ((acc[0] / 5) << 16) | ((acc[1] / 5) << 8) | (acc[2] / 5);
            }
        }
        for qy in 0..qh {
            for qx in 0..qw {
                let mut acc = [0u32; 3];
                for dy in -2i32..=2 {
                    let sy = (qy as i32 + dy).clamp(0, qh as i32 - 1) as usize;
                    let packed = tmp[sy * QW + qx];
                    acc[0] += (packed >> 16) & 0xFF;
                    acc[1] += (packed >> 8) & 0xFF;
                    acc[2] += packed & 0xFF;
                }
                blur[qy * QW + qx] = ((acc[0] / 5) << 16) | ((acc[1] / 5) << 8) | (acc[2] / 5);
            }
        }

        // 3. Bilinear upsample to full resolution (integer fixed point).
        for y in 0..h {
            let syf = (y as i64 * 64 - 96).max(0);
            let mut y0 = (syf >> 8) as usize;
            let mut wy = (syf & 255) as u32;
            if y0 >= qh - 1 {
                y0 = qh - 1;
                wy = 0;
            }
            let y1 = (y0 + 1).min(qh - 1);
            for x in 0..w {
                let sxf = (x as i64 * 64 - 96).max(0);
                let mut x0 = (sxf >> 8) as usize;
                let mut wx = (sxf & 255) as u32;
                if x0 >= qw - 1 {
                    x0 = qw - 1;
                    wx = 0;
                }
                let x1 = (x0 + 1).min(qw - 1);
                let color = bilerp(src, QW, x0, x1, y0, y1, wx, wy);
                wall[y * w + x] = fb.pack_color(color);
                let soft = bilerp(blur, QW, x0, x1, y0, y1, wx, wy);
                full_blur[y * w + x] = pack_rgb(soft);
            }
        }
        *DIMS.get() = (w, h);
    }
    READY.store(true, Ordering::Relaxed);
}

/// True when the caches match the framebuffer dimensions.
pub fn ready_for(fb: &Framebuffer) -> bool {
    if !READY.load(Ordering::Relaxed) {
        return false;
    }
    // SAFETY: single boot CPU; DIMS is written once during init.
    let dims = unsafe { *DIMS.get() };
    dims == (fb.width(), fb.height())
}

/// Blit the cached sharp wallpaper to the screen (or a gradient fallback).
pub fn draw(fb: &Framebuffer) {
    if ready_for(fb) {
        let w = fb.width();
        let h = fb.height();
        // SAFETY: single boot CPU; cache is ready for these dimensions.
        let wall = unsafe { &*WALL.get() };
        for y in 0..h {
            fb.blit_span(0, y, &wall[y * w..(y + 1) * w]);
        }
        return;
    }
    // Fallback for non-cached resolutions: gradient plus soft aurora glows.
    let w = fb.width();
    let h = fb.height();
    fb.fill_gradient_rect(0, 0, w, h, BG_TOP, BG_BOTTOM);
    let glows: [(isize, isize, usize, Color); 2] = [
        (w as isize - 150, -110, 330, VIOLET),
        (110, h as isize + 40, 300, CYAN),
    ];
    for (cx, cy, radius, color) in glows {
        for step in 0..4u8 {
            let r = radius.saturating_mul(usize::from(4 - step)) / 4;
            fb.fill_glass_rect(
                cx - r as isize,
                cy - r as isize,
                r * 2,
                r * 2,
                r,
                color,
                3 + step * 3,
            );
        }
    }
}

/// Run `f` with the packed blurred-backdrop cache and its dimensions, if the
/// cache is ready. Used by the glass compositor to sample rows directly.
pub fn with_blur<R>(f: impl FnOnce(&[u32], usize, usize) -> R) -> Option<R> {
    if !READY.load(Ordering::Relaxed) {
        return None;
    }
    // SAFETY: single boot CPU; the cache is written once during init.
    let (w, h) = unsafe { *DIMS.get() };
    if w == 0 || h == 0 {
        return None;
    }
    let blur = unsafe { &*BLUR.get() };
    Some(f(&blur[..w * h], w, h))
}
