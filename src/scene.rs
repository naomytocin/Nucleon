//! The control room: geometry, procedural materials, physical instruments,
//! lighting and the animated details driven by plant telemetry.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};

use bevy::core_pipeline::bloom::Bloom;
use bevy::core_pipeline::fxaa::Fxaa;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::core_pipeline::prepass::{DeferredPrepass, DepthPrepass, NormalPrepass};
use bevy::math::Affine2;
use bevy::pbr::{
    NotShadowCaster, NotShadowReceiver, ScreenSpaceAmbientOcclusion,
    ScreenSpaceAmbientOcclusionQualityLevel, ScreenSpaceReflections,
};
use bevy::prelude::*;
use bevy::render::camera::Exposure;

use crate::game::{Game, Station, ALARM_TILES};
use crate::gfx::{self, Align, Canvas, DialSpec, FontKind, Fonts, Rgba, SurfaceTex};
use crate::sim::state::{flags, tg, RodCommand, Telemetry};

pub struct ScenePlugin;

impl Plugin for ScenePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup_scene).add_systems(
            Update,
            (animate_scene, update_annunciators, update_core_map, apply_graphics_settings)
                .in_set(crate::GameSet::Visual),
        );
    }
}

#[derive(Component)]
pub struct MainCamera;

// ===========================================================================
// Components driven at runtime
// ===========================================================================

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GaugeId {
    ThermalPct,
    DrumPress,
    DrumLevel,
    FlowPct,
    FuelTemp,
    ElecMw,
    GridFreq,
    SteamFlow,
}

impl GaugeId {
    fn value(self, t: &Telemetry) -> f32 {
        match self {
            GaugeId::ThermalPct => t.p_thermal_mw / 3200.0 * 100.0,
            GaugeId::DrumPress => t.drum_press_mpa / 8.0,
            GaugeId::DrumLevel => t.drum_level_m * 1000.0 / 1600.0,
            GaugeId::FlowPct => t.core_flow_kgs / 10_000.0 * 100.0,
            GaugeId::FuelTemp => t.fuel_temp_c / 1000.0,
            GaugeId::ElecMw => t.p_electric_mw / 1200.0,
            GaugeId::GridFreq => (t.rpm_tg1 / 3000.0 * 50.0 - 48.0) / 4.0,
            GaugeId::SteamFlow => (t.steam_prod_kgs * 3.6) / 4800.0,
        }
    }
}

fn gauge_spec(id: GaugeId) -> DialSpec {
    match id {
        GaugeId::ThermalPct => DialSpec {
            label: "THERM PWR",
            unit: "% NOMINAL",
            min: 0.0,
            max: 120.0,
            minor_div: 24,
            major_div: 6,
            danger: Some((105.0, 120.0)),
            size: 256,
        },
        GaugeId::DrumPress => DialSpec {
            label: "DRUM PRESS",
            unit: "MPa",
            min: 0.0,
            max: 8.0,
            minor_div: 16,
            major_div: 4,
            danger: Some((6.4, 8.0)),
            size: 256,
        },
        GaugeId::DrumLevel => DialSpec {
            label: "DRUM LEVEL",
            unit: "mm",
            min: 0.0,
            max: 1600.0,
            minor_div: 16,
            major_div: 4,
            danger: Some((1450.0, 1600.0)),
            size: 256,
        },
        GaugeId::FlowPct => DialSpec {
            label: "CORE FLOW",
            unit: "% NOMINAL",
            min: 0.0,
            max: 120.0,
            minor_div: 24,
            major_div: 6,
            danger: None,
            size: 256,
        },
        GaugeId::FuelTemp => DialSpec {
            label: "FUEL TEMP",
            unit: "°C",
            min: 0.0,
            max: 1000.0,
            minor_div: 20,
            major_div: 5,
            danger: Some((750.0, 1000.0)),
            size: 256,
        },
        GaugeId::ElecMw => DialSpec {
            label: "ELEC PWR",
            unit: "MW",
            min: 0.0,
            max: 1200.0,
            minor_div: 24,
            major_div: 6,
            danger: Some((1050.0, 1200.0)),
            size: 256,
        },
        GaugeId::GridFreq => DialSpec {
            label: "GRID FREQ",
            unit: "Hz",
            min: 48.0,
            max: 52.0,
            minor_div: 16,
            major_div: 4,
            danger: None,
            size: 256,
        },
        GaugeId::SteamFlow => DialSpec {
            label: "STEAM FLOW",
            unit: "t/h",
            min: 0.0,
            max: 4800.0,
            minor_div: 16,
            major_div: 4,
            danger: None,
            size: 256,
        },
    }
}

#[derive(Component, Clone, Copy)]
struct Needle(GaugeId);

#[derive(Component)]
struct SynchroRotor;

#[derive(Component, Clone, Copy)]
struct ClockHand {
    which: u8,
}

#[derive(Component)]
struct AnnunTile {
    index: usize,
}

/// LED on a physical desk pad. `pad`: 0 SIUR, 1 COOLANT, 2 SIUT.
/// `color`: 0 red, 1 green, 2 amber, 3 cyan, 4 white.
#[derive(Component, Clone, Copy)]
struct PadLed {
    pad: u8,
    idx: u8,
    color: u8,
}

#[derive(Component)]
struct AzLamp;

#[derive(Component)]
struct FlickerLight {
    base: f32,
    seed: f32,
    depth: f32,
}

#[derive(Component)]
struct DustSpeck {
    base: Vec3,
    phase: f32,
    speed: f32,
    amp: f32,
}

/// Material that glows with the AZ-5 state (used on small pilot lamps).
#[derive(Component, Clone, Copy)]
struct PilotLamp {
    kind: PilotKind,
    color: u8,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PilotKind {
    AzActive,
    PowerHigh,
    FlowOk,
}

// ===========================================================================
// Shared handles
// ===========================================================================

#[derive(Resource)]
pub struct VisualHandles {
    core_tex: Handle<Image>,
    led_on: [Handle<StandardMaterial>; 5],
    led_off: [Handle<StandardMaterial>; 5],
    az_off: Handle<StandardMaterial>,
    az_on: Handle<StandardMaterial>,
    pilot_on: Handle<StandardMaterial>,
    pilot_off: Handle<StandardMaterial>,
    // Static palette shared by builders.
    wall: Handle<StandardMaterial>,
    dado: Handle<StandardMaterial>,
    floor: Handle<StandardMaterial>,
    ceiling: Handle<StandardMaterial>,
    concrete: Handle<StandardMaterial>,
    wood: Handle<StandardMaterial>,
    wall_side: Handle<StandardMaterial>,
    dado_side: Handle<StandardMaterial>,
    housing_wall: Handle<StandardMaterial>,
    enamel_top: Handle<StandardMaterial>,
    panel: Handle<StandardMaterial>,
    pad_block: Handle<StandardMaterial>,
    steel_dark: Handle<StandardMaterial>,
    steel_light: Handle<StandardMaterial>,
    paint_red: Handle<StandardMaterial>,
    paint_yellow: Handle<StandardMaterial>,
    black: Handle<StandardMaterial>,
    glass: Handle<StandardMaterial>,
    lamp_glow: Handle<StandardMaterial>,
    lamp_glow_dim: Handle<StandardMaterial>,
    lamp_glow_dead: Handle<StandardMaterial>,
    bulb_warm: Handle<StandardMaterial>,
    red_lamp: Handle<StandardMaterial>,
    sodium: Handle<StandardMaterial>,
    lamp_housing: Handle<StandardMaterial>,
}

const TONE_COLORS: [Rgba; 4] = [
    [236, 74, 52, 255],   // Alarm
    [96, 214, 120, 255],  // Ok
    [96, 188, 230, 255],  // Status
    [248, 190, 70, 255],  // Warn
];

fn tone_slot(tone: crate::game::TileTone) -> usize {
    use crate::game::TileTone::*;
    match tone {
        Alarm => 0,
        Ok => 1,
        Status => 2,
        Warn => 3,
    }
}

// ===========================================================================
// Small builder helpers
// ===========================================================================

fn col(r: f32, g: f32, b: f32) -> Color {
    Color::srgb(r, g, b)
}

fn std_mat(
    materials: &mut Assets<StandardMaterial>,
    color: Color,
    rough: f32,
    metal: f32,
) -> Handle<StandardMaterial> {
    materials.add(StandardMaterial {
        base_color: color,
        perceptual_roughness: rough,
        metallic: metal,
        ..default()
    })
}

fn tex_mat(
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    tex: &SurfaceTex,
    uv: Vec2,
    rough: f32,
    metal: f32,
) -> Handle<StandardMaterial> {
    let albedo = images.add(tex.albedo.clone());
    let normal = tex.normal.clone().map(|n| images.add(n));
    materials.add(StandardMaterial {
        base_color_texture: Some(albedo),
        normal_map_texture: normal,
        perceptual_roughness: rough,
        metallic: metal,
        uv_transform: Affine2::from_scale(uv),
        ..default()
    })
}

fn emissive_mat(
    materials: &mut Assets<StandardMaterial>,
    base: Color,
    emissive: LinearRgba,
    rough: f32,
) -> Handle<StandardMaterial> {
    materials.add(StandardMaterial {
        base_color: base,
        emissive,
        perceptual_roughness: rough,
        ..default()
    })
}

fn add_mesh(
    commands: &mut Commands,
    mesh: Handle<Mesh>,
    mat: Handle<StandardMaterial>,
    parent: Option<Entity>,
    pos: Vec3,
    rot: Quat,
) -> Entity {
    let mut e = commands.spawn((
        Mesh3d(mesh),
        MeshMaterial3d(mat),
        Transform::from_translation(pos).with_rotation(rot),
    ));
    if let Some(p) = parent {
        e.insert(ChildOf(p));
    }
    e.id()
}

#[allow(clippy::too_many_arguments)]
fn add_box(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    mat: &Handle<StandardMaterial>,
    parent: Option<Entity>,
    pos: Vec3,
    rot: Quat,
    size: Vec3,
) -> Entity {
    let mesh = meshes.add(Cuboid::new(size.x, size.y, size.z));
    add_mesh(commands, mesh, mat.clone(), parent, pos, rot)
}

#[allow(clippy::too_many_arguments)]
fn add_cyl(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    mat: &Handle<StandardMaterial>,
    parent: Option<Entity>,
    pos: Vec3,
    rot: Quat,
    radius: f32,
    height: f32,
) -> Entity {
    let mesh = meshes.add(Cylinder::new(radius, height));
    add_mesh(commands, mesh, mat.clone(), parent, pos, rot)
}

#[allow(clippy::too_many_arguments)]
fn add_sphere(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    mat: &Handle<StandardMaterial>,
    parent: Option<Entity>,
    pos: Vec3,
    rot: Quat,
    radius: f32,
) -> Entity {
    let mesh = meshes.add(Sphere::new(radius).mesh().uv(16, 10));
    add_mesh(commands, mesh, mat.clone(), parent, pos, rot)
}

/// Add a rectangular textured plate facing `rot * +Z`.
#[allow(clippy::too_many_arguments)]
fn add_plate(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    mat: &Handle<StandardMaterial>,
    parent: Option<Entity>,
    pos: Vec3,
    rot: Quat,
    w: f32,
    h: f32,
) -> Entity {
    let mesh = meshes.add(Rectangle::new(w, h));
    add_mesh(commands, mesh, mat.clone(), parent, pos, rot)
}

fn image_mat(
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    img: Image,
    unlit: bool,
    glow: f32,
) -> Handle<StandardMaterial> {
    let handle = images.add(img);
    materials.add(StandardMaterial {
        base_color_texture: Some(handle.clone()),
        emissive: LinearRgba::rgb(glow, glow, glow),
        emissive_texture: Some(handle),
        unlit,
        perceptual_roughness: 0.55,
        ..default()
    })
}

/// Convert pad-local (x right, y away from operator, z out of the panel) into
/// console-local space. Matches `game::pad_to_world`.
fn pad_local(station: Station, local: Vec3) -> Vec3 {
    let (x, z) = match station {
        Station::Siur => (-3.05_f32, 0.24_f32),
        Station::Coolant => (0.0, 0.24),
        Station::Siut => (3.05, 0.24),
    };
    let root = Transform::from_xyz(x, 0.082, z)
        .with_rotation(Quat::from_rotation_x(-FRAC_PI_2));
    root.transform_point(local)
}

// ===========================================================================
// Startup
// ===========================================================================

fn setup_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let fonts = Fonts::embedded();

    // ---- surface textures ------------------------------------------------
    let wall_tex = gfx::tex_wall(11);
    let dado_tex = gfx::tex_dado(23);
    let floor_tex = gfx::tex_floor(31);
    let ceil_tex = gfx::tex_ceiling(41);
    let conc_tex = gfx::tex_concrete(53);
    let wood_tex = gfx::tex_wood(67);
    let enamel_top_tex = gfx::tex_enamel(71, [94.0, 99.0, 88.0], 0.45, true, 512, 512);
    let panel_tex = gfx::tex_enamel(83, [56.0, 62.0, 60.0], 0.22, true, 512, 512);
    let pad_block_tex = gfx::tex_enamel(97, [40.0, 44.0, 44.0], 0.3, true, 256, 256);
    let housing_tex = gfx::tex_enamel(101, [74.0, 76.0, 70.0], 0.35, true, 256, 256);

    let wall = tex_mat(&mut materials, &mut images, &wall_tex, Vec2::new(3.2, 1.0), 0.92, 0.0);
    let wall_side = tex_mat(&mut materials, &mut images, &wall_tex, Vec2::new(2.3, 1.0), 0.92, 0.0);
    let dado = tex_mat(&mut materials, &mut images, &dado_tex, Vec2::new(4.0, 1.0), 0.6, 0.0);
    let dado_side = tex_mat(&mut materials, &mut images, &dado_tex, Vec2::new(2.8, 1.0), 0.6, 0.0);
    let floor_mat = tex_mat(&mut materials, &mut images, &floor_tex, Vec2::new(3.6, 2.6), 0.42, 0.06);
    let ceiling_mat = tex_mat(&mut materials, &mut images, &ceil_tex, Vec2::new(4.0, 3.0), 0.95, 0.0);
    let concrete = tex_mat(&mut materials, &mut images, &conc_tex, Vec2::new(2.0, 1.0), 0.9, 0.0);
    let _concrete_out = tex_mat(&mut materials, &mut images, &conc_tex, Vec2::new(4.0, 6.0), 0.9, 0.0);
    let wood = tex_mat(&mut materials, &mut images, &wood_tex, Vec2::new(1.0, 1.0), 0.55, 0.0);
    let enamel_top = tex_mat(&mut materials, &mut images, &enamel_top_tex, Vec2::new(5.0, 1.0), 0.48, 0.25);
    let panel = tex_mat(&mut materials, &mut images, &panel_tex, Vec2::new(4.0, 1.0), 0.5, 0.3);
    let pad_block = tex_mat(&mut materials, &mut images, &pad_block_tex, Vec2::new(3.0, 1.0), 0.45, 0.4);
    let housing_wall = tex_mat(&mut materials, &mut images, &housing_tex, Vec2::new(1.0, 1.0), 0.5, 0.4);

