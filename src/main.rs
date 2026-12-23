//! NUCLEON — a first-person 3D RBMK-1000 control room simulator.
//!
//! The reactor model in `sim/` is the NucleonWeb simulation engine, ported to
//! Rust. Everything visual and audible is generated in code: no art or audio
//! files beyond the embedded OFL fonts.

mod audio;
mod game;
mod gfx;
mod scene;
mod sim;
mod ui;

use std::f32::consts::{PI, TAU};

use bevy::input::mouse::MouseMotion;
use bevy::pbr::DefaultOpaqueRendererMethod;
use bevy::prelude::*;
use bevy::render::view::screenshot::{save_to_disk, Screenshot};
use bevy::window::{CursorGrabMode, PrimaryWindow, WindowResolution};

use audio::NucleonAudioPlugin;
use game::{
    alarm_tiles, alarm_tiles_mask, focus_targets, pick_focus, resolve_player_position, Action,
    AppMode, Game, MenuPage, PausePage, ScenarioId, SoundCue, Station, WorldTarget,
};
use scene::{MainCamera, ScenePlugin};
use sim::state::{flags, tg};
use ui::UiPlugin;

/// Ordered phases of the per-frame update schedule.
#[derive(SystemSet, Clone, PartialEq, Eq, Hash, Debug)]
pub enum GameSet {
    Input,
    Sim,
    Ui,
    Visual,
    Audio,
}

#[derive(Resource)]
struct AutoShot {
    active: bool,
    path: String,
    started: std::time::Instant,
    requested: bool,
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let shot: Option<String> = args
        .iter()
        .position(|a| a == "--shot")
        .and_then(|i| args.get(i + 1).cloned());
    let out: Option<String> = args
        .iter()
        .position(|a| a == "--out")
        .and_then(|i| args.get(i + 1).cloned());

    let mut game = Game::new();
    // Set NUCLEON_TRACE=1 to print input and state traces to the log.
    game.trace = std::env::var_os("NUCLEON_TRACE").is_some();
    // Debug aid: NUCLEON_FREE_CURSOR=1 keeps the cursor visible while playing.
    game.free_cursor = std::env::var_os("NUCLEON_FREE_CURSOR").is_some();
    if let Some(mode) = &shot {
        game.auto_shot = true;
        game.audio_disabled = true;
        configure_shot(&mut game, mode);
    }
    let auto = AutoShot {
        active: shot.is_some(),
        path: out.unwrap_or_else(|| "shot.png".to_string()),
        started: std::time::Instant::now(),
        requested: false,
    };
    if auto.active {
        // Watchdog: never leave a capture process behind.
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(30));
            std::process::exit(3);
        });
    }

    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: format!("NUCLEON v{} — RBMK-1000 Control Room", env!("CARGO_PKG_VERSION")),
                resolution: WindowResolution::new(1440.0, 900.0),
                ..default()
            }),
            ..default()
        }))
        .insert_resource(ClearColor(Color::srgb(0.006, 0.007, 0.009)))
        .insert_resource(DefaultOpaqueRendererMethod::deferred())
        .insert_resource(AmbientLight {
            color: Color::srgb(0.60, 0.64, 0.72),
            brightness: 54.0,
            ..default()
        })
        .insert_resource(game)
        .insert_resource(auto)
        .add_plugins((NucleonAudioPlugin, ScenePlugin, UiPlugin))
        .configure_sets(
            Update,
            (
                GameSet::Input,
                GameSet::Sim,
                GameSet::Ui,
                GameSet::Visual,
                GameSet::Audio,
            )
                .chain(),
        )
        .add_systems(
            Update,
            (input_keys, mouse_look, player_move, update_focus, update_cursor)
                .in_set(GameSet::Input),
        )
        .add_systems(Update, trace_system.in_set(GameSet::Input))
        .add_systems(Update, (step_simulation, quit_system).in_set(GameSet::Sim))
        .add_systems(
            Update,
            (camera_system, auto_shot_system)
                .chain()
                .in_set(GameSet::Visual),
        )
        .run();
}

