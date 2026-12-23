//! Procedural panel, plate and display artwork.
//!
//! Everything here paints an RGBA canvas at startup (or, for the reactor map,
//! at a few hertz) and hands a Bevy image back to the scene builder.

use bevy::prelude::*;

use crate::game::{Station, ALARM_TILES};
use crate::gfx::{self, Align, Canvas, FontKind, Fonts, Rgba};
use crate::sim::state::Telemetry;

pub const CORE_W: usize = 960;
pub const CORE_H: usize = 600;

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
        Alarm => [230, 74, 46, 255],
        Ok => [148, 190, 104, 255],
        Status => [224, 186, 102, 255],
        Warn => [242, 160, 60, 255],
    }
}

/// Warm lamp colour for an alarm tile tone, shared with the scene builder.
pub fn tone_color(tone: crate::game::TileTone) -> Rgba {
    tone_col(tone)
}

fn fit_px(c: &Canvas, fonts: &Fonts, label: &str, px: f32, max_w: f32, track: f32) -> f32 {
    let tw = c.measure(fonts, label, px, FontKind::MonoBold, track);
    if tw > max_w && tw > 0.0 { px * max_w / tw } else { px }
}

/// One annunciator tile: warm bakelite frame, cream legends, lit state in a
/// warm lamp colour (no cold glass or scanlines).
pub fn make_annun_tex(fonts: &Fonts, label: &str, bg: Option<Rgba>, seed: u32) -> Image {
    let (w, h) = (320usize, 100usize);
    let mut c = Canvas::new(w, h, [16, 13, 10, 255]);
    let inner = match bg {
        Some(col) => col,
        None => [35, 29, 22, 255],
    };
    c.fill_rect(6, 6, (w - 12) as i32, (h - 12) as i32, inner);
    c.frame_rect(2, 2, (w - 4) as i32, (h - 4) as i32, 3, [64, 52, 36, 255]);
    c.frame_rect(7, 7, (w - 14) as i32, (h - 14) as i32, 2, if bg.is_some() { [255, 246, 222, 210] } else { [74, 62, 44, 255] });
    let text_col = if bg.is_some() { [28, 19, 10, 255] } else { [178, 162, 132, 255] };
    let base = if label.len() <= 12 { 28.0 } else if label.len() <= 15 { 24.0 } else { 21.0 };
    let px = fit_px(&c, fonts, label, base, (w - 30) as f32, 0.4);
    c.text(fonts, label, w as f32 * 0.5, h as f32 * 0.5 + px * 0.34, px, FontKind::MonoBold, text_col, Align::Center, 0.4);
    if bg.is_none() {
        c.fill_rect(10, 10, (w - 20) as i32, 10, [255, 240, 214, 9]);
    }
    c.age_plate(seed.wrapping_mul(13).wrapping_add(3), 0.0, 0.35);
    gfx::image_srgb(&c, false)
}

/// Small backlit mosaic tile for the console instrument boards (aspect 1.6).
pub fn make_mosaic_tex(fonts: &Fonts, label: &str, bg: Rgba, seed: u32) -> Image {
    let (w, h) = (256usize, 160usize);
    let mut c = Canvas::new(w, h, [14, 11, 8, 255]);
    c.fill_rect(7, 7, (w - 14) as i32, (h - 14) as i32, bg);
    c.frame_rect(2, 2, (w - 4) as i32, (h - 4) as i32, 3, [62, 50, 34, 255]);
    c.frame_rect(7, 7, (w - 14) as i32, (h - 14) as i32, 2, [255, 246, 222, 200]);
    let base = if label.len() <= 7 { 30.0 } else if label.len() <= 10 { 25.0 } else { 21.0 };
    let px = fit_px(&c, fonts, label, base, (w - 26) as f32, 0.4);
    c.text(fonts, label, w as f32 * 0.5, h as f32 * 0.5 + px * 0.34, px, FontKind::MonoBold, [28, 19, 10, 255], Align::Center, 0.4);
    c.age_plate(seed.wrapping_mul(13).wrapping_add(3), 0.0, 0.35);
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
    let mut c = Canvas::new(w, h, [26, 21, 16, 255]);
    c.frame_rect(1, 1, (w - 2) as i32, (h - 2) as i32, 2, [104, 86, 58, 255]);
    let text_w = c.measure(fonts, text, px, FontKind::MonoBold, 1.0);
    let fit = if text_w > w as f32 - 24.0 { px * (w as f32 - 24.0) / text_w } else { px };
    c.text(fonts, text, w as f32 * 0.5, h as f32 * 0.5 + fit * 0.36, fit, FontKind::MonoBold, color, Align::Center, 1.0);
    c.age_plate(seed, 0.0, 0.3);
    gfx::image_srgb(&c, false)
}

