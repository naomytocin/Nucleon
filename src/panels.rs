//! Procedural panel, plate and display artwork.
//!
//! Everything here paints an RGBA canvas at startup (or, for the reactor map,
//! at a few hertz) and hands a Bevy image back to the scene builder.

use bevy::prelude::*;

use crate::game::{Station, ALARM_TILES};
use crate::gfx::{self, Align, Canvas, FontKind, Fonts, Rgba};
use crate::sim::state::Telemetry;

pub const CORE_W: usize = 768;
pub const CORE_H: usize = 480;

/// Station pad face plate size [m] and LED / button layout. Shared with
/// `scene.rs`, which places the physical LEDs and buttons on top of the plate.
pub const PAD_FACE_W: f32 = 1.90;
pub const PAD_FACE_D: f32 = 0.42;
pub const PAD_LED_X: f32 = 0.74;
pub const PAD_LED_Z: [f32; 4] = [-0.13, -0.043, 0.043, 0.13];
pub const PAD_BUTTON_X: f32 = -0.62;
pub const PAD_BUTTON_Z: f32 = 0.02;

/// Map a point on the pad face (pad-local x and z [m]) to texture pixels.
fn pad_px(x: f32, z: f32, w: usize, h: usize) -> (f32, f32) {
    let u = (x + PAD_FACE_W * 0.5) / PAD_FACE_W;
    let v = (z + PAD_FACE_D * 0.5) / PAD_FACE_D;
    (u * w as f32, v * h as f32)
}

fn tone_col(tone: crate::game::TileTone) -> Rgba {
    use crate::game::TileTone::*;
    match tone {
        Alarm => [236, 74, 52, 255],
        Ok => [96, 214, 120, 255],
        Status => [96, 188, 230, 255],
        Warn => [248, 190, 70, 255],
    }
}

pub fn make_annun_tex(fonts: &Fonts, label: &str, bg: Option<Rgba>, seed: u32) -> Image {
    let (w, h) = (320usize, 100usize);
    let mut c = Canvas::new(w, h, [8, 12, 12, 255]);
    let inner = match bg {
        Some(col) => col,
        None => [22, 30, 30, 255],
    };
    c.fill_rect(6, 6, (w - 12) as i32, (h - 12) as i32, inner);
    c.frame_rect(3, 3, (w - 6) as i32, (h - 6) as i32, 2, [54, 62, 58, 255]);
    c.frame_rect(6, 6, (w - 12) as i32, (h - 12) as i32, 2, if bg.is_some() { [248, 240, 214, 215] } else { [60, 72, 68, 255] });
    let px = if label.len() <= 12 { 30.0 } else { 26.0 };
    let text_col = if bg.is_some() { [18, 16, 13, 255] } else { [156, 168, 152, 255] };
    c.text(fonts, label, w as f32 * 0.5, h as f32 * 0.5 + px * 0.34, px, FontKind::MonoBold, text_col, Align::Center, 0.4);
    if bg.is_none() {
        c.fill_rect(9, 9, (w - 18) as i32, 12, [255, 250, 235, 10]);
    }
    c.age_plate(seed.wrapping_mul(13).wrapping_add(3), 0.0, 0.3);
    gfx::image_srgb(&c, false)
}

pub fn make_label_plate(
    fonts: &Fonts,
    text: &str,
    w: usize,
    h: usize,
    px: f32,
    color: Rgba,
    seed: u32,
) -> Image {
    let mut c = Canvas::new(w, h, [17, 21, 20, 255]);
    c.frame_rect(1, 1, (w - 2) as i32, (h - 2) as i32, 2, [78, 84, 74, 255]);
    let text_w = c.measure(fonts, text, px, FontKind::MonoBold, 1.0);
    let fit = if text_w > w as f32 - 24.0 { px * (w as f32 - 24.0) / text_w } else { px };
    c.text(fonts, text, w as f32 * 0.5, h as f32 * 0.5 + fit * 0.36, fit, FontKind::MonoBold, color, Align::Center, 1.0);
    c.age_plate(seed, 0.0, 0.3);
    gfx::image_srgb(&c, false)
}

pub fn make_header_plate(fonts: &Fonts) -> Image {
    let (w, h) = (1600usize, 48usize);
    let mut c = Canvas::new(w, h, [13, 17, 16, 255]);
    c.fill_rect(0, 0, w as i32, 3, [200, 116, 50, 255]);
    c.fill_rect(0, (h - 3) as i32, w as i32, 3, [200, 116, 50, 255]);
    for x in [12_i32, 26, 40] {
        c.fill_rect(x, 11, 5, (h - 22) as i32, [200, 116, 50, 255]);
    }
    c.text(fonts, "Nucleon Works  ·  Unit 4  ·  Central Control Room  ·  RBMK-1000", w as f32 * 0.5, 33.0, 28.0, FontKind::CondSemi, gfx::CREAM, Align::Center, 3.0);
    c.text(fonts, "SHIFT C", w as f32 - 28.0, 31.0, 19.0, FontKind::MonoBold, [200, 116, 50, 255], Align::Right, 1.5);
    gfx::image_srgb(&c, false)
}

