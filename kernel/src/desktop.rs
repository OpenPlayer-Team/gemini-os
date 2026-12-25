//! Native framebuffer desktop shell, milestone 0.7-A.
//! This is an early keyboard-driven desktop surface, not yet a full window manager.
//! Press 2-5 to inspect app surfaces and T to switch to the interactive terminal.
use crate::{input, timer};
use gemini_framebuffer::{Color, Framebuffer};
use gemini_keyboard::KeyEvent;

const BG: Color = Color::rgb(8, 12, 22);
const PANEL: Color = Color::rgb(18, 25, 40);
const PANEL_ALT: Color = Color::rgb(24, 33, 51);
const BORDER: Color = Color::rgb(45, 59, 82);
const TEXT: Color = Color::rgb(238, 242, 250);
const MUTED: Color = Color::rgb(151, 164, 187);
const LIME: Color = Color::rgb(185, 255, 65);
const PURPLE: Color = Color::rgb(157, 125, 255);
const CYAN: Color = Color::rgb(91, 207, 220);
const AMBER: Color = Color::rgb(255, 195, 91);

#[derive(Clone, Copy, PartialEq, Eq)]
enum App {
    Home,
    Files,
    Monitor,
    Settings,
    Assistant,
}

impl App {
    fn from_key(ch: char) -> Option<Self> {
        match ch {
            '1' => Some(Self::Home),
            '2' => Some(Self::Files),
            '3' => Some(Self::Monitor),
            '4' => Some(Self::Settings),
            '5' => Some(Self::Assistant),
            _ => None,
        }
    }
}

fn text(fb: &Framebuffer, x: usize, y: usize, value: &str, color: Color, scale: usize) {
    fb.draw_text(x as isize, y as isize, value, color, scale);
}

fn card(fb: &Framebuffer, x: usize, y: usize, w: usize, h: usize) {
    fb.fill_rect(x as isize, y as isize, w, h, PANEL);
    fb.fill_rect(x as isize, y as isize, w, 1, BORDER);
    fb.fill_rect(x as isize, (y + h - 1) as isize, w, 1, BORDER);
    fb.fill_rect(x as isize, y as isize, 1, h, BORDER);
    fb.fill_rect((x + w - 1) as isize, y as isize, 1, h, BORDER);
}