pub fn make_header_plate(fonts: &Fonts) -> Image {
    let (w, h) = (1600usize, 48usize);
    let mut c = Canvas::new(w, h, [20, 16, 12, 255]);
    c.fill_rect(0, 0, w as i32, 3, [196, 116, 50, 255]);
    c.fill_rect(0, (h - 3) as i32, w as i32, 3, [196, 116, 50, 255]);
    for x in [12_i32, 26, 40] {
        c.fill_rect(x, 11, 5, (h - 22) as i32, [196, 116, 50, 255]);
    }
    c.text(fonts, "Nucleon Works  ·  Unit 4  ·  Central Control Room  ·  RBMK-1000", w as f32 * 0.5, 33.0, 28.0, FontKind::CondSemi, gfx::CREAM, Align::Center, 3.0);
    c.text(fonts, "SHIFT C", w as f32 - 28.0, 31.0, 19.0, FontKind::MonoBold, [204, 150, 84, 255], Align::Right, 1.5);
    gfx::image_srgb(&c, false)
}

pub fn make_station_plate(fonts: &Fonts, station: Station, seed: u32) -> Image {
    let (w, h) = (1024usize, 64usize);
    let mut c = Canvas::new(w, h, [30, 25, 18, 255]);
    let accent: Rgba = match station {
        Station::Siur => [224, 148, 70, 255],
        Station::Coolant => [194, 174, 104, 255],
        Station::Siut => [196, 132, 102, 255],
    };
    c.fill_rect(0, 0, 92, h as i32, accent);
    let key = match station {
        Station::Siur => "F1",
        Station::Coolant => "F2",
        Station::Siut => "F3",
    };
    c.text(fonts, key, 46.0, 46.0, 36.0, FontKind::CondBold, [22, 18, 12, 255], Align::Center, 0.5);
    let title = match station {
        Station::Siur => "SIUR  ·  REACTOR & RODS",
        Station::Coolant => "COOLANT  ·  PUMPS & FEEDWATER",
        Station::Siut => "SIUT  ·  TURBINE & GRID",
    };
    c.text(fonts, title, 116.0, 44.0, 33.0, FontKind::CondSemi, [236, 222, 190, 255], Align::Left, 2.0);
    c.frame_rect(0, 0, w as i32, h as i32, 3, [74, 62, 44, 255]);
    c.age_plate(seed, 0.0, 0.35);
    gfx::image_srgb(&c, false)
}

fn pad_title(station: Station) -> (&'static str, &'static str) {
    match station {
        Station::Siur => ("SIUR · REACTOR CONTROL", "ROD DRIVES · AR-2 REGULATOR · AZ-5 SCRAM"),
        Station::Coolant => ("COOLANT · PRIMARY CIRCUIT", "MAIN CIRCULATION · FEEDWATER · BYPASS"),
        Station::Siut => ("SIUT · TURBINE & GRID", "STOP VALVES · GOVERNORS · SYNCHRONISER"),
    }
}

fn pad_led_labels(station: Station) -> [&'static str; 4] {
    match station {
        Station::Siur => ["AZ-5 ACTIVE", "AR-2 AUTO", "ROD DRIVE", "SYNCH OK"],
        Station::Coolant => ["MCP 1–4", "MCP 5–8", "FEEDWATER", "BRU-K"],
        Station::Siut => ["TSV 1 OPEN", "TSV 2 OPEN", "BRK 1 CLOSED", "BRK 2 CLOSED"],
    }
}