fn configure_shot(game: &mut Game, mode: &str) {
    match mode {
        "play" => game.start_scenario(ScenarioId::Nominal100),
        "tutorial" => game.enter_shift_from_menu(),
        "siur" => {
            game.start_scenario(ScenarioId::Nominal100);
            game.open_station(Station::Siur);
        }
        "coolant" => {
            game.start_scenario(ScenarioId::Nominal100);
            game.open_station(Station::Coolant);
        }
        "siut" => {
            game.start_scenario(ScenarioId::Nominal100);
            game.open_station(Station::Siut);
        }
        "scenarios" => game.set_menu_page(MenuPage::Scenarios),
        "settings" => game.set_menu_page(MenuPage::Settings),
        "controls" => game.set_menu_page(MenuPage::Controls),
        "pause" => {
            game.start_scenario(ScenarioId::Nominal100);
            game.pause(PausePage::Home);
        }
        "mcp" => game.start_scenario(ScenarioId::McpTrip),
        _ => {}
    }
    game.ui_time = 0.0;
    game.mode_time = 0.0;
    game.push_cue(SoundCue::Click);
    game.audio_events.clear();
}

#[derive(Default)]
struct FrameStats {
    sum: f32,
    count: u32,
    max: f32,
}

fn trace_system(time: Res<Time>, game: Res<Game>, mut acc: Local<f32>, mut stats: Local<FrameStats>) {
    if !game.trace {
        return;
    }
    let dt = time.delta_secs();
    stats.sum += dt;
    stats.count += 1;
    if dt > stats.max {
        stats.max = dt;
    }
    *acc += dt;
    if *acc < 0.5 {
        return;
    }
    *acc = 0.0;
    let avg_ms = if stats.count > 0 {
        stats.sum / stats.count as f32 * 1000.0
    } else {
        0.0
    };
    let max_ms = stats.max * 1000.0;
    let fps = if avg_ms > 0.0 { 1000.0 / avg_ms } else { 0.0 };
    stats.sum = 0.0;
    stats.count = 0;
    stats.max = 0.0;
    let t = game.reactor.tele();
    let p = game.player.pos;
    info!(
        target: "nucleon::trace",
        "STATE mode={:?} scale={} pos=({:.2},{:.2}) yaw={:.2} pitch={:.2} focus={:?} tut={}/{}/{} fin={} therm={:.1} elec={:.1} flow={:.0} drum={:.2} frame_ms avg={:.2} max={:.2} fps={:.0}",
        game.mode,
        game.time_scale,
        p.x,
        p.z,
        game.player.yaw,
        game.player.pitch,
        game.focus.as_ref().map(|f| f.prompt),
        game.tutorial.step,
        game.tutorial.done,
        game.tutorial.active,
        game.tutorial.finished,
        t.p_thermal_mw,
        t.p_electric_mw,
        t.core_flow_kgs,
        t.drum_level_m,
        avg_ms,
        max_ms,
        fps,
    );
}

fn input_keys(keys: Res<ButtonInput<KeyCode>>, mut game: ResMut<Game>) {
    let mode = game.mode;
    if game.trace {
        for k in keys.get_just_pressed() {
            info!(target: "nucleon::trace", "KEY {:?} in {:?}", k, mode);
        }
    }
    match mode {
        AppMode::Playing | AppMode::Station(_) => {
            for (key, scale) in [
                (KeyCode::Digit1, 1u32),
                (KeyCode::Digit2, 2),
                (KeyCode::Digit3, 5),
                (KeyCode::Digit4, 10),
            ] {
                if keys.just_pressed(key) {
                    game.dispatch(Action::SetClock(scale));
                }
            }
            if keys.just_pressed(KeyCode::Space) {
                game.dispatch(Action::ToggleHold);
            }
            if keys.just_pressed(KeyCode::KeyX) {
                game.dispatch(Action::Ack);
            }
            if keys.just_pressed(KeyCode::KeyH) {
                game.dispatch(Action::ToggleHud);
            }
            for (key, station) in [
                (KeyCode::F1, Station::Siur),
                (KeyCode::F2, Station::Coolant),
                (KeyCode::F3, Station::Siut),
            ] {
                if keys.just_pressed(key) {
                    game.push_cue(SoundCue::Click);
                    game.open_station(station);
                }
            }
        }
        _ => {}
    }
    match mode {
        AppMode::Playing => {
            if keys.just_pressed(KeyCode::KeyE) {
                game.interact();
            }
            if keys.just_pressed(KeyCode::Escape) {
                game.push_cue(SoundCue::Click);
                game.pause(PausePage::Home);
            }
        }
        AppMode::Station(_) => {
            if keys.just_pressed(KeyCode::Escape) {
                game.push_cue(SoundCue::Click);
                game.close_station();
            }
        }
        AppMode::Paused(page) => {
            if keys.just_pressed(KeyCode::Escape) {
                match page {
                    PausePage::Home => game.resume_from_pause(),
                    _ => {
                        game.push_cue(SoundCue::Click);
                        game.switch_pause_page(PausePage::Home);
                    }
                }
            }
        }
        AppMode::Menu(page) => {
            if keys.just_pressed(KeyCode::Escape) && page != MenuPage::Home {
                game.push_cue(SoundCue::Click);
                game.set_menu_page(MenuPage::Home);
            }
        }
    }
}