    let steel_dark = std_mat(&mut materials, col(0.085, 0.09, 0.092), 0.52, 0.75);
    let steel_light = std_mat(&mut materials, col(0.30, 0.31, 0.30), 0.38, 0.85);
    let paint_red = std_mat(&mut materials, col(0.42, 0.075, 0.055), 0.42, 0.2);
    let paint_yellow = std_mat(&mut materials, col(0.60, 0.42, 0.08), 0.5, 0.15);
    let black = std_mat(&mut materials, col(0.022, 0.023, 0.025), 0.72, 0.1);
    let glass = materials.add(StandardMaterial {
        base_color: Color::srgba(0.55, 0.68, 0.72, 0.13),
        perceptual_roughness: 0.04,
        metallic: 0.2,
        alpha_mode: AlphaMode::Blend,
        ..default()
    });
    let lamp_glow = emissive_mat(
        &mut materials,
        col(0.9, 0.86, 0.75),
        LinearRgba::rgb(15.0, 12.5, 8.8),
        0.4,
    );
    let lamp_glow_dim = emissive_mat(
        &mut materials,
        col(0.7, 0.68, 0.6),
        LinearRgba::rgb(5.5, 5.0, 3.8),
        0.4,
    );
    let lamp_glow_dead = std_mat(&mut materials, col(0.16, 0.16, 0.15), 0.4, 0.1);
    let bulb_warm = emissive_mat(
        &mut materials,
        col(1.0, 0.8, 0.5),
        LinearRgba::rgb(26.0, 15.0, 6.0),
        0.3,
    );
    let red_lamp = emissive_mat(
        &mut materials,
        col(0.45, 0.04, 0.03),
        LinearRgba::rgb(9.0, 0.7, 0.35),
        0.35,
    );
    let sodium = emissive_mat(
        &mut materials,
        col(1.0, 0.62, 0.22),
        LinearRgba::rgb(24.0, 9.0, 2.2),
        0.35,
    );
    let lamp_housing = std_mat(&mut materials, col(0.19, 0.20, 0.19), 0.5, 0.6);

    // ---- annunciator tiles ------------------------------------------------
    // Each tile gets an off, steady-on and acknowledged (dimmed) material.
    let mut annun_off_tiles: Vec<Handle<StandardMaterial>> = Vec::new();
    let mut annun_on_tiles: Vec<Handle<StandardMaterial>> = Vec::new();
    let mut annun_dim_tiles: Vec<Handle<StandardMaterial>> = Vec::new();
    for i in 0..ALARM_TILES.len() {
        let off = image_mat(&mut materials, &mut images, make_annun_tex(&fonts, ALARM_TILES[i], None, i as u32), false, 0.05);
        annun_off_tiles.push(off);
        let slot = tone_slot(crate::game::tile_tone(i));
        let on = image_mat(&mut materials, &mut images, make_annun_tex(&fonts, ALARM_TILES[i], Some(TONE_COLORS[slot]), i as u32), false, 2.1);
        let dim_col = [
            (TONE_COLORS[slot][0] as f32 * 0.52) as u8,
            (TONE_COLORS[slot][1] as f32 * 0.52) as u8,
            (TONE_COLORS[slot][2] as f32 * 0.52) as u8,
            255,
        ];
        let dim = image_mat(&mut materials, &mut images, make_annun_tex(&fonts, ALARM_TILES[i], Some(dim_col), i as u32), false, 0.42);
        annun_on_tiles.push(on);
        annun_dim_tiles.push(dim);
    }

    // ---- LEDs, AZ lamp, pilot lamps ----------------------------------------
    let led_colors: [(f32, f32, f32); 5] = [
        (1.0, 0.16, 0.09),
        (0.22, 0.95, 0.38),
        (1.0, 0.66, 0.14),
        (0.25, 0.78, 1.0),
        (1.0, 0.92, 0.78),
    ];
    let mut led_on = Vec::new();
    let mut led_off = Vec::new();
    for (c, (r, g, b)) in led_colors.iter().enumerate() {
        let base = col(r * 0.22, g * 0.22, b * 0.22);
        led_off.push(std_mat(&mut materials, base, 0.25, 0.0));
        let k = 7.5 + c as f32 * 0.4;
        led_on.push(emissive_mat(
            &mut materials,
            col(*r, *g, *b),
            LinearRgba::rgb(k * r, k * g, k * b),
            0.22,
        ));
    }
    let az_off = emissive_mat(
        &mut materials,
        col(0.42, 0.035, 0.03),
        LinearRgba::rgb(1.4, 0.10, 0.06),
        0.3,
    );
    let az_on = emissive_mat(
        &mut materials,
        col(1.0, 0.12, 0.06),
        LinearRgba::rgb(22.0, 2.4, 1.0),
        0.3,
    );
    let pilot_on = emissive_mat(
        &mut materials,
        col(1.0, 0.8, 0.55),
        LinearRgba::rgb(16.0, 10.0, 4.0),
        0.3,
    );
    let pilot_off = std_mat(&mut materials, col(0.15, 0.14, 0.12), 0.35, 0.0);

    // ---- core map texture ---------------------------------------------------
    let mut core_canvas = Canvas::new(CORE_W, CORE_H, [8, 16, 16, 255]);
    paint_core_map(&mut core_canvas, &fonts, &Telemetry::default());
    let core_tex = images.add(gfx::image_srgb(&core_canvas, false));
    let core_screen_mat = materials.add(StandardMaterial {
        base_color_texture: Some(core_tex.clone()),
        emissive: LinearRgba::rgb(1.15, 1.15, 1.15),
        emissive_texture: Some(core_tex.clone()),
        perceptual_roughness: 0.22,
        ..default()
    });

    // ---- runtime-swappable materials ---------------------------------------
    let handles = VisualHandles {
        core_tex,
        led_on: led_on.try_into().unwrap_or_else(|_| panic!("led palette")),
        led_off: led_off.try_into().unwrap_or_else(|_| panic!("led palette")),
        az_off,
        az_on,
        pilot_on,
        pilot_off,
        wall,
        dado,
        floor: floor_mat,
        ceiling: ceiling_mat,
        concrete,
        wood,
        wall_side,
        dado_side,
        housing_wall,
        enamel_top,
        panel,
        pad_block,
        steel_dark,
        steel_light,
        paint_red,
        paint_yellow,
        black,
        glass,
        lamp_glow,
        lamp_glow_dim,
        lamp_glow_dead,
        bulb_warm,
        red_lamp,
        sodium,
        lamp_housing,
    };

    // Per-tile materials are shared with the mimic builder and the annunciator
    // system.
    let tile_mats = AnnunTileMats {
        off: annun_off_tiles,
        on: annun_on_tiles,
        dim: annun_dim_tiles,
    };

    // ---- build the room -----------------------------------------------------
    build_room(&mut commands, &mut meshes, &handles);
    let console = build_console(&mut commands, &mut meshes, &mut materials, &mut images, &fonts, &handles);
    build_mimic(&mut commands, &mut meshes, &mut materials, &mut images, &fonts, &handles, core_screen_mat, &tile_mats);
    build_doors(&mut commands, &mut meshes, &mut materials, &mut images, &fonts, &handles);
    build_window(&mut commands, &mut meshes, &handles);
    build_notice_board(&mut commands, &mut meshes, &mut materials, &mut images, &fonts, &handles);
    build_props(&mut commands, &mut meshes, &mut materials, &mut images, &fonts, &handles, console);
    build_lights(&mut commands, &mut meshes, &handles, console);
    build_dust(&mut commands, &mut meshes, &mut materials);
    build_camera(&mut commands);

    commands.insert_resource(tile_mats);
    commands.insert_resource(SceneFonts(fonts));


    commands.insert_resource(handles);
}

const CORE_W: usize = 192;
const CORE_H: usize = 128;

/// Control room shell. Must agree with `game::ROOM_*`.
const ROOM_H: f32 = 5.1;
const ROOM_HW: f32 = 9.5;

#[derive(Resource)]
struct AnnunTileMats {
    off: Vec<Handle<StandardMaterial>>,
    on: Vec<Handle<StandardMaterial>>,
    dim: Vec<Handle<StandardMaterial>>,
}

const PAD_LED_X: f32 = 0.74;
const PAD_LED_Y: [f32; 4] = [0.105, 0.035, -0.035, -0.105];

// ===========================================================================
// Room shell
// ===========================================================================

fn build_room(commands: &mut Commands, meshes: &mut Assets<Mesh>, h: &VisualHandles) {
    let id = Quat::IDENTITY;

    // Floor and ceiling.
    let floor_mesh = meshes.add(Plane3d::default().mesh().size(19.2, 11.2));
    add_mesh(commands, floor_mesh, h.floor.clone(), None, Vec3::new(0.0, 0.0, 0.5), id);
    let ceil_mesh = meshes.add(Plane3d::default().mesh().size(19.2, 11.2));
    add_mesh(commands, ceil_mesh, h.ceiling.clone(), None, Vec3::new(0.0, ROOM_H, 0.5), Quat::from_rotation_x(PI));

    // Back and front walls.
    add_box(commands, meshes, &h.wall, None, Vec3::new(0.0, ROOM_H * 0.5, -5.12), id, Vec3::new(19.48, ROOM_H, 0.24));
    add_box(commands, meshes, &h.wall, None, Vec3::new(0.0, ROOM_H * 0.5, 6.12), id, Vec3::new(19.48, ROOM_H, 0.24));
    // Left wall (solid).
    add_box(commands, meshes, &h.wall_side, None, Vec3::new(-9.62, ROOM_H * 0.5, 0.5), id, Vec3::new(0.24, ROOM_H, 11.48));

    // Right wall in four pieces around the turbine-hall window:
    // opening z in [-3.4, -0.6], y in [1.40, 2.98].
    add_box(commands, meshes, &h.wall_side, None, Vec3::new(9.62, 0.70, 0.5), id, Vec3::new(0.24, 1.40, 11.48));
    add_box(commands, meshes, &h.wall_side, None, Vec3::new(9.62, 4.04, 0.5), id, Vec3::new(0.24, 2.12, 11.48));
    add_box(commands, meshes, &h.wall_side, None, Vec3::new(9.62, 2.19, -4.32), id, Vec3::new(0.24, 1.58, 1.84));
    add_box(commands, meshes, &h.wall_side, None, Vec3::new(9.62, 2.19, 2.82), id, Vec3::new(0.24, 1.58, 6.84));

    // Painted dado band, chair rail and baseboard.
    let band = 1.55_f32;
    let band_y = 0.775_f32;
    add_box(commands, meshes, &h.dado, None, Vec3::new(0.0, band_y, -4.995), id, Vec3::new(19.0, band, 0.03));
    add_box(commands, meshes, &h.dado, None, Vec3::new(0.0, band_y, 5.995), id, Vec3::new(19.0, band, 0.03));
    add_box(commands, meshes, &h.dado_side, None, Vec3::new(-9.495, band_y, 0.5), id, Vec3::new(0.03, band, 11.0));
    add_box(commands, meshes, &h.dado_side, None, Vec3::new(9.495, band_y, 0.5), id, Vec3::new(0.03, band, 11.0));
    let rail_y = 1.62_f32;
    add_box(commands, meshes, &h.wood, None, Vec3::new(0.0, rail_y, -4.975), id, Vec3::new(19.0, 0.075, 0.055));
    add_box(commands, meshes, &h.wood, None, Vec3::new(0.0, rail_y, 5.975), id, Vec3::new(19.0, 0.075, 0.055));
    add_box(commands, meshes, &h.wood, None, Vec3::new(-9.475, rail_y, 0.5), id, Vec3::new(0.055, 0.075, 11.0));
    add_box(commands, meshes, &h.wood, None, Vec3::new(9.475, rail_y, 0.5), id, Vec3::new(0.055, 0.075, 11.0));
    let base_y = 0.08_f32;
    add_box(commands, meshes, &h.black, None, Vec3::new(0.0, base_y, -4.98), id, Vec3::new(19.0, 0.16, 0.05));
    add_box(commands, meshes, &h.black, None, Vec3::new(0.0, base_y, 5.98), id, Vec3::new(19.0, 0.16, 0.05));
    add_box(commands, meshes, &h.black, None, Vec3::new(-9.48, base_y, 0.5), id, Vec3::new(0.05, 0.16, 11.0));
    add_box(commands, meshes, &h.black, None, Vec3::new(9.48, base_y, 0.5), id, Vec3::new(0.05, 0.16, 11.0));

    // Ceiling cross beams and four long beams.
    for z in [-2.8_f32, -0.4, 2.0, 4.4] {
        add_box(commands, meshes, &h.concrete, None, Vec3::new(0.0, ROOM_H - 0.16, z), id, Vec3::new(19.0, 0.28, 0.22));
    }
    for x in [-5.2_f32, -1.8, 1.8, 5.2] {
        add_box(commands, meshes, &h.concrete, None, Vec3::new(x, ROOM_H - 0.13, 0.5), id, Vec3::new(0.20, 0.22, 11.0));
    }

    // Pipes below the ceiling along the back wall and down the left rear corner.
    let along_x = Quat::from_rotation_z(FRAC_PI_2);
    add_cyl(commands, meshes, &h.steel_light, None, Vec3::new(0.0, ROOM_H - 0.58, -4.86), along_x, 0.065, 18.9);
    add_cyl(commands, meshes, &h.paint_red, None, Vec3::new(0.0, ROOM_H - 0.43, -4.88), along_x, 0.048, 18.9);
    add_cyl(commands, meshes, &h.steel_light, None, Vec3::new(-9.30, ROOM_H * 0.5, -4.82), id, 0.07, ROOM_H);
    add_cyl(commands, meshes, &h.paint_yellow, None, Vec3::new(-9.12, ROOM_H * 0.5, -4.85), id, 0.04, ROOM_H);
    // Pipe brackets.
    for x in [-7.8_f32, -3.9, 0.0, 3.9, 7.8] {
        add_box(commands, meshes, &h.steel_dark, None, Vec3::new(x, ROOM_H - 0.52, -4.90), id, Vec3::new(0.06, 0.42, 0.13));
    }
}