pub fn make_station_plate(fonts: &Fonts, station: Station, seed: u32) -> Image {
    let (w, h) = (896usize, 44usize);
    let mut c = Canvas::new(w, h, [24, 29, 28, 255]);
    let accent: Rgba = match station {
        Station::Siur => [224, 130, 56, 255],
        Station::Coolant => [86, 172, 162, 255],
        Station::Siut => [158, 132, 198, 255],
    };
    c.fill_rect(0, 0, 62, h as i32, accent);
    let key = match station {
        Station::Siur => "F1",
        Station::Coolant => "F2",
        Station::Siut => "F3",
    };
    c.text(fonts, key, 31.0, 31.0, 26.0, FontKind::MonoBold, [18, 18, 16, 255], Align::Center, 0.5);
    let title = match station {
        Station::Siur => "SIUR  ·  REACTOR & RODS",
        Station::Coolant => "COOLANT  ·  PUMPS & FEEDWATER",
        Station::Siut => "SIUT  ·  TURBINE & GRID",
    };
    c.text(fonts, title, 80.0, 31.0, 25.0, FontKind::CondSemi, gfx::CREAM, Align::Left, 2.0);
    let panel = match station {
        Station::Siur => "PANEL 4-01",
        Station::Coolant => "PANEL 4-02",
        Station::Siut => "PANEL 4-03",
    };
    c.text(fonts, panel, w as f32 - 18.0, 28.0, 16.0, FontKind::MonoBold, [156, 148, 126, 255], Align::Right, 1.2);
    c.frame_rect(0, 0, w as i32, h as i32, 2, [66, 72, 66, 255]);
    c.age_plate(seed, 0.0, 0.35);
    gfx::image_srgb(&c, false)
}

fn pad_title(station: Station) -> (&'static str, &'static str, &'static str) {
    match station {
        Station::Siur => ("SIUR · REACTOR CONTROL", "CONTROL RODS · AR-2 REGULATOR · EMERGENCY PROTECTION", "RR · AR · USP rod drives  ·  AZ-5 scram"),
        Station::Coolant => ("COOLANT · PRIMARY CIRCUIT", "MAIN CIRCULATION · FEEDWATER · BYPASS", "MCP 1–8  ·  FW 1–4  ·  BRU-K · AUX"),
        Station::Siut => ("SIUT · TURBINE & GRID", "STOP VALVES · GOVERNORS · SYNCHRONISER", "TSV 1–2  ·  GVP 1–2  ·  TG-1 · TG-2"),
    }
}

fn pad_led_labels(station: Station) -> [&'static str; 4] {
    match station {
        Station::Siur => ["AZ-5 ACTIVE", "AR-2 AUTO", "ROD DRIVE", "SYNC OK"],
        Station::Coolant => ["MCP 1–4", "MCP 5–8", "FEEDWATER", "BRU-K"],
        Station::Siut => ["TSV 1 OPEN", "TSV 2 OPEN", "BRK 1 CLOSED", "BRK 2 CLOSED"],
    }
}