fn mouse_look(mut motion: EventReader<MouseMotion>, mut game: ResMut<Game>) {
    if !matches!(game.mode, AppMode::Playing) || game.auto_shot {
        motion.clear();
        return;
    }
    let mut delta = Vec2::ZERO;
    for ev in motion.read() {
        delta += ev.delta;
    }
    if game.trace && delta.length_squared() > 0.01 {
        info!(target: "nucleon::trace", "MOUSE dx={:.1} dy={:.1}", delta.x, delta.y);
    }
    let s = game.settings.sensitivity * 0.0019;
    game.player.yaw -= delta.x * s;
    game.player.pitch = (game.player.pitch - delta.y * s).clamp(-1.2, 1.2);
    if game.player.yaw > PI {
        game.player.yaw -= TAU;
    } else if game.player.yaw < -PI {
        game.player.yaw += TAU;
    }
}

fn player_move(time: Res<Time>, keys: Res<ButtonInput<KeyCode>>, mut game: ResMut<Game>) {
    if !matches!(game.mode, AppMode::Playing) || game.auto_shot {
        game.player.vel = Vec2::ZERO;
        return;
    }
    let dt = time.delta_secs().min(0.05);
    let mut wish = Vec2::ZERO;
    if keys.pressed(KeyCode::KeyW) || keys.pressed(KeyCode::ArrowUp) {
        wish.y += 1.0;
    }
    if keys.pressed(KeyCode::KeyS) || keys.pressed(KeyCode::ArrowDown) {
        wish.y -= 1.0;
    }
    if keys.pressed(KeyCode::KeyA) || keys.pressed(KeyCode::ArrowLeft) {
        wish.x -= 1.0;
    }
    if keys.pressed(KeyCode::KeyD) || keys.pressed(KeyCode::ArrowRight) {
        wish.x += 1.0;
    }
    if wish.length_squared() > 1.0 {
        wish = wish.normalize();
    }
    let (sy, cy) = game.player.yaw.sin_cos();
    let forward = Vec2::new(-sy, -cy);
    let right = Vec2::new(cy, -sy);
    let target = (forward * wish.y + right * wish.x) * 2.45;
    let k = 1.0 - (-dt * 10.0).exp();
    let mut vel = game.player.vel + (target - game.player.vel) * k;
    let p = game.player.pos;
    let desired = p + Vec3::new(vel.x * dt, 0.0, vel.y * dt);
    let pos = resolve_player_position(p, desired);
    let speed = vel.length();
    let mut bob = game.player.bob;
    let mut step = game.player.step_accum;
    let mut footstep = false;
    if speed > 0.25 {
        bob += dt * (6.4 + speed * 1.3);
        step += speed * dt;
        if step > 0.86 {
            step = 0.0;
            footstep = true;
        }
    } else {
        step = 0.0;
    }
    vel = if matches!(game.mode, AppMode::Playing) { vel } else { Vec2::ZERO };
    let pl = &mut game.player;
    pl.pos = pos;
    pl.vel = vel;
    pl.bob = bob;
    pl.step_accum = step;
    if footstep {
        game.push_cue(SoundCue::Footstep);
    }
}