// ===========================================================================
// Operator console
// ===========================================================================

fn build_console(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    fonts: &Fonts,
    h: &VisualHandles,
) -> Entity {
    let console_tf = crate::game::console_transform();
    let console = commands
        .spawn((
            Transform::from_translation(console_tf.translation).with_rotation(console_tf.rotation),
            Visibility::default(),
        ))
        .id();
    let id = Quat::IDENTITY;

    // Sloped top slab, back riser, side cheeks, front trim.
    add_box(commands, meshes, &h.enamel_top, Some(console), Vec3::new(0.0, -0.055, 0.0), id, Vec3::new(8.92, 0.11, 0.70));
    add_box(commands, meshes, &h.enamel_top, Some(console), Vec3::new(0.0, 0.085, -0.345), id, Vec3::new(8.92, 0.17, 0.05));
    add_box(commands, meshes, &h.steel_dark, Some(console), Vec3::new(-4.46, -0.065, 0.0), id, Vec3::new(0.06, 0.15, 0.74));
    add_box(commands, meshes, &h.steel_dark, Some(console), Vec3::new(4.46, -0.065, 0.0), id, Vec3::new(0.06, 0.15, 0.74));
    add_box(commands, meshes, &h.steel_light, Some(console), Vec3::new(0.0, -0.006, 0.352), id, Vec3::new(8.92, 0.028, 0.03));

    // Front fascia reaching the floor.
    add_box(commands, meshes, &h.panel, None, Vec3::new(0.0, 0.665, -3.80), id, Vec3::new(8.92, 1.33, 0.10));
    add_box(commands, meshes, &h.black, None, Vec3::new(0.0, 0.05, -3.76), id, Vec3::new(8.92, 0.10, 0.05));
    for x in [-4.42_f32, -1.48, 1.48, 4.42] {
        add_box(commands, meshes, &h.steel_dark, None, Vec3::new(x, 0.68, -3.742), id, Vec3::new(0.035, 1.28, 0.03));
    }

    // Fascia instrument strip behind each pad.
    let mut pad_seed = 300u32;
    for station in Station::ALL {
        pad_seed += 13;
        let (sx, tone) = match station {
            Station::Siur => (-3.05_f32, 0),
            Station::Coolant => (0.0, 1),
            Station::Siut => (3.05, 2),
        };
        // Instrument sub-panel on the vertical fascia.
        add_box(commands, meshes, &h.black, None, Vec3::new(sx, 0.86, -3.735), id, Vec3::new(2.58, 0.52, 0.03));
        // A row of status lamps and two toggle banks on the strip.
        for k in 0..7 {
            let lx = sx - 1.05 + k as f32 * 0.17;
            let mat = if k % 3 == 0 { &h.led_on[tone + 1] } else { &h.led_off[tone + 1] };
            add_sphere(commands, meshes, mat, None, Vec3::new(lx, 1.02, -3.712), id, 0.022);
        }
        for k in 0..9 {
            let lx = sx - 1.04 + k as f32 * 0.26;
            add_box(commands, meshes, &h.steel_light, None, Vec3::new(lx, 0.80, -3.708), id, Vec3::new(0.035, 0.11, 0.035));
            add_box(commands, meshes, &h.steel_dark, None, Vec3::new(lx, 0.80, -3.705), id, Vec3::new(0.05, 0.03, 0.03));
        }
        // Station name plate on the fascia above the strip.
        let plate_mat = image_mat(materials, images, make_station_plate(fonts, station, tone as u32 * 7 + 3), false, 0.22);
        add_plate(commands, meshes, &plate_mat, None, Vec3::new(sx, 1.175, -3.742), id, 2.56, 0.13);

        // Pad block, face plate and LEDs on the sloped surface.
        add_box(commands, meshes, &h.pad_block, Some(console), Vec3::new(sx, 0.055, 0.1425), id, Vec3::new(2.64, 0.055, 0.285));
        let face_mat = image_mat(materials, images, make_pad_face(fonts, station, pad_seed), false, 0.14);
        let face_rot = Quat::from_rotation_x(-FRAC_PI_2);
        add_plate(commands, meshes, &face_mat, Some(console), pad_local(station, Vec3::new(0.0, -0.015, 0.004)), face_rot, 2.64, 0.39);
        // Corner screws.
        for (lx, ly) in [(-1.25_f32, 0.16_f32), (1.25, 0.16), (-1.25, -0.17), (1.25, -0.17)] {
            let p = pad_local(station, Vec3::new(lx, ly, 0.006));
            add_sphere(commands, meshes, &h.steel_light, Some(console), p, id, 0.011);
        }
        // Physical LEDs.
        let led_colors: [u8; 4] = match station {
            Station::Siur => [0, 1, 1, 2],
            Station::Coolant => [1, 1, 1, 1],
            Station::Siut => [1, 1, 1, 1],
        };
        for (idx, y) in PAD_LED_Y.iter().enumerate() {
            let p = pad_local(station, Vec3::new(PAD_LED_X, *y, 0.011));
            let e = add_sphere(commands, meshes, &h.led_off[led_colors[idx] as usize], Some(console), p, id, 0.0135);
            commands.entity(e).insert(PadLed {
                pad: tone as u8,
                idx: idx as u8,
                color: led_colors[idx],
            });
        }
    }

    // ---- AZ-5 mushroom on the SIUR pad --------------------------------
    let az_base = pad_local(Station::Siur, Vec3::new(-0.93, -0.015, 0.0));
    add_cyl(commands, meshes, &h.paint_yellow, Some(console), Vec3::new(az_base.x, az_base.y + 0.014, az_base.z), id, 0.085, 0.028);
    let torus = meshes.add(Torus::new(0.070, 0.092));
    add_mesh(commands, torus, h.steel_dark.clone(), Some(console), Vec3::new(az_base.x, az_base.y + 0.034, az_base.z), Quat::from_rotation_x(FRAC_PI_2));
    let stem = add_cyl(commands, meshes, &h.steel_light, Some(console), Vec3::new(az_base.x, az_base.y + 0.045, az_base.z), id, 0.028, 0.04);
    let _ = stem;
    let cap = add_sphere(commands, meshes, &h.az_off, Some(console), Vec3::new(az_base.x, az_base.y + 0.066, az_base.z), id, 0.066);
    commands.entity(cap).insert((AzLamp, Transform::from_xyz(az_base.x, az_base.y + 0.066, az_base.z).with_rotation(id).with_scale(Vec3::new(1.0, 0.62, 1.0))));

    // ---- Six desk gauges in the back strip ------------------------------
    let gauges = [
        (GaugeId::ThermalPct, -0.95_f32),
        (GaugeId::DrumPress, -0.57),
        (GaugeId::FuelTemp, -0.19),
        (GaugeId::DrumLevel, 0.19),
        (GaugeId::FlowPct, 0.57),
        (GaugeId::ElecMw, 0.95),
    ];
    for (k, (gid, x)) in gauges.iter().enumerate() {
        let z = -0.185_f32;
        let gy = 0.105_f32;
        add_cyl(commands, meshes, &h.housing_wall, Some(console), Vec3::new(*x, 0.052, z), id, 0.118, 0.104);
        let dial_root = commands
            .spawn((
                Transform::from_xyz(*x, gy + 0.002, z).with_rotation(Quat::from_rotation_x(-FRAC_PI_2)),
                Visibility::default(),
                ChildOf(console),
            ))
            .id();
        let spec = gauge_spec(*gid);
        let face_mat = image_mat(materials, images, gfx::make_dial(fonts, &spec, 900 + *gid as u32), false, 0.10);
        let face_mesh = meshes.add(Rectangle::new(0.212, 0.212));
        add_mesh(commands, face_mesh, face_mat, Some(dial_root), Vec3::ZERO, id);
        let bezel = meshes.add(Torus::new(0.104, 0.119));
        add_mesh(commands, bezel, h.steel_dark.clone(), Some(dial_root), Vec3::new(0.0, 0.0, 0.005), Quat::from_rotation_x(FRAC_PI_2));
        // Glass cover.
        let cover_mat = materials.add(StandardMaterial {
            base_color: Color::srgba(0.7, 0.8, 0.85, 0.08),
            perceptual_roughness: 0.03,
            metallic: 0.1,
            alpha_mode: AlphaMode::Blend,
            ..default()
        });
        let cover = meshes.add(Circle::new(0.104));
        add_mesh(commands, cover, cover_mat, Some(dial_root), Vec3::new(0.0, 0.0, 0.016), id);
        // Needle.
        let needle_mesh = meshes.add(Cuboid::new(0.008, 0.086, 0.004));
        let needle = add_mesh(commands, needle_mesh, h.black.clone(), Some(dial_root), Vec3::new(0.0, 0.033, 0.010), id);
        commands.entity(needle).insert((Needle(*gid), NotShadowCaster));
        let hub = meshes.add(Cylinder::new(0.012, 0.01));
        add_mesh(commands, hub, h.steel_dark.clone(), Some(dial_root), Vec3::new(0.0, 0.0, 0.012), Quat::from_rotation_x(FRAC_PI_2));
        let _ = k;
    }

    // ---- Pilot lamps along the back riser --------------------------------
    let pilots = [
        (PilotKind::AzActive, -1.20_f32, 0),
        (PilotKind::PowerHigh, 1.20_f32, 2),
        (PilotKind::FlowOk, 1.40_f32, 1),
    ];
    for (kind, x, color) in pilots {
        add_cyl(commands, meshes, &h.steel_dark, Some(console), Vec3::new(x, 0.175, -0.30), Quat::from_rotation_x(-0.5), 0.03, 0.03);
        let e = add_sphere(commands, meshes, &h.led_off[color], Some(console), Vec3::new(x, 0.186, -0.272), id, 0.022);
        commands.entity(e).insert(PilotLamp { kind, color: color as u8 });
    }

    console
}

// ===========================================================================
// Wall mimic panel
// ===========================================================================