pub fn make_pad_face(fonts: &Fonts, station: Station, seed: u32) -> Image {
    let (w, h) = (1024usize, 226usize);
    let mut c = Canvas::new(w, h, [26, 31, 33, 255]);
    // Brushed anodised plate.
    for y in 0..h {
        for x in 0..w {
            let u = x as f32 / w as f32;
            let v = y as f32 / h as f32;
            let brush = gfx::fbm(u * 3.0, v * 40.0, 2, 8.0, seed.wrapping_add(5));
            let grain = gfx::hash2(x as i32, y as i32, seed);
            let k = 0.86 + brush * 0.22 + (grain - 0.5) * 0.06;
            let i = (y * w + x) * 4;
            c.px[i] = (34.0 * k).min(255.0) as u8;
            c.px[i + 1] = (40.0 * k).min(255.0) as u8;
            c.px[i + 2] = (42.0 * k).min(255.0) as u8;
        }
    }
    c.frame_rect(0, 0, w as i32, h as i32, 4, [10, 12, 13, 255]);
    c.frame_rect(4, 4, (w - 8) as i32, (h - 8) as i32, 2, [92, 102, 102, 170]);
    let accent: Rgba = match station {
        Station::Siur => [224, 130, 56, 255],
        Station::Coolant => [86, 172, 162, 255],
        Station::Siut => [158, 132, 198, 255],
    };
    c.fill_rect(6, h as i32 - 10, w as i32 - 12, 4, accent);

    // Station badge.
    let key = match station {
        Station::Siur => "F1",
        Station::Coolant => "F2",
        Station::Siut => "F3",
    };
    c.text(fonts, "STATION", 58.0, 42.0, 13.0, FontKind::MonoBold, [150, 144, 124, 255], Align::Center, 1.6);
    c.circle(58.0, 94.0, 36.0, [15, 19, 20, 255]);
    c.ring(58.0, 94.0, 35.0, 4.0, accent);
    c.text(fonts, key, 58.0, 108.0, 36.0, FontKind::CondBold, gfx::CREAM, Align::Center, 1.0);

    // OPEN button ring (the physical button sits on this spot).
    let (bx, by) = pad_px(PAD_BUTTON_X, PAD_BUTTON_Z, w, h);
    c.circle(bx, by, 25.0, [14, 17, 18, 255]);
    c.ring(bx, by, 24.0, 3.0, [206, 196, 170, 190]);
    c.ring(bx, by, 17.0, 1.5, [206, 196, 170, 90]);
    c.text(fonts, "OPEN · E", bx, by + 44.0, 14.0, FontKind::MonoBold, [214, 204, 178, 230], Align::Center, 0.8);

    // Main text block.
    let (title, sub, bullets) = pad_title(station);
    let tx = 132.0_f32;
    c.text(fonts, title, tx, 58.0, 35.0, FontKind::CondBold, gfx::CREAM, Align::Left, 1.6);
    c.text(fonts, sub, tx, 86.0, 15.0, FontKind::Mono, [170, 162, 138, 255], Align::Left, 0.8);
    c.fill_rect(tx as i32, 98, 420, 1, [96, 104, 100, 160]);
    c.text(fonts, bullets, tx, 128.0, 17.0, FontKind::MonoBold, accent, Align::Left, 0.6);
    c.text(fonts, "HOLD · TURN · TALK", tx, 164.0, 12.5, FontKind::Mono, [120, 124, 112, 255], Align::Left, 1.6);

    // Divider and LED column.
    c.fill_rect(760, 18, 2, (h - 36) as i32, [84, 94, 94, 180]);
    for (idx, z) in PAD_LED_Z.iter().enumerate() {
        let (lx, ly) = pad_px(PAD_LED_X, *z, w, h);
        c.ring(lx, ly, 15.0, 3.0, [8, 10, 11, 255]);
        c.circle(lx, ly, 12.0, [12, 15, 16, 255]);
        c.text(fonts, pad_led_labels(station)[idx], lx - 30.0, ly + 5.5, 16.0, FontKind::MonoBold, [182, 174, 150, 255], Align::Right, 0.6);
    }
    c.age_plate(seed, 0.0, 0.5);
    gfx::image_srgb(&c, false)
}

pub fn make_checklist(fonts: &Fonts, seed: u32) -> Image {
    let (w, h) = (420usize, 600usize);
    let mut c = Canvas::new(w, h, [222, 210, 176, 255]);
    c.age_plate(seed, 0.0, 0.45);
    c.fill_rect(0, 0, w as i32, 5, [44, 46, 42, 255]);
    c.text(fonts, "START-UP CHECKLIST", 24.0, 52.0, 32.0, FontKind::CondBold, gfx::INK, Align::Left, 1.2);
    c.fill_rect(24, 62, 372, 2, gfx::INK);
    c.text(fonts, "RBMK-1000 · UNIT 4 · COLD START", 24.0, 86.0, 14.0, FontKind::MonoBold, [70, 62, 48, 255], Align::Left, 0.8);
    let lines = [
        "Set clock 2x-10x, ACK alarms",
        "Reset AZ-5, AR-2 setpoint 1%",
        "Start MCP 1-4, check core flow",
        "Start FW 1-2 and BRU-K AUTO",
        "Condensate + circulating water ON",
        "Withdraw RR: 0.3 -> 0.6 -> 0.9",
        "Fuel temp > 250 C? Heat up 1-3 MPa",
        "Open TSV 1-2, GVP 1-2 to 3-4%",
        "At 3,000 rpm close BRK 1 (GVP 5+)",
        "Trim GVP 1-2 with AR-2 in AUTO",
        "Log readings every 30 plant minutes",
    ];
    for (i, line) in lines.iter().enumerate() {
        let y = 132.0 + i as f32 * 36.0;
        c.frame_rect(24, (y - 17.0) as i32, 18, 18, 2, gfx::INK);
        c.text(fonts, &format!("{:02}", i + 1), 52.0, y, 15.0, FontKind::MonoBold, [120, 48, 36, 255], Align::Left, 0.4);
        c.text(fonts, line, 78.0, y, 15.0, FontKind::Mono, gfx::INK, Align::Left, 0.0);
    }
    c.frame_rect(146, 536, 250, 44, 3, [150, 46, 34, 255]);
    c.text(fonts, "SHIFT C · SENIOR ENGINEER", 271.0, 564.0, 15.0, FontKind::MonoBold, [150, 46, 34, 255], Align::Center, 1.0);
    gfx::image_srgb(&c, false)
}

