//! GEMINI-OS "Liquid Glass" design system for the 0.7 desktop.
//!
//! One place for the visual identity: graphite + aurora accents (lime, violet,
//! cyan, amber), translucent glass surfaces, hairline luminous borders, soft
//! shadows, 8 px spacing grid, radii, motion timings and small math helpers.

#![allow(clippy::too_many_arguments)]
//! Physical glass rendering (frosted backdrop, shadows, highlights) lives in
//! `desktop::glass`; reusable components and vector icons live in `ui.rs`.

use gemini_framebuffer::Color;

// ---------------------------------------------------------------------------
// Palette
// ---------------------------------------------------------------------------

/// Wallpaper gradient, top.
pub const BG_TOP: Color = Color::rgb(13, 19, 32);
/// Wallpaper gradient, bottom.
pub const BG_BOTTOM: Color = Color::rgb(4, 7, 14);

/// Glass surface gradient, top.
pub const GLASS_TOP: Color = Color::rgb(34, 45, 70);
/// Glass surface gradient, bottom.
pub const GLASS_BOTTOM: Color = Color::rgb(13, 19, 33);

/// Nested card surface gradient.
pub const CARD_TOP: Color = Color::rgb(40, 52, 80);

/// Liquid Glass tint laid over the blurred backdrop.
pub const GLASS_TINT: Color = Color::rgb(26, 34, 58);
/// Deeper tint for popovers and modal dialogs.
pub const GLASS_TINT_DEEP: Color = Color::rgb(16, 22, 40);

/// Hairline border on glass.
pub const BORDER: Color = Color::rgb(74, 90, 126);

/// Primary text.
pub const TEXT: Color = Color::rgb(242, 246, 252);
/// Secondary text.
pub const MUTED: Color = Color::rgb(156, 170, 196);
/// Captions and footers.
pub const DIM: Color = Color::rgb(104, 118, 144);

/// Aurora accent — lime.
pub const LIME: Color = Color::rgb(186, 255, 82);
/// Aurora accent — violet.
pub const VIOLET: Color = Color::rgb(162, 132, 255);
/// Aurora accent — cyan.
pub const CYAN: Color = Color::rgb(96, 214, 226);
/// Aurora accent — amber.
pub const AMBER: Color = Color::rgb(255, 196, 102);
/// Danger / inactive state.
pub const RED: Color = Color::rgb(248, 118, 118);
/// Success / ready state.
pub const GREEN: Color = Color::rgb(104, 224, 154);

/// Legacy aliases kept for the terminal console and panic screens.
pub const BG: Color = BG_TOP;
pub const PANEL: Color = CARD_TOP;

// ---------------------------------------------------------------------------
// Geometry, scale, motion
// ---------------------------------------------------------------------------

/// Corner radii.
pub const RADIUS_SM: usize = 8;
pub const RADIUS_MD: usize = 14;
pub const RADIUS: usize = RADIUS_MD;
pub const WINDOW_RADIUS: usize = 18;
pub const CARD_RADIUS: usize = 14;
pub const TILE_RADIUS: usize = 12;

/// Shell metrics.
pub const TOPBAR_H: usize = 44;
pub const DOCK_H: usize = 64;
pub const DOCK_ITEM: usize = 46;
pub const DOCK_RADIUS: usize = 22;
pub const WINDOW_TITLEBAR_H: usize = 42;

// ---------------------------------------------------------------------------
// Colour and number helpers
// ---------------------------------------------------------------------------

/// Scale an alpha value by an animation `intensity` (0..=255).
#[inline]
pub fn alpha_scaled(base: u8, intensity: u8) -> u8 {
    ((u32::from(base) * u32::from(intensity) + 127) / 255) as u8
}

/// Linear interpolation between two colours (`t` 0 = `a`, 255 = `b`).
pub fn lerp_color(a: Color, b: Color, t: u8) -> Color {
    let t = u32::from(t);
    let inv = 255 - t;
    let ch = |x: u8, y: u8| -> u8 { ((u32::from(x) * inv + u32::from(y) * t + 127) / 255) as u8 };
    Color {
        r: ch(a.r, b.r),
        g: ch(a.g, b.g),
        b: ch(a.b, b.b),
    }
}

/// Interpolate two bytes (`t` 0 = `a`, 255 = `b`).
pub const fn lerp_u8(a: u8, b: u8, t: u8) -> u8 {
    let t = t as u32;
    let inv = 255 - t;
    ((a as u32 * inv + b as u32 * t + 127) / 255) as u8
}

/// Interpolate two signed integers (`t` 0..=255).
pub fn lerp_i32(a: i32, b: i32, t: u8) -> i32 {
    a + (b - a) * i32::from(t) / 255
}

/// Multiply two 0..=255 alpha values into one.
pub const fn mul_alpha(a: u8, b: u8) -> u8 {
    ((a as u32 * b as u32 + 127) / 255) as u8
}

/// Add a white sheen to a colour (`amount` 0..=255).
pub fn lighten(c: Color, amount: u8) -> Color {
    lerp_color(c, Color::rgb(255, 255, 255), amount)
}