#[allow(clippy::too_many_arguments)]
fn build_mimic(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    fonts: &Fonts,
    h: &VisualHandles,
    core_screen_mat: Handle<StandardMaterial>,
    tile_mats: &AnnunTileMats,
) {
    let id = Quat::IDENTITY;

    // Panel backing and heavy trim.
    add_box(commands, meshes, &h.panel, None, Vec3::new(0.0, 2.76, -4.955), id, Vec3::new(7.9, 2.18, 0.09));
    add_box(commands, meshes, &h.steel_dark, None, Vec3::new(-3.97, 2.76, -4.90), id, Vec3::new(0.08, 2.26, 0.12));
    add_box(commands, meshes, &h.steel_dark, None, Vec3::new(3.97, 2.76, -4.90), id, Vec3::new(0.08, 2.26, 0.12));
    add_box(commands, meshes, &h.steel_dark, None, Vec3::new(0.0, 3.87, -4.915), id, Vec3::new(8.06, 0.08, 0.18));
    add_box(commands, meshes, &h.steel_dark, None, Vec3::new(0.0, 1.65, -4.915), id, Vec3::new(8.06, 0.08, 0.18));
    // White painted wall band above the panel to seat it visually.
    add_box(commands, meshes, &h.concrete, None, Vec3::new(0.0, 1.58, -4.99), id, Vec3::new(7.9, 0.13, 0.03));

    // Header plate.
    let header = image_mat(materials, images, make_header_plate(fonts), false, 0.42);
    add_plate(commands, meshes, &header, None, Vec3::new(0.0, 3.705, -4.903), id, 7.56, 0.17);

    // Annunciator banks 2 x 5 on each side.
    for block in 0..2usize {
        let bx = if block == 0 { -3.02_f32 } else { 3.02_f32 };
        add_box(commands, meshes, &h.black, None, Vec3::new(bx, 2.90, -4.888), id, Vec3::new(1.06, 1.06, 0.04));
        for row in 0..5usize {
            for col in 0..2usize {
                let index = if block == 0 { row * 2 + col } else { 10 + row * 2 + col };
                let x = bx - 0.25 + col as f32 * 0.50;
                let y = 3.155 - row as f32 * 0.17;
                let mesh = meshes.add(Rectangle::new(0.47, 0.15));
                let e = add_mesh(commands, mesh, tile_mats.off[index].clone(), None, Vec3::new(x, y, -4.862), id);
                commands.entity(e).insert((AnnunTile { index }, NotShadowCaster));
            }
        }
        let bank = if block == 0 { "ALARM ANNUNCIATOR · BANK A" } else { "ALARM ANNUNCIATOR · BANK B" };
        let label = image_mat(materials, images, make_label_plate(fonts, bank, 512, 30, 10.0, gfx::CREAM_DIM, 18), false, 0.16);
        add_plate(commands, meshes, &label, None, Vec3::new(bx, 2.30, -4.90), id, 0.96, 0.056);
    }

    // ---- Core map ---------------------------------------------------------
    add_box(commands, meshes, &h.steel_dark, None, Vec3::new(-1.25, 2.80, -4.885), id, Vec3::new(1.46, 1.46, 0.055));
    add_plate(commands, meshes, &core_screen_mat, None, Vec3::new(-1.25, 2.80, -4.852), id, 1.34, 1.34);
    let core_label = image_mat(materials, images, make_label_plate(fonts, "CORE MAP · FLUX SHAPE & ROD BANKS", 512, 30, 10.0, gfx::CREAM_DIM, 18), false, 0.16);
    add_plate(commands, meshes, &core_label, None, Vec3::new(-1.25, 2.03, -4.90), id, 1.30, 0.076);
    // Small corner screws on the core frame.
    for (dx, dy) in [(-0.66_f32, 0.66_f32), (0.66, 0.66), (-0.66, -0.66), (0.66, -0.66)] {
        add_sphere(commands, meshes, &h.steel_light, None, Vec3::new(-1.25 + dx, 2.80 + dy, -4.855), id, 0.016);
    }

    // ---- Synchroscope -----------------------------------------------------
    let sx = 0.20_f32;
    let sy = 2.76_f32;
    let face_z = -4.842_f32;
    add_cyl(commands, meshes, &h.housing_wall, None, Vec3::new(sx, sy, -4.88), Quat::from_rotation_x(FRAC_PI_2), 0.48, 0.07);
    let synchro_mat = image_mat(materials, images, gfx::make_synchro_dial(fonts, 512, 77), false, 0.16);
    add_plate(commands, meshes, &synchro_mat, None, Vec3::new(sx, sy, face_z), id, 0.90, 0.90);
    let bezel = meshes.add(Torus::new(0.44, 0.49));
    add_mesh(commands, bezel, h.steel_dark.clone(), None, Vec3::new(sx, sy, face_z + 0.006), Quat::from_rotation_x(FRAC_PI_2));
    let rotor = add_box(commands, meshes, &h.black, None, Vec3::new(sx, sy, face_z + 0.012), id, Vec3::new(0.024, 0.82, 0.006));
    commands.entity(rotor).insert((SynchroRotor, NotShadowCaster));
    let syn_label = image_mat(materials, images, make_label_plate(fonts, "SYNCHROSCOPE · TG-1 TO GRID", 512, 30, 10.0, gfx::CREAM_DIM, 18), false, 0.16);
    add_plate(commands, meshes, &syn_label, None, Vec3::new(sx, 2.19, -4.90), id, 0.92, 0.054);

    // ---- Clock ------------------------------------------------------------
    let cx = 1.32_f32;
    let cy = 2.76_f32;
    add_cyl(commands, meshes, &h.housing_wall, None, Vec3::new(cx, cy, -4.88), Quat::from_rotation_x(FRAC_PI_2), 0.265, 0.07);
    let clock_mat = image_mat(materials, images, gfx::make_clock_face(fonts, 384, 13), false, 0.14);
    add_plate(commands, meshes, &clock_mat, None, Vec3::new(cx, cy, face_z), id, 0.46, 0.46);
    let bezel2 = meshes.add(Torus::new(0.23, 0.268));
    add_mesh(commands, bezel2, h.steel_dark.clone(), None, Vec3::new(cx, cy, face_z + 0.006), Quat::from_rotation_x(FRAC_PI_2));
    let clock_root = commands
        .spawn((Transform::from_xyz(cx, cy, face_z + 0.012), Visibility::default()))
        .id();
    let hour_mesh = meshes.add(Cuboid::new(0.024, 0.11, 0.005));
    let hour = add_mesh(commands, hour_mesh, h.black.clone(), Some(clock_root), Vec3::new(0.0, 0.042, 0.0), id);
    commands.entity(hour).insert((ClockHand { which: 0 }, NotShadowCaster));
    let minute_mesh = meshes.add(Cuboid::new(0.016, 0.165, 0.005));
    let minute = add_mesh(commands, minute_mesh, h.black.clone(), Some(clock_root), Vec3::new(0.0, 0.064, 0.003), id);
    commands.entity(minute).insert((ClockHand { which: 1 }, NotShadowCaster));
    let sec_mesh = meshes.add(Cuboid::new(0.007, 0.18, 0.004));
    let sec = add_mesh(commands, sec_mesh, h.paint_red.clone(), Some(clock_root), Vec3::new(0.0, 0.072, 0.006), id);
    commands.entity(sec).insert((ClockHand { which: 2 }, NotShadowCaster));
    let hub = meshes.add(Cylinder::new(0.02, 0.02));
    add_mesh(commands, hub, h.steel_dark.clone(), Some(clock_root), Vec3::new(0.0, 0.0, 0.008), Quat::from_rotation_x(FRAC_PI_2));

    // ---- Two wall dials between clock and the right annunciator bank ------
    let wall_dials = [(GaugeId::GridFreq, 2.05_f32, 2.95_f32), (GaugeId::SteamFlow, 2.05, 2.15)];
    for (gid, x, y) in wall_dials {
        add_cyl(commands, meshes, &h.housing_wall, None, Vec3::new(x, y, -4.88), Quat::from_rotation_x(FRAC_PI_2), 0.255, 0.07);
        let root = commands
            .spawn((Transform::from_xyz(x, y, face_z - 0.002), Visibility::default()))
            .id();
        let spec = gauge_spec(gid);
        let face_mat = image_mat(materials, images, gfx::make_dial(fonts, &spec, 1200 + gid as u32), false, 0.14);
        let fm = meshes.add(Rectangle::new(0.44, 0.44));
        add_mesh(commands, fm, face_mat, Some(root), Vec3::ZERO, id);
        let bz = meshes.add(Torus::new(0.215, 0.252));
        add_mesh(commands, bz, h.steel_dark.clone(), Some(root), Vec3::new(0.0, 0.0, 0.006), Quat::from_rotation_x(FRAC_PI_2));
        let nm = meshes.add(Cuboid::new(0.010, 0.155, 0.005));
        let needle = add_mesh(commands, nm, h.black.clone(), Some(root), Vec3::new(0.0, 0.06, 0.012), id);
        commands.entity(needle).insert((Needle(gid), NotShadowCaster));
        let hm = meshes.add(Cylinder::new(0.018, 0.014));
        add_mesh(commands, hm, h.steel_dark.clone(), Some(root), Vec3::new(0.0, 0.0, 0.012), Quat::from_rotation_x(FRAC_PI_2));
    }

    // Bottom row of small indicator lamps on the panel lip.
    for k in 0..14 {
        let x = -3.6 + k as f32 * 0.55;
        let color = if k % 4 == 1 { 2 } else if k % 3 == 0 { 1 } else { 3 };
        add_sphere(commands, meshes, &h.led_on[color], None, Vec3::new(x, 1.60, -4.885), id, 0.022);
    }
    // ---- Switchgear wing panels filling the rest of the back wall --------
    for (side, bus, seed) in [(-1.0_f32, "6 kV SWITCHGEAR · BUS A", 61u32), (1.0, "6 kV SWITCHGEAR · BUS B", 73)] {
        let wx = side * 5.80;
        add_box(commands, meshes, &h.panel, None, Vec3::new(wx, 2.76, -4.955), id, Vec3::new(3.20, 2.18, 0.09));
        add_box(commands, meshes, &h.steel_dark, None, Vec3::new(wx, 3.87, -4.915), id, Vec3::new(3.36, 0.08, 0.18));
        add_box(commands, meshes, &h.steel_dark, None, Vec3::new(wx, 1.65, -4.915), id, Vec3::new(3.36, 0.08, 0.18));
        add_box(commands, meshes, &h.steel_dark, None, Vec3::new(side * 4.16, 2.76, -4.90), id, Vec3::new(0.08, 2.26, 0.12));
        add_box(commands, meshes, &h.steel_dark, None, Vec3::new(side * 7.44, 2.76, -4.90), id, Vec3::new(0.08, 2.26, 0.12));
        add_box(commands, meshes, &h.black, None, Vec3::new(wx, 2.74, -4.888), id, Vec3::new(2.94, 1.58, 0.035));
        // Breaker rows with status lamps.
        for r in 0..4usize {
            let y = 3.24 - r as f32 * 0.36;
            for c in 0..8usize {
                let x = wx + (c as f32 - 3.5) * 0.34;
                add_box(commands, meshes, &h.steel_light, None, Vec3::new(x, y, -4.858), id, Vec3::new(0.06, 0.13, 0.035));
                add_box(commands, meshes, &h.steel_dark, None, Vec3::new(x, y, -4.838), id, Vec3::new(0.085, 0.035, 0.03));
                let col = if (r + c + (side > 0.0) as usize) % 4 == 0 { 1 } else if (r * 3 + c) % 5 == 0 { 2 } else { 3 };
                add_sphere(commands, meshes, &h.led_on[col], None, Vec3::new(x, y - 0.13, -4.845), id, 0.021);
            }
        }
        let lab = image_mat(materials, images, make_label_plate(fonts, bus, 512, 30, 10.0, gfx::CREAM_DIM, seed), false, 0.16);
        add_plate(commands, meshes, &lab, None, Vec3::new(wx, 3.68, -4.90), id, 2.40, 0.10);
    }
    let _ = (h.red_lamp.clone(), h.lamp_glow.clone());
}

// ===========================================================================
// Blast doors
// ===========================================================================

fn build_doors(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    fonts: &Fonts,
    h: &VisualHandles,
) {
    spawn_door(commands, meshes, materials, images, fonts, h, -ROOM_HW, -2.4, 1.0, "BLAST DOOR 4-A", "UNIT 4 · HALL ACCESS", 5);
    spawn_door(commands, meshes, materials, images, fonts, h, ROOM_HW, 2.8, -1.0, "BLAST DOOR 4-B", "UNIT 4 · ADMIN ACCESS", 9);
}

#[allow(clippy::too_many_arguments)]
fn spawn_door(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    fonts: &Fonts,
    h: &VisualHandles,
    wall_x: f32,
    z: f32,
    facing: f32,
    title: &str,
    sub: &str,
    seed: u32,
) {
    let id = Quat::IDENTITY;
    let root = commands
        .spawn((
            Transform::from_xyz(wall_x, 0.0, z).with_rotation(Quat::from_rotation_y(facing * FRAC_PI_2)),
            Visibility::default(),
        ))
        .id();

    // Steel frame.
    add_box(commands, meshes, &h.steel_dark, Some(root), Vec3::new(-0.97, 1.30, 0.03), id, Vec3::new(0.16, 2.60, 0.20));
    add_box(commands, meshes, &h.steel_dark, Some(root), Vec3::new(0.97, 1.30, 0.03), id, Vec3::new(0.16, 2.60, 0.20));
    add_box(commands, meshes, &h.steel_dark, Some(root), Vec3::new(0.0, 2.66, 0.03), id, Vec3::new(2.10, 0.18, 0.20));
    // Hazard stripe across the lintel.
    add_box(commands, meshes, &h.paint_yellow, Some(root), Vec3::new(0.0, 2.47, 0.125), id, Vec3::new(1.80, 0.05, 0.012));

    // Door slab and painted face.
    add_box(commands, meshes, &h.steel_dark, Some(root), Vec3::new(0.0, 1.25, 0.06), id, Vec3::new(1.76, 2.34, 0.11));
    let face = image_mat(materials, images, make_door_face(fonts, title, sub, seed), false, 0.07);
    add_plate(commands, meshes, &face, Some(root), Vec3::new(0.0, 1.25, 0.118), id, 1.76, 2.34);

    // Hinges on the left jamb.
    for y in [0.32_f32, 1.25, 2.18] {
        add_box(commands, meshes, &h.steel_light, Some(root), Vec3::new(-0.90, y, 0.125), id, Vec3::new(0.11, 0.18, 0.05));
        add_cyl(commands, meshes, &h.steel_dark, Some(root), Vec3::new(-0.90, y, 0.155), id, 0.022, 0.17);
    }

    // Locking wheel.
    let wheel_z = 0.175;
    let rim = meshes.add(Torus::new(0.195, 0.238));
    add_mesh(commands, rim, h.steel_light.clone(), Some(root), Vec3::new(0.0, 1.22, wheel_z), Quat::from_rotation_x(FRAC_PI_2));
    for k in 0..4 {
        let ang = k as f32 * FRAC_PI_4;
        let spoke = meshes.add(Cuboid::new(0.40, 0.03, 0.028));
        add_mesh(commands, spoke, h.steel_light.clone(), Some(root), Vec3::new(0.0, 1.22, wheel_z), Quat::from_rotation_z(ang));
    }
    add_cyl(commands, meshes, &h.steel_dark, Some(root), Vec3::new(0.0, 1.22, 0.15), Quat::from_rotation_x(FRAC_PI_2), 0.06, 0.09);
    add_sphere(commands, meshes, &h.steel_light, Some(root), Vec3::new(0.0, 1.22, wheel_z + 0.02), id, 0.045);

    // Bolts around the frame.
    for y in [0.28_f32, 0.92, 1.56, 2.20] {
        add_sphere(commands, meshes, &h.steel_light, Some(root), Vec3::new(-0.97, y, 0.132), id, 0.022);
        add_sphere(commands, meshes, &h.steel_light, Some(root), Vec3::new(0.97, y, 0.132), id, 0.022);
    }

    // Lock lamp above the lintel.
    add_box(commands, meshes, &h.black, Some(root), Vec3::new(0.0, 2.86, 0.07), id, Vec3::new(0.36, 0.14, 0.10));
    add_box(commands, meshes, &h.red_lamp, Some(root), Vec3::new(0.0, 2.86, 0.126), id, Vec3::new(0.20, 0.055, 0.016));
    let lock_plate = image_mat(materials, images, make_label_plate(fonts, "SECURITY LOCKDOWN · DOOR BOLTED", 512, 30, 10.0, [244, 170, 90, 255], 20), false, 0.4);
    add_plate(commands, meshes, &lock_plate, Some(root), Vec3::new(0.0, 3.12, 0.035), id, 0.98, 0.06);

    // A red rotating-beacon style pilot beside the frame.
    add_cyl(commands, meshes, &h.steel_dark, Some(root), Vec3::new(1.22, 2.2, 0.03), Quat::from_rotation_x(FRAC_PI_2), 0.05, 0.03);
    add_sphere(commands, meshes, &h.red_lamp, Some(root), Vec3::new(1.22, 2.2, 0.075), id, 0.042);
}

// ===========================================================================
// Window and static turbine hall
// ===========================================================================