pub fn make_door_face(fonts: &Fonts, title: &str, sub: &str, seed: u32) -> Image {
    let (w, h) = (512usize, 681usize);
    let mut c = Canvas::new(w, h, [98, 106, 98, 255]);
    c.age_plate(seed, 0.55, 0.6);
    for y in [228_i32, 454] {
        c.fill_rect(0, y, w as i32, 3, [44, 48, 44, 255]);
        c.fill_rect(0, y + 3, w as i32, 1, [160, 166, 152, 120]);
        for k in 0..22 {
            let x = 14 + k * 23;
            c.circle(x as f32, y as f32 - 8.0, 3.2, [52, 56, 52, 255]);
            c.circle(x as f32 - 0.8, y as f32 - 8.8, 1.3, [176, 180, 168, 180]);
        }
    }
    for y in 30..80 {
        for x in 0..w {
            let s = ((x as i32 + y as i32) / 26) % 2 == 0;
            let col = if s { [224, 176, 42, 255] } else { [26, 26, 24, 255] };
            c.blend(x as i32, y as i32, col, 0.94);
        }
    }
    c.fill_rect(0, 26, w as i32, 4, [36, 38, 36, 255]);
    c.fill_rect(0, 80, w as i32, 4, [36, 38, 36, 255]);
    c.text(fonts, title, 256.0, 138.0, 46.0, FontKind::CondBold, [28, 32, 30, 255], Align::Center, 2.4);
    c.text(fonts, sub, 256.0, 174.0, 18.0, FontKind::MonoBold, [40, 44, 42, 255], Align::Center, 1.6);
    c.circle(256.0, 349.0, 92.0, [54, 60, 58, 255]);
    c.ring(256.0, 349.0, 92.0, 7.0, [32, 36, 34, 255]);
    c.ring(256.0, 349.0, 76.0, 2.0, [122, 128, 118, 140]);
    c.fill_rect(36, 520, 440, 3, [42, 46, 42, 255]);
    c.text(fonts, "KEEP CLEAR · SECURITY LOCKDOWN IN FORCE", 256.0, 556.0, 19.0, FontKind::MonoBold, [146, 42, 32, 255], Align::Center, 1.2);
    c.text(fonts, "DO NOT OBSTRUCT · SEALED BY PLANT SECURITY", 256.0, 590.0, 13.0, FontKind::Mono, [40, 44, 42, 255], Align::Center, 0.8);
    c.age_plate(seed.wrapping_add(7), 0.35, 0.7);
    gfx::image_srgb(&c, false)
}