/// Darken a colour toward black.
pub fn darken(c: Color, amount: u8) -> Color {
    lerp_color(c, Color::rgb(0, 0, 0), amount)
}

/// Ease-out cubic, input and output 0..=255.
pub fn ease_out(t: u8) -> u8 {
    let x = u32::from(t);
    let inv = 255 - x;
    let y = 255 - (inv * inv * inv) / (255 * 255);
    y.min(255) as u8
}

/// Ease-in-out quadratic, input and output 0..=255.
pub fn ease_in_out(t: u8) -> u8 {
    let x = u32::from(t);
    if x < 128 {
        ((x * x) / 127).min(255) as u8
    } else {
        let inv = 255 - x;
        (255 - (inv * inv) / 127).clamp(0, 255) as u8
    }
}

/// Format timer ticks (100 Hz) as `HH:MM:SS`.
pub fn fmt_uptime(ticks: u64, buf: &mut [u8; 8]) -> &str {
    let secs = ticks / 100;
    let h = (secs / 3600) % 100;
    let m = (secs / 60) % 60;
    let s = secs % 60;
    buf[0] = b'0' + (h / 10) as u8;
    buf[1] = b'0' + (h % 10) as u8;
    buf[2] = b':';
    buf[3] = b'0' + (m / 10) as u8;
    buf[4] = b'0' + (m % 10) as u8;
    buf[5] = b':';
    buf[6] = b'0' + (s / 10) as u8;
    buf[7] = b'0' + (s % 10) as u8;
    core::str::from_utf8(buf).unwrap_or("??:??:??")
}

// ---------------------------------------------------------------------------
// Legacy glass helpers (terminal console, panic screen)
// ---------------------------------------------------------------------------

/// Floating glass panel drawn with blended gradients (no backdrop blur).
pub fn draw_glass_panel(
    fb: &gemini_framebuffer::Framebuffer,
    x: isize,
    y: isize,
    w: usize,
    h: usize,
    radius: usize,
    accent: Option<Color>,
    intensity: u8,
) {
    if w == 0 || h == 0 {
        return;
    }
    fb.soft_shadow(x, y, w, h, radius, 18.0, 6.0, alpha_scaled(120, intensity));
    fb.fill_round_gradient(
        x,
        y,
        w,
        h,
        radius,
        GLASS_TOP,
        GLASS_BOTTOM,
        alpha_scaled(222, intensity),
        alpha_scaled(226, intensity),
    );
    let sheen_h = (h / 4).clamp(10, 64);
    fb.fill_round_gradient(
        x + 1,
        y + 1,
        w.saturating_sub(2),
        sheen_h,
        radius.saturating_sub(1),
        Color::rgb(255, 255, 255),
        GLASS_TOP,
        alpha_scaled(13, intensity),
        alpha_scaled(0, intensity),
    );
    let border = accent.map_or(BORDER, |a| lerp_color(BORDER, a, 90));
    stroke(fb, x, y, w, h, radius, 1, border);
    let highlight = accent.unwrap_or(Color::rgb(255, 255, 255));
    let inset = radius.min(w / 2);
    if w > inset * 2 {
        fb.fill_glass_rect(
            x + inset as isize,
            y + 1,
            w - inset * 2,
            1,
            0,
            highlight,
            alpha_scaled(if accent.is_some() { 170 } else { 70 }, intensity),
        );
    }
    if let Some(color) = accent {
        if w > inset * 2 {
            fb.fill_gradient_rect(x + inset as isize, y, w - inset * 2, 2, color, GLASS_TOP);
        }
    }
}

/// Anti-aliased rounded outline at full alpha.
pub fn stroke(
    fb: &gemini_framebuffer::Framebuffer,
    x: isize,
    y: isize,
    w: usize,
    h: usize,
    radius: usize,
    thickness: usize,
    color: Color,
) {
    fb.stroke_round_rect(x, y, w, h, radius, thickness, color, 255);
}

/// Plain glass card used by the terminal console and the panic screen.
pub fn draw_card(
    fb: &gemini_framebuffer::Framebuffer,
    x: isize,
    y: isize,
    w: usize,
    h: usize,
    radius: usize,
) {
    draw_glass_panel(fb, x, y, w, h, radius, None, 255);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolation_and_easing_edges() {
        assert_eq!(lerp_u8(0, 200, 0), 0);
        assert_eq!(lerp_u8(0, 200, 255), 200);
        assert_eq!(lerp_u8(100, 100, 128), 100);
        assert_eq!(ease_out(0), 0);
        assert_eq!(ease_out(255), 255);
        assert!(ease_out(128) > 128);
        assert_eq!(ease_in_out(0), 0);
        assert_eq!(ease_in_out(255), 255);
        assert_eq!(ease_in_out(128), 128);
        assert_eq!(
            lerp_color(Color::rgb(0, 0, 0), Color::rgb(255, 255, 255), 255),
            Color::rgb(255, 255, 255)
        );
        assert_eq!(mul_alpha(255, 128), 128);
        assert_eq!(alpha_scaled(255, 128), 128);
    }
}