fn build_window(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    h: &VisualHandles,
) {
    let id = Quat::IDENTITY;
    let root = commands
        .spawn((
            Transform::from_xyz(ROOM_HW, 2.19, -2.0).with_rotation(Quat::from_rotation_y(-FRAC_PI_2)),
            Visibility::default(),
        ))
        .id();
    // Frame: outer bars, sill, mullions and a transom.
    add_box(commands, meshes, &h.housing_wall, Some(root), Vec3::new(0.0, 0.80, 0.02), id, Vec3::new(2.98, 0.10, 0.30));
    add_box(commands, meshes, &h.housing_wall, Some(root), Vec3::new(0.0, -0.81, 0.07), id, Vec3::new(3.02, 0.10, 0.40));
    add_box(commands, meshes, &h.housing_wall, Some(root), Vec3::new(-1.46, 0.0, 0.02), id, Vec3::new(0.12, 1.60, 0.30));
    add_box(commands, meshes, &h.housing_wall, Some(root), Vec3::new(1.46, 0.0, 0.02), id, Vec3::new(0.12, 1.60, 0.30));
    for x in [-0.48_f32, 0.48] {
        add_box(commands, meshes, &h.housing_wall, Some(root), Vec3::new(x, 0.0, 0.01), id, Vec3::new(0.055, 1.54, 0.10));
    }
    add_box(commands, meshes, &h.housing_wall, Some(root), Vec3::new(0.0, 0.34, 0.01), id, Vec3::new(2.86, 0.045, 0.09));
    let glass_mesh = meshes.add(Rectangle::new(2.82, 1.56));
    let glass_e = add_mesh(commands, glass_mesh, h.glass.clone(), Some(root), Vec3::new(0.0, 0.0, 0.0), id);
    commands.entity(glass_e).insert(NotShadowCaster);
    // Window latches.
    for x in [-0.7_f32, 0.7] {
        add_box(commands, meshes, &h.steel_light, Some(root), Vec3::new(x, 0.0, 0.07), id, Vec3::new(0.05, 0.14, 0.05));
    }

    // ---- Static turbine hall beyond the glass. Nothing here is simulated. --
    // The hall sits outside the bigger east wall: everything is shifted +3 m in X.
    let hall_floor_y = -1.6_f32;
    add_box(commands, meshes, &h.concrete, None, Vec3::new(13.4, hall_floor_y - 0.1, -2.0), id, Vec3::new(7.4, 0.2, 14.0));
    add_box(commands, meshes, &h.concrete, None, Vec3::new(16.7, 2.8, -2.0), id, Vec3::new(0.4, 9.0, 14.0));
    add_box(commands, meshes, &h.concrete, None, Vec3::new(13.4, 7.3, -2.0), id, Vec3::new(7.4, 0.2, 14.0));
    // Columns.
    for z in [-7.4_f32, -4.6, -1.8, 1.0, 3.8] {
        for x in [11.15_f32, 14.9] {
            add_box(commands, meshes, &h.panel, None, Vec3::new(x, 2.85, z), id, Vec3::new(0.32, 8.9, 0.32));
        }
        // Roof trusses.
        add_box(commands, meshes, &h.steel_dark, None, Vec3::new(13.4, 6.9, z), id, Vec3::new(4.2, 0.22, 0.16));
    }
    // Turbine pedestal and train (axis along Z).
    let tx = 13.0_f32;
    let shaft_y = 0.55_f32;
    add_box(commands, meshes, &h.concrete, None, Vec3::new(tx, -0.7, -0.4), id, Vec3::new(2.0, 1.8, 9.4));
    let along_z = Quat::from_rotation_x(FRAC_PI_2);
    add_cyl(commands, meshes, &h.steel_light, None, Vec3::new(tx, shaft_y + 0.15, -4.0), along_z, 0.72, 2.2);
    add_cyl(commands, meshes, &h.steel_light, None, Vec3::new(tx, shaft_y + 0.28, -1.7), along_z, 1.02, 2.6);
    add_cyl(commands, meshes, &h.lamp_housing, None, Vec3::new(tx, shaft_y + 0.12, 1.2), along_z, 0.80, 2.8);
    add_cyl(commands, meshes, &h.steel_dark, None, Vec3::new(tx, shaft_y + 0.12, 3.1), along_z, 0.42, 1.0);
    add_cyl(commands, meshes, &h.steel_dark, None, Vec3::new(tx, shaft_y + 0.12, -5.6), along_z, 0.28, 1.2);
    // Condenser boxes below.
    for z in [-2.6_f32, 0.2] {
        add_box(commands, meshes, &h.steel_dark, None, Vec3::new(tx - 0.9, -0.2, z), id, Vec3::new(1.0, 1.4, 2.2));
    }
    // Main steam pipes running overhead.
    let along_x = Quat::from_rotation_z(FRAC_PI_2);
    add_cyl(commands, meshes, &h.steel_light, None, Vec3::new(13.0, 4.6, -4.4), along_x, 0.24, 6.8);
    add_cyl(commands, meshes, &h.paint_red, None, Vec3::new(13.0, 4.1, -4.0), along_x, 0.14, 6.8);
    add_cyl(commands, meshes, &h.steel_light, None, Vec3::new(11.9, 5.6, -4.4), along_z, 0.24, 3.0);
    add_cyl(commands, meshes, &h.steel_light, None, Vec3::new(14.6, 4.6, -4.4), along_z, 0.20, 5.0);
    // Walkway and railing near the window.
    add_box(commands, meshes, &h.steel_dark, None, Vec3::new(10.4, 0.45, -2.0), id, Vec3::new(1.1, 0.08, 12.0));
    for k in 0..9 {
        let z = -7.2 + k as f32 * 1.35;
        add_cyl(commands, meshes, &h.steel_dark, None, Vec3::new(9.92, 1.02, z), id, 0.028, 1.05);
    }
    add_cyl(commands, meshes, &h.paint_yellow, None, Vec3::new(9.92, 1.55, -2.0), along_z, 0.032, 11.2);
    add_cyl(commands, meshes, &h.paint_yellow, None, Vec3::new(9.92, 1.05, -2.0), along_z, 0.024, 11.2);
    // Ladder on a column.
    for k in 0..9 {
        add_box(commands, meshes, &h.steel_light, None, Vec3::new(10.82, -0.7 + k as f32 * 0.42, -4.6), id, Vec3::new(0.04, 0.035, 0.5));
    }
    for dz in [-0.25_f32, 0.25] {
        add_box(commands, meshes, &h.steel_light, None, Vec3::new(10.82, 1.0, -4.6 + dz), id, Vec3::new(0.04, 4.2, 0.035));
    }
    // Sodium lamps, static and bright.
    for (lx, ly, lz) in [(12.0_f32, 5.3_f32, -3.4_f32), (12.2, 5.3, 1.2), (15.2, 5.0, -1.0)] {
        add_box(commands, meshes, &h.lamp_housing, None, Vec3::new(lx, ly + 0.16, lz), id, Vec3::new(0.5, 0.1, 0.3));
        add_sphere(commands, meshes, &h.sodium, None, Vec3::new(lx, ly, lz), id, 0.15);
    }
    commands.spawn((
        PointLight {
            color: col(1.0, 0.60, 0.26),
            intensity: 420_000.0,
            range: 26.0,
            radius: 0.4,
            shadows_enabled: false,
            ..default()
        },
        Transform::from_xyz(12.4, 5.2, -2.4),
    ));
    commands.spawn((
        PointLight {
            color: col(0.50, 0.66, 0.95),
            intensity: 220_000.0,
            range: 28.0,
            radius: 1.0,
            shadows_enabled: false,
            ..default()
        },
        Transform::from_xyz(14.6, 3.6, 0.6),
    ));

    let _ = &h.sodium;
}

// ===========================================================================
// Props and set dressing
// ===========================================================================

#[allow(clippy::too_many_arguments)]
fn build_props(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    fonts: &Fonts,
    h: &VisualHandles,
    console: Entity,
) {
    let id = Quat::IDENTITY;

    // ---- Side table with the start-up clipboard (world target at -1.45, 1.0, -2.55) ----
    let (tx, tz) = (-1.45_f32, -2.55_f32);
    add_box(commands, meshes, &h.wood, None, Vec3::new(tx, 0.96, tz), id, Vec3::new(0.68, 0.045, 0.46));
    add_box(commands, meshes, &h.wood, None, Vec3::new(tx, 0.34, tz), id, Vec3::new(0.56, 0.028, 0.36));
    for (dx, dz) in [(-0.29_f32, -0.18_f32), (0.29, -0.18), (-0.29, 0.18), (0.29, 0.18)] {
        add_cyl(commands, meshes, &h.steel_dark, None, Vec3::new(tx + dx, 0.47, tz + dz), id, 0.022, 0.94);
    }
    // Clipboard.
    let board_rot = Quat::from_rotation_y(0.32);
    add_box(commands, meshes, &h.wood, None, Vec3::new(tx, 0.992, tz), board_rot, Vec3::new(0.25, 0.012, 0.35));
    let paper_mat = image_mat(materials, images, make_checklist(fonts, 601), false, 0.18);
    let paper_rot = board_rot * Quat::from_rotation_x(-FRAC_PI_2);
    add_plate(commands, meshes, &paper_mat, None, Vec3::new(tx, 1.0005, tz), paper_rot, 0.21, 0.30);
    let clip_off = board_rot * Vec3::new(0.0, 0.0, -0.155);
    add_box(commands, meshes, &h.steel_light, None, Vec3::new(tx, 1.008, tz) + clip_off, board_rot, Vec3::new(0.10, 0.016, 0.04));
    // Logbook and pen.
    let leather = std_mat(materials, col(0.20, 0.095, 0.055), 0.62, 0.0);
    add_box(commands, meshes, &leather, None, Vec3::new(tx - 0.33, 0.995, tz + 0.10), Quat::from_rotation_y(-0.25), Vec3::new(0.24, 0.035, 0.32));
    add_cyl(commands, meshes, &h.steel_dark, None, Vec3::new(tx + 0.12, 0.990, tz + 0.10), Quat::from_rotation_x(FRAC_PI_2), 0.006, 0.15);
    // Mug.
    let ceramic = std_mat(materials, col(0.76, 0.72, 0.60), 0.28, 0.0);
    add_cyl(commands, meshes, &ceramic, None, Vec3::new(tx + 0.34, 1.035, tz - 0.12), id, 0.042, 0.095);

    // ---- Two old chairs parked at the desk ends ----
    for (cx, cz, yaw) in [(-5.30_f32, -2.90_f32, 0.28_f32), (5.30, -2.90, -0.32)] {
        let chair = commands
            .spawn((Transform::from_xyz(cx, 0.0, cz).with_rotation(Quat::from_rotation_y(yaw)), Visibility::default()))
            .id();
        let vinyl = std_mat(materials, col(0.14, 0.12, 0.10), 0.55, 0.0);
        add_box(commands, meshes, &vinyl, Some(chair), Vec3::new(0.0, 0.46, 0.0), id, Vec3::new(0.46, 0.07, 0.44));
        add_box(commands, meshes, &vinyl, Some(chair), Vec3::new(0.0, 0.80, 0.215), Quat::from_rotation_x(-0.12), Vec3::new(0.43, 0.42, 0.055));
        for dx in [-0.19_f32, 0.19] {
            add_box(commands, meshes, &h.steel_dark, Some(chair), Vec3::new(dx, 0.63, 0.208), id, Vec3::new(0.03, 0.34, 0.03));
            for dz in [-0.18_f32, 0.18] {
                add_cyl(commands, meshes, &h.steel_dark, Some(chair), Vec3::new(dx, 0.21, dz), id, 0.02, 0.42);
            }
        }
        // Armrests.
        for dx in [-0.255_f32, 0.255] {
            add_box(commands, meshes, &h.steel_dark, Some(chair), Vec3::new(dx, 0.64, 0.02), id, Vec3::new(0.04, 0.03, 0.32));
            add_box(commands, meshes, &h.steel_dark, Some(chair), Vec3::new(dx, 0.55, 0.13), id, Vec3::new(0.035, 0.18, 0.035));
        }
    }

    // ---- Console-top items (children of the console) ----
    // Bakelite telephone on the left rear strip.
    add_box(commands, meshes, &h.black, Some(console), Vec3::new(-2.25, 0.035, -0.20), Quat::from_rotation_y(0.22), Vec3::new(0.21, 0.07, 0.17));
    add_box(commands, meshes, &h.black, Some(console), Vec3::new(-2.25, 0.105, -0.20), Quat::from_rotation_y(0.22), Vec3::new(0.25, 0.05, 0.06));
    for dx in [-0.09_f32, 0.09] {
        let off = Quat::from_rotation_y(0.22) * Vec3::new(dx, 0.0, 0.0);
        add_cyl(commands, meshes, &h.black, Some(console), Vec3::new(-2.25, 0.085, -0.20) + off, Quat::from_rotation_z(FRAC_PI_2), 0.036, 0.065);
    }
    // Desk lamp on the right rear strip.
    let lamp_x = 2.55_f32;
    let lamp_z = -0.21_f32;
    add_cyl(commands, meshes, &h.steel_dark, Some(console), Vec3::new(lamp_x, 0.014, lamp_z), id, 0.085, 0.028);
    add_cyl(commands, meshes, &h.steel_light, Some(console), Vec3::new(lamp_x, 0.20, lamp_z), id, 0.016, 0.36);
    add_cyl(commands, meshes, &h.steel_light, Some(console), Vec3::new(lamp_x, 0.415, lamp_z + 0.055), Quat::from_rotation_x(1.05), 0.014, 0.20);
    let shade_mat = std_mat(materials, col(0.08, 0.24, 0.15), 0.34, 0.3);
    let shade_mesh = meshes.add(Cone::new(0.115, 0.14));
    add_mesh(commands, shade_mesh, shade_mat, Some(console), Vec3::new(lamp_x, 0.455, lamp_z + 0.115), id);
    add_sphere(commands, meshes, &h.bulb_warm, Some(console), Vec3::new(lamp_x, 0.405, lamp_z + 0.115), id, 0.034);
    // Console mug and binders.
    add_cyl(commands, meshes, &ceramic, Some(console), Vec3::new(1.55, 0.050, -0.14), id, 0.042, 0.095);
    let binder_a = std_mat(materials, col(0.20, 0.26, 0.18), 0.6, 0.0);
    let binder_b = std_mat(materials, col(0.36, 0.12, 0.08), 0.6, 0.0);
    add_box(commands, meshes, &binder_a, Some(console), Vec3::new(-1.58, 0.022, -0.16), Quat::from_rotation_y(0.12), Vec3::new(0.26, 0.012, 0.34));
    add_box(commands, meshes, &binder_b, Some(console), Vec3::new(-1.57, 0.036, -0.15), Quat::from_rotation_y(0.05), Vec3::new(0.25, 0.014, 0.33));

    // ---- Fire extinguisher by the left door ----
    let ext_body = add_cyl(commands, meshes, &h.paint_red, None, Vec3::new(-9.32, 0.92, -1.15), id, 0.078, 0.46);
    let _ = ext_body;
    add_cyl(commands, meshes, &h.steel_dark, None, Vec3::new(-9.32, 1.18, -1.15), id, 0.03, 0.09);
    add_box(commands, meshes, &h.black, None, Vec3::new(-9.29, 1.25, -1.09), Quat::from_rotation_x(0.6), Vec3::new(0.035, 0.035, 0.20));
    add_box(commands, meshes, &h.steel_dark, None, Vec3::new(-9.42, 0.98, -1.15), id, Vec3::new(0.10, 0.04, 0.20));
    // ---- First aid cabinet near the right door ----
    add_box(commands, meshes, &ceramic, None, Vec3::new(9.44, 1.72, 1.45), id, Vec3::new(0.09, 0.36, 0.30));
    add_box(commands, meshes, &h.paint_red, None, Vec3::new(9.395, 1.72, 1.45), id, Vec3::new(0.012, 0.10, 0.10));
    // ---- Waste bin by the console ----
    add_cyl(commands, meshes, &h.steel_dark, None, Vec3::new(5.0, 0.17, -3.0), id, 0.15, 0.34);

    // ---- Two rod-drive cabinets on the front wall ----
    for (cx, label, seed) in [(-4.6_f32, "ROD DRIVE POWER · CABINET 4-R", 18u32), (4.6, "ROD DRIVE POWER · CABINET 4-L", 27)] {
        add_box(commands, meshes, &h.panel, None, Vec3::new(cx, 1.25, 5.80), id, Vec3::new(1.6, 2.3, 0.36));
        for dx in [-0.38_f32, 0.38] {
            add_box(commands, meshes, &h.steel_dark, None, Vec3::new(cx + dx, 1.25, 5.615), id, Vec3::new(0.70, 2.08, 0.02));
            add_box(commands, meshes, &h.steel_light, None, Vec3::new(cx + dx + 0.26, 1.25, 5.595), id, Vec3::new(0.035, 0.16, 0.04));
            for r in 0..4 {
                add_sphere(commands, meshes, &h.led_on[if r == 0 { 1 } else { 2 }], None, Vec3::new(cx + dx - 0.20, 1.95 - r as f32 * 0.14, 5.60), id, 0.024);
            }
        }
        let cab_label = image_mat(materials, images, make_label_plate(fonts, label, 512, 30, 10.0, gfx::CREAM_DIM, seed), false, 0.16);
        add_plate(commands, meshes, &cab_label, None, Vec3::new(cx, 2.32, 5.612), id, 1.3, 0.076);
    }
    // Emergency exit lamp above the front wall centre.
    add_box(commands, meshes, &h.black, None, Vec3::new(0.0, 3.15, 5.96), id, Vec3::new(1.5, 0.30, 0.08));
    add_box(commands, meshes, &h.red_lamp, None, Vec3::new(0.0, 3.15, 5.91), id, Vec3::new(1.32, 0.16, 0.02));

    // ---- Workbench along the front wall between the cabinets ----
    add_box(commands, meshes, &h.wood, None, Vec3::new(0.0, 0.94, 5.78), id, Vec3::new(2.0, 0.06, 0.46));
    for dx in [-0.88_f32, 0.88] {
        for dz in [-0.18_f32, 0.18] {
            add_cyl(commands, meshes, &h.steel_dark, None, Vec3::new(dx, 0.46, 5.78 + dz), id, 0.024, 0.92);
        }
    }
    add_box(commands, meshes, &h.wood, None, Vec3::new(0.0, 0.30, 5.80), id, Vec3::new(1.80, 0.035, 0.38));
    add_cyl(commands, meshes, &ceramic, None, Vec3::new(-0.55, 1.02, 5.72), id, 0.045, 0.10);
    let toolbox = std_mat(materials, col(0.46, 0.13, 0.07), 0.5, 0.3);
    add_box(commands, meshes, &toolbox, None, Vec3::new(0.42, 1.02, 5.76), Quat::from_rotation_y(0.12), Vec3::new(0.44, 0.11, 0.20));
    add_box(commands, meshes, &h.black, None, Vec3::new(0.42, 1.085, 5.76), Quat::from_rotation_y(0.12), Vec3::new(0.14, 0.02, 0.03));

    // ---- Tall relay racks in the back corners ----
    for (cx, label, seed) in [(-8.3_f32, "RELAY RACK 4-R1 · PROTECTION", 31u32), (8.3, "RELAY RACK 4-R2 · SIGNALLING", 43)] {
        add_box(commands, meshes, &h.panel, None, Vec3::new(cx, 1.55, -4.79), id, Vec3::new(1.5, 2.9, 0.38));
        add_box(commands, meshes, &h.steel_dark, None, Vec3::new(cx, 3.02, -4.76), id, Vec3::new(1.56, 0.07, 0.42));
        for k in 0..2 {
            let dx = if k == 0 { -0.36_f32 } else { 0.36_f32 };
            add_box(commands, meshes, &h.steel_dark, None, Vec3::new(cx + dx, 1.50, -4.595), id, Vec3::new(0.66, 2.60, 0.02));
            add_box(commands, meshes, &h.steel_light, None, Vec3::new(cx + dx + 0.26, 1.45, -4.575), id, Vec3::new(0.035, 0.18, 0.04));
            for r in 0..6 {
                let c = if r % 3 == 0 { 1 } else if r % 3 == 1 { 2 } else { 3 };
                add_sphere(commands, meshes, &h.led_on[c], None, Vec3::new(cx + dx - 0.22, 2.45 - r as f32 * 0.36, -4.58), id, 0.026);
            }
        }
        let lab = image_mat(materials, images, make_label_plate(fonts, label, 512, 30, 10.0, gfx::CREAM_DIM, seed), false, 0.16);
        add_plate(commands, meshes, &lab, None, Vec3::new(cx, 2.86, -4.592), id, 1.24, 0.072);
    }
}

