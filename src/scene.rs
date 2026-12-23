//! The control room: geometry, procedural materials, physical instruments,
//! lighting and the animated details driven by plant telemetry.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::asset::RenderAssetUsages;
use bevy::core_pipeline::bloom::Bloom;
use bevy::core_pipeline::fxaa::Fxaa;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::math::Affine2;
use bevy::pbr::{NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;
use bevy::render::camera::Exposure;
use bevy::render::mesh::{Indices, Mesh, PrimitiveTopology};

use crate::game::{console_seg_xform, Game, Station, TileTone, ALARM_TILES, DESK_TOP_Y};
use crate::gfx::{self, Canvas, DialSpec, Fonts, Rgba, SurfaceTex};
use crate::panels::{
    self, PAD_BUTTON_X, PAD_BUTTON_Z, PAD_FACE_D, PAD_FACE_W, PAD_LED_X, PAD_LED_Z,
};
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

/// LED on a station pad. `pad`: 0 SIUR, 1 COOLANT, 2 SIUT.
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

/// Marks a spotlight whose shadows follow the graphics preset. `tier` is the
/// lowest quality level (0 LOW .. 3 ULTRA) that turns its shadows on.
#[derive(Component)]
struct ShadowSpot {
    tier: u8,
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
    wall: Handle<StandardMaterial>,
    dado: Handle<StandardMaterial>,
    floor: Handle<StandardMaterial>,
    ceiling: Handle<StandardMaterial>,
    concrete: Handle<StandardMaterial>,
    wood: Handle<StandardMaterial>,
    housing_wall: Handle<StandardMaterial>,
    enamel_top: Handle<StandardMaterial>,
    panel: Handle<StandardMaterial>,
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
    [236, 74, 52, 255],
    [96, 214, 120, 255],
    [96, 188, 230, 255],
    [248, 190, 70, 255],
];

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

/// Textured material. Box UVs are in metres, so `tile_m` is the world size of
/// one texture repeat: large surfaces never stretch.
fn tex_mat(
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    tex: &SurfaceTex,
    tile_m: f32,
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
        uv_transform: Affine2::from_scale(Vec2::splat(1.0 / tile_m)),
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

/// Box mesh with UVs in metres on every face.
fn box_mesh(size: Vec3) -> Mesh {
    let (hx, hy, hz) = (size.x * 0.5, size.y * 0.5, size.z * 0.5);
    let mut pos: Vec<[f32; 3]> = Vec::with_capacity(24);
    let mut nrm: Vec<[f32; 3]> = Vec::with_capacity(24);
    let mut uv: Vec<[f32; 2]> = Vec::with_capacity(24);
    let mut idx: Vec<u32> = Vec::with_capacity(36);
    // origin, u axis, v axis, normal, u length, v length
    let faces: [(Vec3, Vec3, Vec3, Vec3, f32, f32); 6] = [
        (Vec3::new(-hx, -hy, hz), Vec3::X, Vec3::Y, Vec3::Z, size.x, size.y),
        (Vec3::new(hx, -hy, -hz), Vec3::NEG_X, Vec3::Y, Vec3::NEG_Z, size.x, size.y),
        (Vec3::new(hx, -hy, hz), Vec3::NEG_Z, Vec3::Y, Vec3::X, size.z, size.y),
        (Vec3::new(-hx, -hy, -hz), Vec3::Z, Vec3::Y, Vec3::NEG_X, size.z, size.y),
        (Vec3::new(-hx, hy, hz), Vec3::X, Vec3::NEG_Z, Vec3::Y, size.x, size.z),
        (Vec3::new(-hx, -hy, -hz), Vec3::X, Vec3::Z, Vec3::NEG_Y, size.x, size.z),
    ];
    for (o, u, v, n, uw, vw) in faces {
        let base = pos.len() as u32;
        for (du, dv) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
            let p = o + u * (uw * du) + v * (vw * dv);
            pos.push([p.x, p.y, p.z]);
            nrm.push([n.x, n.y, n.z]);
            uv.push([uw * du, vw * dv]);
        }
        idx.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nrm);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    m.insert_indices(Indices::U32(idx));
    m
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
    let mesh = meshes.add(box_mesh(size));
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
    let mesh = meshes.add(Sphere::new(radius).mesh().uv(14, 9));
    add_mesh(commands, mesh, mat.clone(), parent, pos, rot)
}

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

/// Add a small unshadowed lamp sphere.
fn add_lamp(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    mat: &Handle<StandardMaterial>,
    parent: Option<Entity>,
    pos: Vec3,
    radius: f32,
) -> Entity {
    let e = add_sphere(commands, meshes, mat, parent, pos, Quat::IDENTITY, radius);
    commands.entity(e).insert((NotShadowCaster, NotShadowReceiver));
    e
}

/// Build an analog gauge. Dial-local space: XY is the face, +Z points at the
/// viewer. Works for wall gauges (root_rot = identity) and desk gauges
/// (root_rot = -90 deg about X).
#[allow(clippy::too_many_arguments)]
fn add_dial(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    fonts: &Fonts,
    h: &VisualHandles,
    parent: Option<Entity>,
    root_pos: Vec3,
    root_rot: Quat,
    gid: GaugeId,
    face_size: f32,
    bezel: (f32, f32),
    needle_len: f32,
    housing_depth: f32,
    seed: u32,
) {
    let root = commands
        .spawn((Transform::from_translation(root_pos).with_rotation(root_rot), Visibility::default()))
        .id();
    if let Some(p) = parent {
        commands.entity(root).insert(ChildOf(p));
    }
    let spec = gauge_spec(gid);
    let face_mat = image_mat(materials, images, gfx::make_dial(fonts, &spec, seed), false, 0.12);
    let face_mesh = meshes.add(Rectangle::new(face_size, face_size));
    let face = add_mesh(commands, face_mesh, face_mat, Some(root), Vec3::ZERO, Quat::IDENTITY);
    commands.entity(face).insert(NotShadowCaster);
    // Housing barrel behind the face.
    let barrel = add_cyl(
        commands,
        meshes,
        &h.housing_wall,
        Some(root),
        Vec3::new(0.0, 0.0, -housing_depth * 0.5),
        Quat::from_rotation_x(FRAC_PI_2),
        bezel.1,
        housing_depth,
    );
    commands.entity(barrel).insert(NotShadowCaster);
    let bezel_mesh = meshes.add(Torus::new(bezel.0, bezel.1));
    let bz = add_mesh(commands, bezel_mesh, h.steel_dark.clone(), Some(root), Vec3::new(0.0, 0.0, 0.008), Quat::from_rotation_x(FRAC_PI_2));
    commands.entity(bz).insert(NotShadowCaster);
    // Needle: a pivot entity rotates about the hub.
    let pivot = commands
        .spawn((
            Transform::from_xyz(0.0, 0.0, 0.014),
            Visibility::default(),
            Needle(gid),
            NotShadowCaster,
            ChildOf(root),
        ))
        .id();
    let needle_mesh = meshes.add(Cuboid::new(face_size * 0.045, needle_len * 0.72, 0.004));
    let _ = add_mesh(commands, needle_mesh, h.black.clone(), Some(pivot), Vec3::new(0.0, needle_len * 0.34, 0.0), Quat::IDENTITY);
    add_cyl(commands, meshes, &h.steel_dark, Some(root), Vec3::new(0.0, 0.0, 0.014), Quat::from_rotation_x(FRAC_PI_2), face_size * 0.055, 0.012);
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
    let housing_tex = gfx::tex_enamel(101, [74.0, 76.0, 70.0], 0.35, true, 256, 256);

    let wall = tex_mat(&mut materials, &mut images, &wall_tex, 2.6, 0.92, 0.0);
    let dado = tex_mat(&mut materials, &mut images, &dado_tex, 1.8, 0.62, 0.0);
    let floor_mat = tex_mat(&mut materials, &mut images, &floor_tex, 2.4, 0.42, 0.06);
    let ceiling_mat = tex_mat(&mut materials, &mut images, &ceil_tex, 2.0, 0.95, 0.0);
    let concrete = tex_mat(&mut materials, &mut images, &conc_tex, 1.6, 0.9, 0.0);
    let wood = tex_mat(&mut materials, &mut images, &wood_tex, 0.9, 0.55, 0.0);
    let enamel_top = tex_mat(&mut materials, &mut images, &enamel_top_tex, 1.1, 0.48, 0.25);
    let panel = tex_mat(&mut materials, &mut images, &panel_tex, 0.9, 0.5, 0.3);
    let housing_wall = tex_mat(&mut materials, &mut images, &housing_tex, 0.6, 0.5, 0.4);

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
    let lamp_glow = emissive_mat(&mut materials, col(0.9, 0.86, 0.75), LinearRgba::rgb(15.0, 12.5, 8.8), 0.4);
    let lamp_glow_dim = emissive_mat(&mut materials, col(0.7, 0.68, 0.6), LinearRgba::rgb(5.5, 5.0, 3.8), 0.4);
    let lamp_glow_dead = std_mat(&mut materials, col(0.16, 0.16, 0.15), 0.4, 0.1);
    let bulb_warm = emissive_mat(&mut materials, col(1.0, 0.8, 0.5), LinearRgba::rgb(26.0, 15.0, 6.0), 0.3);
    let red_lamp = emissive_mat(&mut materials, col(0.45, 0.04, 0.03), LinearRgba::rgb(9.0, 0.7, 0.35), 0.35);
    let sodium = emissive_mat(&mut materials, col(1.0, 0.62, 0.22), LinearRgba::rgb(24.0, 9.0, 2.2), 0.35);
    let lamp_housing = std_mat(&mut materials, col(0.19, 0.20, 0.19), 0.5, 0.6);

    // ---- annunciator tiles ------------------------------------------------
    let mut annun_off_tiles: Vec<Handle<StandardMaterial>> = Vec::new();
    let mut annun_on_tiles: Vec<Handle<StandardMaterial>> = Vec::new();
    let mut annun_dim_tiles: Vec<Handle<StandardMaterial>> = Vec::new();
    for i in 0..ALARM_TILES.len() {
        let off = image_mat(&mut materials, &mut images, panels::make_annun_tex(&fonts, ALARM_TILES[i], None, i as u32), false, 0.05);
        annun_off_tiles.push(off);
        let slot = panels::tile_color(i);
        let on = image_mat(&mut materials, &mut images, panels::make_annun_tex(&fonts, ALARM_TILES[i], Some(slot), i as u32), false, 2.1);
        let dim_col = [
            (slot[0] as f32 * 0.52) as u8,
            (slot[1] as f32 * 0.52) as u8,
            (slot[2] as f32 * 0.52) as u8,
            255,
        ];
        let dim = image_mat(&mut materials, &mut images, panels::make_annun_tex(&fonts, ALARM_TILES[i], Some(dim_col), i as u32), false, 0.42);
        annun_on_tiles.push(on);
        annun_dim_tiles.push(dim);
    }

    // ---- LEDs and AZ-5 lamp ------------------------------------------------
    let led_colors: [(f32, f32, f32); 5] = [
        (1.0, 0.22, 0.10),
        (0.62, 0.90, 0.34),
        (1.0, 0.62, 0.16),
        (1.0, 0.86, 0.62),
        (1.0, 0.94, 0.80),
    ];
    let mut led_on = Vec::new();
    let mut led_off = Vec::new();
    for (c, (r, g, b)) in led_colors.iter().enumerate() {
        let base = col(r * 0.22, g * 0.22, b * 0.22);
        led_off.push(std_mat(&mut materials, base, 0.25, 0.0));
        let k = 5.5 + c as f32 * 0.35;
        led_on.push(emissive_mat(&mut materials, col(*r, *g, *b), LinearRgba::rgb(k * r, k * g, k * b), 0.22));
    }
    let az_off = emissive_mat(&mut materials, col(0.42, 0.035, 0.03), LinearRgba::rgb(1.4, 0.10, 0.06), 0.3);
    let az_on = emissive_mat(&mut materials, col(1.0, 0.12, 0.06), LinearRgba::rgb(22.0, 2.4, 1.0), 0.3);

    // ---- reactor core display texture -------------------------------------
    let mut core_canvas = Canvas::new(panels::CORE_W, panels::CORE_H, [22, 18, 14, 255]);
    panels::paint_core_map(&mut core_canvas, &fonts, &Telemetry::default());
    let core_tex = images.add(gfx::image_srgb(&core_canvas, false));
    let core_screen_mat = materials.add(StandardMaterial {
        base_color_texture: Some(core_tex.clone()),
        emissive: LinearRgba::rgb(1.25, 1.25, 1.25),
        emissive_texture: Some(core_tex.clone()),
        perceptual_roughness: 0.22,
        ..default()
    });

    let handles = VisualHandles {
        core_tex,
        led_on: led_on.try_into().unwrap_or_else(|_| panic!("led palette")),
        led_off: led_off.try_into().unwrap_or_else(|_| panic!("led palette")),
        az_off,
        az_on,
        wall,
        dado,
        floor: floor_mat,
        ceiling: ceiling_mat,
        concrete,
        wood,
        housing_wall,
        enamel_top,
        panel,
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

    let tile_mats = AnnunTileMats {
        off: annun_off_tiles,
        on: annun_on_tiles,
        dim: annun_dim_tiles,
    };

    // ---- build the room -----------------------------------------------------
    build_room(&mut commands, &mut meshes, &handles);
    let lamp_root = build_consoles(&mut commands, &mut meshes, &mut materials, &mut images, &fonts, &handles);
    build_mimic(&mut commands, &mut meshes, &mut materials, &mut images, &fonts, &handles, core_screen_mat, &tile_mats);
    build_doors(&mut commands, &mut meshes, &mut materials, &mut images, &fonts, &handles);
    build_window(&mut commands, &mut meshes, &handles);
    build_notice_board(&mut commands, &mut meshes, &mut materials, &mut images, &fonts, &handles);
    build_props(&mut commands, &mut meshes, &mut materials, &mut images, &fonts, &handles);
    build_lights(&mut commands, &mut meshes, &handles, lamp_root);
    build_dust(&mut commands, &mut meshes, &mut materials);
    build_camera(&mut commands);

    commands.insert_resource(tile_mats);
    commands.insert_resource(SceneFonts(fonts));
    commands.insert_resource(handles);
}

/// Control room shell. Must agree with `game::ROOM_*`.
const ROOM_H: f32 = 5.6;
const ROOM_HW: f32 = 11.0;
const ROOM_BACK: f32 = -6.0;
const ROOM_FRONT: f32 = 6.0;

#[derive(Resource)]
struct AnnunTileMats {
    off: Vec<Handle<StandardMaterial>>,
    on: Vec<Handle<StandardMaterial>>,
    dim: Vec<Handle<StandardMaterial>>,
}

// ===========================================================================
// Room shell
// ===========================================================================

fn build_room(commands: &mut Commands, meshes: &mut Assets<Mesh>, h: &VisualHandles) {
    let id = Quat::IDENTITY;

    // Floor and ceiling slabs (top faces carry metre-scaled UVs).
    add_box(commands, meshes, &h.floor, None, Vec3::new(0.0, -0.05, 0.0), id, Vec3::new(22.4, 0.10, 12.6));
    add_box(commands, meshes, &h.ceiling, None, Vec3::new(0.0, ROOM_H + 0.05, 0.0), id, Vec3::new(22.4, 0.10, 12.6));

    // Walls: inner faces at x = +-11.0, z = -6.0 and +6.0.
    add_box(commands, meshes, &h.wall, None, Vec3::new(0.0, ROOM_H * 0.5, ROOM_BACK - 0.12), id, Vec3::new(22.48, ROOM_H, 0.24));
    add_box(commands, meshes, &h.wall, None, Vec3::new(0.0, ROOM_H * 0.5, ROOM_FRONT + 0.12), id, Vec3::new(22.48, ROOM_H, 0.24));
    add_box(commands, meshes, &h.wall, None, Vec3::new(-ROOM_HW - 0.12, ROOM_H * 0.5, 0.0), id, Vec3::new(0.24, ROOM_H, 12.48));
    // Right wall in four pieces around the turbine-hall window:
    // opening z in [-3.4, -0.6], y in [1.40, 2.98].
    add_box(commands, meshes, &h.wall, None, Vec3::new(ROOM_HW + 0.12, 0.70, 0.0), id, Vec3::new(0.24, 1.40, 12.48));
    add_box(commands, meshes, &h.wall, None, Vec3::new(ROOM_HW + 0.12, 4.29, 0.0), id, Vec3::new(0.24, 2.62, 12.48));
    add_box(commands, meshes, &h.wall, None, Vec3::new(ROOM_HW + 0.12, 2.19, -4.70), id, Vec3::new(0.24, 1.58, 2.60));
    add_box(commands, meshes, &h.wall, None, Vec3::new(ROOM_HW + 0.12, 2.19, 2.70), id, Vec3::new(0.24, 1.58, 6.60));

    // Painted dado, chair rail and baseboard.
    let band = 1.55_f32;
    let band_y = 0.775_f32;
    add_box(commands, meshes, &h.dado, None, Vec3::new(0.0, band_y, ROOM_BACK + 0.005), id, Vec3::new(22.0, band, 0.03));
    add_box(commands, meshes, &h.dado, None, Vec3::new(0.0, band_y, ROOM_FRONT - 0.005), id, Vec3::new(22.0, band, 0.03));
    add_box(commands, meshes, &h.dado, None, Vec3::new(-ROOM_HW + 0.005, band_y, 0.0), id, Vec3::new(0.03, band, 12.0));
    add_box(commands, meshes, &h.dado, None, Vec3::new(ROOM_HW - 0.005, band_y, -4.70), id, Vec3::new(0.03, band, 2.60));
    add_box(commands, meshes, &h.dado, None, Vec3::new(ROOM_HW - 0.005, band_y, 2.70), id, Vec3::new(0.03, band, 6.60));
    let rail_y = 1.61_f32;
    add_box(commands, meshes, &h.wood, None, Vec3::new(0.0, rail_y, ROOM_BACK + 0.025), id, Vec3::new(22.0, 0.075, 0.055));
    add_box(commands, meshes, &h.wood, None, Vec3::new(0.0, rail_y, ROOM_FRONT - 0.025), id, Vec3::new(22.0, 0.075, 0.055));
    add_box(commands, meshes, &h.wood, None, Vec3::new(-ROOM_HW + 0.025, rail_y, 0.0), id, Vec3::new(0.055, 0.075, 12.0));
    add_box(commands, meshes, &h.wood, None, Vec3::new(ROOM_HW - 0.025, rail_y, -4.75), id, Vec3::new(0.055, 0.075, 2.50));
    add_box(commands, meshes, &h.wood, None, Vec3::new(ROOM_HW - 0.025, rail_y, 2.70), id, Vec3::new(0.055, 0.075, 6.60));
    let base_y = 0.08_f32;
    add_box(commands, meshes, &h.black, None, Vec3::new(0.0, base_y, ROOM_BACK + 0.02), id, Vec3::new(22.0, 0.16, 0.05));
    add_box(commands, meshes, &h.black, None, Vec3::new(0.0, base_y, ROOM_FRONT - 0.02), id, Vec3::new(22.0, 0.16, 0.05));
    add_box(commands, meshes, &h.black, None, Vec3::new(-ROOM_HW + 0.02, base_y, 0.0), id, Vec3::new(0.05, 0.16, 12.0));
    add_box(commands, meshes, &h.black, None, Vec3::new(ROOM_HW - 0.02, base_y, 0.0), id, Vec3::new(0.05, 0.16, 12.0));

    // Concrete pilasters and wall panels so the shell reads as a hall, not a box.
    for z in [-5.35_f32, 4.55, 5.65] {
        add_box(commands, meshes, &h.concrete, None, Vec3::new(-ROOM_HW + 0.08, ROOM_H * 0.5, z), id, Vec3::new(0.16, ROOM_H, 0.34));
    }
    for z in [-5.35_f32, 0.25, 4.75, 5.65] {
        add_box(commands, meshes, &h.concrete, None, Vec3::new(ROOM_HW - 0.08, ROOM_H * 0.5, z), id, Vec3::new(0.16, ROOM_H, 0.34));
    }
    for x in [-9.4_f32, -2.6, 2.6, 9.4] {
        add_box(commands, meshes, &h.concrete, None, Vec3::new(x, ROOM_H * 0.5, ROOM_FRONT - 0.08), id, Vec3::new(0.36, ROOM_H, 0.16));
    }
    // Upper wall moulding.
    let trim_y = 4.66_f32;
    add_box(commands, meshes, &h.wood, None, Vec3::new(0.0, trim_y, ROOM_FRONT - 0.015), id, Vec3::new(22.0, 0.05, 0.04));
    add_box(commands, meshes, &h.wood, None, Vec3::new(-ROOM_HW + 0.015, trim_y, 0.0), id, Vec3::new(0.04, 0.05, 12.0));
    add_box(commands, meshes, &h.wood, None, Vec3::new(ROOM_HW - 0.015, trim_y, 0.0), id, Vec3::new(0.04, 0.05, 12.0));

    // Ceiling beams.
    for z in [-3.2_f32, -0.8, 1.6, 4.0] {
        add_box(commands, meshes, &h.concrete, None, Vec3::new(0.0, ROOM_H - 0.16, z), id, Vec3::new(22.0, 0.28, 0.24));
    }
    for x in [-6.0_f32, -2.0, 2.0, 6.0] {
        add_box(commands, meshes, &h.concrete, None, Vec3::new(x, ROOM_H - 0.14, 0.0), id, Vec3::new(0.22, 0.24, 12.0));
    }

    // Ventilation duct across the ceiling with hanger straps.
    add_box(commands, meshes, &h.housing_wall, None, Vec3::new(0.0, ROOM_H - 0.48, 1.15), id, Vec3::new(21.6, 0.32, 0.52));
    for x in [-9.0_f32, -4.5, 0.0, 4.5, 9.0] {
        add_box(commands, meshes, &h.steel_dark, None, Vec3::new(x, ROOM_H - 0.30, 1.15), id, Vec3::new(0.06, 0.20, 0.62));
    }
    for x in [-7.0_f32, -2.1, 2.1, 7.0] {
        add_box(commands, meshes, &h.black, None, Vec3::new(x, ROOM_H - 0.48, 1.42), id, Vec3::new(0.9, 0.18, 0.02));
    }

    // Pipes below the ceiling along the back wall and down the left rear corner.
    let along_x = Quat::from_rotation_z(FRAC_PI_2);
    add_cyl(commands, meshes, &h.steel_light, None, Vec3::new(0.0, 5.26, -5.86), along_x, 0.065, 22.0);
    add_cyl(commands, meshes, &h.paint_red, None, Vec3::new(0.0, 5.13, -5.88), along_x, 0.045, 22.0);
    add_cyl(commands, meshes, &h.steel_light, None, Vec3::new(-10.80, ROOM_H * 0.5, -5.72), Quat::IDENTITY, 0.07, ROOM_H);
    add_cyl(commands, meshes, &h.paint_yellow, None, Vec3::new(-10.62, ROOM_H * 0.5, -5.75), Quat::IDENTITY, 0.04, ROOM_H);
    for x in [-8.0_f32, -4.0, 0.0, 4.0, 8.0] {
        add_box(commands, meshes, &h.steel_dark, None, Vec3::new(x, 5.20, -5.90), id, Vec3::new(0.06, 0.42, 0.13));
    }
    // Cable tray along the front wall.
    add_box(commands, meshes, &h.steel_dark, None, Vec3::new(0.0, 5.05, 5.86), id, Vec3::new(21.6, 0.05, 0.30));
    for x in [-8.0_f32, -3.0, 3.0, 8.0] {
        let cable = if x < 0.0 { &h.black } else { &h.paint_red };
        add_cyl(commands, meshes, cable, None, Vec3::new(x, 5.11, 5.84), along_x, 0.035, 3.4);
    }
}

// ===========================================================================
// Curved operator console bank
// ===========================================================================

fn station_gauges(station: Station) -> [GaugeId; 3] {
    match station {
        Station::Siur => [GaugeId::ThermalPct, GaugeId::FuelTemp, GaugeId::DrumPress],
        Station::Coolant => [GaugeId::DrumLevel, GaugeId::FlowPct, GaugeId::SteamFlow],
        Station::Siut => [GaugeId::ElecMw, GaugeId::GridFreq, GaugeId::SteamFlow],
    }
}

fn station_tile_labels(station: Station) -> [&'static str; 8] {
    match station {
        Station::Siur => ["AZ-5 ACTIVE", "AR-2 AUTO", "ROD DRIVE", "SYNCH OK", "RR BANKS", "AR BANKS", "AZ BANKS", "USP BANKS"],
        Station::Coolant => ["MCP 1-4", "MCP 5-8", "FEEDWATER", "BRU-K", "DRUM PRESS", "DRUM LVL", "CONDENSATE", "CIRC WATER"],
        Station::Siut => ["TSV 1 OPEN", "TSV 2 OPEN", "BRK 1 CLOSED", "BRK 2 CLOSED", "GVP 1", "GVP 2", "SYNC OK", "GRID OK"],
    }
}

fn station_tile_tones(station: Station) -> [TileTone; 8] {
    use TileTone::*;
    match station {
        Station::Siur => [Alarm, Ok, Warn, Ok, Warn, Warn, Alarm, Warn],
        Station::Coolant => [Ok, Ok, Ok, Warn, Status, Status, Ok, Ok],
        Station::Siut => [Ok, Ok, Ok, Ok, Status, Status, Warn, Warn],
    }
}

/// Dim backlit mosaic tile material for the console instrument boards.
fn dim_tile_mat(
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    fonts: &Fonts,
    label: &str,
    tone: TileTone,
    seed: u32,
) -> Handle<StandardMaterial> {
    let slot = panels::tone_color(tone);
    let dim = [
        (slot[0] as f32 * 0.62) as u8,
        (slot[1] as f32 * 0.62) as u8,
        (slot[2] as f32 * 0.62) as u8,
        255,
    ];
    image_mat(materials, images, panels::make_mosaic_tex(fonts, label, dim, seed), false, 0.42)
}

#[allow(clippy::too_many_arguments)]
fn build_consoles(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    fonts: &Fonts,
    h: &VisualHandles,
) -> Entity {
    let id = Quat::IDENTITY;
    let along_x = Quat::from_rotation_z(FRAC_PI_2);
    let face_rot = Quat::from_rotation_x(-FRAC_PI_2);
    let mut lamp_root = Entity::PLACEHOLDER;
    let pad_z = 0.15_f32;
    let board_z = -0.316_f32;
    let ceramic = std_mat(materials, col(0.64, 0.58, 0.46), 0.35, 0.0);
    let leather = std_mat(materials, col(0.10, 0.085, 0.062), 0.62, 0.0);
    let shade_mat = std_mat(materials, col(0.10, 0.22, 0.13), 0.38, 0.3);
    let binder_a = std_mat(materials, col(0.20, 0.25, 0.17), 0.6, 0.0);
    let binder_b = std_mat(materials, col(0.34, 0.12, 0.08), 0.6, 0.0);

    for seg in 0..5usize {
        let (center, yaw) = console_seg_xform(seg);
        let root = commands
            .spawn((Transform::from_translation(center).with_rotation(Quat::from_rotation_y(yaw)), Visibility::default()))
            .id();
        if seg == 4 {
            lamp_root = root;
        }
        let station = match seg {
            1 => Some(Station::Siur),
            2 => Some(Station::Coolant),
            3 => Some(Station::Siut),
            _ => None,
        };
        let pad_idx = match seg {
            1 => 0u8,
            2 => 1,
            3 => 2,
            _ => 3,
        };

        // Low desk body: top at DESK_TOP_Y, painted enamel cabinet.
        add_box(commands, meshes, &h.enamel_top, Some(root), Vec3::new(0.0, DESK_TOP_Y - 0.035, 0.0), id, Vec3::new(2.20, 0.07, 0.84));
        add_box(commands, meshes, &h.panel, Some(root), Vec3::new(0.0, 0.475, 0.40), id, Vec3::new(2.20, 0.95, 0.06));
        add_box(commands, meshes, &h.black, Some(root), Vec3::new(0.0, 0.05, 0.425), id, Vec3::new(2.20, 0.10, 0.05));
        add_box(commands, meshes, &h.steel_dark, Some(root), Vec3::new(-1.10, 0.50, 0.0), id, Vec3::new(0.05, 1.00, 0.84));
        add_box(commands, meshes, &h.steel_dark, Some(root), Vec3::new(1.10, 0.50, 0.0), id, Vec3::new(0.05, 1.00, 0.84));
        for sx in [-0.55_f32, 0.55] {
            add_box(commands, meshes, &h.steel_dark, Some(root), Vec3::new(sx, 0.46, 0.434), id, Vec3::new(0.98, 0.62, 0.02));
            add_box(commands, meshes, &h.steel_light, Some(root), Vec3::new(sx + 0.40, 0.46, 0.452), id, Vec3::new(0.03, 0.12, 0.03));
        }
        add_cyl(commands, meshes, &h.steel_light, Some(root), Vec3::new(0.0, 0.10, 0.47), along_x, 0.016, 2.0);

        // Low instrument backboard (top 1.455 m) so the mimic wall stays clear.
        add_box(commands, meshes, &h.panel, Some(root), Vec3::new(0.0, 1.21, -0.36), id, Vec3::new(2.20, 0.42, 0.08));
        add_box(commands, meshes, &h.steel_dark, Some(root), Vec3::new(0.0, 1.435, -0.36), id, Vec3::new(2.26, 0.04, 0.13));
        add_box(commands, meshes, &h.steel_dark, Some(root), Vec3::new(-1.102, 1.21, -0.33), id, Vec3::new(0.045, 0.44, 0.13));
        add_box(commands, meshes, &h.steel_dark, Some(root), Vec3::new(1.102, 1.21, -0.33), id, Vec3::new(0.045, 0.44, 0.13));

        if let Some(st) = station {
            // Three old analog dials on the left of the board.
            for (k, gid) in station_gauges(st).iter().enumerate() {
                add_dial(
                    commands, meshes, materials, images, fonts, h, Some(root),
                    Vec3::new(-0.74 + k as f32 * 0.30, 1.215, board_z),
                    id, *gid, 0.26, (0.118, 0.145), 0.175, 0.05,
                    900 + seg as u32 * 17 + k as u32 * 3,
                );
            }
            // Mosaic annunciator tiles: 4 columns x 2 rows of warm backlit windows.
            add_box(commands, meshes, &h.black, Some(root), Vec3::new(0.58, 1.22, -0.322), id, Vec3::new(1.08, 0.36, 0.02));
            let labels = station_tile_labels(st);
            let tones = station_tile_tones(st);
            for (i, lab) in labels.iter().enumerate() {
                let tx = 0.19 + (i % 4) as f32 * 0.26;
                let ty = 1.30 - (i / 4) as f32 * 0.16;
                let mat = dim_tile_mat(materials, images, fonts, lab, tones[i], 500 + seg as u32 * 11 + i as u32);
                let e = add_plate(commands, meshes, &mat, Some(root), Vec3::new(tx, ty, -0.310), id, 0.225, 0.14);
                commands.entity(e).insert(NotShadowCaster);
            }
            let plate_mat = image_mat(materials, images, panels::make_station_plate(fonts, st, 31 + seg as u32 * 7), false, 0.16);
            add_plate(commands, meshes, &plate_mat, Some(root), Vec3::new(0.0, 0.85, 0.434), id, 1.30, 0.08125);
        } else {
            // Outer wings: two dials and a 2x2 block of static mosaic tiles.
            let gids = if seg == 0 {
                [GaugeId::DrumPress, GaugeId::DrumLevel]
            } else {
                [GaugeId::FlowPct, GaugeId::SteamFlow]
            };
            for (k, gid) in gids.iter().enumerate() {
                add_dial(
                    commands, meshes, materials, images, fonts, h, Some(root),
                    Vec3::new(-0.66 + k as f32 * 0.36, 1.215, board_z),
                    id, *gid, 0.26, (0.118, 0.145), 0.175, 0.05,
                    960 + seg as u32 * 19 + k as u32 * 3,
                );
            }
            add_box(commands, meshes, &h.black, Some(root), Vec3::new(0.58, 1.225, -0.322), id, Vec3::new(1.08, 0.22, 0.02));
            let tiles: [(&str, TileTone); 4] = if seg == 0 {
                [("AZ-5", TileTone::Alarm), ("ROD PWR", TileTone::Warn), ("BUS A", TileTone::Status), ("SPARE", TileTone::Status)]
            } else {
                [("BUS B", TileTone::Status), ("TURB AUX", TileTone::Warn), ("LAMP TEST", TileTone::Status), ("SPARE", TileTone::Status)]
            };
            for (i, (lab, tone)) in tiles.iter().enumerate() {
                let tx = 0.17 + i as f32 * 0.26;
                let mat = dim_tile_mat(materials, images, fonts, lab, *tone, 620 + seg as u32 * 13 + i as u32);
                let e = add_plate(commands, meshes, &mat, Some(root), Vec3::new(tx, 1.22, -0.310), id, 0.225, 0.14);
                commands.entity(e).insert(NotShadowCaster);
            }
            let label = if seg == 0 { "OPERATIONS · DESK 4-A" } else { "OPERATIONS · DESK 4-B" };
            let plate_mat = image_mat(materials, images, panels::make_label_plate(fonts, label, 640, 40, 22.0, gfx::CREAM_DIM, 51 + seg as u32), false, 0.16);
            add_plate(commands, meshes, &plate_mat, Some(root), Vec3::new(0.0, 0.85, 0.434), id, 1.30, 0.08125);
        }

        // Desk top: engraved pad with the physical button and lamps, or a writing mat.
        if let Some(st) = station {
            let face_mat = image_mat(materials, images, panels::make_pad_face(fonts, st, 300 + seg as u32 * 13), false, 0.10);
            let face = add_plate(commands, meshes, &face_mat, Some(root), Vec3::new(0.0, DESK_TOP_Y + 0.003, pad_z), face_rot, PAD_FACE_W, PAD_FACE_D);
            commands.entity(face).insert(NotShadowCaster);
            let led_colors: [u8; 4] = match st {
                Station::Siur => [0, 1, 1, 2],
                Station::Coolant => [1, 1, 1, 1],
                Station::Siut => [1, 1, 1, 1],
            };
            for (idx, zoff) in PAD_LED_Z.iter().enumerate() {
                let e = add_lamp(
                    commands, meshes, &h.led_off[led_colors[idx] as usize], Some(root),
                    Vec3::new(PAD_LED_X, DESK_TOP_Y + 0.014, pad_z + zoff), 0.0115,
                );
                commands.entity(e).insert(PadLed { pad: pad_idx, idx: idx as u8, color: led_colors[idx] });
            }
            let btn_x = PAD_BUTTON_X;
            let btn_z = pad_z + PAD_BUTTON_Z;
            add_cyl(commands, meshes, &h.black, Some(root), Vec3::new(btn_x, DESK_TOP_Y + 0.010, btn_z), id, 0.042, 0.020);
            add_cyl(commands, meshes, &h.steel_light, Some(root), Vec3::new(btn_x, DESK_TOP_Y + 0.024, btn_z), id, 0.030, 0.014);
        } else if seg == 4 {
            add_box(commands, meshes, &leather, Some(root), Vec3::new(0.0, DESK_TOP_Y + 0.002, 0.16), id, Vec3::new(1.55, 0.006, 0.34));
        }
    }

    // ---- AZ-5 mushroom and telephone on the far-left desk -------------------
    let (c0, yaw0) = console_seg_xform(0);
    let root0 = commands
        .spawn((Transform::from_translation(c0).with_rotation(Quat::from_rotation_y(yaw0)), Visibility::default()))
        .id();
    let ax = 0.50_f32;
    let az = 0.02_f32;
    add_cyl(commands, meshes, &h.paint_yellow, Some(root0), Vec3::new(ax, DESK_TOP_Y + 0.012, az), id, 0.105, 0.024);
    add_cyl(commands, meshes, &h.paint_red, Some(root0), Vec3::new(ax, DESK_TOP_Y + 0.028, az), id, 0.090, 0.018);
    add_cyl(commands, meshes, &h.steel_light, Some(root0), Vec3::new(ax, DESK_TOP_Y + 0.050, az), id, 0.030, 0.036);
    let cap = add_sphere(commands, meshes, &h.az_off, Some(root0), Vec3::new(ax, DESK_TOP_Y + 0.082, az), id, 0.068);
    commands.entity(cap).insert((
        AzLamp,
        Transform::from_xyz(ax, DESK_TOP_Y + 0.082, az).with_scale(Vec3::new(1.0, 0.62, 1.0)),
    ));
    let collar = meshes.add(Torus::new(0.090, 0.108));
    add_mesh(commands, collar, h.steel_dark.clone(), Some(root0), Vec3::new(ax, DESK_TOP_Y + 0.040, az), id);
    let az_plate = image_mat(materials, images, panels::make_label_plate(fonts, "AZ-5 · EMERGENCY SCRAM", 640, 40, 21.0, [244, 170, 90, 255], 9), false, 0.22);
    add_plate(commands, meshes, &az_plate, Some(root0), Vec3::new(ax, DESK_TOP_Y + 0.006, az + 0.19), face_rot, 1.00, 0.0625);

    // Bakelite telephone on the far-left desk.
    let px = -0.58_f32;
    let pz = 0.06_f32;
    let phone_rot = Quat::from_rotation_y(0.22);
    add_box(commands, meshes, &h.black, Some(root0), Vec3::new(px, DESK_TOP_Y + 0.036, pz), phone_rot, Vec3::new(0.21, 0.07, 0.17));
    add_box(commands, meshes, &h.black, Some(root0), Vec3::new(px, DESK_TOP_Y + 0.100, pz), phone_rot, Vec3::new(0.25, 0.05, 0.06));
    for dx in [-0.09_f32, 0.09] {
        let off = phone_rot * Vec3::new(dx, 0.0, 0.0);
        add_cyl(commands, meshes, &h.black, Some(root0), Vec3::new(px, DESK_TOP_Y + 0.085, pz) + off, Quat::from_rotation_z(FRAC_PI_2), 0.036, 0.065);
    }
    // Log binders beside the AZ-5 plate.
    add_box(commands, meshes, &binder_a, Some(root0), Vec3::new(-0.18, DESK_TOP_Y + 0.012, 0.30), Quat::from_rotation_y(0.05), Vec3::new(0.26, 0.024, 0.22));
    add_box(commands, meshes, &binder_b, Some(root0), Vec3::new(-0.16, DESK_TOP_Y + 0.032, 0.30), Quat::from_rotation_y(0.02), Vec3::new(0.25, 0.022, 0.21));

    // ---- Desk lamp and mug on the far-right desk ----------------------------
    let (c4, yaw4) = console_seg_xform(4);
    let root4 = commands
        .spawn((Transform::from_translation(c4).with_rotation(Quat::from_rotation_y(yaw4)), Visibility::default()))
        .id();
    let lx = 0.52_f32;
    let lz = 0.06_f32;
    add_cyl(commands, meshes, &h.steel_dark, Some(root4), Vec3::new(lx, DESK_TOP_Y + 0.019, lz), id, 0.085, 0.028);
    add_cyl(commands, meshes, &h.steel_light, Some(root4), Vec3::new(lx, DESK_TOP_Y + 0.215, lz), id, 0.016, 0.36);
    add_cyl(commands, meshes, &h.steel_light, Some(root4), Vec3::new(lx, DESK_TOP_Y + 0.430, lz + 0.055), Quat::from_rotation_x(1.05), 0.014, 0.20);
    let shade_mesh = meshes.add(Cone::new(0.115, 0.14));
    add_mesh(commands, shade_mesh, shade_mat, Some(root4), Vec3::new(lx, DESK_TOP_Y + 0.470, lz + 0.115), id);
    add_sphere(commands, meshes, &h.bulb_warm, Some(root4), Vec3::new(lx, DESK_TOP_Y + 0.420, lz + 0.115), id, 0.034);
    add_cyl(commands, meshes, &ceramic, Some(root4), Vec3::new(-0.52, DESK_TOP_Y + 0.053, 0.22), id, 0.042, 0.095);

    lamp_root
}

// ===========================================================================
// Panoramic mimic wall with the reactor core display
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

    // Backing panel and heavy trim: 20.4 m wide, 3.6 m tall, bottom at 1.4 m.
    add_box(commands, meshes, &h.panel, None, Vec3::new(0.0, 3.20, -5.94), id, Vec3::new(20.4, 3.60, 0.10));
    for sx in [-10.24_f32, 10.24] {
        add_box(commands, meshes, &h.steel_dark, None, Vec3::new(sx, 3.20, -5.90), id, Vec3::new(0.10, 3.72, 0.16));
    }
    add_box(commands, meshes, &h.steel_dark, None, Vec3::new(0.0, 5.03, -5.90), id, Vec3::new(20.6, 0.10, 0.16));
    add_box(commands, meshes, &h.steel_dark, None, Vec3::new(0.0, 1.37, -5.90), id, Vec3::new(20.6, 0.10, 0.16));

    // Header plate (aspect matched to its texture: 1600 x 48).
    let header = image_mat(materials, images, panels::make_header_plate(fonts), false, 0.38);
    add_plate(commands, meshes, &header, None, Vec3::new(0.0, 4.84, -5.882), id, 9.6, 0.288);

    // ---- Hero: big reactor core mosaic --------------------------------------
    let core_x = -1.95_f32;
    let core_y = 3.02_f32;
    add_box(commands, meshes, &h.steel_dark, None, Vec3::new(core_x, core_y, -5.875), id, Vec3::new(5.22, 3.33, 0.07));
    add_box(commands, meshes, &h.black, None, Vec3::new(core_x, core_y, -5.838), id, Vec3::new(5.10, 3.21, 0.02));
    let screen = add_plate(commands, meshes, &core_screen_mat, None, Vec3::new(core_x, core_y, -5.826), id, 5.04, 3.15);
    commands.entity(screen).insert(NotShadowCaster);
    for (dx, dy) in [(-2.50_f32, 1.60_f32), (2.50, 1.60), (-2.50, -1.60), (2.50, -1.60)] {
        add_lamp(commands, meshes, &h.steel_light, None, Vec3::new(core_x + dx, core_y + dy, -5.836), 0.018);
    }

    // ---- Far-left: 6 kV switchgear bus A ------------------------------------
    for (side, bus, seed) in [(-1.0_f32, "6 kV SWITCHGEAR · BUS A", 63u32), (1.0, "6 kV SWITCHGEAR · BUS B", 75)] {
        let wx = side * 9.20;
        add_box(commands, meshes, &h.panel, None, Vec3::new(wx, 3.16, -5.90), id, Vec3::new(1.45, 3.08, 0.09));
        add_box(commands, meshes, &h.steel_dark, None, Vec3::new(wx, 4.73, -5.86), id, Vec3::new(1.55, 0.07, 0.15));
        add_box(commands, meshes, &h.steel_dark, None, Vec3::new(wx, 1.60, -5.86), id, Vec3::new(1.55, 0.07, 0.15));
        add_box(commands, meshes, &h.black, None, Vec3::new(wx, 3.14, -5.84), id, Vec3::new(1.24, 2.36, 0.035));
        for r in 0..5usize {
            let y = 4.06 - r as f32 * 0.44;
            for c in 0..6usize {
                let x = wx + (c as f32 - 2.5) * 0.19;
                add_box(commands, meshes, &h.steel_light, None, Vec3::new(x, y, -5.815), id, Vec3::new(0.05, 0.10, 0.03));
                add_box(commands, meshes, &h.steel_dark, None, Vec3::new(x, y, -5.795), id, Vec3::new(0.07, 0.028, 0.025));
                let lc = if (r + c + (side > 0.0) as usize) % 4 == 0 { 2 } else if (r * 3 + c) % 5 == 0 { 1 } else { 4 };
                add_lamp(commands, meshes, &h.led_on[lc], None, Vec3::new(x, y - 0.105, -5.805), 0.017);
            }
        }
        let lab = image_mat(materials, images, panels::make_label_plate(fonts, bus, 512, 30, 17.0, gfx::CREAM_DIM, seed), false, 0.14);
        add_plate(commands, meshes, &lab, None, Vec3::new(wx, 4.48, -5.85), id, 1.30, 0.0762);
    }

    // ---- Left column: three big reactor dials -------------------------------
    let dx_left = -7.55_f32;
    for (k, gid) in [GaugeId::ThermalPct, GaugeId::FuelTemp, GaugeId::DrumPress].iter().enumerate() {
        add_dial(
            commands, meshes, materials, images, fonts, h, None,
            Vec3::new(dx_left, 3.92 - k as f32 * 0.90, -5.86),
            id, *gid, 0.56, (0.265, 0.300), 0.32, 0.07,
            1401 + k as u32 * 2,
        );
    }
    let left_lab = image_mat(materials, images, panels::make_label_plate(fonts, "REACTOR PARAMETERS", 512, 34, 19.0, gfx::CREAM_DIM, 1403), false, 0.16);
    add_plate(commands, meshes, &left_lab, None, Vec3::new(dx_left, 1.60, -5.88), id, 1.45, 0.0963);

    // ---- Control rod position mosaic ----------------------------------------
    let rx0 = -6.05_f32;
    add_box(commands, meshes, &h.panel, None, Vec3::new(rx0, 3.16, -5.90), id, Vec3::new(1.45, 2.50, 0.09));
    add_box(commands, meshes, &h.steel_dark, None, Vec3::new(rx0, 4.43, -5.86), id, Vec3::new(1.55, 0.07, 0.15));
    add_box(commands, meshes, &h.steel_dark, None, Vec3::new(rx0, 1.89, -5.86), id, Vec3::new(1.55, 0.07, 0.15));
    add_box(commands, meshes, &h.black, None, Vec3::new(rx0, 3.14, -5.845), id, Vec3::new(1.24, 2.24, 0.03));
    let rod_title = image_mat(materials, images, panels::make_label_plate(fonts, "CONTROL RODS", 512, 30, 18.0, gfx::CREAM_DIM, 1420), false, 0.14);
    add_plate(commands, meshes, &rod_title, None, Vec3::new(rx0, 4.16, -5.826), id, 1.12, 0.0656);
    let bank_names = ["RR", "AR", "AZ", "USP"];
    let bank_cols: [usize; 4] = [2, 4, 0, 1];
    for c in 0..4usize {
        let x = rx0 + (c as f32 - 1.5) * 0.28;
        let lab = image_mat(materials, images, panels::make_label_plate(fonts, bank_names[c], 256, 30, 18.0, gfx::CREAM_DIM, 1421 + c as u32), false, 0.14);
        add_plate(commands, meshes, &lab, None, Vec3::new(x, 3.985, -5.824), id, 0.34, 0.0398);
        for r in 0..5usize {
            let y = 3.72 - r as f32 * 0.30;
            add_box(commands, meshes, &h.steel_dark, None, Vec3::new(x, y, -5.826), id, Vec3::new(0.16, 0.10, 0.02));
            let lit = (r + c) % 3 != 2;
            let mat = if lit { &h.led_on[bank_cols[c]] } else { &h.led_off[bank_cols[c]] };
            add_lamp(commands, meshes, mat, None, Vec3::new(x, y, -5.808), 0.030);
        }
    }
    let ins_lab = image_mat(materials, images, panels::make_label_plate(fonts, "INSERTION", 512, 26, 15.0, gfx::CREAM_DIM, 1430), false, 0.12);
    add_plate(commands, meshes, &ins_lab, None, Vec3::new(rx0, 2.26, -5.826), id, 1.05, 0.0533);

    // ---- Annunciator banks (20 tiles) ---------------------------------------
    let row_y = [4.38_f32, 4.1175, 3.855, 3.5925, 3.33];
    let bank_x = [1.42_f32, 2.86];
    for (block, bx) in bank_x.iter().enumerate() {
        add_box(commands, meshes, &h.black, None, Vec3::new(*bx, 3.855, -5.90), id, Vec3::new(1.36, 1.30, 0.04));
        for (row, y) in row_y.iter().enumerate() {
            for col in 0..2usize {
                let index = if block == 0 { row * 2 + col } else { 10 + row * 2 + col };
                let x = bx - 0.33 + col as f32 * 0.66;
                let mesh = meshes.add(Rectangle::new(0.60, 0.1875));
                let e = add_mesh(commands, mesh, tile_mats.off[index].clone(), None, Vec3::new(x, *y, -5.872), id);
                commands.entity(e).insert((AnnunTile { index }, NotShadowCaster));
            }
        }
        let bank = if block == 0 { "ALARM ANNUNCIATOR · BANK A" } else { "ALARM ANNUNCIATOR · BANK B" };
        let label = image_mat(materials, images, panels::make_label_plate(fonts, bank, 512, 30, 17.0, gfx::CREAM_DIM, 18 + block as u32), false, 0.16);
        add_plate(commands, meshes, &label, None, Vec3::new(*bx, 3.005, -5.88), id, 1.26, 0.0738);
    }

    // ---- Under the banks: synchroscope, clock, grid frequency ---------------
    let sy = 2.30_f32;
    let hub = -5.86_f32;
    let sx = 1.10_f32;
    add_cyl(commands, meshes, &h.housing_wall, None, Vec3::new(sx, sy, hub - 0.035), Quat::from_rotation_x(FRAC_PI_2), 0.30, 0.07);
    let synchro_mat = image_mat(materials, images, gfx::make_synchro_dial(fonts, 512, 77), false, 0.16);
    let syn_face = add_plate(commands, meshes, &synchro_mat, None, Vec3::new(sx, sy, hub), id, 0.56, 0.56);
    commands.entity(syn_face).insert(NotShadowCaster);
    let bezel = meshes.add(Torus::new(0.280, 0.312));
    add_mesh(commands, bezel, h.steel_dark.clone(), None, Vec3::new(sx, sy, hub + 0.008), Quat::from_rotation_x(FRAC_PI_2));
    let rotor_pivot = commands
        .spawn((Transform::from_xyz(sx, sy, hub + 0.014), Visibility::default(), SynchroRotor, NotShadowCaster))
        .id();
    let rotor_mesh = meshes.add(Cuboid::new(0.024, 0.50, 0.006));
    let _ = add_mesh(commands, rotor_mesh, h.black.clone(), Some(rotor_pivot), Vec3::ZERO, id);

    let cx = 1.88_f32;
    let cy_clock = 2.32_f32;
    add_cyl(commands, meshes, &h.housing_wall, None, Vec3::new(cx, cy_clock, hub - 0.035), Quat::from_rotation_x(FRAC_PI_2), 0.225, 0.07);
    let clock_mat = image_mat(materials, images, gfx::make_clock_face(fonts, 384, 13), false, 0.14);
    let clock_face = add_plate(commands, meshes, &clock_mat, None, Vec3::new(cx, cy_clock, hub), id, 0.42, 0.42);
    commands.entity(clock_face).insert(NotShadowCaster);
    let bezel2 = meshes.add(Torus::new(0.210, 0.238));
    add_mesh(commands, bezel2, h.steel_dark.clone(), None, Vec3::new(cx, cy_clock, hub + 0.008), Quat::from_rotation_x(FRAC_PI_2));
    let clock_root = commands
        .spawn((Transform::from_xyz(cx, cy_clock, hub + 0.014), Visibility::default()))
        .id();
    for (which, w, len, mat, z) in [
        (0u8, 0.022_f32, 0.10_f32, &h.black, 0.0_f32),
        (1, 0.015, 0.15, &h.black, 0.003),
        (2, 0.007, 0.165, &h.paint_red, 0.006),
    ] {
        let pivot = commands
            .spawn((Transform::from_xyz(0.0, 0.0, z), Visibility::default(), ClockHand { which }, NotShadowCaster, ChildOf(clock_root)))
            .id();
        let mesh = meshes.add(Cuboid::new(w, len * 0.72, 0.004));
        let _ = add_mesh(commands, mesh, mat.clone(), Some(pivot), Vec3::new(0.0, len * 0.34, 0.0), id);
    }
    add_cyl(commands, meshes, &h.steel_dark, Some(clock_root), Vec3::new(0.0, 0.0, 0.010), Quat::from_rotation_x(FRAC_PI_2), 0.020, 0.016);

    add_dial(commands, meshes, materials, images, fonts, h, None, Vec3::new(2.68, 2.30, -5.86), id, GaugeId::GridFreq, 0.44, (0.205, 0.238), 0.24, 0.07, 1411);
    let sync_row = image_mat(
        materials, images,
        panels::make_label_plate(fonts, "SYNCHRONISER  ·  CLOCK  ·  GRID FREQUENCY", 1024, 30, 17.0, gfx::CREAM_DIM, 1412),
        false, 0.16,
    );
    add_plate(commands, meshes, &sync_row, None, Vec3::new(1.90, 1.86, -5.88), id, 2.30, 0.0674);

    // ---- Right column: steam flow and electric power dials ------------------
    let dx_right = 4.42_f32;
    add_dial(commands, meshes, materials, images, fonts, h, None, Vec3::new(dx_right, 3.92, -5.86), id, GaugeId::SteamFlow, 0.56, (0.265, 0.300), 0.32, 0.07, 1421);
    add_dial(commands, meshes, materials, images, fonts, h, None, Vec3::new(dx_right, 3.02, -5.86), id, GaugeId::ElecMw, 0.56, (0.265, 0.300), 0.32, 0.07, 1422);
    let right_lab = image_mat(materials, images, panels::make_label_plate(fonts, "TURBINE · GENERATOR", 512, 34, 19.0, gfx::CREAM_DIM, 1423), false, 0.16);
    add_plate(commands, meshes, &right_lab, None, Vec3::new(dx_right, 2.40, -5.88), id, 1.35, 0.0896);
    let right_sub = image_mat(materials, images, panels::make_label_plate(fonts, "UNIT 4 · 500 MW × 2", 512, 30, 16.0, gfx::CREAM_DIM, 1424), false, 0.12);
    add_plate(commands, meshes, &right_sub, None, Vec3::new(dx_right, 1.80, -5.88), id, 1.20, 0.0703);

    // ---- Right status boards ------------------------------------------------
    for (px, title, seed) in [(5.80_f32, "GENERATOR OUTPUT · TG-1 / TG-2", 61u32), (7.25, "UNIT AUXILIARIES · 6 kV", 73)] {
        add_box(commands, meshes, &h.black, None, Vec3::new(px, 3.12, -5.885), id, Vec3::new(1.34, 2.10, 0.04));
        let lab = image_mat(materials, images, panels::make_label_plate(fonts, title, 512, 32, 17.0, gfx::CREAM_DIM, seed), false, 0.16);
        add_plate(commands, meshes, &lab, None, Vec3::new(px, 3.94, -5.862), id, 1.22, 0.0763);
        for r in 0..7usize {
            let y = 3.66 - r as f32 * 0.24;
            for c in 0..2usize {
                let x = px - 0.29 + c as f32 * 0.58;
                add_box(commands, meshes, &h.steel_light, None, Vec3::new(x, y, -5.862), id, Vec3::new(0.07, 0.12, 0.025));
                add_box(commands, meshes, &h.steel_dark, None, Vec3::new(x, y, -5.845), id, Vec3::new(0.09, 0.03, 0.02));
                let lc = if (r + c + seed as usize) % 5 == 0 { 2 } else if (r * 3 + c) % 4 == 0 { 1 } else { 4 };
                let mat = if (r + c) % 3 == 0 { &h.led_off[lc] } else { &h.led_on[lc] };
                add_lamp(commands, meshes, mat, None, Vec3::new(x, y - 0.08, -5.858), 0.015);
            }
        }
    }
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
        .spawn((Transform::from_xyz(wall_x, 0.0, z).with_rotation(Quat::from_rotation_y(facing * FRAC_PI_2)), Visibility::default()))
        .id();

    add_box(commands, meshes, &h.steel_dark, Some(root), Vec3::new(-0.97, 1.30, 0.03), id, Vec3::new(0.16, 2.60, 0.20));
    add_box(commands, meshes, &h.steel_dark, Some(root), Vec3::new(0.97, 1.30, 0.03), id, Vec3::new(0.16, 2.60, 0.20));
    add_box(commands, meshes, &h.steel_dark, Some(root), Vec3::new(0.0, 2.66, 0.03), id, Vec3::new(2.10, 0.18, 0.20));
    add_box(commands, meshes, &h.paint_yellow, Some(root), Vec3::new(0.0, 2.47, 0.125), id, Vec3::new(1.80, 0.05, 0.012));

    add_box(commands, meshes, &h.steel_dark, Some(root), Vec3::new(0.0, 1.25, 0.06), id, Vec3::new(1.76, 2.34, 0.11));
    let face = image_mat(materials, images, panels::make_door_face(fonts, title, sub, seed), false, 0.07);
    add_plate(commands, meshes, &face, Some(root), Vec3::new(0.0, 1.25, 0.118), id, 1.76, 2.34);

    for y in [0.32_f32, 1.25, 2.18] {
        add_box(commands, meshes, &h.steel_light, Some(root), Vec3::new(-0.90, y, 0.125), id, Vec3::new(0.11, 0.18, 0.05));
        add_cyl(commands, meshes, &h.steel_dark, Some(root), Vec3::new(-0.90, y, 0.155), id, 0.022, 0.17);
    }

    let wheel_z = 0.175;
    let rim = meshes.add(Torus::new(0.195, 0.238));
    add_mesh(commands, rim, h.steel_light.clone(), Some(root), Vec3::new(0.0, 1.22, wheel_z), Quat::from_rotation_x(FRAC_PI_2));
    for k in 0..4 {
        let ang = k as f32 * std::f32::consts::FRAC_PI_4;
        let spoke = meshes.add(Cuboid::new(0.40, 0.03, 0.028));
        add_mesh(commands, spoke, h.steel_light.clone(), Some(root), Vec3::new(0.0, 1.22, wheel_z), Quat::from_rotation_z(ang));
    }
    add_cyl(commands, meshes, &h.steel_dark, Some(root), Vec3::new(0.0, 1.22, 0.15), Quat::from_rotation_x(FRAC_PI_2), 0.06, 0.09);
    add_sphere(commands, meshes, &h.steel_light, Some(root), Vec3::new(0.0, 1.22, wheel_z + 0.02), id, 0.045);

    for y in [0.28_f32, 0.92, 1.56, 2.20] {
        add_sphere(commands, meshes, &h.steel_light, Some(root), Vec3::new(-0.97, y, 0.132), id, 0.022);
        add_sphere(commands, meshes, &h.steel_light, Some(root), Vec3::new(0.97, y, 0.132), id, 0.022);
    }

    add_box(commands, meshes, &h.black, Some(root), Vec3::new(0.0, 2.86, 0.07), id, Vec3::new(0.36, 0.14, 0.10));
    add_box(commands, meshes, &h.red_lamp, Some(root), Vec3::new(0.0, 2.86, 0.126), id, Vec3::new(0.20, 0.055, 0.016));
    let lock_plate = image_mat(materials, images, panels::make_label_plate(fonts, "SECURITY LOCKDOWN · DOOR BOLTED", 512, 30, 17.0, [244, 170, 90, 255], 20), false, 0.4);
    add_plate(commands, meshes, &lock_plate, Some(root), Vec3::new(0.0, 3.12, 0.035), id, 1.10, 0.065);

    add_cyl(commands, meshes, &h.steel_dark, Some(root), Vec3::new(1.22, 2.2, 0.03), Quat::from_rotation_x(FRAC_PI_2), 0.05, 0.03);
    add_sphere(commands, meshes, &h.red_lamp, Some(root), Vec3::new(1.22, 2.2, 0.075), id, 0.042);
}

// ===========================================================================
// Window and static turbine hall
// ===========================================================================

fn build_window(commands: &mut Commands, meshes: &mut Assets<Mesh>, h: &VisualHandles) {
    let id = Quat::IDENTITY;
    let root = commands
        .spawn((Transform::from_xyz(ROOM_HW, 2.19, -2.0).with_rotation(Quat::from_rotation_y(-FRAC_PI_2)), Visibility::default()))
        .id();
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
    for x in [-0.7_f32, 0.7] {
        add_box(commands, meshes, &h.steel_light, Some(root), Vec3::new(x, 0.0, 0.07), id, Vec3::new(0.05, 0.14, 0.05));
    }

    // ---- Static turbine hall beyond the glass (shifted with the wider room) --
    let hall_floor_y = -1.6_f32;
    add_box(commands, meshes, &h.concrete, None, Vec3::new(14.9, hall_floor_y - 0.1, -2.0), id, Vec3::new(7.4, 0.2, 14.0));
    add_box(commands, meshes, &h.concrete, None, Vec3::new(18.2, 2.8, -2.0), id, Vec3::new(0.4, 9.0, 14.0));
    add_box(commands, meshes, &h.concrete, None, Vec3::new(14.9, 7.3, -2.0), id, Vec3::new(7.4, 0.2, 14.0));
    for z in [-7.4_f32, -4.6, -1.8, 1.0, 3.8] {
        for x in [12.65_f32, 16.4] {
            add_box(commands, meshes, &h.panel, None, Vec3::new(x, 2.85, z), id, Vec3::new(0.32, 8.9, 0.32));
        }
        add_box(commands, meshes, &h.steel_dark, None, Vec3::new(14.9, 6.9, z), id, Vec3::new(4.2, 0.22, 0.16));
    }
    let tx = 14.5_f32;
    let shaft_y = 0.55_f32;
    add_box(commands, meshes, &h.concrete, None, Vec3::new(tx, -0.7, -0.4), id, Vec3::new(2.0, 1.8, 9.4));
    let along_z = Quat::from_rotation_x(FRAC_PI_2);
    add_cyl(commands, meshes, &h.steel_light, None, Vec3::new(tx, shaft_y + 0.15, -4.0), along_z, 0.72, 2.2);
    add_cyl(commands, meshes, &h.steel_light, None, Vec3::new(tx, shaft_y + 0.28, -1.7), along_z, 1.02, 2.6);
    add_cyl(commands, meshes, &h.lamp_housing, None, Vec3::new(tx, shaft_y + 0.12, 1.2), along_z, 0.80, 2.8);
    add_cyl(commands, meshes, &h.steel_dark, None, Vec3::new(tx, shaft_y + 0.12, 3.1), along_z, 0.42, 1.0);
    add_cyl(commands, meshes, &h.steel_dark, None, Vec3::new(tx, shaft_y + 0.12, -5.6), along_z, 0.28, 1.2);
    for z in [-2.6_f32, 0.2] {
        add_box(commands, meshes, &h.steel_dark, None, Vec3::new(tx - 0.9, -0.2, z), id, Vec3::new(1.0, 1.4, 2.2));
    }
    let along_x = Quat::from_rotation_z(FRAC_PI_2);
    add_cyl(commands, meshes, &h.steel_light, None, Vec3::new(14.5, 4.6, -4.4), along_x, 0.24, 6.8);
    add_cyl(commands, meshes, &h.paint_red, None, Vec3::new(14.5, 4.1, -4.0), along_x, 0.14, 6.8);
    add_cyl(commands, meshes, &h.steel_light, None, Vec3::new(13.4, 5.6, -4.4), along_z, 0.24, 3.0);
    add_cyl(commands, meshes, &h.steel_light, None, Vec3::new(16.1, 4.6, -4.4), along_z, 0.20, 5.0);
    add_box(commands, meshes, &h.steel_dark, None, Vec3::new(11.9, 0.45, -2.0), id, Vec3::new(1.1, 0.08, 12.0));
    for k in 0..9 {
        let z = -7.2 + k as f32 * 1.35;
        add_cyl(commands, meshes, &h.steel_dark, None, Vec3::new(11.42, 1.02, z), id, 0.028, 1.05);
    }
    add_cyl(commands, meshes, &h.paint_yellow, None, Vec3::new(11.42, 1.55, -2.0), along_z, 0.032, 11.2);
    add_cyl(commands, meshes, &h.paint_yellow, None, Vec3::new(11.42, 1.05, -2.0), along_z, 0.024, 11.2);
    for k in 0..9 {
        add_box(commands, meshes, &h.steel_light, None, Vec3::new(12.32, -0.7 + k as f32 * 0.42, -4.6), id, Vec3::new(0.04, 0.035, 0.5));
    }
    for dz in [-0.25_f32, 0.25] {
        add_box(commands, meshes, &h.steel_light, None, Vec3::new(12.32, 1.0, -4.6 + dz), id, Vec3::new(0.04, 4.2, 0.035));
    }
    for (lx, ly, lz) in [(13.5_f32, 5.3_f32, -3.4_f32), (13.7, 5.3, 1.2), (16.7, 5.0, -1.0)] {
        add_box(commands, meshes, &h.lamp_housing, None, Vec3::new(lx, ly + 0.16, lz), id, Vec3::new(0.5, 0.1, 0.3));
        add_lamp(commands, meshes, &h.sodium, None, Vec3::new(lx, ly, lz), 0.15);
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
        Transform::from_xyz(13.9, 5.2, -2.4),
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
        Transform::from_xyz(16.1, 3.6, 0.6),
    ));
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
) {
    let id = Quat::IDENTITY;

    // ---- Side table with the start-up clipboard (world target at 6.2, 1.02, -0.4) ----
    let (tx, tz) = (6.2_f32, -0.4_f32);
    add_box(commands, meshes, &h.wood, None, Vec3::new(tx, 0.96, tz), id, Vec3::new(0.68, 0.045, 0.46));
    add_box(commands, meshes, &h.wood, None, Vec3::new(tx, 0.34, tz), id, Vec3::new(0.56, 0.028, 0.36));
    for (dx, dz) in [(-0.29_f32, -0.18_f32), (0.29, -0.18), (-0.29, 0.18), (0.29, 0.18)] {
        add_cyl(commands, meshes, &h.steel_dark, None, Vec3::new(tx + dx, 0.47, tz + dz), id, 0.022, 0.94);
    }
    let board_rot = Quat::from_rotation_y(0.32);
    add_box(commands, meshes, &h.wood, None, Vec3::new(tx, 0.992, tz), board_rot, Vec3::new(0.25, 0.012, 0.35));
    let paper_mat = image_mat(materials, images, panels::make_checklist(fonts, 601), false, 0.18);
    let paper_rot = board_rot * Quat::from_rotation_x(-FRAC_PI_2);
    add_plate(commands, meshes, &paper_mat, None, Vec3::new(tx, 1.0005, tz), paper_rot, 0.21, 0.30);
    let clip_off = board_rot * Vec3::new(0.0, 0.0, -0.155);
    add_box(commands, meshes, &h.steel_light, None, Vec3::new(tx, 1.008, tz) + clip_off, board_rot, Vec3::new(0.10, 0.016, 0.04));
    let leather = std_mat(materials, col(0.20, 0.095, 0.055), 0.62, 0.0);
    add_box(commands, meshes, &leather, None, Vec3::new(tx - 0.33, 0.995, tz + 0.10), Quat::from_rotation_y(-0.25), Vec3::new(0.24, 0.035, 0.32));
    add_cyl(commands, meshes, &h.steel_dark, None, Vec3::new(tx + 0.12, 0.990, tz + 0.10), Quat::from_rotation_x(FRAC_PI_2), 0.006, 0.15);
    let ceramic = std_mat(materials, col(0.76, 0.72, 0.60), 0.28, 0.0);
    add_cyl(commands, meshes, &ceramic, None, Vec3::new(tx + 0.34, 1.035, tz - 0.12), id, 0.042, 0.095);

    // ---- Two old chairs: one at the operator's position, one by the side table ----
    for (cx, cz, yaw) in [(-0.45_f32, 1.05_f32, 0.18_f32), (4.95, 0.35, -1.9)] {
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
        for dx in [-0.255_f32, 0.255] {
            add_box(commands, meshes, &h.steel_dark, Some(chair), Vec3::new(dx, 0.64, 0.02), id, Vec3::new(0.04, 0.03, 0.32));
            add_box(commands, meshes, &h.steel_dark, Some(chair), Vec3::new(dx, 0.55, 0.13), id, Vec3::new(0.035, 0.18, 0.035));
        }
    }

    // ---- Fire extinguisher by the left door ----
    add_cyl(commands, meshes, &h.paint_red, None, Vec3::new(-10.80, 0.92, -1.15), id, 0.078, 0.46);
    add_cyl(commands, meshes, &h.steel_dark, None, Vec3::new(-10.80, 1.18, -1.15), id, 0.03, 0.09);
    add_box(commands, meshes, &h.black, None, Vec3::new(-10.77, 1.25, -1.09), Quat::from_rotation_x(0.6), Vec3::new(0.035, 0.035, 0.20));
    // ---- First aid cabinet near the right door ----
    add_box(commands, meshes, &ceramic, None, Vec3::new(10.94, 1.72, 1.45), id, Vec3::new(0.09, 0.36, 0.30));
    add_box(commands, meshes, &h.paint_red, None, Vec3::new(10.895, 1.72, 1.45), id, Vec3::new(0.012, 0.10, 0.10));
    // ---- Waste bin ----
    add_cyl(commands, meshes, &h.steel_dark, None, Vec3::new(5.0, 0.17, -3.0), id, 0.15, 0.34);

    // ---- Left wall: tall switchboard near the front ----
    add_box(commands, meshes, &h.panel, None, Vec3::new(-10.80, 1.35, 3.25), id, Vec3::new(0.34, 2.30, 1.70));
    add_box(commands, meshes, &h.black, None, Vec3::new(-10.615, 1.62, 3.25), id, Vec3::new(0.03, 1.20, 1.42));
    for r in 0..4usize {
        for c in 0..6usize {
            let z = 3.25 + (c as f32 - 2.5) * 0.22;
            let y = 2.02 - r as f32 * 0.24;
            add_box(commands, meshes, &h.steel_light, None, Vec3::new(-10.59, y, z), id, Vec3::new(0.03, 0.085, 0.035));
            let lc = (r + c) % 3;
            add_lamp(commands, meshes, &h.led_on[if lc == 0 { 1 } else if lc == 1 { 2 } else { 4 }], None, Vec3::new(-10.585, y - 0.10, z), 0.016);
        }
    }
    let sw_lab = image_mat(materials, images, panels::make_label_plate(fonts, "STATION SERVICE BOARD · 220 V DC", 512, 30, 17.0, gfx::CREAM_DIM, 37), false, 0.16);
    add_plate(commands, meshes, &sw_lab, None, Vec3::new(-10.62, 2.36, 3.25), Quat::from_rotation_y(FRAC_PI_2), 1.50, 0.075);

    // ---- Front wall: rod-drive cabinets, workbench, lockers ----
    for (cx, label, seed) in [(-4.6_f32, "ROD DRIVE POWER · CABINET 4-R", 18u32), (4.6, "ROD DRIVE POWER · CABINET 4-L", 27)] {
        add_box(commands, meshes, &h.panel, None, Vec3::new(cx, 1.25, 5.80), id, Vec3::new(1.6, 2.3, 0.36));
        for dx in [-0.38_f32, 0.38] {
            add_box(commands, meshes, &h.steel_dark, None, Vec3::new(cx + dx, 1.25, 5.615), id, Vec3::new(0.70, 2.08, 0.02));
            add_box(commands, meshes, &h.steel_light, None, Vec3::new(cx + dx + 0.26, 1.25, 5.595), id, Vec3::new(0.035, 0.16, 0.04));
            for r in 0..4 {
                add_lamp(commands, meshes, &h.led_on[if r == 0 { 1 } else { 2 }], None, Vec3::new(cx + dx - 0.20, 1.95 - r as f32 * 0.14, 5.60), 0.024);
            }
        }
        let cab_label = image_mat(materials, images, panels::make_label_plate(fonts, label, 512, 30, 16.0, gfx::CREAM_DIM, seed), false, 0.16);
        add_plate(commands, meshes, &cab_label, None, Vec3::new(cx, 2.32, 5.612), id, 1.3, 0.076);
    }
    add_box(commands, meshes, &h.black, None, Vec3::new(0.0, 3.15, 5.96), id, Vec3::new(1.5, 0.30, 0.08));
    add_box(commands, meshes, &h.red_lamp, None, Vec3::new(0.0, 3.15, 5.91), id, Vec3::new(1.32, 0.16, 0.02));
    let exit_lab = image_mat(materials, images, panels::make_label_plate(fonts, "EMERGENCY EXIT · KEEP CLEAR", 512, 30, 17.0, [248, 214, 150, 255], 29), false, 0.25);
    add_plate(commands, meshes, &exit_lab, None, Vec3::new(0.0, 2.90, 5.96), Quat::from_rotation_y(PI), 1.20, 0.07);

    // Workbench between the cabinets.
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

    // Steel lockers either side of the workbench.
    for lx in [-7.6_f32, 7.6] {
        let lr = Quat::from_rotation_y(PI);
        add_box(commands, meshes, &h.housing_wall, None, Vec3::new(lx, 1.05, 5.76), id, Vec3::new(1.20, 2.10, 0.44));
        for dx in [-0.30_f32, 0.30] {
            add_box(commands, meshes, &h.panel, None, Vec3::new(lx + dx, 1.05, 5.53), id, Vec3::new(0.55, 1.96, 0.025));
            for k in 0..5 {
                add_box(commands, meshes, &h.black, None, Vec3::new(lx + dx, 1.72 - k as f32 * 0.06, 5.512), id, Vec3::new(0.36, 0.018, 0.012));
            }
            add_box(commands, meshes, &h.steel_light, None, Vec3::new(lx + dx + 0.20, 1.05, 5.505), id, Vec3::new(0.035, 0.14, 0.03));
        }
        let locker_lab = image_mat(materials, images, panels::make_label_plate(fonts, if lx < 0.0 { "PROTECTIVE CLOTHING · SHIFT C" } else { "SPARES & TOOLS · UNIT 4" }, 512, 28, 15.0, gfx::CREAM_DIM, 71 + lx as u32), false, 0.14);
        add_plate(commands, meshes, &locker_lab, None, Vec3::new(lx, 2.18, 5.52), lr, 1.0, 0.065);
    }
}