pub fn make_notice_board(fonts: &Fonts, seed: u32) -> Image {
    let (w, h) = (768usize, 552usize);
    let mut c = Canvas::new(w, h, [86, 62, 40, 255]);
    for y in 0..h {
        for x in 0..w {
            let n = gfx::fbm(x as f32 / 40.0, y as f32 / 40.0, 2, 8.0, seed) * 0.6 + gfx::hash2(x as i32, y as i32, seed) * 0.4;
            let i = (y * w + x) * 4;
            c.px[i] = (84.0 + n * 34.0) as u8;
            c.px[i + 1] = (59.0 + n * 26.0) as u8;
            c.px[i + 2] = (36.0 + n * 18.0) as u8;
        }
    }
    c.frame_rect(0, 0, w as i32, h as i32, 10, [50, 34, 22, 255]);
    c.frame_rect(10, 10, (w - 20) as i32, (h - 20) as i32, 2, [128, 96, 62, 160]);

    let mut sheet = |c: &mut Canvas, x: i32, y: i32, sw: i32, sh: i32, tone: Rgba, tilt: i32| {
        c.fill_rect(x + 5, y + 6, sw, sh, [20, 14, 10, 150]);
        let mut yy = 0;
        while yy < sh {
            let off = (yy * tilt) / sh.max(1);
            c.fill_rect(x + off, y + yy, sw, 1, tone);
            yy += 1;
        }
    };

    // A: operator's card (large, left).
    let (ax, ay, aw, ah) = (34_i32, 36, 250, 330);
    sheet(&mut c, ax, ay, aw, ah, [224, 212, 180, 255], 0);
    c.fill_rect(ax, ay, aw, 8, [150, 46, 34, 255]);
    c.text(fonts, "OPERATOR'S CARD", ax as f32 + 16.0, ay as f32 + 42.0, 24.0, FontKind::CondBold, gfx::INK, Align::Left, 1.0);
    c.fill_rect(ax + 16, ay + 50, aw - 32, 1, gfx::INK);
    let card = [
        "1  Services: MCP, FW, BRU-K",
        "2  Withdraw RR in steps",
        "3  Watch period and ORM",
        "4  Heat up to 1-3 MPa",
        "5  Open TSV, roll TG-1",
        "6  GVP to 3,000 rpm",
        "7  Close BRK at 50 Hz",
        "8  Load with GVP, AR AUTO",
        "9  ORM never below 15 rods",
        "10 Log all readings, 30 min",
    ];
    for (i, line) in card.iter().enumerate() {
        c.text(fonts, line, ax as f32 + 16.0, ay as f32 + 80.0 + i as f32 * 23.0, 13.0, FontKind::Mono, gfx::INK, Align::Left, 0.0);
    }
    c.frame_rect(ax + 156, ay + 296, 82, 26, 2, [150, 46, 34, 255]);
    c.text(fonts, "SHIFT C", ax as f32 + 197.0, ay as f32 + 314.0, 12.5, FontKind::MonoBold, [150, 46, 34, 255], Align::Center, 1.0);
    c.circle(ax as f32 + aw as f32 * 0.5, ay as f32 + 11.0, 7.0, [190, 52, 40, 255]);

    // B: shift roster (top middle).
    let (bx, by, bw, bh) = (304_i32, 34, 206, 150);
    sheet(&mut c, bx, by, bw, bh, [214, 206, 180, 255], 0);
    c.text(fonts, "SHIFT ROSTER · UNIT 4", bx as f32 + 12.0, by as f32 + 26.0, 17.0, FontKind::CondBold, gfx::INK, Align::Left, 0.6);
    c.fill_rect(bx + 12, by + 32, bw - 24, 1, gfx::INK);
    let roster = [
        "A  Petrov    SR. ENGINEER",
        "B  Volkova   SIUR",
        "C  Sokolov   COOLANT",
        "D  Ivanova   SIUT",
        "E  Orlov     SIUT",
        "F  Morozov   TRAINEE",
    ];
    for (i, line) in roster.iter().enumerate() {
        c.text(fonts, line, bx as f32 + 12.0, by as f32 + 54.0 + i as f32 * 16.0, 11.5, FontKind::Mono, [44, 40, 32, 255], Align::Left, 0.2);
    }
    c.circle(bx as f32 + bw as f32 * 0.5, by as f32 + 9.0, 6.0, [60, 110, 170, 255]);

    // C: safety bulletin (bottom middle).
    let (cx, cy, cw, ch) = (312_i32, 200, 196, 162);
    sheet(&mut c, cx, cy, cw, ch, [228, 198, 128, 255], 3);
    c.fill_rect(cx, cy, cw, 6, [40, 42, 38, 255]);
    c.text(fonts, "SAFETY BULLETIN 12/86", cx as f32 + 14.0, cy as f32 + 30.0, 17.0, FontKind::CondBold, [120, 38, 28, 255], Align::Left, 0.6);
    c.text(fonts, "ORM MUST STAY AT OR ABOVE\n15 RODS. REPORT ANY STUCK\nROD BEFORE NEXT START-UP.\nAZ-5 IS NOT A NORMAL SHUTDOWN.", cx as f32 + 14.0, cy as f32 + 56.0, 12.5, FontKind::MonoBold, [40, 34, 26, 255], Align::Left, 0.3);
    c.ring(cx as f32 + cw as f32 - 40.0, cy as f32 + 130.0, 20.0, 3.0, [140, 40, 30, 200]);
    c.text(fonts, "READ", cx as f32 + cw as f32 - 40.0, cy as f32 + 135.0, 12.0, FontKind::MonoBold, [140, 40, 30, 220], Align::Center, 0.8);

    // D: trend chart (top right).
    let (dx, dy, dw, dh) = (532_i32, 36, 204, 160);
    sheet(&mut c, dx, dy, dw, dh, [206, 214, 208, 255], 0);
    c.fill_rect(dx + 12, dy + 34, dw - 24, dh - 56, [232, 238, 232, 255]);
    for k in 0..6 {
        c.fill_rect(dx + 12, dy + 34 + k * 13, dw - 24, 1, [150, 170, 160, 200]);
    }
    c.fill_rect(dx + 12, dy + 33, dw - 24, 1, [60, 64, 60, 255]);
    let pts = [(0.0_f32, 0.86_f32), (0.18, 0.80), (0.32, 0.62), (0.5, 0.48), (0.66, 0.36), (0.82, 0.26), (1.0, 0.22)];
    for k in 0..pts.len() - 1 {
        let (u0, v0) = pts[k];
        let (u1, v1) = pts[k + 1];
        let x0 = dx as f32 + 16.0 + u0 * (dw as f32 - 32.0);
        let y0 = dy as f32 + 40.0 + v0 * 92.0;
        let x1 = dx as f32 + 16.0 + u1 * (dw as f32 - 32.0);
        let y1 = dy as f32 + 40.0 + v1 * 92.0;
        c.line(x0, y0, x1, y1, 2.6, [150, 46, 34, 255]);
    }
    c.text(fonts, "POWER · START-UP 14/12", dx as f32 + 12.0, dy as f32 + 25.0, 16.0, FontKind::CondBold, gfx::INK, Align::Left, 0.6);
    c.circle(dx as f32 + dw as f32 * 0.5, dy as f32 + 9.0, 6.0, [60, 110, 170, 255]);

    // E: turbine hall lockdown notice (bottom left).
    let (ex, ey, ew, eh) = (40_i32, 386, 224, 132);
    sheet(&mut c, ex, ey, ew, eh, [210, 196, 162, 255], -2);
    c.text(fonts, "TURBINE HALL", ex as f32 + 14.0, ey as f32 + 32.0, 22.0, FontKind::CondBold, gfx::INK, Align::Left, 0.8);
    c.fill_rect(ex + 14, ey + 40, ew - 28, 1, gfx::INK);
    c.text(fonts, "ACCESS SUSPENDED\nALL BLAST DOORS SEALED\nUNTIL FURTHER NOTICE", ex as f32 + 14.0, ey as f32 + 62.0, 13.5, FontKind::MonoBold, [120, 38, 28, 255], Align::Left, 0.4);
    c.text(fonts, "PLANT SECURITY · 02:10", ex as f32 + 14.0, ey as f32 + 118.0, 11.0, FontKind::Mono, [60, 54, 44, 255], Align::Left, 0.3);
    c.circle(ex as f32 + 60.0, ey as f32 + 9.0, 6.0, [190, 52, 40, 255]);

    // F: small pinned note (bottom right).
    let (fx, fy, fw, fh) = (574_i32, 226, 166, 120);
    sheet(&mut c, fx, fy, fw, fh, [222, 214, 190, 255], 2);
    c.text(fonts, "Remember", fx as f32 + 14.0, fy as f32 + 34.0, 20.0, FontKind::CondSemi, [120, 38, 28, 255], Align::Left, 0.4);
    c.text(fonts, "The graphite tips\nare faster than\nthe boron.", fx as f32 + 14.0, fy as f32 + 60.0, 14.0, FontKind::Mono, [36, 32, 26, 255], Align::Left, 0.2);
    c.circle(fx as f32 + fw as f32 * 0.5, fy as f32 + 9.0, 6.0, [190, 52, 40, 255]);

    // G: old photograph of the hall (bottom right lower).
    let (gx, gy, gw, gh) = (570_i32, 366, 172, 138);
    sheet(&mut c, gx, gy, gw, gh, [186, 184, 172, 255], 0);
    for yy in 0..100 {
        for xx in 0..(gw - 16) {
            let u = xx as f32 / (gw - 16) as f32;
            let v = yy as f32 / 100.0;
            let shade = 0.35 + 0.4 * (1.0 - v) + 0.25 * (1.0 - (u - 0.5).abs() * 2.0);
            let col = [(112.0 * shade) as u8, (108.0 * shade) as u8, (98.0 * shade) as u8, 255];
            c.blend(gx + 8 + xx, gy + 10 + yy, col, 1.0);
        }
    }
    c.fill_rect(gx + 70, gy + 44, 22, 66, [40, 38, 34, 255]);
    c.fill_rect(gx + 96, gy + 54, 50, 40, [52, 50, 44, 255]);
    c.circle(gx as f32 + 40.0, gy as f32 + 26.0, 6.0, [60, 110, 170, 255]);
    c.circle(gx as f32 + gw as f32 * 0.5, gy as f32 + 8.0, 6.0, [190, 52, 40, 255]);

    c.age_plate(seed.wrapping_add(17), 0.0, 0.5);
    gfx::image_srgb(&c, false)
}

