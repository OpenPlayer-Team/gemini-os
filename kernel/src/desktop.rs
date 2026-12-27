//! Native framebuffer desktop shell, milestone 0.7 — "Liquid Glass".
//!
//! Layered desktop: cached aurora wallpaper with a real quarter-resolution
//! backdrop blur cache, frosted glass panels (tint + sheen + soft shadows),
//! overlapping application windows managed by a keyboard window manager,
//! top bar with RTC clock, dock, notifications and overlays (launcher, quick
//! settings, notification center, calendar, About dialog).
//!
//! Keys: 1-5 open apps, SPACE launcher, TAB cycle windows, W move, R resize,
//! M maximize, Z minimize, X close, Q quick settings, N notifications,
//! C calendar, F FPS overlay, I about, T return to the terminal.

mod apps;
mod glass;
mod panels;
mod state;
mod wallpaper;
mod wm;

use gemini_framebuffer::Framebuffer;

use crate::{console, input, timer};
use state::Shell;

/// Smallest screen the desktop layout is designed for (1024x600 netbooks).
const MIN_WIDTH: usize = 800;
const MIN_HEIGHT: usize = 600;

/// Validate the framebuffer handed over by the bootloader before the desktop
/// starts. Returns `Some(reason)` when the geometry cannot drive the desktop,
/// so the caller can show a controlled graphics-failure screen instead of
/// starting a broken session.
pub fn graphics_preflight(fb: &Framebuffer) -> Option<&'static str> {
    if fb.width() < MIN_WIDTH || fb.height() < MIN_HEIGHT {
        return Some("resolution_too_small");
    }
    if fb.pitch() < fb.width().saturating_mul(4) {
        return Some("pitch_too_small");
    }
    None
}

pub fn run(fb: Framebuffer) {
    let wp_start = state::rdtsc();
    wallpaper::init(&fb);
    let wp_cycles = state::rdtsc().saturating_sub(wp_start);
    let mut shell = Shell::new();
    shell.load_settings();
    shell.pointer.x = fb.width() as i32 / 2;
    shell.pointer.y = fb.height() as i32 / 2;
    let wp_ms_x10 = wp_cycles.saturating_mul(10) / shell.stats.cycles_per_ms.max(1);
    console::println_fmt(format_args!(
        "GEMINI-OS:DESKTOP_POINTER x={} y={} cursor={}x{}",
        shell.pointer.x, shell.pointer.y, 12, 18
    ));
    console::println_fmt(format_args!(
        "GEMINI-OS:DESKTOP_WALLPAPER init_ms_x10={} tsc_ok={}",
        wp_ms_x10, shell.stats.tsc_ok
    ));
    let chrome = panels::chrome(&fb);
    let anim = !shell.settings.reduced;
    shell.wm.open(state::App::Home, chrome.area, anim);
    if let Some(win) = shell.wm.window(state::App::Home) {
        let r = win.rect;
        console::println_fmt(format_args!(
            "GEMINI-OS:DESKTOP_WINDOW app=home x={} y={} w={} h={}",
            r.x, r.y, r.w, r.h
        ));
    }
    let now = timer::ticks();
    shell.update(now);
    shell.render(&fb, now);
    console::println_fmt(format_args!(
        "GEMINI-OS:DESKTOP_READY theme=liquid-glass blur=quarter-res tsc_mhz={} windows=1",
        shell.stats.cycles_per_ms / 1000
    ));

    loop {
        // Interrupts wake this loop; no busy polling.
        // SAFETY: interrupts are enabled; hlt wakes on the next IRQ.
        unsafe {
            core::arch::asm!("sti; hlt", options(nomem, nostack));
        }
        let mut exit = false;
        while let Some(event) = input::pop() {
            if shell.handle_key(&fb, event) {
                exit = true;
                break;
            }
        }
        if exit {
            break;
        }
        if shell.settings != shell.last_settings {
            shell.save_settings();
            shell.last_settings = shell.settings;
        }
        let mouse = input::mouse_take();
        shell.handle_mouse(&fb, mouse);
        if shell.settings != shell.last_settings {
            shell.save_settings();
            shell.last_settings = shell.settings;
        }
        let now = timer::ticks();
        shell.update(now);
        if shell.wants_redraw(now) {
            shell.render(&fb, now);
        }
    }

    shell.save_settings();
    let stats = &shell.stats;
    let heap_stats = crate::heap::stats();
    console::println_fmt(format_args!(
        "GEMINI-OS:DESKTOP_STATS frames={} fps={} avg_frame_ms_x10={} last_frame_ms_x10={} fps_cap={} gui_cpu_pct={} heap_used_bytes={} free_frames={}",
        stats.frames,
        stats.fps,
        stats.avg_frame_ms_x10,
        stats.last_frame_ms_x10,
        stats.fps_cap,
        stats.cpu_pct,
        heap_stats.used_bytes,
        crate::pmm::stats().free_frames
    ));
}