fn update_focus(mut game: ResMut<Game>, mut targets: Local<Option<Vec<WorldTarget>>>) {
    let list = targets.get_or_insert_with(focus_targets);
    if !matches!(game.mode, AppMode::Playing) {
        game.focus = None;
        return;
    }
    let eye = game.player.pos + Vec3::new(0.0, 1.62, 0.0);
    let forward = Quat::from_rotation_y(game.player.yaw)
        * Quat::from_rotation_x(game.player.pitch)
        * Vec3::NEG_Z;
    let found = pick_focus(eye, forward, list);
    let same = match (&game.focus, &found) {
        (Some(a), Some(b)) => a.kind == b.kind,
        (None, None) => true,
        _ => false,
    };
    if !same {
        if game.trace {
            info!(target: "nucleon::trace", "FOCUS {:?}", found.as_ref().map(|f| f.prompt));
        }
        game.focus = found;
    }
}

fn update_cursor(
    game: Res<Game>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    mut last: Local<Option<bool>>,
) {
    let want_lock = matches!(game.mode, AppMode::Playing) && !game.auto_shot && !game.free_cursor;
    if *last == Some(want_lock) {
        return;
    }
    *last = Some(want_lock);
    if game.trace {
        info!(target: "nucleon::trace", "POINTER_LOCK {}", want_lock);
    }
    for mut win in &mut windows {
        win.cursor_options.grab_mode = if want_lock {
            CursorGrabMode::Locked
        } else {
            CursorGrabMode::None
        };
        win.cursor_options.visible = !want_lock;
    }
}

fn step_simulation(time: Res<Time>, mut game: ResMut<Game>) {
    let dt = time.delta_secs().min(0.1) as f64;
    let dt_f = dt as f32;
    game.ui_time += dt_f;
    game.menu_time += dt_f;
    game.mode_time += dt_f;
    if let Some(toast) = &mut game.toast {
        toast.remaining -= dt_f;
        if toast.remaining <= 0.0 {
            game.toast = None;
        }
    }
    game.shake = (game.shake - dt_f * 1.9).max(0.0);

    if matches!(game.mode, AppMode::Playing | AppMode::Station(_)) {
        game.tick_tutorial(dt_f);
    }

    let running = matches!(game.mode, AppMode::Playing | AppMode::Station(_));
    let scale = if running { game.time_scale } else { 0.0 };
    let manual_az = game.controls.az5;
    let mut sim_advanced = 0.0_f64;
    if scale > 0.0 {
        let sim_dt = (dt * scale).min(1.5);
        let mut rem = sim_dt;
        let mut first = true;
        while rem > 1e-6 {
            let h = rem.min(0.25);
            let controls = game.controls.clone();
            game.reactor.step(h, &controls);
            if first {
                game.controls.az5 = false;
                game.controls.az_reset = false;
                game.controls.breaker_close = [false; 2];
                game.controls.breaker_open = [false; 2];
                game.controls.turbine_reset = [false; 2];
                first = false;
            }
            sim_advanced += h;
            rem -= h;
        }
    }

    let t = game.reactor.tele();

    // ---- Annunciator state, flashing and the audible alarm summary --------
    let tiles = alarm_tiles(&t, &game.controls);
    let mask = alarm_tiles_mask(&tiles);
    let alarm_like: u32 = 0x7fff | (1u32 << 17);
    let new_bits = mask & !game.prev_tiles_active & alarm_like & !game.flash_mask;
    if new_bits != 0 {
        game.flash_mask |= new_bits;
        game.push_cue(SoundCue::Beep);
    }
    game.flash_mask &= mask;
    game.prev_tiles_active = mask;

    // ---- AZ-5 rising edge (auto or manual) ---------------------------------
    let az_now = (t.flags & flags::AZ_ACTIVE) != 0;
    if az_now && !game.prev_az {
        game.shake = game.shake.max(0.5);
        game.push_cue(SoundCue::Scram);
        if !manual_az {
            game.toast(
                "AUTOMATIC AZ-5 ACTUATION — protection has driven every rod into the core.",
                game::Tone::Danger,
            );
        }
    }
    game.prev_az = az_now;

    // ---- Turbogenerator breaker transitions --------------------------------
    for i in 0..2 {
        let bit = if i == 0 { tg::BRK1 } else { tg::BRK2 };
        let now = (t.tg_state & bit) != 0;
        if now && !game.prev_breaker[i] {
            game.flash_mask &= !(1u32 << 15);
            game.push_cue(SoundCue::Success);
            game.toast(
                format!(
                    "TG-{} breaker CLOSED — generator synchronised to the grid at {:.0} rpm.",
                    i + 1,
                    if i == 0 { t.rpm_tg1 } else { t.rpm_tg2 }
                ),
                game::Tone::Success,
            );
        } else if !now && game.prev_breaker[i] {
            game.push_cue(SoundCue::Relay);
            game.toast(
                format!("TG-{} breaker OPEN — generator load rejected.", i + 1),
                game::Tone::Warn,
            );
        }
        game.prev_breaker[i] = now;
    }

    // ---- Synchroscope phase -------------------------------------------------
    let any_closed = (t.tg_state & (tg::BRK1 | tg::BRK2)) != 0;
    let rpm = if (t.tg_state & tg::BRK1) != 0 {
        t.rpm_tg1
    } else {
        t.rpm_tg2
    };
    if sim_advanced > 0.0 {
        let slip = if any_closed {
            4.5
        } else {
            ((rpm - 3000.0) * 0.03).clamp(-220.0, 220.0) + 9.0
        };
        game.sync_phase_deg = (game.sync_phase_deg + slip * sim_advanced as f32).rem_euclid(360.0);
    }
}

