//! Physical Liquid Glass rendering: frosted backdrop, tint, sheen and edges.
//!
//! In normal mode a glass panel replaces its pixels with
//! `mix(blurred_backdrop, tint, opacity)` plus a soft top sheen and a specular
//! border, which is a real backdrop-filter-style blur of the wallpaper cache.
//! In reduced-effects mode (or on uncached resolutions) the panel falls back
//! to a fast translucent gradient with no blur and no shadow.

use core::sync::atomic::{AtomicU64, Ordering};

use gemini_framebuffer::{Color, Framebuffer, round_rect_coverage256};

use crate::design::*;
use crate::ui;

use super::state::rdtsc;
use super::wallpaper;

/// Profiling accumulators (cycles spent in glass panels / shadows per frame).
pub static PANEL_CYCLES: AtomicU64 = AtomicU64::new(0);
pub static SHADOW_CYCLES: AtomicU64 = AtomicU64::new(0);

/// Dim the whole screen behind modal overlays (fast integer halving).
pub fn dim(fb: &Framebuffer) {
    fb.dim_area(0, 0, fb.width(), fb.height());
}

/// Draw a frosted glass panel body (no shadow).
#[allow(clippy::too_many_arguments)]
pub fn panel(
    fb: &Framebuffer,
    x: isize,
    y: isize,
    w: usize,
    h: usize,
    radius: usize,
    tint: Color,
    opacity: u8,
    reduced: bool,
) {
    let start = rdtsc();
    panel_inner(fb, x, y, w, h, radius, tint, opacity, reduced);
    PANEL_CYCLES.fetch_add(rdtsc().saturating_sub(start), Ordering::Relaxed);
}

#[allow(clippy::too_many_arguments)]
fn panel_inner(
    fb: &Framebuffer,
    x: isize,
    y: isize,
    w: usize,
    h: usize,
    radius: usize,
    tint: Color,
    opacity: u8,
    reduced: bool,
) {
    if w == 0 || h == 0 {
        return;
    }
    if reduced || !wallpaper::ready_for(fb) {
        let top = lighten(tint, 22);
        let bottom = darken(tint, 28);
        let alpha = if reduced { 255 } else { 228 };
        fb.fill_round_gradient(x, y, w, h, radius, top, bottom, alpha, alpha);
        ui::glass_edge(fb, x, y, w, h, radius, if reduced { 54 } else { 76 });
        return;
    }

    let op = i32::from(opacity).clamp(0, 255);
    let inv = 255 - op;
    let tint_r = i32::from(tint.r) * op;
    let tint_g = i32::from(tint.g) * op;
    let tint_b = i32::from(tint.b) * op;
    let sheen_h = (h / 3).clamp(8, 56);
    let fb_w = fb.width() as isize;
    let fb_h = fb.height() as isize;
    let r_i = radius.min(w / 2).min(h / 2);
    let row_start = y.clamp(0, fb_h) as usize;
    let row_end = (y + h as isize).clamp(0, fb_h) as usize;
    let col_lo = (-x).max(0) as usize;
    let col_hi = (w as isize).min(fb_w - x).max(0) as usize;
    if col_lo >= col_hi || row_start >= row_end {
        return;
    }

    let draw_rows = |blur: &[u32], bw: usize, bh: usize| {
        for py in row_start..row_end {
            let row = py - y as usize;
            let sheen = if row < sheen_h {
                ((sheen_h - row) * 30 / sheen_h) as i32
            } else {
                0
            };
            let band_y = row < r_i || row + r_i >= h;
            let blur_row = py.min(bh - 1) * bw;
            for col in col_lo..col_hi {
                let px = x + col as isize;
                let in_corner = band_y && (col < r_i || col + r_i >= w);
                let coverage = if in_corner {
                    round_rect_coverage256(px, py as isize, x, y, w, h, radius)
                } else {
                    256
                };
                if coverage == 0 {
                    continue;
                }
                let p = blur[blur_row + (px as usize).min(bw - 1)];
                let br = ((p >> 8) & 0xFF) as i32;
                let bg = ((p >> 16) & 0xFF) as i32;
                let bb = (p & 0xFF) as i32;
                let r = ((br * inv + tint_r) / 255 + sheen).clamp(0, 255);
                let g = ((bg * inv + tint_g) / 255 + sheen).clamp(0, 255);
                let b = ((bb * inv + tint_b) / 255 + sheen).clamp(0, 255);
                let out = Color {
                    r: r as u8,
                    g: g as u8,
                    b: b as u8,
                };
                if coverage >= 256 {
                    fb.put_pixel(px as usize, py, out);
                } else {
                    fb.blend_pixel(px as usize, py, out, coverage as u8);
                }
            }
        }
    };
    if wallpaper::with_blur(draw_rows).is_none() {
        return;
    }
    ui::glass_edge(fb, x, y, w, h, radius, 84);
}

/// Floating glass panel with a soft drop shadow (skipped in reduced mode).
#[allow(clippy::too_many_arguments)]
pub fn floater(
    fb: &Framebuffer,
    x: isize,
    y: isize,
    w: usize,
    h: usize,
    radius: usize,
    tint: Color,
    opacity: u8,
    reduced: bool,
    shadow: u8,
) {
    if !reduced && shadow > 0 {
        let start = rdtsc();
        fb.soft_shadow(x, y, w, h, radius, 18.0, 7.0, shadow);
        SHADOW_CYCLES.fetch_add(rdtsc().saturating_sub(start), Ordering::Relaxed);
    }
    panel(fb, x, y, w, h, radius, tint, opacity, reduced);
}

/// Accent rim for the focused window: bright top specular line plus a soft
/// accent outline.
pub fn accent_edge(
    fb: &Framebuffer,
    x: isize,
    y: isize,
    w: usize,
    h: usize,
    radius: usize,
    accent: Color,
) {
    fb.stroke_round_rect(x, y, w, h, radius, 1, accent, 140);
    if w > radius * 2 + 8 {
        fb.fill_round_rect_alpha(x + radius as isize, y, w - radius * 2, 2, 1, accent, 190);
    }
}