// ===========================================================================
// Lighting
// ===========================================================================

fn build_lights(commands: &mut Commands, meshes: &mut Assets<Mesh>, h: &VisualHandles, console: Entity) {
    let id = Quat::IDENTITY;
    let down = Quat::from_rotation_x(-FRAC_PI_2);

    // Ceiling fixtures. Some tubes are dead, some are tired.
    let fixtures: [(f32, f32, u8); 16] = [
        (-6.2, -3.2, 0),
        (-2.2, -3.2, 0),
        (2.2, -3.2, 1),
        (6.2, -3.2, 0),
        (-6.2, -0.4, 1),
        (-2.2, -0.4, 0),
        (2.2, -0.4, 2),
        (6.2, -0.4, 1),
        (-6.2, 2.4, 0),
        (-2.2, 2.4, 1),
        (2.2, 2.4, 0),
        (6.2, 2.4, 0),
        (-6.2, 4.9, 2),
        (-2.2, 4.9, 0),
        (2.2, 4.9, 1),
        (6.2, 4.9, 0),
    ];
    for (x, z, state) in fixtures {
        add_box(commands, meshes, &h.lamp_housing, None, Vec3::new(x, ROOM_H - 0.045, z), id, Vec3::new(1.62, 0.07, 0.38));
        let mat = match state {
            0 => &h.lamp_glow,
            1 => &h.lamp_glow_dim,
            _ => &h.lamp_glow_dead,
        };
        add_box(commands, meshes, mat, None, Vec3::new(x, ROOM_H - 0.088, z), id, Vec3::new(1.46, 0.028, 0.27));
    }

    // Shadow-casting spots for the bright fixtures.
    let spots: [(f32, f32, f32, f32, f32, bool); 6] = [
        (-4.4, -3.2, 200_000.0, 1.9, 15.0, false),
        (4.4, -3.2, 176_000.0, 4.3, 18.0, true),
        (-4.4, 2.2, 140_000.0, 6.1, 30.0, true),
        (4.4, 2.2, 188_000.0, 8.7, 10.0, false),
        (-4.4, 4.9, 130_000.0, 3.4, 12.0, false),
        (4.4, 4.9, 132_000.0, 7.1, 20.0, false),
    ];
    for (x, z, intensity, seed, depth, flicker) in spots {
        let mut e = commands.spawn((
            SpotLight {
                color: col(1.0, 0.86, 0.68),
                intensity,
                range: 14.0,
                radius: 0.08,
                inner_angle: 0.46,
                outer_angle: 1.10,
                shadows_enabled: true,
                ..default()
            },
            Transform::from_xyz(x, ROOM_H - 0.16, z).with_rotation(down),
            ShadowSpot,
        ));
        if flicker {
            e.insert(FlickerLight { base: intensity, seed, depth });
        }
    }

    // Weak, failing fixtures mid-room (no shadows).
    commands.spawn((
        PointLight {
            color: col(1.0, 0.82, 0.62),
            intensity: 30_000.0,
            range: 9.0,
            radius: 0.2,
            shadows_enabled: false,
            ..default()
        },
        Transform::from_xyz(-4.4, ROOM_H - 0.35, -0.4),
        FlickerLight { base: 30_000.0, seed: 12.3, depth: 0.35 },
    ));
    commands.spawn((
        PointLight {
            color: col(1.0, 0.84, 0.66),
            intensity: 12_000.0,
            range: 7.0,
            radius: 0.2,
            shadows_enabled: false,
            ..default()
        },
        Transform::from_xyz(4.4, ROOM_H - 0.35, -0.4),
        FlickerLight { base: 12_000.0, seed: 2.2, depth: 0.75 },
    ));
    // Wash lights on the mimic and back wall.
    for x in [-7.0_f32, -3.0, 3.0, 7.0] {
        commands.spawn((
            PointLight {
                color: col(1.0, 0.88, 0.72),
                intensity: 26_000.0,
                range: 5.8,
                radius: 0.25,
                shadows_enabled: false,
                ..default()
            },
            Transform::from_xyz(x, 3.40, -4.45),
        ));
    }
    // Soft centre fill so the room never falls to black.
    commands.spawn((
        PointLight {
            color: col(1.0, 0.88, 0.74),
            intensity: 110_000.0,
            range: 24.0,
            radius: 0.8,
            shadows_enabled: false,
            ..default()
        },
        Transform::from_xyz(0.0, 4.2, 1.5),
    ));
    // Side fills for the wider hall.
    for x in [-6.8_f32, 6.8] {
        commands.spawn((
            PointLight {
                color: col(1.0, 0.86, 0.70),
                intensity: 74_000.0,
                range: 11.0,
                radius: 0.5,
                shadows_enabled: false,
                ..default()
            },
            Transform::from_xyz(x, 4.4, 3.2),
        ));
    }

    // Desk lamp pool, parented to the console at the lamp head.
    commands.spawn((
        PointLight {
            color: col(1.0, 0.70, 0.40),
            intensity: 48_000.0,
            range: 5.5,
            radius: 0.06,
            shadows_enabled: false,
            ..default()
        },
        Transform::from_xyz(2.55, 0.34, 0.04),
        ChildOf(console),
    ));
    let _ = id;
}

/// Marks the spotlights whose shadows follow the graphics quality preset.
#[derive(Component)]
struct ShadowSpot;

/// Apply the tunable graphics settings to the camera and shadow lights.
fn apply_graphics_settings(
    mut commands: Commands,
    game: Res<Game>,
    mut last: Local<Option<(u8, i32, i32)>>,
    cam: Query<Entity, With<MainCamera>>,
    mut spots: Query<&mut SpotLight, With<ShadowSpot>>,
) {
    let s = &game.settings;
    let key = (
        s.quality,
        (s.exposure * 100.0).round() as i32,
        (s.bloom * 100.0).round() as i32,
    );
    if *last == Some(key) {
        return;
    }
    *last = Some(key);
    if let Ok(e) = cam.single() {
        // Exposure is EV100; the default camera look is EV100_BLENDER (9.7).
        commands.entity(e).insert(Exposure { ev100: 9.7 - s.exposure });
        if s.bloom <= 0.01 {
            commands.entity(e).remove::<Bloom>();
        } else {
            commands.entity(e).insert(Bloom {
                intensity: 0.17 * s.bloom,
                low_frequency_boost: 0.55,
                ..Bloom::NATURAL
            });
        }
        let ssao = |q: ScreenSpaceAmbientOcclusionQualityLevel| ScreenSpaceAmbientOcclusion {
            quality_level: q,
            constant_object_thickness: 0.28,
        };
        match s.quality {
            0 => {
                commands.entity(e).remove::<ScreenSpaceAmbientOcclusion>();
                commands.entity(e).remove::<ScreenSpaceReflections>();
            }
            1 => {
                commands.entity(e).remove::<ScreenSpaceReflections>();
                commands.entity(e).insert(ssao(ScreenSpaceAmbientOcclusionQualityLevel::Low));
            }
            2 => {
                commands.entity(e).insert((
                    ScreenSpaceReflections::default(),
                    ssao(ScreenSpaceAmbientOcclusionQualityLevel::Medium),
                ));
            }
            _ => {
                commands.entity(e).insert((
                    ScreenSpaceReflections::default(),
                    ssao(ScreenSpaceAmbientOcclusionQualityLevel::High),
                ));
            }
        }
    }
    let shadows = s.quality >= 1;
    for mut light in &mut spots {
        if light.shadows_enabled != shadows {
            light.shadows_enabled = shadows;
        }
    }
}

// ===========================================================================
// Dust motes
// ===========================================================================

fn build_dust(commands: &mut Commands, meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>) {
    use rand::rngs::StdRng;
    use rand::{Rng, SeedableRng};
    let mut rng = StdRng::seed_from_u64(0xD057);
    let mat = emissive_mat(materials, col(0.85, 0.80, 0.70), LinearRgba::rgb(0.34, 0.30, 0.24), 0.8);
    let mesh = meshes.add(Sphere::new(1.0).mesh().uv(8, 6));
    for _ in 0..70 {
        let base = Vec3::new(
            rng.gen_range(-8.0..8.0),
            rng.gen_range(0.6..4.4),
            rng.gen_range(-4.0..5.0),
        );
        let size = rng.gen_range(0.0022..0.0058);
        let phase = rng.gen_range(0.0..TAU);
        let speed = rng.gen_range(0.4..1.4);
        let amp = rng.gen_range(0.12..0.42);
        commands.spawn((
            Mesh3d(mesh.clone()),
            MeshMaterial3d(mat.clone()),
            Transform::from_translation(base).with_scale(Vec3::splat(size)),
            DustSpeck { base, phase, speed, amp },
            NotShadowCaster,
            NotShadowReceiver,
        ));
    }
}

// ===========================================================================
// Camera
// ===========================================================================

fn build_camera(commands: &mut Commands) {
    commands.spawn((
        Camera3d::default(),
        Camera {
            hdr: true,
            ..default()
        },
        Transform::from_xyz(0.0, 1.62, 1.85)
            .with_rotation(Quat::from_rotation_y(0.0) * Quat::from_rotation_x(-0.035)),
        Projection::Perspective(PerspectiveProjection {
            fov: 68.0_f32.to_radians(),
            near: 0.04,
            far: 90.0,
            ..default()
        }),
        Msaa::Off,
        Fxaa::default(),
        ScreenSpaceReflections::default(),
        ScreenSpaceAmbientOcclusion {
            quality_level: ScreenSpaceAmbientOcclusionQualityLevel::Medium,
            constant_object_thickness: 0.28,
        },
        Bloom {
            intensity: 0.17,
            low_frequency_boost: 0.55,
            ..Bloom::NATURAL
        },
        Tonemapping::TonyMcMapface,
        DepthPrepass,
        NormalPrepass,
        DeferredPrepass,
        MainCamera,
    ));
}