fn core_heat(f: f32) -> Rgba {
    let stops: [[f32; 3]; 5] = [
        [8.0, 24.0, 26.0],
        [16.0, 78.0, 72.0],
        [212.0, 150.0, 48.0],
        [244.0, 128.0, 38.0],
        [255.0, 236.0, 170.0],
    ];
    let x = f.clamp(0.0, 1.0) * (stops.len() - 1) as f32;
    let i = (x.floor() as usize).min(stops.len() - 2);
    let k = x - i as f32;
    let mut out = [0u8; 4];
    for ch in 0..3 {
        out[ch] = (stops[i][ch] + (stops[i + 1][ch] - stops[i][ch]) * k).clamp(0.0, 255.0) as u8;
    }
    out[3] = 255;
    out
}

/// Paint the big reactor core display: plan-view channel map on the left, power
/// and rod-bank readouts on the right.
pub fn paint_core_map(c: &mut Canvas, fonts: &Fonts, t: &Telemetry) {
    let w = CORE_W as i32;
    let h = CORE_H as i32;
    // Deep glass background with a soft vertical gradient.
    for band in 0..24 {
        let y0 = band * 20;
        let k = band as f32 / 23.0;
        let col = [(7.0 + 5.0 * (1.0 - k)) as u8, (15.0 + 7.0 * (1.0 - k)) as u8, (15.0 + 6.0 * (1.0 - k)) as u8, 255];
        c.fill_rect(0, y0, w, 20, col);
    }
    // Scanlines.
    let mut sy = 0;
    while sy < h {
        c.fill_rect(0, sy, w, 1, [0, 0, 0, 22]);
        sy += 3;
    }
    c.frame_rect(0, 0, w, h, 3, [46, 84, 78, 255]);
    c.frame_rect(3, 3, w - 6, h - 6, 1, [20, 40, 38, 255]);

    // Header.
    c.text(fonts, "REACTOR CORE · PLAN VIEW", 20.0, 32.0, 17.0, FontKind::MonoBold, [150, 184, 170, 255], Align::Left, 1.4);
    c.text(fonts, "RBMK-1000 · UNIT 4 · 1661 CHANNELS", w as f32 - 20.0, 32.0, 14.0, FontKind::MonoBold, [104, 134, 124, 255], Align::Right, 1.0);
    c.fill_rect(20, 42, w - 40, 1, [48, 86, 80, 255]);

    // ---- Plan-view core map ------------------------------------------------
    let cx = 236.0_f32;
    let cy = 248.0_f32;
    let r_disc = 166.0_f32;
    c.circle(cx, cy, r_disc + 8.0, [5, 10, 10, 255]);
    c.ring(cx, cy, r_disc + 6.0, 3.0, [66, 118, 108, 255]);
    c.ring(cx, cy, r_disc + 12.0, 1.0, [34, 62, 58, 255]);
    c.circle(cx, cy, r_disc, [8, 20, 20, 255]);
    // Graphite stack shading rings.
    for rr in [0.34_f32, 0.66] {
        c.ring(cx, cy, r_disc * rr, 1.0, [24, 52, 48, 255]);
    }
    c.ring(cx, cy, r_disc * 0.25, 1.0, [24, 52, 48, 255]);

    let n = t.n_rel.clamp(0.0, 1.3);
    let insert_avg = (t.rod_rr + t.rod_ar + t.rod_usp) / 3.0;
    let rod_factor = 0.72 + 0.28 * (1.0 - insert_avg.clamp(0.0, 1.0));
    let void = t.void_frac.clamp(0.0, 1.0);
    let dx = 15.5_f32;
    let dy = 13.5_f32;
    let r_lat = 148.0_f32;
    let mut row = 0i32;
    let mut yy = cy - r_lat - dy;
    while yy <= cy + r_lat + dy {
        let offset = if row % 2 == 0 { 0.0 } else { dx * 0.5 };
        let mut xx = cx - r_lat - dx + offset;
        while xx <= cx + r_lat + dx {
            let px = xx - cx;
            let py = yy - cy;
            let dist = (px * px + py * py).sqrt();
            if dist <= r_lat {
                let rn = dist / r_lat;
                let theta = py.atan2(px);
                let ripple = 1.0 + 0.045 * (theta * 6.0).sin() + 0.025 * (theta * 11.0 + 0.7).sin();
                let jitter = 0.94 + 0.10 * gfx::hash2(xx as i32 / 8, yy as i32 / 8, 77);
                let axial = 1.0 + 0.10 * void * (0.35 - py / r_lat * 0.5);
                let flux = n * (1.0 - 0.50 * rn * rn) * ripple * rod_factor * axial * jitter;
                let f = (flux / 1.04).clamp(0.0, 1.0);
                if f < 0.03 {
                    c.circle(xx, yy, 4.2, [12, 30, 30, 255]);
                } else {
                    let col = core_heat(f);
                    if f > 0.52 {
                        let a = ((f - 0.52) * 2.2).clamp(0.0, 1.0);
                        let glow = [col[0], col[1], col[2], (70.0 * a) as u8];
                        c.glow(xx, yy, 13.0, glow);
                    }
                    c.circle(xx, yy, 5.6, col);
                    let hi = [
                        (col[0] as f32 + (255.0 - col[0] as f32) * 0.35) as u8,
                        (col[1] as f32 + (255.0 - col[1] as f32) * 0.30) as u8,
                        (col[2] as f32 + (255.0 - col[2] as f32) * 0.22) as u8,
                        200,
                    ];
                    c.circle(xx - 1.4, yy - 1.4, 2.1, hi);
                }
            }
            xx += dx;
        }
        yy += dy;
        row += 1;
    }

    // Rod-bank arcs on the rim.
    let arc = |c: &mut Canvas, a_deg0: f32, a_deg1: f32, col: Rgba| {
        c.arc(cx, cy, r_disc + 6.0, 5.0, a_deg0.to_radians(), a_deg1.to_radians(), col);
    };
    arc(c, -58.0, -22.0, [232, 150, 70, 255]);  // RR
    arc(c, -16.0, 16.0, [98, 196, 186, 255]);   // AR
    arc(c, 22.0, 58.0, [232, 86, 68, 255]);     // AZ
    arc(c, 116.0, 150.0, [172, 146, 214, 255]); // USP
    c.text(fonts, "RR", cx - 6.0, cy - r_disc + 42.0, 16.0, FontKind::MonoBold, [232, 150, 70, 255], Align::Center, 1.0);
    c.text(fonts, "AZ", cx + r_disc - 40.0, cy + 6.0, 16.0, FontKind::MonoBold, [232, 86, 68, 255], Align::Center, 1.0);
    c.text(fonts, "USP", cx - r_disc + 46.0, cy + r_disc - 34.0, 15.0, FontKind::MonoBold, [172, 146, 214, 255], Align::Center, 0.8);
    // Centre marker.
    c.ring(cx, cy, 7.0, 1.5, [210, 214, 196, 150]);
    c.text(fonts, &format!("{:.0}%", n * 100.0), cx, cy + 28.0, 17.0, FontKind::MonoBold, [250, 232, 188, 235], Align::Center, 0.6);

    // Status line under the disc.
    c.text(
        fonts,
        &format!("VOID {:.0}%   ·   FLOW {:.0} kg/s   ·   XENON {:.0} pcm", void * 100.0, t.core_flow_kgs, t.rho_xenon_pcm),
        24.0,
        h as f32 - 18.0,
        15.0,
        FontKind::MonoBold,
        [140, 164, 150, 255],
        Align::Left,
        0.5,
    );

    // ---- Right readout block ----------------------------------------------
    let x0 = 448.0_f32;
    c.fill_rect(432, 20, 1, (h - 44) as i32, [44, 78, 72, 255]);
    c.text(fonts, "NEUTRON POWER", x0, 58.0, 14.0, FontKind::MonoBold, [128, 158, 146, 255], Align::Left, 1.2);
    c.text(fonts, &format!("{:.1}%", n * 100.0), x0, 116.0, 64.0, FontKind::CondBold, gfx::CREAM, Align::Left, 1.0);
    let rx = x0 + 212.0;
    c.text(fonts, "THERMAL", rx, 62.0, 12.0, FontKind::MonoBold, [120, 148, 138, 255], Align::Left, 1.0);
    c.text(fonts, &format!("{:.0} MW", t.p_thermal_mw), rx, 86.0, 21.0, FontKind::MonoBold, [236, 196, 104, 255], Align::Left, 0.4);
    c.text(fonts, "ELECTRIC", rx, 110.0, 12.0, FontKind::MonoBold, [120, 148, 138, 255], Align::Left, 1.0);
    c.text(fonts, &format!("{:.0} MW", t.p_electric_mw), rx, 134.0, 21.0, FontKind::MonoBold, [236, 196, 104, 255], Align::Left, 0.4);
    c.fill_rect(448, 158, w as i32 - 468, 1, [44, 78, 72, 255]);
    c.text(fonts, "REACTIVITY", x0, 184.0, 12.0, FontKind::MonoBold, [120, 148, 138, 255], Align::Left, 1.0);
    c.text(fonts, &format!("{:+.0} pcm", t.reactivity_pcm), x0, 208.0, 21.0, FontKind::MonoBold, [150, 214, 196, 255], Align::Left, 0.4);
    c.text(fonts, "ORM", x0 + 168.0, 184.0, 12.0, FontKind::MonoBold, [120, 148, 138, 255], Align::Left, 1.0);
    c.text(fonts, &format!("{:.0} rods", t.orm_rods), x0 + 168.0, 208.0, 21.0, FontKind::MonoBold, [236, 196, 104, 255], Align::Left, 0.4);
    c.fill_rect(448, 224, w as i32 - 468, 1, [44, 78, 72, 255]);

    // Rod-bank bars.
    let banks: [(&str, f32, Rgba); 4] = [
        ("RR", t.rod_rr, [236, 150, 70, 255]),
        ("AR", t.rod_ar, [98, 196, 186, 255]),
        ("AZ", t.rod_az, [232, 86, 68, 255]),
        ("USP", t.rod_usp, [172, 146, 214, 255]),
    ];
    for (i, (name, val, col)) in banks.iter().enumerate() {
        let bx = x0 + 4.0 + i as f32 * 72.0;
        c.text(fonts, name, bx + 32.0, 252.0, 18.0, FontKind::MonoBold, [226, 218, 192, 255], Align::Center, 1.2);
        c.frame_rect(bx as i32 + 8, 262, 48, 160, 2, [48, 86, 80, 255]);
        c.fill_rect(bx as i32 + 12, 266, 40, 152, [12, 24, 24, 255]);
        let insert = val.clamp(0.0, 1.0);
        let bh = (insert * 152.0).round() as i32;
        if bh > 0 {
            c.fill_rect(bx as i32 + 12, 266 + 152 - bh, 40, bh, *col);
            if bh > 3 {
                c.fill_rect(bx as i32 + 12, 266 + 152 - bh, 40, 3, [255, 246, 220, 160]);
            }
        }
        for k in 1..4 {
            let ty = 266 + 152 * k / 4;
            c.fill_rect(bx as i32 + 12, ty, 40, 1, [0, 0, 0, 70]);
        }
        c.text(fonts, &format!("{:.0}%", insert * 100.0), bx + 32.0, 446.0, 18.0, FontKind::MonoBold, *col, Align::Center, 0.4);
    }
    c.text(fonts, "RODS INSERTED · % OF FULL TRAVEL", w as f32 * 0.5 + 224.0, h as f32 - 16.0, 12.0, FontKind::MonoBold, [110, 138, 128, 255], Align::Center, 1.0);
}

/// Annunciator tile palette for the 20 alarm tiles, used by the scene.
pub fn tile_color(i: usize) -> Rgba {
    tone_col(crate::game::tile_tone(i))
}

/// Names of the 20 alarm tiles, re-exported for convenience.
pub fn alarm_labels() -> &'static [&'static str; 20] {
    &ALARM_TILES
}