fn quit_system(game: Res<Game>, mut exit: EventWriter<AppExit>, auto: Res<AutoShot>) {
    if auto.active {
        return;
    }
    if game.quit_requested {
        exit.write(AppExit::Success);
    }
}

fn camera_system(
    time: Res<Time>,
    mut game: ResMut<Game>,
    mut cam: Query<(&mut Transform, &mut Projection), With<MainCamera>>,
) {
    let dt = time.delta_secs().min(0.05);
    let Ok((mut tf, mut proj)) = cam.single_mut() else {
        return;
    };
    let target_fov_deg = match game.mode {
        AppMode::Menu(_) => 50.0,
        AppMode::Paused(_) => game.settings.fov.min(64.0),
        _ => game.settings.fov,
    };
    let target = target_fov_deg.to_radians();
    game.cam_fov += (target - game.cam_fov) * (1.0 - (-dt * 5.0).exp());
    if let Projection::Perspective(p) = &mut *proj {
        p.fov = game.cam_fov;
    }

    match game.mode {
        AppMode::Menu(_) => {
            let t = game.menu_time;
            let pos = Vec3::new(
                -0.75 + (t * 0.055).sin() * 0.70,
                1.95 + (t * 0.11).sin() * 0.05,
                4.85 - (t * 0.08).cos() * 0.22,
            );
            let yaw = 0.19 + (t * 0.07).sin() * 0.05;
            let pitch = -0.03 + (t * 0.09).sin() * 0.02;
            tf.translation = pos;
            tf.rotation = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch);
        }
        _ => {
            let p = &game.player;
            let bob = if matches!(game.mode, AppMode::Playing) && p.vel.length() > 0.3 {
                p.bob.sin() * 0.024
            } else {
                0.0
            };
            let mut shake = Vec3::ZERO;
            if game.shake > 0.0 {
                let s = game.shake * game.shake;
                let et = time.elapsed_secs();
                shake = Vec3::new(
                    (et * 53.0).sin() * 0.014 * s,
                    (et * 61.0).cos() * 0.017 * s,
                    (et * 47.0).sin() * 0.008 * s,
                );
            }
            let eye = p.pos + Vec3::new(0.0, 1.62 + bob, 0.0) + shake;
            tf.translation = eye;
            tf.rotation = (Quat::from_rotation_y(p.yaw) * Quat::from_rotation_x(p.pitch))
                * Quat::from_rotation_z((time.elapsed_secs() * 39.0).sin() * 0.01 * game.shake);
        }
    }
}

fn auto_shot_system(
    mut auto: ResMut<AutoShot>,
    mut commands: Commands,
    mut exit: EventWriter<AppExit>,
    mut done: Local<bool>,
) {
    if !auto.active || *done {
        return;
    }
    // Wall-clock timing, so an occluded window still finishes promptly.
    let elapsed = auto.started.elapsed().as_secs_f32();
    if !auto.requested && elapsed > 3.6 {
        auto.requested = true;
        let path = auto.path.clone();
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(path));
    }
    if auto.requested && elapsed > 5.2 {
        *done = true;
        exit.write(AppExit::Success);
    }
    if auto.requested && elapsed > 8.0 {
        std::process::exit(0);
    }
}