// ===========================================================================
// Notice board on the left wall
// ===========================================================================

fn build_notice_board(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    fonts: &Fonts,
    h: &VisualHandles,
) {
    let id = Quat::IDENTITY;
    let root = commands
        .spawn((
            Transform::from_xyz(-ROOM_HW, 2.12, 0.90).with_rotation(Quat::from_rotation_y(FRAC_PI_2)),
            Visibility::default(),
        ))
        .id();
    // Cork backing and wooden frame.
    add_box(commands, meshes, &h.wood, Some(root), Vec3::new(0.0, 0.0, 0.025), id, Vec3::new(1.62, 1.18, 0.05));
    add_box(commands, meshes, &h.steel_dark, Some(root), Vec3::new(0.0, 0.60, 0.045), id, Vec3::new(1.72, 0.06, 0.09));
    add_box(commands, meshes, &h.steel_dark, Some(root), Vec3::new(0.0, -0.60, 0.045), id, Vec3::new(1.72, 0.06, 0.09));
    add_box(commands, meshes, &h.steel_dark, Some(root), Vec3::new(-0.83, 0.0, 0.045), id, Vec3::new(0.06, 1.26, 0.09));
    add_box(commands, meshes, &h.steel_dark, Some(root), Vec3::new(0.83, 0.0, 0.045), id, Vec3::new(0.06, 1.26, 0.09));
    let board_mat = image_mat(materials, images, make_notice_board(fonts, 421), false, 0.10);
    add_plate(commands, meshes, &board_mat, Some(root), Vec3::new(0.0, 0.0, 0.053), id, 1.56, 1.12);
    let label = image_mat(materials, images, make_label_plate(fonts, "UNIT 4 · OPERATIONS NOTICE BOARD", 512, 30, 10.0, gfx::CREAM_DIM, 18), false, 0.16);
    add_plate(commands, meshes, &label, Some(root), Vec3::new(0.0, -0.70, 0.03), id, 1.10, 0.065);
    // Ledge with two binders under the board.
    add_box(commands, meshes, &h.wood, Some(root), Vec3::new(0.0, -0.80, 0.12), id, Vec3::new(1.36, 0.045, 0.22));
    let b1 = std_mat(materials, col(0.16, 0.22, 0.16), 0.6, 0.0);
    let b2 = std_mat(materials, col(0.30, 0.10, 0.07), 0.6, 0.0);
    add_box(commands, meshes, &b1, Some(root), Vec3::new(-0.36, -0.72, 0.12), id, Vec3::new(0.09, 0.30, 0.24));
    add_box(commands, meshes, &b2, Some(root), Vec3::new(-0.24, -0.72, 0.12), id, Vec3::new(0.08, 0.28, 0.23));
    add_box(commands, meshes, &b1, Some(root), Vec3::new(0.02, -0.72, 0.12), Quat::from_rotation_z(0.12), Vec3::new(0.08, 0.28, 0.23));
}

// ===========================================================================
// Procedural plates and panels
// ===========================================================================

fn make_annun_tex(fonts: &Fonts, label: &str, bg: Option<Rgba>, seed: u32) -> Image {
    let (w, h) = (256usize, 82usize);
    let mut c = Canvas::new(w, h, [10, 12, 12, 255]);
    let inner = match bg {
        Some(col) => col,
        None => [18, 22, 23, 255],
    };
    c.fill_rect(5, 5, (w - 10) as i32, (h - 10) as i32, inner);
    // Border and inner lip.
    c.frame_rect(3, 3, (w - 6) as i32, (h - 6) as i32, 2, [46, 50, 48, 255]);
    c.frame_rect(5, 5, (w - 10) as i32, (h - 10) as i32, 2, if bg.is_some() { [248, 240, 214, 210] } else { [60, 64, 60, 255] });
    let px = if label.len() <= 12 { 28.0 } else if label.len() <= 14 { 25.0 } else { 22.0 };
    let text_col = if bg.is_some() { [18, 16, 13, 255] } else { [150, 142, 120, 255] };
    c.text(fonts, label, w as f32 * 0.5, h as f32 * 0.5 + px * 0.34, px, FontKind::MonoBold, text_col, Align::Center, 0.4);
    if bg.is_none() {
        // Subtle sheen so dark tiles still read as glass.
        c.fill_rect(7, 7, (w - 14) as i32, 10, [255, 250, 235, 9]);
    }
    c.age_plate(seed.wrapping_mul(13).wrapping_add(3), 0.0, 0.35);
    gfx::image_srgb(&c, false)
}

fn make_label_plate(
    fonts: &Fonts,
    text: &str,
    w: usize,
    h: usize,
    px: f32,
    color: Rgba,
    seed: u32,
) -> Image {
    let mut c = Canvas::new(w, h, [17, 20, 20, 255]);
    c.frame_rect(1, 1, (w - 2) as i32, (h - 2) as i32, 2, [74, 76, 68, 255]);
    c.text(fonts, text, w as f32 * 0.5, h as f32 * 0.5 + px * 0.36, px, FontKind::MonoBold, color, Align::Center, 1.0);
    c.age_plate(seed, 0.0, 0.3);
    gfx::image_srgb(&c, false)
}

fn make_header_plate(fonts: &Fonts) -> Image {
    let (w, h) = (1600usize, 40usize);
    let mut c = Canvas::new(w, h, [14, 17, 17, 255]);
    c.fill_rect(0, 0, w as i32, 3, [200, 116, 50, 255]);
    c.fill_rect(0, (h - 3) as i32, w as i32, 3, [200, 116, 50, 255]);
    for x in [10_i32, 24, 38] {
        c.fill_rect(x, 9, 5, (h - 18) as i32, [200, 116, 50, 255]);
    }
    c.text(fonts, "NUCLEON WORKS  ·  UNIT 4  ·  CENTRAL CONTROL ROOM  ·  RBMK-1000", w as f32 * 0.5, 28.5, 25.0, FontKind::CondSemi, gfx::CREAM, Align::Center, 3.0);
    c.text(fonts, "SHIFT C", w as f32 - 26.0, 26.0, 17.0, FontKind::MonoBold, [200, 116, 50, 255], Align::Right, 1.5);
    gfx::image_srgb(&c, false)
}

fn make_station_plate(fonts: &Fonts, station: Station, seed: u32) -> Image {
    let (w, h) = (768usize, 38usize);
    let mut c = Canvas::new(w, h, [24, 28, 28, 255]);
    let accent: Rgba = match station {
        Station::Siur => [224, 130, 56, 255],
        Station::Coolant => [86, 172, 162, 255],
        Station::Siut => [158, 132, 198, 255],
    };
    c.fill_rect(0, 0, 54, h as i32, accent);
    let key = match station {
        Station::Siur => "F1",
        Station::Coolant => "F2",
        Station::Siut => "F3",
    };
    c.text(fonts, key, 27.0, 26.0, 23.0, FontKind::MonoBold, [18, 18, 16, 255], Align::Center, 0.5);
    let title = match station {
        Station::Siur => "SIUR  ·  REACTOR & RODS",
        Station::Coolant => "COOLANT  ·  PUMPS & FEEDWATER",
        Station::Siut => "SIUT  ·  TURBINE & GRID",
    };
    c.text(fonts, title, 70.0, 26.0, 22.0, FontKind::CondSemi, gfx::CREAM, Align::Left, 2.0);
    let panel = match station {
        Station::Siur => "PANEL 4-01",
        Station::Coolant => "PANEL 4-02",
        Station::Siut => "PANEL 4-03",
    };
    c.text(fonts, panel, w as f32 - 16.0, 24.0, 14.0, FontKind::MonoBold, [150, 142, 122, 255], Align::Right, 1.2);
    c.frame_rect(0, 0, w as i32, h as i32, 2, [62, 66, 62, 255]);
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

fn pad_station(station: Station) -> u8 {
    match station {
        Station::Siur => 0,
        Station::Coolant => 1,
        Station::Siut => 2,
    }
}

fn make_pad_face(fonts: &Fonts, station: Station, seed: u32) -> Image {
    let (w, h) = (1024usize, 152usize);
    let mut c = Canvas::new(w, h, [26, 31, 33, 255]);
    // Brushed anodised panel with a lighter upper edge and grime towards the rim.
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
    c.frame_rect(0, 0, w as i32, h as i32, 3, [12, 14, 15, 255]);
    c.frame_rect(3, 3, (w - 6) as i32, (h - 6) as i32, 1, [96, 104, 104, 170]);
    let accent: Rgba = match station {
        Station::Siur => [224, 130, 56, 255],
        Station::Coolant => [86, 172, 162, 255],
        Station::Siut => [158, 132, 198, 255],
    };

    // Left zone: AZ-5 target ring on SIUR, station key badge elsewhere.
    if station == Station::Siur {
        let (cx, cy) = (0.148 * w as f32, 0.538 * h as f32);
        c.circle(cx, cy, 34.0, [46, 16, 14, 255]);
        c.ring(cx, cy, 33.0, 4.0, [214, 72, 52, 255]);
        c.ring(cx, cy, 26.0, 1.5, [238, 190, 150, 160]);
        c.text(fonts, "AZ-5", cx, 142.0, 15.0, FontKind::MonoBold, [244, 190, 150, 255], Align::Center, 1.0);
        c.text(fonts, "SCRAM", 34.0, 70.0, 13.0, FontKind::MonoBold, [206, 110, 90, 255], Align::Center, 1.0);
        c.text(fonts, "PRESS", 34.0, 88.0, 11.0, FontKind::Mono, [150, 140, 126, 255], Align::Center, 0.6);
    } else {
        let key = if station == Station::Coolant { "F2" } else { "F3" };
        c.circle(76.0, 76.0, 38.0, [16, 19, 20, 255]);
        c.ring(76.0, 76.0, 36.0, 4.0, accent);
        c.text(fonts, key, 76.0, 91.0, 38.0, FontKind::CondBold, gfx::CREAM, Align::Center, 1.0);
        c.text(fonts, "STATION", 76.0, 28.0, 12.0, FontKind::MonoBold, [150, 142, 122, 255], Align::Center, 1.4);
    }
    // Divider.
    c.fill_rect(204, 14, 2, (h - 28) as i32, [86, 94, 94, 180]);

    // Main text block.
    let (title, sub, bullets) = pad_title(station);
    let tx = 220.0_f32;
    c.text(fonts, title, tx, 46.0, 33.0, FontKind::CondBold, gfx::CREAM, Align::Left, 1.6);
    c.text(fonts, sub, tx, 72.0, 14.0, FontKind::Mono, [166, 158, 136, 255], Align::Left, 0.9);
    c.fill_rect(tx as i32, 82, 300, 1, [96, 102, 98, 160]);
    c.text(fonts, bullets, tx, 104.0, 15.0, FontKind::MonoBold, accent, Align::Left, 0.6);

    // Station focus hotspot ring.
    let (fx, fy) = (0.568 * w as f32, 0.551 * h as f32);
    c.ring(fx, fy, 27.0, 2.0, [232, 220, 192, 120]);
    c.ring(fx, fy, 21.0, 1.0, [232, 220, 192, 60]);
    c.text(fonts, "E · OPEN", fx, 140.0, 12.0, FontKind::MonoBold, [208, 198, 172, 220], Align::Center, 0.8);

    // LED recesses and labels.
    let led_x = 0.7803 * w as f32;
    for (idx, y) in PAD_LED_Y.iter().enumerate() {
        let py = (0.195 - y) / 0.39 * h as f32;
        c.ring(led_x, py, 12.5, 2.2, [8, 10, 11, 255]);
        c.circle(led_x, py, 10.5, [12, 15, 16, 255]);
        c.text(fonts, pad_led_labels(station)[idx], led_x - 22.0, py + 4.5, 13.0, FontKind::MonoBold, [176, 168, 146, 255], Align::Right, 0.6);
    }
    c.fill_rect(776, 16, 1, (h - 32) as i32, [86, 94, 94, 140]);

    c.age_plate(seed, 0.0, 0.55);
    gfx::image_srgb(&c, false)
}

fn make_checklist(fonts: &Fonts, seed: u32) -> Image {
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
        c.text(fonts, line, 78.0, y, 16.0, FontKind::Mono, gfx::INK, Align::Left, 0.0);
    }
    // Station stamp.
    c.frame_rect(24, 532, 250, 44, 3, [150, 46, 34, 255]);
    c.text(fonts, "SHIFT C · SENIOR ENGINEER", 149.0, 560.0, 15.0, FontKind::MonoBold, [150, 46, 34, 255], Align::Center, 1.0);
    c.text(fonts, "Form 4-SU-01", 396.0, 560.0, 12.0, FontKind::Mono, [90, 80, 62, 255], Align::Right, 0.4);
    gfx::image_srgb(&c, false)
}

fn make_door_face(fonts: &Fonts, title: &str, sub: &str, seed: u32) -> Image {
    let (w, h) = (512usize, 681usize);
    let mut c = Canvas::new(w, h, [98, 106, 98, 255]);
    c.age_plate(seed, 0.55, 0.6);
    // Panel seams and rivets.
    for y in [228_i32, 454] {
        c.fill_rect(0, y, w as i32, 3, [44, 48, 44, 255]);
        c.fill_rect(0, y + 3, w as i32, 1, [160, 166, 152, 120]);
        for k in 0..22 {
            let x = 14 + k * 23;
            c.circle(x as f32, y as f32 - 8.0, 3.2, [52, 56, 52, 255]);
            c.circle(x as f32 - 0.8, y as f32 - 8.8, 1.3, [176, 180, 168, 180]);
        }
    }
    // Hazard stripe band near the top.
    for y in 30..80 {
        for x in 0..w {
            let s = ((x as i32 + y as i32) / 26) % 2 == 0;
            let col = if s { [224, 176, 42, 255] } else { [26, 26, 24, 255] };
            c.blend(x as i32, y as i32, col, 0.94);
        }
    }
    c.fill_rect(0, 26, w as i32, 4, [36, 38, 36, 255]);
    c.fill_rect(0, 80, w as i32, 4, [36, 38, 36, 255]);
    // Stencilled titles.
    c.text(fonts, title, 256.0, 138.0, 46.0, FontKind::CondBold, [28, 32, 30, 255], Align::Center, 2.4);
    c.text(fonts, sub, 256.0, 174.0, 18.0, FontKind::MonoBold, [40, 44, 42, 255], Align::Center, 1.6);
    // Wheel backing plate.
    c.circle(256.0, 349.0, 92.0, [54, 60, 58, 255]);
    c.ring(256.0, 349.0, 92.0, 7.0, [32, 36, 34, 255]);
    c.ring(256.0, 349.0, 76.0, 2.0, [122, 128, 118, 140]);
    // Lower warnings.
    c.fill_rect(36, 520, 440, 3, [42, 46, 42, 255]);
    c.text(fonts, "KEEP CLEAR · SECURITY LOCKDOWN IN FORCE", 256.0, 556.0, 19.0, FontKind::MonoBold, [146, 42, 32, 255], Align::Center, 1.2);
    c.text(fonts, "DO NOT OBSTRUCT · SEALED BY PLANT SECURITY", 256.0, 590.0, 13.0, FontKind::Mono, [40, 44, 42, 255], Align::Center, 0.8);
    // Corner grime and wear.
    c.age_plate(seed.wrapping_add(7), 0.35, 0.7);
    gfx::image_srgb(&c, false)
}

