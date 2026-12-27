//! Window manager: overlapping glass windows with focus, z-order, animated
//! open/close/minimize/maximize transitions and keyboard move/resize.

use core::sync::atomic::{AtomicU64, Ordering};

use gemini_framebuffer::{Color, Framebuffer, text_width};

use crate::design::*;
use crate::ui;

use super::apps;
use super::glass;
use super::state::{App, MAX_WINDOWS, Shell, rdtsc};

/// Profiling accumulators (cycles spent in window chrome / app content).
pub static TITLE_CYCLES: AtomicU64 = AtomicU64::new(0);
pub static CONTENT_CYCLES: AtomicU64 = AtomicU64::new(0);

/// Axis-aligned rectangle in screen pixels.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: usize,
    pub h: usize,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: usize, h: usize) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> i32 {
        self.x + self.w as i32
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h as i32
    }
    pub fn lerp(a: Rect, b: Rect, t: u8) -> Rect {
        Rect {
            x: lerp_i32(a.x, b.x, t),
            y: lerp_i32(a.y, b.y, t),
            w: lerp_i32(a.w as i32, b.w as i32, t).max(1) as usize,
            h: lerp_i32(a.h as i32, b.h as i32, t).max(1) as usize,
        }
    }
    pub fn inset(&self, by: i32) -> Rect {
        let w = (self.w as i32 - by * 2).max(1) as usize;
        let h = (self.h as i32 - by * 2).max(1) as usize;
        Rect::new(self.x + by, self.y + by, w, h)
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
}