fn render(fb: &Framebuffer, active: App) {
    let w = fb.width();
    let h = fb.height();
    let compact = w < 1000 || h < 650;
    let margin = if compact { 18 } else { 42 };
    let top = if compact { 48 } else { 62 };
    let dock_h = if compact { 54 } else { 68 };
    let side_w = if compact { 0 } else { 204 };
    let content_x = margin + side_w + if compact { 0 } else { 24 };
    let content_w = w.saturating_sub(content_x + margin);
    let content_h = h.saturating_sub(top + dock_h + margin + 18);

    fb.clear(BG);
    fb.fill_rect(0, 0, w, h / 3, Color::rgb(11, 19, 34));
    fb.fill_rect(0, 0, 5, h, LIME);
    fb.fill_rect(0, 0, w, 3, PURPLE);
    text(fb, margin, 18, "GEMINI-OS", TEXT, 2);
    text(fb, margin + 126, 22, "PREVIEW 0.7", LIME, 1);
    let status = "SYSTEM ONLINE  |  x86_64";
    text(
        fb,
        w.saturating_sub(status.len() * 8 + margin),
        22,
        status,
        MUTED,
        1,
    );
    fb.fill_rect(margin as isize, 42, w.saturating_sub(margin * 2), 1, BORDER);

    if side_w > 0 {
        card(fb, margin, top, side_w, content_h);
        text(fb, margin + 18, top + 20, "WORKSPACE", MUTED, 1);
        let items = [
            ("1", "Overview", App::Home),
            ("2", "File manager", App::Files),
            ("3", "System monitor", App::Monitor),
            ("4", "Settings", App::Settings),
            ("5", "AI assistant", App::Assistant),
        ];
        for (index, (key, label, app)) in items.iter().enumerate() {
            let y = top + 48 + index * 48;
            if *app == active {
                fb.fill_rect(
                    (margin + 9) as isize,
                    y as isize,
                    side_w - 18,
                    38,
                    PANEL_ALT,
                );
                fb.fill_rect((margin + 9) as isize, y as isize, 3, 38, LIME);
            }
            text(fb, margin + 23, y + 11, key, LIME, 1);
            text(
                fb,
                margin + 52,
                y + 11,
                label,
                if *app == active { TEXT } else { MUTED },
                1,
            );
        }
        let bottom = top + content_h.saturating_sub(54);
        fb.fill_rect(
            (margin + 16) as isize,
            bottom as isize,
            side_w - 32,
            1,
            BORDER,
        );
        text(fb, margin + 18, bottom + 16, "T  Open terminal", MUTED, 1);
    }

    match active {
        App::Home => {
            text(fb, content_x, top + 8, "Good day.", TEXT, 3);
            text(
                fb,
                content_x,
                top + 48,
                "Your system, your workspace.",
                MUTED,
                1,
            );
            let gap = 14;
            let tile_w = content_w.saturating_sub(gap * 2) / 3;
            let tile_y = top + 94;
            let tile_h = if compact { 112 } else { 142 };
            let tiles = [
                ("2", "FILES", "Browse local storage", CYAN),
                ("3", "SYSTEM", "Memory and uptime", PURPLE),
                ("4", "SETTINGS", "Personalize GEMINI-OS", AMBER),
            ];
            for (index, (key, title, desc, accent)) in tiles.iter().enumerate() {
                let x = content_x + index * (tile_w + gap);
                card(fb, x, tile_y, tile_w, tile_h);
                fb.fill_rect(x as isize, tile_y as isize, tile_w, 3, *accent);
                text(fb, x + 16, tile_y + 18, key, *accent, 2);
                text(fb, x + 16, tile_y + 58, title, TEXT, 1);
                text(fb, x + 16, tile_y + 82, desc, MUTED, 1);
            }
            let panel_y = tile_y + tile_h + 18;
            let panel_h = content_h.saturating_sub(panel_y - top);
            card(fb, content_x, panel_y, content_w, panel_h.max(88));
            text(fb, content_x + 18, panel_y + 18, "QUICK START", LIME, 1);
            text(
                fb,
                content_x + 18,
                panel_y + 48,
                "Press 2-5 to open a workspace.",
                TEXT,
                1,
            );
            text(
                fb,
                content_x + 18,
                panel_y + 72,
                "Press T at any time to use the interactive terminal.",
                MUTED,
                1,
            );
        }
        App::Files => {
            card(fb, content_x, top, content_w, content_h);
            text(fb, content_x + 22, top + 24, "FILE MANAGER", TEXT, 2);
            text(fb, content_x + 22, top + 66, "GemFS local volume", LIME, 1);
            text(
                fb,
                content_x + 22,
                top + 104,
                "/                 Root directory",
                TEXT,
                1,
            );
            text(
                fb,
                content_x + 22,
                top + 134,
                "/docs             Documents",
                MUTED,
                1,
            );
            text(
                fb,
                content_x + 22,
                top + 164,
                "/docs/note.txt    Sample text file",
                MUTED,
                1,
            );
            text(
                fb,
                content_x + 22,
                top + 214,
                "Use terminal commands: ls, cat, write, mkdir, rm.",
                CYAN,
                1,
            );
            text(
                fb,
                content_x + 22,
                top + 244,
                "Interactive browsing is a later desktop increment.",
                MUTED,
                1,
            );
        }
        App::Monitor => {
            card(fb, content_x, top, content_w, content_h);
            text(fb, content_x + 22, top + 24, "SYSTEM MONITOR", TEXT, 2);
            text(fb, content_x + 22, top + 72, "Kernel timer", MUTED, 1);
            text(fb, content_x + 22, top + 96, "PIT ticks:", LIME, 1);
            let mut digits = [b'0'; 20];
            let mut n = timer::ticks();
            let mut pos = digits.len();
            loop {
                pos -= 1;
                digits[pos] = b'0' + (n % 10) as u8;
                n /= 10;
                if n == 0 || pos == 0 {
                    break;
                }
            }
            let number = core::str::from_utf8(&digits[pos..]).unwrap_or("?");
            text(fb, content_x + 22, top + 126, number, TEXT, 2);
            text(
                fb,
                content_x + 22,
                top + 182,
                "Memory, disk and network: mem, disk, net, uptime.",
                MUTED,
                1,
            );
        }
        App::Settings => {
            card(fb, content_x, top, content_w, content_h);
            text(fb, content_x + 22, top + 24, "SETTINGS", TEXT, 2);
            text(fb, content_x + 22, top + 72, "Appearance", LIME, 1);
            text(
                fb,
                content_x + 22,
                top + 102,
                "Dark graphite / Lime accent / Violet highlights",
                TEXT,
                1,
            );
            text(fb, content_x + 22, top + 154, "Boot mode", LIME, 1);
            text(
                fb,
                content_x + 22,
                top + 184,
                "Choose Desktop or Terminal from the Limine boot menu.",
                TEXT,
                1,
            );
            text(fb, content_x + 22, top + 236, "Hardware", LIME, 1);
            text(
                fb,
                content_x + 22,
                top + 266,
                "Current target: x86_64 PC / QEMU. ARMv6 is separate.",
                TEXT,
                1,
            );
        }
        App::Assistant => {
            card(fb, content_x, top, content_w, content_h);
            text(fb, content_x + 22, top + 24, "AI ASSISTANT", TEXT, 2);
            text(
                fb,
                content_x + 22,
                top + 78,
                "Provider integration is not active yet.",
                AMBER,
                1,
            );
            text(fb, content_x + 22, top + 116, "Planned providers", MUTED, 1);
            text(
                fb,
                content_x + 22,
                top + 148,
                "Gemini  |  Ollama  |  Automatic",
                LIME,
                1,
            );
            text(
                fb,
                content_x + 22,
                top + 202,
                "AI requires process isolation, TLS and credential",
                TEXT,
                1,
            );
            text(
                fb,
                content_x + 22,
                top + 226,
                "storage before connecting to real services.",
                TEXT,
                1,
            );
            text(
                fb,
                content_x + 22,
                top + 286,
                "No API key is requested or stored by this preview.",
                MUTED,
                1,
            );
        }
    }

    let dock_w = if compact { w.saturating_sub(36) } else { 440 };
    let dock_x = w.saturating_sub(dock_w) / 2;
    let dock_y = h.saturating_sub(dock_h + 12);
    fb.fill_rect(dock_x as isize, dock_y as isize, dock_w, dock_h, PANEL_ALT);
    fb.fill_rect(dock_x as isize, dock_y as isize, dock_w, 1, BORDER);
    text(
        fb,
        dock_x + 14,
        dock_y + (dock_h / 2).saturating_sub(4),
        "G HOME   2 FILES   3 MONITOR   4 SETTINGS   5 AI",
        TEXT,
        1,
    );
    text(
        fb,
        margin,
        h.saturating_sub(18),
        "GEMINI-OS  |  T: TERMINAL",
        MUTED,
        1,
    );
}

pub fn run(fb: Framebuffer) {
    let mut active = App::Home;
    render(&fb, active);
    loop {
        // Interrupts wake this loop; no busy polling.
        unsafe {
            core::arch::asm!("sti; hlt", options(nomem, nostack));
        }
        while let Some(event) = input::pop() {
            match event {
                KeyEvent::Char('t') | KeyEvent::Char('T') => return,
                KeyEvent::Char(ch) => {
                    if let Some(next) = App::from_key(ch) {
                        active = next;
                        render(&fb, active);
                    }
                }
                KeyEvent::Enter => {
                    active = App::Home;
                    render(&fb, active);
                }
                _ => {}
            }
        }
    }
}