fn make_notice_board(fonts: &Fonts, seed: u32) -> Image {
    let (w, h) = (768usize, 552usize);
    let mut c = Canvas::new(w, h, [86, 62, 40, 255]);
    // Cork speckle.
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

    // Sheet helper.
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
        "9  Never let ORM < 15 rods",
        "10 Log everything, every 30 min",
    ];
    for (i, line) in card.iter().enumerate() {
        c.text(fonts, line, ax as f32 + 16.0, ay as f32 + 82.0 + i as f32 * 24.0, 14.0, FontKind::Mono, gfx::INK, Align::Left, 0.0);
    }
    c.frame_rect(ax + 150, ay + 286, 84, 28, 2, [150, 46, 34, 255]);
    c.text(fonts, "SHIFT C", ax as f32 + 192.0, ay as f32 + 305.0, 13.0, FontKind::MonoBold, [150, 46, 34, 255], Align::Center, 1.0);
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

    // C: safety bulletin (bottom middle, slightly askew look via offset edges).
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
    for wdw in 0..pts.len() - 1 {
        let (u0, v0) = pts[wdw];
        let (u1, v1) = pts[wdw + 1];
        let x0 = dx as f32 + 16.0 + u0 * (dw as f32 - 32.0);
        let y0 = dy as f32 + 40.0 + v0 * 92.0;
        let x1 = dx as f32 + 16.0 + u1 * (dw as f32 - 32.0);
        let y1 = dy as f32 + 40.0 + v1 * 92.0;
        c.line(x0, y0, x1, y1, 2.6, [150, 46, 34, 255]);
    }
    c.text(fonts, "POWER · START-UP 14/12", dx as f32 + 12.0, dy as f32 + 25.0, 16.0, FontKind::CondBold, gfx::INK, Align::Left, 0.6);
    c.circle(dx as f32 + dw as f32 * 0.5, dy as f32 + 9.0, 6.0, [60, 110, 170, 255]);

    // E: turbine hall lockdown notice (bottom left, small).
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

#[derive(Resource)]
struct SceneFonts(Fonts);

// ===========================================================================
// Runtime animation
// ===========================================================================

#[allow(clippy::too_many_arguments)]
fn animate_scene(
    time: Res<Time>,
    game: Res<Game>,
    h: Res<VisualHandles>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut needles: Query<
        (&Needle, &mut Transform),
        (Without<SynchroRotor>, Without<ClockHand>, Without<DustSpeck>, Without<FlickerLight>),
    >,
    mut rotors: Query<
        &mut Transform,
        (With<SynchroRotor>, Without<Needle>, Without<ClockHand>, Without<DustSpeck>, Without<FlickerLight>),
    >,
    mut hands: Query<(&ClockHand, &mut Transform), (Without<Needle>, Without<SynchroRotor>, Without<DustSpeck>, Without<FlickerLight>)>,
    mut spots: Query<(&FlickerLight, &mut SpotLight), Without<PointLight>>,
    mut points: Query<(&FlickerLight, &mut PointLight), Without<SpotLight>>,
    mut flecks: Query<(&DustSpeck, &mut Transform)>,
    mut az_caps: Query<&mut MeshMaterial3d<StandardMaterial>, (With<AzLamp>, Without<PadLed>, Without<PilotLamp>)>,
    mut leds: Query<(&PadLed, &mut MeshMaterial3d<StandardMaterial>), (Without<AzLamp>, Without<PilotLamp>)>,
    mut pilots: Query<(&PilotLamp, &mut MeshMaterial3d<StandardMaterial>), (Without<AzLamp>, Without<PadLed>)>,
) {
    let t = game.reactor.tele();
    let now = time.elapsed_secs();

    for (needle, mut tf) in &mut needles {
        let v = needle.0.value(&t).clamp(-0.02, 1.03);
        let angle = (-120.0 + 240.0 * v).to_radians();
        tf.rotation = Quat::from_rotation_z(-angle);
    }

    for mut tf in &mut rotors {
        tf.rotation = Quat::from_rotation_z(-game.sync_phase_deg.to_radians());
    }

    // Wall clock runs on real local time.
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    let s_frac = secs.fract() as f32;
    let sec = (secs % 60.0) as f32 + s_frac;
    let min = ((secs / 60.0) % 60.0) as f32 + sec / 60.0;
    let hour = ((secs / 3600.0) % 12.0) as f32 + min / 60.0;
    for (hand, mut tf) in &mut hands {
        let ang = match hand.which {
            0 => hour / 12.0 * TAU,
            1 => min / 60.0 * TAU,
            _ => sec / 60.0 * TAU,
        };
        tf.rotation = Quat::from_rotation_z(-ang);
    }

    // Failing lamps and tired ballasts.
    for (f, mut light) in &mut spots {
        light.intensity = f.base * flicker_factor(now, f.seed, f.depth);
    }
    for (f, mut light) in &mut points {
        light.intensity = f.base * flicker_factor(now, f.seed, f.depth);
    }

    for (speck, mut tf) in &mut flecks {
        let ph = speck.phase + now * 0.23 * speck.speed;
        tf.translation = speck.base
            + Vec3::new(
                ph.sin() * speck.amp,
                (ph * 0.63 + 1.3).sin() * speck.amp * 0.55 + (now * 0.05 + speck.phase).sin() * 0.12,
                (ph * 0.81 + 0.4).cos() * speck.amp,
            );
    }

    // AZ-5 mushroom glows and pulses while the scram latch is active.
    let az_active = (t.flags & flags::AZ_ACTIVE) != 0;
    for mut mat in &mut az_caps {
        mat.0 = if az_active { h.az_on.clone() } else { h.az_off.clone() };
    }
    if let Some(m) = materials.get_mut(&h.az_on) {
        let p = 0.78 + 0.22 * (now * 6.0).sin().abs();
        m.emissive = LinearRgba::rgb(22.0 * p, 2.4 * p, 1.0 * p);
    }

    // Physical LEDs on the desk pads.
    for (led, mut mat) in &mut leds {
        let on = pad_led_on(led.pad, led.idx, &t, &game);
        mat.0 = if on { h.led_on[led.color as usize].clone() } else { h.led_off[led.color as usize].clone() };
    }

    // Pilot lamps on the console riser.
    for (pilot, mut mat) in &mut pilots {
        let on = match pilot.kind {
            PilotKind::AzActive => az_active,
            PilotKind::PowerHigh => t.p_thermal_mw > 3000.0,
            PilotKind::FlowOk => t.core_flow_kgs > 5500.0,
        };
        mat.0 = if on { h.led_on[pilot.color as usize].clone() } else { h.led_off[pilot.color as usize].clone() };
    }
}

fn flicker_factor(now: f32, seed: f32, depth: f32) -> f32 {
    let tt = now + seed * 3.7;
    let slow = (tt * 1.3).sin() * 0.5 + 0.5;
    let base = 0.90 + 0.08 * slow + 0.03 * (tt * 17.0).sin();
    // Occasional stutter: the tube chatters for a fraction of a second.
    let gate = (tt * 1.9 + 0.6).sin();
    if gate > 0.88 {
        let chatter = 0.5 + 0.5 * (tt * 47.0).sin();
        base * (1.0 - depth * (0.45 + 0.55 * chatter)).max(0.06)
    } else {
        base
    }
}

fn pad_led_on(pad: u8, idx: u8, t: &Telemetry, game: &Game) -> bool {
    let c = &game.controls;
    match (pad, idx) {
        (0, 0) => (t.flags & flags::AZ_ACTIVE) != 0,
        (0, 1) => c.ar_auto,
        (0, 2) => t.rod_rr < 0.99 || c.rods[0] != RodCommand::Stop || c.rods[1] != RodCommand::Stop,
        (0, 3) => (t.tg_state & (tg::BRK1 | tg::BRK2)) != 0,
        (1, 0) => c.mcp_run[0] && c.mcp_run[1] && c.mcp_run[2] && c.mcp_run[3],
        (1, 1) => c.mcp_run[4] && c.mcp_run[5] && c.mcp_run[6] && c.mcp_run[7],
        (1, 2) => c.feed_pump_run[0] && c.feed_pump_run[1],
        (1, 3) => c.bruk_auto || c.bruk_valve > 0.02,
        (2, 0) => c.tsv_open[0],
        (2, 1) => c.tsv_open[1],
        (2, 2) => (t.tg_state & tg::BRK1) != 0,
        (2, 3) => (t.tg_state & tg::BRK2) != 0,
        _ => false,
    }
}

fn update_annunciators(
    game: Res<Game>,
    tile_mats: Res<AnnunTileMats>,
    mut tiles: Query<(&AnnunTile, &mut MeshMaterial3d<StandardMaterial>)>,
) {
    let (active, flash) = game.tile_states();
    for (tile, mut mat) in &mut tiles {
        let i = tile.index;
        let handle = if !active[i] {
            &tile_mats.off[i]
        } else if (game.flash_mask & (1u32 << i)) != 0 && !flash[i] {
            &tile_mats.dim[i]
        } else {
            &tile_mats.on[i]
        };
        if mat.0 != *handle {
            mat.0 = handle.clone();
        }
    }
}

fn core_heat(f: f32) -> Rgba {
    let stops: [[f32; 3]; 5] = [
        [6.0, 18.0, 18.0],
        [14.0, 62.0, 58.0],
        [104.0, 128.0, 54.0],
        [232.0, 146.0, 44.0],
        [255.0, 232.0, 152.0],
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

fn paint_core_map(c: &mut Canvas, fonts: &Fonts, t: &Telemetry) {
    let w = CORE_W as i32;
    let h = CORE_H as i32;
    c.fill_rect(0, 0, w, h, [8, 15, 15, 255]);
    c.frame_rect(0, 0, w, h, 1, [46, 70, 66, 255]);

    let n = t.n_rel.clamp(0.0, 1.25);
    let cols = 11_i32;
    let rows = 7_i32;
    for r in 0..rows {
        for cc in 0..cols {
            let xc = (cc as f32 - 5.0) / 5.0;
            let yr = (r as f32 - 3.0) / 3.0;
            let radial = 1.0 - 0.40 * xc * xc;
            let axial = 0.82 + 0.20 * (1.0 - yr * yr * 0.7) + 0.16 * t.void_frac.clamp(0.0, 1.0) * (yr + 1.0) * 0.5;
            let rod_effect = 0.70 + 0.30 * (1.0 - t.rod_rr.clamp(0.0, 1.0));
            let flux = (n * radial * axial * rod_effect * 0.94).clamp(0.0, 1.25);
            let frac = (flux / 1.1).clamp(0.0, 1.0);
            let col = core_heat(frac);
            c.fill_rect(8 + cc * 10, 22 + r * 13, 9, 12, col);
        }
    }
    c.text(fonts, "CORE", 8.0, 14.0, 10.0, FontKind::MonoBold, [172, 190, 176, 255], Align::Left, 0.6);
    c.text(fonts, &format!("{:.0}%", n * 100.0), 122.0, 14.0, 9.0, FontKind::MonoBold, [236, 196, 104, 255], Align::Right, 0.3);

    let banks: [(&str, f32, Rgba); 4] = [
        ("RR", t.rod_rr, [236, 150, 70, 255]),
        ("AR", t.rod_ar, [98, 196, 186, 255]),
        ("AZ", t.rod_az, [232, 86, 68, 255]),
        ("USP", t.rod_usp, [172, 146, 214, 255]),
    ];
    for (i, (name, val, col)) in banks.iter().enumerate() {
        let bx = 136 + i as i32 * 13;
        c.fill_rect(bx, 24, 9, 86, [18, 30, 30, 255]);
        c.frame_rect(bx - 1, 23, 11, 88, 1, [52, 78, 74, 255]);
        let insert = val.clamp(0.0, 1.0);
        let bh = (insert * 84.0).round() as i32;
        if bh > 0 {
            c.fill_rect(bx, 24 + 86 - bh, 9, bh, *col);
        }
        c.text(fonts, name, bx as f32 + 4.5, 124.0, 7.5, FontKind::MonoBold, [176, 186, 172, 255], Align::Center, 0.0);
    }
    // Subtle LCD scanlines.
    let mut y = 0;
    while y < h {
        c.fill_rect(0, y, w, 1, [0, 0, 0, 26]);
        y += 2;
    }
}

fn update_core_map(
    time: Res<Time>,
    game: Res<Game>,
    h: Res<VisualHandles>,
    fonts: Res<SceneFonts>,
    mut images: ResMut<Assets<Image>>,
    mut acc: Local<f32>,
    mut first: Local<bool>,
) {
    // Repaint the core map at about 10 Hz, not every frame.
    *acc += time.delta_secs();
    if *first && *acc < 0.1 {
        return;
    }
    *acc = 0.0;
    *first = true;
    let t = game.reactor.tele();
    let mut canvas = Canvas::new(CORE_W, CORE_H, [8, 16, 16, 255]);
    paint_core_map(&mut canvas, &fonts.0, &t);
    if let Some(img) = images.get_mut(&h.core_tex) {
        if let Some(data) = img.data.as_mut() {
            let n = data.len().min(canvas.px.len());
            data[..n].copy_from_slice(&canvas.px[..n]);
        }
    }
}