/// What lies under a screen point in the managed windows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WinHit {
    None,
    Content(App),
    Title(App),
    Minimize(App),
    Maximize(App),
    Close(App),
    Resize(App),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WinState {
    Normal,
    Maximized,
    Minimized,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Trans {
    None,
    Opening,
    Closing,
    Minimizing,
    Restoring,
    Maximizing,
    Unmaximizing,
}

/// One managed window.
#[derive(Clone, Copy)]
pub struct Window {
    pub app: App,
    /// Target geometry (the normal rectangle, or the maximized rectangle).
    pub rect: Rect,
    /// Normal geometry saved while maximized.
    pub restore: Rect,
    pub state: WinState,
    pub z: u32,
    pub trans: Trans,
    pub progress: u8,
    pub anim_from: Rect,
    pub anim_to: Rect,
}

/// Geometry and opacity of a window for the current frame.
#[derive(Clone, Copy)]
pub struct Visual {
    pub rect: Rect,
    pub alpha: u8,
}

/// Cached glass panel pixels for a window whose geometry and focus have not
/// changed since the last frame. Avoids recomposing the expensive frosted
/// glass backdrop blend every frame.
#[derive(Clone)]
pub struct GlassCache {
    pub rect: Rect,
    pub focused: bool,
    pub reduced: bool,
    pub opacity: u8,
    pub tint: Color,
    pub pixels: alloc::vec::Vec<u32>,
}

fn scale_rect(rect: Rect, permille: i32, dy: i32) -> Rect {
    let w = (rect.w as i32 * permille / 1000).max(1) as usize;
    let h = (rect.h as i32 * permille / 1000).max(1) as usize;
    let x = rect.x + (rect.w as i32 - w as i32) / 2;
    let y = rect.y + (rect.h as i32 - h as i32) / 2 + dy;
    Rect { x, y, w, h }
}

impl Window {
    /// Visual state for the current animation progress. `None` means the
    /// window is minimized and hidden.
    pub fn visual(&self) -> Option<Visual> {
        match self.trans {
            Trans::Opening => {
                let e = ease_out(self.progress);
                let rect = scale_rect(
                    self.rect,
                    944 + 56 * i32::from(e) / 255,
                    (255 - i32::from(e)) * 16 / 255,
                );
                Some(Visual { rect, alpha: e })
            }
            Trans::Closing => {
                let e = ease_in_out(self.progress);
                let rect = scale_rect(self.rect, 1000 - 52 * i32::from(e) / 255, 6);
                Some(Visual {
                    rect,
                    alpha: 255u8.saturating_sub(e),
                })
            }
            Trans::Minimizing => {
                let e = ease_in_out(self.progress);
                let rect = scale_rect(
                    self.rect,
                    1000 - 112 * i32::from(e) / 255,
                    34 * i32::from(e) / 255,
                );
                Some(Visual {
                    rect,
                    alpha: lerp_u8(255, 36, e),
                })
            }
            Trans::Restoring => {
                let e = ease_out(self.progress);
                let rect = scale_rect(self.rect, 900 + 100 * i32::from(e) / 255, 0);
                Some(Visual {
                    rect,
                    alpha: lerp_u8(50, 255, e),
                })
            }
            Trans::Maximizing | Trans::Unmaximizing => {
                let e = ease_in_out(self.progress);
                Some(Visual {
                    rect: Rect::lerp(self.anim_from, self.anim_to, e),
                    alpha: 255,
                })
            }
            Trans::None => {
                if self.state == WinState::Minimized {
                    None
                } else {
                    Some(Visual {
                        rect: self.rect,
                        alpha: 255,
                    })
                }
            }
        }
    }
}

/// Window manager state for up to five application windows.
pub struct Wm {
    slots: [Option<Window>; MAX_WINDOWS],
    z_counter: u32,
    focus: Option<App>,
    cascade: usize,
}

impl Wm {
    pub const fn new() -> Self {
        Self {
            slots: [None; MAX_WINDOWS],
            z_counter: 1,
            focus: None,
            cascade: 0,
        }
    }

    pub fn window(&self, app: App) -> Option<&Window> {
        self.slots[app.index()].as_ref()
    }

    pub fn focused_app(&self) -> Option<App> {
        self.focus
    }

    pub fn focused(&self) -> Option<&Window> {
        self.focus.and_then(|app| self.window(app))
    }

    pub fn is_open(&self, app: App) -> bool {
        self.window(app).is_some_and(|w| w.trans != Trans::Closing)
    }

    fn raise(&mut self, app: App) {
        self.z_counter = self.z_counter.wrapping_add(1);
        let z = self.z_counter;
        if let Some(win) = self.slots[app.index()].as_mut() {
            win.z = z;
        }
    }

    fn topmost(&self, exclude: Option<App>) -> Option<App> {
        let mut best: Option<(u32, App)> = None;
        for app in App::ALL {
            if Some(app) == exclude {
                continue;
            }
            if let Some(w) = self.window(app) {
                if w.state == WinState::Minimized || w.trans == Trans::Closing {
                    continue;
                }
                if best.is_none_or(|(bz, _)| w.z > bz) {
                    best = Some((w.z, app));
                }
            }
        }
        best.map(|(_, app)| app)
    }

    /// Open (or restore/focus) an application window. Returns `true` when a
    /// new window was created.
    pub fn open(&mut self, app: App, area: Rect, anim: bool) -> bool {
        let idx = app.index();
        if let Some(existing) = self.slots[idx].as_mut() {
            match existing.trans {
                Trans::Closing => {
                    existing.trans = if anim { Trans::Opening } else { Trans::None };
                    existing.progress = 0;
                    existing.state = WinState::Normal;
                }
                Trans::Minimizing => {
                    existing.state = WinState::Normal;
                    existing.trans = if anim { Trans::Restoring } else { Trans::None };
                    existing.progress = 0;
                }
                _ => {
                    if existing.state == WinState::Minimized {
                        existing.state = WinState::Normal;
                        if anim {
                            existing.trans = Trans::Restoring;
                            existing.progress = 0;
                        }
                    }
                }
            }
            self.focus = Some(app);
            self.raise(app);
            return false;
        }

        let max_w = area.w.saturating_sub(16).max(320);
        let w = max_w.min(920);
        let max_h = area.h.saturating_sub(22).max(280);
        let h = max_h.min(540);
        let offset = (self.cascade % 5) as i32 * 14;
        let mut x = area.x + (area.w as i32 - w as i32) / 2 - 24 + offset;
        let mut y = area.y + 14 + offset;
        let min_x = area.x + 6;
        let max_x = area.right() - w as i32 - 6;
        if max_x >= min_x {
            x = x.clamp(min_x, max_x);
        } else {
            x = area.x;
        }
        let min_y = area.y + 4;
        let max_y = area.bottom() - h as i32 - 6;
        if max_y >= min_y {
            y = y.clamp(min_y, max_y);
        } else {
            y = area.y;
        }
        self.cascade = self.cascade.wrapping_add(1);
        let rect = Rect::new(x, y, w, h);
        self.slots[idx] = Some(Window {
            app,
            rect,
            restore: rect,
            state: WinState::Normal,
            z: 0,
            trans: if anim { Trans::Opening } else { Trans::None },
            progress: 0,
            anim_from: rect,
            anim_to: rect,
        });
        self.z_counter = self.z_counter.wrapping_add(1);
        if let Some(win) = self.slots[idx].as_mut() {
            win.z = self.z_counter;
        }
        self.focus = Some(app);
        true
    }

    /// Focus and raise an open window (used by the dock and launcher).
    pub fn focus(&mut self, app: App) {
        let Some(win) = self.window(app) else { return };
        if win.trans == Trans::Closing {
            return;
        }
        self.focus = Some(app);
        if let Some(win) = self.slots[app.index()].as_mut() {
            if win.state == WinState::Minimized {
                win.state = WinState::Normal;
                win.trans = Trans::Restoring;
                win.progress = 0;
            }
        }
        self.raise(app);
    }

    /// Cycle focus through visible windows in z-order.
    pub fn cycle(&mut self, dir: i32) {
        let mut order: [Option<(u32, App)>; MAX_WINDOWS] = [None; MAX_WINDOWS];
        let mut count = 0usize;
        for app in App::ALL {
            if let Some(w) = self.window(app) {
                if w.state == WinState::Minimized || w.trans == Trans::Closing {
                    continue;
                }
                let mut pos = count;
                while pos > 0 && order[pos - 1].is_some_and(|(z, _)| z > w.z) {
                    order[pos] = order[pos - 1];
                    pos -= 1;
                }
                order[pos] = Some((w.z, app));
                count += 1;
            }
        }
        if count == 0 {
            return;
        }
        let current = self
            .focus
            .and_then(|f| (0..count).find(|&i| order[i].map(|(_, a)| a) == Some(f)));
        let next = match current {
            Some(i) => {
                let step = if dir >= 0 { 1 } else { -1 };
                ((i as i32 + step + count as i32) % count as i32) as usize
            }
            None => count - 1,
        };
        if let Some((_, app)) = order[next] {
            self.focus = Some(app);
            self.raise(app);
        }
    }

    pub fn close_focused(&mut self, anim: bool) {
        let Some(app) = self.focus else { return };
        let Some(win) = self.window(app) else { return };
        if win.trans == Trans::Closing {
            return;
        }
        let next = self.topmost(Some(app));
        self.focus = next;
        if anim {
            if let Some(win) = self.slots[app.index()].as_mut() {
                win.trans = Trans::Closing;
                win.progress = 0;
            }
        } else {
            self.slots[app.index()] = None;
        }
    }

    pub fn minimize_focused(&mut self, anim: bool) {
        let Some(app) = self.focus else { return };
        let Some(win) = self.window(app) else { return };
        if win.state == WinState::Minimized || win.trans == Trans::Closing {
            return;
        }
        let next = self.topmost(Some(app));
        self.focus = next;
        if let Some(win) = self.slots[app.index()].as_mut() {
            if anim {
                win.trans = Trans::Minimizing;
                win.progress = 0;
            } else {
                win.state = WinState::Minimized;
                win.trans = Trans::None;
            }
        }
    }

    pub fn toggle_maximize(&mut self, area: Rect, anim: bool) {
        let Some(app) = self.focus else { return };
        let Some(win) = self.slots[app.index()].as_mut() else {
            return;
        };
        if win.trans == Trans::Closing || win.trans == Trans::Minimizing {
            return;
        }
        match win.state {
            WinState::Normal => {
                if matches!(win.trans, Trans::Maximizing | Trans::Unmaximizing) {
                    return;
                }
                let max_rect = area.inset(2);
                win.restore = win.rect;
                win.anim_from = win.rect;
                win.anim_to = max_rect;
                win.rect = max_rect;
                win.state = WinState::Maximized;
                if anim {
                    win.trans = Trans::Maximizing;
                    win.progress = 0;
                } else {
                    win.trans = Trans::None;
                }
            }
            WinState::Maximized => {
                let restore = win.restore;
                let from = win.rect;
                win.anim_from = from;
                win.anim_to = restore;
                win.rect = restore;
                win.state = WinState::Normal;
                if anim {
                    win.trans = Trans::Unmaximizing;
                    win.progress = 0;
                } else {
                    win.trans = Trans::None;
                }
            }
            WinState::Minimized => {}
        }
    }

    /// Move the focused normal window by `(dx, dy)` pixels, clamped to `area`.
    pub fn move_focused(&mut self, dx: i32, dy: i32, area: Rect) {
        if let Some(app) = self.focus {
            self.move_app(app, dx, dy, area);
        }
    }

    /// Resize the focused normal window by `(dw, dh)` pixels, clamped to `area`.
    pub fn resize_focused(&mut self, dw: i32, dh: i32, area: Rect) {
        if let Some(app) = self.focus {
            self.resize_app(app, dw, dh, area);
        }
    }

    pub fn normalize_focused(&mut self, area: Rect) {
        let Some(app) = self.focus else { return };
        let Some(win) = self.slots[app.index()].as_mut() else {
            return;
        };
        if win.state == WinState::Maximized {
            return;
        }
        let w = win.rect.w.min(area.w).max(640.min(area.w));
        let h = win.rect.h.min(area.h).max(420.min(area.h));
        win.rect.w = w;
        win.rect.h = h;
        win.rect.x = win
            .rect
            .x
            .clamp(area.x, (area.right() - w as i32).max(area.x));
        win.rect.y = win
            .rect
            .y
            .clamp(area.y, (area.bottom() - h as i32).max(area.y));
    }

    /// Advance all transitions by `delta_ticks`. Returns true while any
    /// transition is still running.
    pub fn update(&mut self, delta_ticks: u64) -> bool {
        let mut active = false;
        for index in 0..self.slots.len() {
            let mut remove = false;
            if let Some(win) = self.slots[index].as_mut() {
                if win.trans != Trans::None {
                    let duration: u64 = match win.trans {
                        Trans::Opening => 22,
                        Trans::Closing => 15,
                        Trans::Minimizing => 18,
                        Trans::Restoring => 18,
                        Trans::Maximizing | Trans::Unmaximizing => 22,
                        Trans::None => 1,
                    };
                    let step = ((delta_ticks * 255) / duration).clamp(1, 255) as u8;
                    win.progress = win.progress.saturating_add(step);
                    if win.progress == 255 {
                        match win.trans {
                            Trans::Closing => remove = true,
                            Trans::Minimizing => {
                                win.state = WinState::Minimized;
                                win.trans = Trans::None;
                            }
                            Trans::Restoring => {
                                win.state = WinState::Normal;
                                win.trans = Trans::None;
                            }
                            Trans::Maximizing => {
                                win.rect = win.anim_to;
                                win.state = WinState::Maximized;
                                win.trans = Trans::None;
                            }
                            Trans::Unmaximizing => {
                                win.rect = win.anim_to;
                                win.state = WinState::Normal;
                                win.trans = Trans::None;
                            }
                            Trans::Opening | Trans::None => {
                                win.trans = Trans::None;
                            }
                        }
                    } else {
                        active = true;
                    }
                }
            }
            if remove {
                self.slots[index] = None;
            }
        }
        // Keep focus on a visible window.
        let focus_valid = self.focus.is_some_and(|app| {
            self.window(app).is_some_and(|w| {
                w.trans != Trans::Closing
                    && !(w.state == WinState::Minimized && w.trans == Trans::None)
            })
        });
        if !focus_valid {
            self.focus = self.topmost(None);
        }
        active
    }

    /// Topmost window region under a screen point. Window controls are hit
    /// before the title bar; normal windows have a resize grip in the
    /// bottom-right corner.
    pub fn hit(&self, x: i32, y: i32) -> WinHit {
        let mut best: Option<(u32, App)> = None;
        for app in App::ALL {
            let Some(w) = self.window(app) else { continue };
            if w.state == WinState::Minimized || w.trans == Trans::Closing {
                continue;
            }
            if w.trans != Trans::None {
                continue;
            }
            let Some(visual) = w.visual() else { continue };
            if !visual.rect.contains(x, y) {
                continue;
            }
            if best.is_none_or(|(bz, _)| w.z > bz) {
                best = Some((w.z, app));
            }
        }
        let Some((_, app)) = best else {
            return WinHit::None;
        };
        let Some(win) = self.window(app) else {
            return WinHit::None;
        };
        let r = win.rect;
        // Title-bar controls, same layout as `ui::window_controls`.
        let right = r.right() - 14;
        let cy = r.y + 21;
        if (y - cy).abs() <= 9 {
            for (index, hit) in [
                WinHit::Minimize(app),
                WinHit::Maximize(app),
                WinHit::Close(app),
            ]
            .into_iter()
            .enumerate()
            {
                let cx = right - 14 - (2 - index as i32) * 22;
                if (x - cx).abs() <= 10 {
                    return hit;
                }
            }
        }
        if win.state == WinState::Normal {
            if x >= r.right() - 22 && y >= r.bottom() - 22 {
                return WinHit::Resize(app);
            }
            if y < r.y + WINDOW_TITLEBAR_H as i32 {
                return WinHit::Title(app);
            }
        }
        WinHit::Content(app)
    }

    /// Content rectangle of a window (same area apps draw into).
    pub fn content_rect(r: Rect) -> Rect {
        Rect::new(
            r.x + 18,
            r.y + WINDOW_TITLEBAR_H as i32 + 8,
            r.w.saturating_sub(36),
            r.h.saturating_sub(WINDOW_TITLEBAR_H + 20),
        )
    }

    /// Move a normal window by `(dx, dy)` pixels, clamped to `area`.
    pub fn move_app(&mut self, app: App, dx: i32, dy: i32, area: Rect) {
        let Some(win) = self.slots[app.index()].as_mut() else {
            return;
        };
        if win.state != WinState::Normal || win.trans != Trans::None {
            return;
        }
        let min_x = area.x;
        let max_x = (area.right() - win.rect.w as i32).max(min_x);
        let min_y = area.y;
        let max_y = (area.bottom() - win.rect.h as i32).max(min_y);
        win.rect.x = (win.rect.x + dx).clamp(min_x, max_x);
        win.rect.y = (win.rect.y + dy).clamp(min_y, max_y);
    }

    /// Resize a normal window by `(dw, dh)` pixels, clamped to `area`.
    pub fn resize_app(&mut self, app: App, dw: i32, dh: i32, area: Rect) {
        let Some(win) = self.slots[app.index()].as_mut() else {
            return;
        };
        if win.state != WinState::Normal || win.trans != Trans::None {
            return;
        }
        let min_w = 640i32.min(area.w as i32);
        let min_h = 420i32.min(area.h as i32);
        let max_w = (area.right() - win.rect.x).max(min_w);
        let max_h = (area.bottom() - win.rect.y).max(min_h);
        let w = (win.rect.w as i32 + dw).clamp(min_w, max_w.min(area.w as i32).max(min_w));
        let h = (win.rect.h as i32 + dh).clamp(min_h, max_h.min(area.h as i32).max(min_h));
        win.rect.w = w as usize;
        win.rect.h = h as usize;
    }

    /// Move a normal window so its top-left corner is `start + (dx, dy)`.
    pub fn drag_move(&mut self, app: App, start: Rect, dx: i32, dy: i32, area: Rect) {
        let Some(win) = self.slots[app.index()].as_mut() else {
            return;
        };
        if win.state != WinState::Normal || win.trans != Trans::None {
            return;
        }
        let min_x = area.x;
        let max_x = (area.right() - start.w as i32).max(min_x);
        let min_y = area.y;
        let max_y = (area.bottom() - start.h as i32).max(min_y);
        win.rect = Rect::new(
            (start.x + dx).clamp(min_x, max_x),
            (start.y + dy).clamp(min_y, max_y),
            start.w,
            start.h,
        );
    }

    /// Resize a normal window from the geometry `start` plus `(dx, dy)`.
    pub fn drag_resize(&mut self, app: App, start: Rect, dx: i32, dy: i32, area: Rect) {
        let Some(win) = self.slots[app.index()].as_mut() else {
            return;
        };
        if win.state != WinState::Normal || win.trans != Trans::None {
            return;
        }
        let min_w = 640i32.min(area.w as i32);
        let min_h = 420i32.min(area.h as i32);
        let max_w = (area.right() - start.x)
            .max(min_w)
            .min(area.w as i32)
            .max(min_w);
        let max_h = (area.bottom() - start.y)
            .max(min_h)
            .min(area.h as i32)
            .max(min_h);
        let w = (start.w as i32 + dx).clamp(min_w, max_w);
        let h = (start.h as i32 + dy).clamp(min_h, max_h);
        win.rect = Rect::new(start.x, start.y, w as usize, h as usize);
    }
}

/// Draw one window frame and its application content.
pub fn draw_window(
    shell: &mut Shell,
    fb: &Framebuffer,
    win: &Window,
    visual: &Visual,
    focused: bool,
) {
    if visual.alpha < 6 {
        return;
    }
    let r = visual.rect;
    if r.w < 80 || r.h < 60 {
        return;
    }
    let reduced = shell.settings.reduced;
    let accent = win.app.accent();
    let x = r.x as isize;
    let y = r.y as isize;
    let opacity = shell.glass_opacity();
    let tint = if focused {
        GLASS_TINT
    } else {
        darken(GLASS_TINT, 30)
    };
    let panel_opacity = mul_alpha(opacity, visual.alpha);
    let shadow = alpha_scaled(120, visual.alpha);
    if !reduced && shadow > 0 {
        fb.soft_shadow(x, y, r.w, r.h, WINDOW_RADIUS, 20.0, 9.0, shadow);
    }
    // Cache the frosted glass panel: when a window's geometry, focus, reduced
    // mode and opacity are unchanged since the last frame, reuse the cached
    // pixels instead of recomposing the expensive backdrop blend.
    // Only cache stable, fully-opaque windows (no animation) to avoid storing
    // a large buffer per animation frame.
    let cache_idx = win.app.index();
    let can_cache = win.trans == Trans::None && visual.alpha == 255;
    let cache_valid = can_cache
        && shell.glass_cache[cache_idx].as_ref().is_some_and(|c| {
            c.rect == r
                && c.focused == focused
                && c.reduced == reduced
                && c.opacity == panel_opacity
                && c.tint == tint
                && c.pixels.len() == r.w.saturating_mul(r.h)
        });
    if cache_valid {
        if let Some(cache) = shell.glass_cache[cache_idx].as_ref() {
            let fb_pitch = fb.pitch();
            let base = fb.base_ptr();
            for py in 0..r.h {
                let sy = r.y as usize + py;
                if sy >= fb.height() {
                    continue;
                }
                for px in 0..r.w {
                    let sx = r.x as usize + px;
                    if sx >= fb.width() {
                        continue;
                    }
                    let off = sy * fb_pitch + sx * 4;
                    let val = cache.pixels[py * r.w + px];
                    unsafe {
                        base.wrapping_add(off).cast::<u32>().write_volatile(val);
                    }
                }
            }
        }
    } else {
        glass::panel(
            fb,
            x,
            y,
            r.w,
            r.h,
            WINDOW_RADIUS,
            tint,
            panel_opacity,
            reduced,
        );
        if can_cache {
            let mut pixels = alloc::vec![0u32; r.w.saturating_mul(r.h)];
            for py in 0..r.h {
                let sy = r.y as usize + py;
                if sy >= fb.height() {
                    continue;
                }
                for px in 0..r.w {
                    let sx = r.x as usize + px;
                    if sx < fb.width() {
                        pixels[py * r.w + px] = fb.read_pixel(sx, sy);
                    }
                }
            }
            shell.glass_cache[cache_idx] = Some(GlassCache {
                rect: r,
                focused,
                reduced,
                opacity: panel_opacity,
                tint,
                pixels,
            });
        } else {
            // Animation frame: drop any stale cache for this slot.
            shell.glass_cache[cache_idx] = None;
        }
    }
    if focused && !reduced {
        glass::accent_edge(fb, x, y, r.w, r.h, WINDOW_RADIUS, accent);
    }
    // Resize grip on normal windows: diagonal strokes in the bottom-right corner.
    if win.state == WinState::Normal && win.trans == Trans::None {
        let gx = (r.right() - 7) as f32;
        let gy = (r.bottom() - 7) as f32;
        let color = if focused { accent } else { MUTED };
        fb.draw_line(gx - 9.0, gy + 2.0, gx + 2.0, gy - 9.0, 1.3, color, 130);
        fb.draw_line(gx - 4.0, gy + 2.0, gx + 2.0, gy - 4.0, 1.3, color, 170);
        fb.draw_line(gx + 2.0, gy + 2.0, gx + 2.0, gy + 2.0, 2.2, color, 200);
    }

    let title_start = rdtsc();
    let tb = WINDOW_TITLEBAR_H;
    if r.h > tb + 24 && r.w > 240 {
        ui::icon_tile(
            fb,
            x + 14,
            y + 7,
            28,
            win.app.icon(),
            if focused { accent } else { MUTED },
            if focused { 52 } else { 24 },
        );
        fb.draw_text(
            x + 52,
            y + 13,
            win.app.title(),
            if focused { TEXT } else { MUTED },
            2,
        );
        let title_w = text_width(win.app.title(), 2) as isize;
        if r.w >= 600 {
            fb.draw_text(x + 64 + title_w, y + 17, win.app.subtitle(), DIM, 1);
        }
        let (status, color) = apps::status(shell, win.app);
        let chip_w = text_width(status, 1) as isize + 18;
        if r.w >= 520 {
            ui::chip(
                fb,
                x + r.w as isize - 92 - chip_w,
                y + 12,
                status,
                if focused { color } else { DIM },
                if focused { color } else { MUTED },
                if focused { 30 } else { 16 },
            );
        }
        ui::window_controls(fb, x + r.w as isize - 14, y + 21, focused);
        fb.fill_round_rect_alpha(
            x + 14,
            y + tb as isize - 1,
            r.w.saturating_sub(28),
            1,
            0,
            Color::rgb(255, 255, 255),
            if focused { 34 } else { 20 },
        );
    }

    TITLE_CYCLES.fetch_add(rdtsc().saturating_sub(title_start), Ordering::Relaxed);
    let content = Rect::new(
        r.x + 18,
        r.y + tb as i32 + 8,
        r.w.saturating_sub(36),
        r.h.saturating_sub(tb + 20),
    );
    if content.w > 60 && content.h > 50 {
        let start = rdtsc();
        let clipped = fb.with_clip(
            (r.x + 2) as isize,
            (r.y + 2) as isize,
            r.w.saturating_sub(4),
            r.h.saturating_sub(4),
        );
        apps::draw(shell, &clipped, win.app, content, focused);
        CONTENT_CYCLES.fetch_add(rdtsc().saturating_sub(start), Ordering::Relaxed);
    }
}