/// Engraved bakelite desk plate for a station. The OPEN button marker and the
/// four LED rings sit exactly where the physical parts are placed.
pub fn make_pad_face(fonts: &Fonts, station: Station, seed: u32) -> Image {
    let (w, h) = (1024usize, 226usize);
    let mut c = Canvas::new(w, h, [34, 36, 30, 255]);
    for y in 0..h {
        for x in 0..w {
            let u = x as f32 / w as f32;
            let v = y as f32 / h as f32;
            let brush = gfx::fbm(u * 3.0, v * 44.0, 2, 8.0, seed.wrapping_add(5));
            let grain = gfx::hash2(x as i32, y as i32, seed);
            let k = 0.88 + brush * 0.20 + (grain - 0.5) * 0.05;
            let i = (y * w + x) * 4;
            c.px[i] = (36.0 * k).min(255.0) as u8;
            c.px[i + 1] = (39.0 * k).min(255.0) as u8;
            c.px[i + 2] = (31.0 * k).min(255.0) as u8;
        }
    }
    c.frame_rect(0, 0, w as i32, h as i32, 4, [14, 13, 10, 255]);
    c.frame_rect(4, 4, (w - 8) as i32, (h - 8) as i32, 2, [94, 88, 68, 190]);
    let accent: Rgba = match station {
        Station::Siur => [226, 150, 70, 255],
        Station::Coolant => [196, 178, 104, 255],
        Station::Siut => [196, 134, 104, 255],
    };
    let key = match station {
        Station::Siur => "F1",
        Station::Coolant => "F2",
        Station::Siut => "F3",
    };
    c.fill_rect(24, 20, 58, 46, [22, 19, 14, 255]);
    c.frame_rect(24, 20, 58, 46, 2, accent);
    c.text(fonts, key, 53.0, 51.0, 32.0, FontKind::CondBold, [236, 222, 190, 255], Align::Center, 0.5);

    let (title, sub) = pad_title(station);
    c.text(fonts, title, 96.0, 46.0, 31.0, FontKind::CondBold, [236, 222, 190, 255], Align::Left, 1.2);
    c.text(fonts, sub, 96.0, 74.0, 13.5, FontKind::MonoBold, accent, Align::Left, 0.4);
    c.fill_rect(24, 90, 706, 1, [92, 86, 68, 170]);

    // OPEN button ring (the physical button sits on this spot).
    let (bx, by) = pad_px(PAD_BUTTON_X, PAD_BUTTON_Z, w, h);
    c.circle(bx, by, 34.0, [18, 16, 12, 255]);
    c.ring(bx, by, 33.0, 3.0, [206, 190, 156, 220]);
    c.ring(bx, by, 25.0, 1.5, [206, 190, 156, 90]);
    c.text(fonts, "OPEN · E", bx, by + 55.0, 15.0, FontKind::MonoBold, [224, 210, 178, 235], Align::Center, 0.6);
    c.text(fonts, "UNIT 4", 28.0, 204.0, 12.5, FontKind::MonoBold, [132, 124, 100, 255], Align::Left, 1.2);

    // Divider and LED legend column.
    c.fill_rect(752, 16, 2, (h - 32) as i32, [92, 86, 68, 180]);
    for (idx, z) in PAD_LED_Z.iter().enumerate() {
        let (lx, ly) = pad_px(PAD_LED_X, *z, w, h);
        c.ring(lx, ly, 18.0, 3.0, [12, 10, 8, 255]);
        c.circle(lx, ly, 13.0, [18, 16, 12, 255]);
        c.ring(lx, ly, 17.0, 1.5, [88, 82, 64, 255]);
        let lab = pad_led_labels(station)[idx];
        let px = fit_px(&c, fonts, lab, 15.5, 128.0, 0.4);
        c.text(fonts, lab, lx - 30.0, ly + 5.5, px, FontKind::MonoBold, [214, 202, 172, 255], Align::Right, 0.4);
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
        [26.0, 20.0, 14.0],
        [96.0, 60.0, 26.0],
        [180.0, 108.0, 36.0],
        [230.0, 150.0, 52.0],
        [250.0, 224.0, 152.0],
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

/// Paint the big reactor core mimic: a mosaic channel map in warm lamp colours
/// on the left, power, reactivity and rod-bank readouts on the right.
pub fn paint_core_map(c: &mut Canvas, fonts: &Fonts, t: &Telemetry) {
    let w = CORE_W as i32;
    let h = CORE_H as i32;
    // Warm bakelite background in soft bands.
    for band in 0..30 {
        let y0 = band * 20;
        let k = band as f32 / 29.0;
        let col = [(22.0 + 5.0 * (1.0 - k)) as u8, (18.0 + 4.0 * (1.0 - k)) as u8, (13.0 + 3.0 * (1.0 - k)) as u8, 255];
        c.fill_rect(0, y0, w, 20, col);
    }
    // Enamel border.
    c.frame_rect(0, 0, w, h, 5, [82, 66, 46, 255]);
    c.frame_rect(5, 5, w - 10, h - 10, 1, [48, 38, 26, 255]);

    // Header.
    c.text(fonts, "REACTOR CORE · PLAN VIEW", 26.0, 44.0, 21.0, FontKind::MonoBold, [234, 216, 178, 255], Align::Left, 1.6);
    c.text(fonts, "RBMK-1000 · UNIT 4 · 1661 CHANNELS", w as f32 - 26.0, 42.0, 14.5, FontKind::MonoBold, [172, 152, 116, 255], Align::Right, 1.0);
    c.fill_rect(24, 58, w - 48, 1, [94, 76, 52, 255]);

    // ---- Mosaic channel map ------------------------------------------------
    let cx = 292.0_f32;
    let cy = 324.0_f32;
    let r_disc = 226.0_f32;
    c.circle(cx, cy, r_disc + 12.0, [16, 13, 10, 255]);
    c.ring(cx, cy, r_disc + 10.0, 6.0, [138, 112, 74, 255]);
    c.ring(cx, cy, r_disc + 4.0, 2.0, [84, 66, 44, 255]);
    c.circle(cx, cy, r_disc, [14, 12, 9, 255]);

    let n = t.n_rel.clamp(0.0, 1.3);
    let insert_avg = (t.rod_rr + t.rod_ar + t.rod_usp) / 3.0;
    let rod_factor = 0.72 + 0.28 * (1.0 - insert_avg.clamp(0.0, 1.0));
    let void = t.void_frac.clamp(0.0, 1.0);
    let dx = 9.35_f32;
    let dy = 8.10_f32;
    let r_lat = 206.0_f32;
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
                // Recessed lamp holder.
                c.circle(xx, yy, 4.6, [30, 24, 17, 255]);
                if f >= 0.03 {
                    let col = core_heat(f);
                    c.circle(xx, yy, 3.5, col);
                    if f > 0.30 {
                        let hi = [
                            (col[0] as f32 + (255.0 - col[0] as f32) * 0.40) as u8,
                            (col[1] as f32 + (255.0 - col[1] as f32) * 0.34) as u8,
                            (col[2] as f32 + (255.0 - col[2] as f32) * 0.24) as u8,
                            190,
                        ];
                        c.circle(xx - 1.0, yy - 1.0, 1.5, hi);
                    }
                }
            }
            xx += dx;
        }
        yy += dy;
        row += 1;
    }

    // Rod-bank arcs on the rim.
    let arc = |c: &mut Canvas, a_deg0: f32, a_deg1: f32, col: Rgba| {
        c.arc(cx, cy, r_disc + 10.0, 5.0, a_deg0.to_radians(), a_deg1.to_radians(), col);
    };
    arc(c, -58.0, -22.0, [220, 146, 60, 255]);  // RR
    arc(c, -16.0, 16.0, [228, 208, 146, 255]);  // AR
    arc(c, 22.0, 58.0, [224, 86, 56, 255]);     // AZ
    arc(c, 116.0, 150.0, [170, 132, 164, 255]); // USP

    // Centre hub with the neutron power.
    c.circle(cx, cy, 27.0, [26, 20, 14, 255]);
    c.ring(cx, cy, 27.0, 3.0, [158, 128, 84, 255]);
    c.text(fonts, &format!("{:.0}%", n * 100.0), cx, cy + 8.0, 22.0, FontKind::MonoBold, [250, 234, 194, 255], Align::Center, 0.4);

    // ---- Right readout column ---------------------------------------------
    let x0 = 608.0_f32;
    let xr = 936.0_f32;
    c.text(fonts, "NEUTRON POWER", x0, 94.0, 14.5, FontKind::MonoBold, [172, 150, 112, 255], Align::Left, 1.4);
    c.text(fonts, &format!("{:.1}%", n * 100.0), x0, 150.0, 58.0, FontKind::CondBold, [242, 226, 190, 255], Align::Left, 1.0);
    c.fill_rect(x0 as i32, 166, (xr - x0) as i32, 1, [80, 64, 42, 255]);
    c.text(fonts, "THERMAL", x0, 192.0, 13.0, FontKind::MonoBold, [172, 150, 112, 255], Align::Left, 1.2);
    c.text(fonts, &format!("{:.0} MW", t.p_thermal_mw), x0, 218.0, 22.0, FontKind::MonoBold, [236, 192, 112, 255], Align::Left, 0.4);
    c.text(fonts, "ELECTRIC", 776.0, 192.0, 13.0, FontKind::MonoBold, [172, 150, 112, 255], Align::Left, 1.2);
    c.text(fonts, &format!("{:.0} MW", t.p_electric_mw), 776.0, 218.0, 22.0, FontKind::MonoBold, [236, 192, 112, 255], Align::Left, 0.4);
    c.fill_rect(x0 as i32, 234, (xr - x0) as i32, 1, [80, 64, 42, 255]);
    c.text(fonts, "REACTIVITY", x0, 260.0, 13.0, FontKind::MonoBold, [172, 150, 112, 255], Align::Left, 1.2);
    c.text(fonts, &format!("{:+.0} pcm", t.reactivity_pcm), x0, 286.0, 22.0, FontKind::MonoBold, [236, 212, 164, 255], Align::Left, 0.4);
    c.text(fonts, "ORM", 776.0, 260.0, 13.0, FontKind::MonoBold, [172, 150, 112, 255], Align::Left, 1.2);
    c.text(fonts, &format!("{:.0} rods", t.orm_rods), 776.0, 286.0, 22.0, FontKind::MonoBold, [236, 192, 112, 255], Align::Left, 0.4);
    c.fill_rect(x0 as i32, 302, (xr - x0) as i32, 1, [80, 64, 42, 255]);

    // Rod-bank insertion bars.
    c.text(fonts, "CONTROL ROD BANKS · INSERTION %", x0, 326.0, 12.5, FontKind::MonoBold, [172, 150, 112, 255], Align::Left, 1.0);
    let banks: [(&str, f32, Rgba); 4] = [
        ("RR", t.rod_rr, [224, 150, 70, 255]),
        ("AR", t.rod_ar, [226, 208, 146, 255]),
        ("AZ", t.rod_az, [224, 86, 56, 255]),
        ("USP", t.rod_usp, [170, 132, 164, 255]),
    ];
    for (i, (name, val, col)) in banks.iter().enumerate() {
        let bx = x0 + 34.0 + i as f32 * 82.0;
        c.text(fonts, name, bx, 356.0, 17.0, FontKind::MonoBold, [230, 216, 184, 255], Align::Center, 1.0);
        c.frame_rect(bx as i32 - 17, 366, 34, 112, 2, [96, 80, 54, 255]);
        c.fill_rect(bx as i32 - 13, 370, 26, 104, [12, 10, 8, 255]);
        let insert = val.clamp(0.0, 1.0);
        let bh = (insert * 104.0).round() as i32;
        if bh > 0 {
            c.fill_rect(bx as i32 - 13, 370 + 104 - bh, 26, bh, *col);
            if bh > 3 {
                c.fill_rect(bx as i32 - 13, 370 + 104 - bh, 26, 3, [255, 244, 214, 150]);
            }
        }
        for k in 1..4 {
            let ty = 370 + 104 * k / 4;
            c.fill_rect(bx as i32 - 13, ty, 26, 1, [0, 0, 0, 80]);
        }
        c.text(fonts, &format!("{:.0}%", insert * 100.0), bx, 498.0, 16.0, FontKind::MonoBold, *col, Align::Center, 0.2);
    }
    c.fill_rect(x0 as i32, 514, (xr - x0) as i32, 1, [80, 64, 42, 255]);
    c.text(fonts, &format!("VOID {:.0}%   ·   FLOW {:.0} kg/s", void * 100.0, t.core_flow_kgs), x0, 542.0, 16.0, FontKind::MonoBold, [196, 176, 140, 255], Align::Left, 0.3);
    c.text(fonts, &format!("XENON {:+.0} pcm  ·  RR {:.0}%", t.rho_xenon_pcm, t.rod_rr * 100.0), x0, 570.0, 16.0, FontKind::MonoBold, [196, 176, 140, 255], Align::Left, 0.3);
}

/// Annunciator tile palette for the 20 alarm tiles, used by the scene.
pub fn tile_color(i: usize) -> Rgba {
    tone_col(crate::game::tile_tone(i))
}

/// Names of the 20 alarm tiles, re-exported for convenience.
pub fn alarm_labels() -> &'static [&'static str; 20] {
    &ALARM_TILES
}