// ===========================================================================
// Lighting
// ===========================================================================

fn build_lights(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    h: &VisualHandles,
    lamp_root: Entity,
) {
    let id = Quat::IDENTITY;
    let down = Quat::from_rotation_x(-FRAC_PI_2);

    // Ceiling fixtures: some tubes dead, some tired. Placed clear of the beams.
    let fixtures: [(f32, f32, u8); 12] = [
        (-8.4, -3.6, 0), (-3.2, -3.6, 0), (3.2, -3.6, 1), (8.4, -3.6, 0),
        (-8.4, -0.2, 1), (-3.2, -0.2, 0), (3.2, -0.2, 2), (8.4, -0.2, 1),
        (-8.4, 3.0, 0), (-3.2, 3.0, 1), (3.2, 3.0, 0), (8.4, 3.0, 0),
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

    // Spotlights: tier = lowest quality preset that enables shadows.
    let spots: [(f32, f32, f32, f32, f32, bool, u8); 6] = [
        (-2.8, -2.9, 230_000.0, 1.9, 15.0, false, 1),
        (2.8, -2.9, 220_000.0, 4.3, 18.0, false, 1),
        (-3.4, 1.4, 180_000.0, 6.1, 30.0, true, 2),
        (3.4, 1.4, 190_000.0, 8.7, 10.0, false, 2),
        (-8.2, 0.4, 140_000.0, 3.4, 12.0, false, 3),
        (8.2, 0.4, 145_000.0, 7.1, 20.0, true, 3),
    ];
    for (x, z, intensity, seed, depth, flicker, tier) in spots {
        let mut e = commands.spawn((
            SpotLight {
                color: col(1.0, 0.86, 0.68),
                intensity,
                range: 18.0,
                radius: 0.08,
                inner_angle: 0.46,
                outer_angle: 1.12,
                shadows_enabled: tier <= 1,
                ..default()
            },
            Transform::from_xyz(x, ROOM_H - 0.16, z).with_rotation(down),
            ShadowSpot { tier },
        ));
        if flicker {
            e.insert(FlickerLight { base: intensity, seed, depth });
        }
    }

    // Soft fills (no shadows).
    let fill = |commands: &mut Commands, pos: Vec3, color: Color, intensity: f32, range: f32, radius: f32| {
        commands.spawn((
            PointLight { color, intensity, range, radius, shadows_enabled: false, ..default() },
            Transform::from_translation(pos),
        ));
    };
    fill(commands, Vec3::new(0.0, 4.8, 0.6), col(1.0, 0.88, 0.74), 120_000.0, 30.0, 0.8);
    fill(commands, Vec3::new(-8.4, 4.8, 1.8), col(1.0, 0.86, 0.70), 62_000.0, 13.0, 0.5);
    fill(commands, Vec3::new(8.4, 4.8, 1.8), col(1.0, 0.86, 0.70), 62_000.0, 13.0, 0.5);
    fill(commands, Vec3::new(0.0, 4.4, -5.2), col(1.0, 0.88, 0.72), 34_000.0, 9.0, 0.3);

    // Desk lamp pool, parented to the right outer desk.
    commands.spawn((
        PointLight {
            color: col(1.0, 0.70, 0.40),
            intensity: 30_000.0,
            range: 3.6,
            radius: 0.06,
            shadows_enabled: false,
            ..default()
        },
        Transform::from_xyz(0.52, DESK_TOP_Y + 0.40, 0.175),
        ChildOf(lamp_root),
    ));
}

/// Apply the tunable graphics settings to the camera and shadow lights.
fn apply_graphics_settings(
    mut commands: Commands,
    game: Res<Game>,
    mut last: Local<Option<(u8, i32, i32)>>,
    cam: Query<Entity, With<MainCamera>>,
    mut spots: Query<(&mut SpotLight, &ShadowSpot)>,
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
        commands.entity(e).insert(Exposure { ev100: 9.7 - s.exposure });
        let msaa = if s.quality >= 3 { Msaa::Sample4 } else { Msaa::Off };
        commands.entity(e).insert(msaa);
        let bloom_scale = match s.quality {
            0 => 0.0,
            1 => 0.13,
            2 => 0.15,
            _ => 0.18,
        };
        if s.bloom <= 0.01 || bloom_scale <= 0.0 {
            commands.entity(e).remove::<Bloom>();
        } else {
            commands.entity(e).insert(Bloom {
                intensity: bloom_scale * s.bloom,
                low_frequency_boost: 0.55,
                ..Bloom::NATURAL
            });
        }
    }
    for (mut light, spot) in &mut spots {
        let want = s.quality >= spot.tier;
        if light.shadows_enabled != want {
            light.shadows_enabled = want;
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
    for _ in 0..24 {
        let base = Vec3::new(
            rng.gen_range(-10.0..10.0),
            rng.gen_range(0.6..5.0),
            rng.gen_range(-5.0..5.5),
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
        Transform::from_xyz(0.0, 1.62, 2.60)
            .with_rotation(Quat::from_rotation_y(0.0) * Quat::from_rotation_x(-0.035)),
        Projection::Perspective(PerspectiveProjection {
            fov: 68.0_f32.to_radians(),
            near: 0.04,
            far: 90.0,
            ..default()
        }),
        Msaa::Off,
        Fxaa::default(),
        Bloom {
            intensity: 0.15,
            low_frequency_boost: 0.55,
            ..Bloom::NATURAL
        },
        Tonemapping::TonyMcMapface,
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
        .spawn((Transform::from_xyz(-ROOM_HW, 2.12, 0.90).with_rotation(Quat::from_rotation_y(FRAC_PI_2)), Visibility::default()))
        .id();
    add_box(commands, meshes, &h.wood, Some(root), Vec3::new(0.0, 0.0, 0.025), id, Vec3::new(1.62, 1.18, 0.05));
    add_box(commands, meshes, &h.steel_dark, Some(root), Vec3::new(0.0, 0.60, 0.045), id, Vec3::new(1.72, 0.06, 0.09));
    add_box(commands, meshes, &h.steel_dark, Some(root), Vec3::new(0.0, -0.60, 0.045), id, Vec3::new(1.72, 0.06, 0.09));
    add_box(commands, meshes, &h.steel_dark, Some(root), Vec3::new(-0.83, 0.0, 0.045), id, Vec3::new(0.06, 1.26, 0.09));
    add_box(commands, meshes, &h.steel_dark, Some(root), Vec3::new(0.83, 0.0, 0.045), id, Vec3::new(0.06, 1.26, 0.09));
    let board_mat = image_mat(materials, images, panels::make_notice_board(fonts, 421), false, 0.10);
    add_plate(commands, meshes, &board_mat, Some(root), Vec3::new(0.0, 0.0, 0.053), id, 1.56, 1.12);
    let label = image_mat(materials, images, panels::make_label_plate(fonts, "UNIT 4 · OPERATIONS NOTICE BOARD", 512, 30, 17.0, gfx::CREAM_DIM, 18), false, 0.16);
    add_plate(commands, meshes, &label, Some(root), Vec3::new(0.0, -0.70, 0.03), id, 1.10, 0.065);
    add_box(commands, meshes, &h.wood, Some(root), Vec3::new(0.0, -0.80, 0.12), id, Vec3::new(1.36, 0.045, 0.22));
    let b1 = std_mat(materials, col(0.16, 0.22, 0.16), 0.6, 0.0);
    let b2 = std_mat(materials, col(0.30, 0.10, 0.07), 0.6, 0.0);
    add_box(commands, meshes, &b1, Some(root), Vec3::new(-0.36, -0.72, 0.12), id, Vec3::new(0.09, 0.30, 0.24));
    add_box(commands, meshes, &b2, Some(root), Vec3::new(-0.24, -0.72, 0.12), id, Vec3::new(0.08, 0.28, 0.23));
    add_box(commands, meshes, &b1, Some(root), Vec3::new(0.02, -0.72, 0.12), Quat::from_rotation_z(0.12), Vec3::new(0.08, 0.28, 0.23));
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
    mut az_caps: Query<&mut MeshMaterial3d<StandardMaterial>, (With<AzLamp>, Without<PadLed>)>,
    mut leds: Query<(&PadLed, &mut MeshMaterial3d<StandardMaterial>), Without<AzLamp>>,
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

    let az_active = (t.flags & flags::AZ_ACTIVE) != 0;
    for mut mat in &mut az_caps {
        mat.0 = if az_active { h.az_on.clone() } else { h.az_off.clone() };
    }
    if let Some(m) = materials.get_mut(&h.az_on) {
        let p = 0.78 + 0.22 * (now * 6.0).sin().abs();
        m.emissive = LinearRgba::rgb(22.0 * p, 2.4 * p, 1.0 * p);
    }

    for (led, mut mat) in &mut leds {
        let on = pad_led_on(led.pad, led.idx, &t, &game);
        mat.0 = if on { h.led_on[led.color as usize].clone() } else { h.led_off[led.color as usize].clone() };
    }
}

fn flicker_factor(now: f32, seed: f32, depth: f32) -> f32 {
    let tt = now + seed * 3.7;
    let slow = (tt * 1.3).sin() * 0.5 + 0.5;
    let base = 0.90 + 0.08 * slow + 0.03 * (tt * 17.0).sin();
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

fn update_core_map(
    time: Res<Time>,
    game: Res<Game>,
    h: Res<VisualHandles>,
    fonts: Res<SceneFonts>,
    mut images: ResMut<Assets<Image>>,
    mut acc: Local<f32>,
    mut first: Local<bool>,
) {
    // Repaint the core display at 4 Hz, not every frame.
    *acc += time.delta_secs();
    if *first && *acc < 0.25 {
        return;
    }
    *acc = 0.0;
    *first = true;
    let t = game.reactor.tele();
    let mut canvas = Canvas::new(panels::CORE_W, panels::CORE_H, [22, 18, 14, 255]);
    panels::paint_core_map(&mut canvas, &fonts.0, &t);
    if let Some(img) = images.get_mut(&h.core_tex) {
        if let Some(data) = img.data.as_mut() {
            let n = data.len().min(canvas.px.len());
            data[..n].copy_from_slice(&canvas.px[..n]);
        }
    }
}
