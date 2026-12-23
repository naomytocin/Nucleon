//! Menus, HUD, station overlays, tutorial and feedback.
//!
//! The whole UI tree is rebuilt whenever `Game::ui_revision` changes (every
//! operator action bumps it). Live numbers, bars, lamps and prompts are then
//! refreshed in place every frame by marker components.

use bevy::prelude::*;
use bevy::text::Font;

use crate::game::*;
use crate::game::Action::*;
use crate::gfx::{self, Align, Canvas, FontKind, Rgba};
use crate::sim::params::RBMKParams;
use crate::sim::state::{flags, tg, RodCommand, Telemetry};
use crate::GameSet;

pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup_ui).add_systems(
            Update,
            (
                rebuild_ui,
                button_actions,
                button_visuals,
                update_values,
                update_bars_and_dots,
                update_transient,
            )
                .in_set(GameSet::Ui),
        );
    }
}

// ===========================================================================
// Resources and markers
// ===========================================================================

#[derive(Resource)]
struct UiAssets {
    mono: Handle<Font>,
    mono_semi: Handle<Font>,
    mono_bold: Handle<Font>,
    cond_med: Handle<Font>,
    cond_semi: Handle<Font>,
    cond_bold: Handle<Font>,
    vignette: Handle<Image>,
    menu_grad: Handle<Image>,
    menu_bottom: Handle<Image>,
}

#[derive(Component)]
struct RebuildLayer;

#[derive(Component)]
struct PromptLayer;

#[derive(Component)]
struct CrosshairDot;

#[derive(Component)]
struct CrosshairRing;

#[derive(Component)]
struct PromptPill;

#[derive(Component)]
struct PromptKeyText;

#[derive(Component)]
struct PromptText;

#[derive(Component)]
struct ToastBox;

#[derive(Component)]
struct ToastText;

#[derive(Component)]
struct ButtonVisual {
    normal: Color,
    hover: Color,
    press: Color,
    border_normal: Color,
    border_hover: Color,
}

/// Text values refreshed every frame.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum UiVal {
    // HUD
    HudThermal,
    HudElec,
    HudDrumP,
    HudDrumL,
    HudFlow,
    HudOrm,
    HudAlarm,
    // SIUR
    RodPct(u8),
    ArSet,
    ArHint,
    SiurThermal,
    SiurElec,
    SiurPeriod,
    SiurOrm,
    SiurReactivity,
    SiurVoid,
    SiurFuel,
    SiurGraph,
    SiurRhoRod,
    SiurRhoVoid,
    SiurRhoDoppler,
    SiurRhoXenon,
    SiurRhoOther,
    AzState,
    AzCauses,
    // COOLANT
    CoFlow,
    CoMcpAvg,
    CoMcpCount,
    CoDrumP,
    CoDrumL,
    CoSteam,
    CoFeed,
    CoBypass,
    CoRelief,
    CoDeaer,
    CoVac,
    CoFeedValve,
    CoBrukSp,
    CoBrukValve,
    CoBrukHint,
    // SIUT
    TgRpm(u8),
    TgMw(u8),
    TgFreq(u8),
    TgGvp(u8),
    TgBrkState(u8),
    TgSyncState(u8),
    GridMw,
    GridVac,
    GridHint,
    // Settings
    SetMaster,
    SetSens,
    SetFov,
    SetQuality,
    SetExposure,
    SetBloom,
}

/// Progress bars refreshed every frame (width in percent).
#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum UiBar {
    Rod(u8),
    ArSet,
    DrumLevel,
    Deaer,
    FeedValve,
    BrukValve,
    Gvp(u8),
    Void,
    Master,
    Sens,
    Fov,
    Quality,
    Exposure,
    Bloom,
}

/// Status lamps refreshed every frame.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum UiDot {
    Sync(usize),
}

// ===========================================================================
// Palette and fonts
// ===========================================================================

fn ink() -> Color {
    Color::srgb(0.93, 0.90, 0.84)
}
fn dim() -> Color {
    Color::srgb(0.62, 0.61, 0.56)
}
fn faint() -> Color {
    Color::srgb(0.40, 0.41, 0.39)
}
fn orange() -> Color {
    Color::srgb(0.91, 0.53, 0.25)
}
fn teal() -> Color {
    Color::srgb(0.38, 0.73, 0.69)
}
fn violet() -> Color {
    Color::srgb(0.68, 0.57, 0.83)
}
fn red() -> Color {
    Color::srgb(0.94, 0.33, 0.25)
}
fn amber() -> Color {
    Color::srgb(0.96, 0.72, 0.30)
}
fn green() -> Color {
    Color::srgb(0.44, 0.84, 0.50)
}
fn bg_solid(a: f32) -> Color {
    Color::srgba(0.022, 0.028, 0.033, a)
}
fn panel_bg() -> Color {
    Color::srgba(0.045, 0.055, 0.062, 0.94)
}
fn sub_bg() -> Color {
    Color::srgba(1.0, 1.0, 1.0, 0.032)
}
fn line_col() -> Color {
    Color::srgba(0.86, 0.82, 0.72, 0.16)
}
fn dark_text() -> Color {
    Color::srgb(0.055, 0.05, 0.04)
}
fn with_alpha(c: Color, a: f32) -> Color {
    let s = c.to_srgba();
    Color::srgba(s.red, s.green, s.blue, a)
}

fn station_color(s: Station) -> Color {
    match s {
        Station::Siur => orange(),
        Station::Coolant => teal(),
        Station::Siut => violet(),
    }
}
fn scenario_color(tag: &str) -> Color {
    match tag {
        "COLD START" => teal(),
        "STANDBY" => amber(),
        "POWER" => green(),
        "TRANSIENT" => red(),
        "LEGACY 1986" => Color::srgb(0.86, 0.30, 0.42),
        _ => orange(),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Face {
    Mono,
    MonoSemi,
    MonoBold,
    CondMed,
    CondSemi,
    CondBold,
}

fn font(a: &UiAssets, f: Face) -> Handle<Font> {
    match f {
        Face::Mono => a.mono.clone(),
        Face::MonoSemi => a.mono_semi.clone(),
        Face::MonoBold => a.mono_bold.clone(),
        Face::CondMed => a.cond_med.clone(),
        Face::CondSemi => a.cond_semi.clone(),
        Face::CondBold => a.cond_bold.clone(),
    }
}

// ===========================================================================
// Node helpers
// ===========================================================================

fn abs_fill() -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: Val::Px(0.0),
        top: Val::Px(0.0),
        width: Val::Percent(100.0),
        height: Val::Percent(100.0),
        ..default()
    }
}

fn row() -> Node {
    Node {
        display: Display::Flex,
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::Center,
        ..default()
    }
}

fn col() -> Node {
    Node {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        ..default()
    }
}

fn gap(mut n: Node, px: f32) -> Node {
    n.row_gap = Val::Px(px);
    n.column_gap = Val::Px(px);
    n
}

fn pad(mut n: Node, x: f32, y: f32) -> Node {
    n.padding = UiRect::axes(Val::Px(x), Val::Px(y));
    n
}

fn size(mut n: Node, w: Val, h: Val) -> Node {
    n.width = w;
    n.height = h;
    n
}

fn low(commands: &mut Commands, parent: Entity) -> Entity {
    commands.spawn((Node::default(), Pickable::IGNORE, ChildOf(parent))).id()
}

fn node(commands: &mut Commands, parent: Entity, style: Node) -> Entity {
    commands.spawn((style, Pickable::IGNORE, ChildOf(parent))).id()
}

fn box_node(
    commands: &mut Commands,
    parent: Entity,
    style: Node,
    bg: Color,
    border: Color,
    radius: f32,
) -> Entity {
    commands
        .spawn((
            style,
            BackgroundColor(bg),
            BorderColor(border),
            BorderRadius::all(Val::Px(radius)),
            Pickable::IGNORE,
            ChildOf(parent),
        ))
        .id()
}

fn label(
    commands: &mut Commands,
    parent: Entity,
    a: &UiAssets,
    text: &str,
    px: f32,
    face: Face,
    color: Color,
) -> Entity {
    let mut e = commands.spawn((
        Text::new(text),
        TextFont {
            font: font(a, face),
            font_size: px,
            ..default()
        },
        TextColor(color),
        TextShadow {
            offset: Vec2::new(0.0, 1.5),
            color: Color::srgba(0.0, 0.0, 0.0, 0.55),
        },
        Pickable::IGNORE,
        ChildOf(parent),
    ));
    // Text nodes must not eat mouse input.
    e.id()
}

fn dyn_label(
    commands: &mut Commands,
    parent: Entity,
    a: &UiAssets,
    text: &str,
    px: f32,
    face: Face,
    color: Color,
    val: UiVal,
) -> Entity {
    let e = label(commands, parent, a, text, px, face, color);
    commands.entity(e).insert(val);
    e
}

/// A tiny caps caption.
fn caption(commands: &mut Commands, parent: Entity, a: &UiAssets, text: &str) -> Entity {
    label(commands, parent, a, text, 10.5, Face::MonoBold, faint())
}

/// A framed panel with a title strip; returns the inner body entity.
fn section(
    commands: &mut Commands,
    parent: Entity,
    a: &UiAssets,
    title: &str,
    accent: Color,
) -> Entity {
    let outer = box_node(
        commands,
        parent,
        gap(col(), 6.0),
        sub_bg(),
        line_col(),
        8.0,
    );
    commands
        .entity(outer)
        .insert((
            Node {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                padding: UiRect::axes(Val::Px(11.0), Val::Px(8.0)),
                flex_grow: 1.0,
                flex_basis: Val::Px(0.0),
                overflow: Overflow::clip(),
                ..default()
            },
        ));
    let head = node(commands, outer, {
        let mut n = gap(row(), 7.0);
        n.height = Val::Px(16.0);
        n.flex_shrink = 0.0;
        n
    });
    let dot = node(
        commands,
        head,
        size(Node::default(), Val::Px(4.0), Val::Px(12.0)),
    );
    commands.entity(dot).insert(BackgroundColor(accent));
    label(commands, head, a, title, 11.5, Face::MonoBold, dim());
    outer
}

fn hline(commands: &mut Commands, parent: Entity) -> Entity {
    let e = node(
        commands,
        parent,
        size(Node::default(), Val::Percent(100.0), Val::Px(1.0)),
    );
    commands.entity(e).insert(BackgroundColor(line_col()));
    e
}

// ===========================================================================
// Buttons
// ===========================================================================

struct Btn {
    label: String,
    action: Action,
    width: Val,
    height: f32,
    px: f32,
    pad_x: f32,
    face: Face,
    bg: Color,
    hover: Color,
    press: Color,
    border: Color,
    border_hover: Color,
    text: Color,
}

impl Btn {
    fn new(label: impl Into<String>, action: Action) -> Self {
        Self {
            label: label.into(),
            action,
            width: Val::Auto,
            height: 32.0,
            px: 12.5,
            pad_x: 12.0,
            face: Face::MonoBold,
            bg: Color::srgba(1.0, 1.0, 1.0, 0.026),
            hover: Color::srgba(0.91, 0.53, 0.25, 0.20),
            press: Color::srgba(0.91, 53.0 / 255.0, 0.25, 0.34),
            border: line_col(),
            border_hover: Color::srgba(0.91, 0.53, 0.25, 0.75),
            text: ink(),
        }
    }
    fn primary(label: impl Into<String>, action: Action) -> Self {
        let mut b = Self::new(label, action);
        b.bg = Color::srgba(0.91, 0.53, 0.25, 0.96);
        b.hover = Color::srgb(1.0, 0.64, 0.34);
        b.press = Color::srgb(0.76, 0.41, 0.17);
        b.border = Color::srgb(1.0, 0.72, 0.45);
        b.border_hover = Color::srgb(1.0, 0.86, 0.66);
        b.text = dark_text();
        b
    }
    fn danger(label: impl Into<String>, action: Action) -> Self {
        let mut b = Self::new(label, action);
        b.bg = Color::srgba(0.62, 0.11, 0.08, 0.96);
        b.hover = Color::srgb(0.82, 0.18, 0.12);
        b.press = Color::srgb(0.50, 0.08, 0.06);
        b.border = Color::srgba(1.0, 0.45, 0.35, 0.65);
        b.border_hover = Color::srgb(1.0, 0.62, 0.50);
        b.text = Color::srgb(1.0, 0.92, 0.86);
        b
    }
    /// Toggle button: lights up in `accent` when `active`.
    fn toggle(label: impl Into<String>, action: Action, active: bool, accent: Color) -> Self {
        let mut b = Self::new(label, action);
        if active {
            b.bg = with_alpha(accent, 0.30);
            b.hover = with_alpha(accent, 0.40);
            b.press = with_alpha(accent, 0.50);
            b.border = with_alpha(accent, 0.85);
            b.border_hover = accent;
            b.text = ink();
        }
        b
    }
    fn w(mut self, width: Val) -> Self {
        self.width = width;
        self
    }
    fn h(mut self, height: f32, px: f32) -> Self {
        self.height = height;
        self.px = px;
        self
    }
    fn px(mut self, px: f32) -> Self {
        self.px = px;
        self
    }
    fn pad_x(mut self, x: f32) -> Self {
        self.pad_x = x;
        self
    }
    fn face(mut self, face: Face) -> Self {
        self.face = face;
        self
    }
}

fn button(commands: &mut Commands, parent: Entity, a: &UiAssets, b: Btn) -> Entity {
    let e = commands
        .spawn((
            Button,
            Node {
                width: b.width,
                height: Val::Px(b.height),
                display: Display::Flex,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                padding: UiRect::axes(Val::Px(b.pad_x), Val::Px(0.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(b.bg),
            BorderColor(b.border),
            BorderRadius::all(Val::Px(5.0)),
            ButtonVisual {
                normal: b.bg,
                hover: b.hover,
                press: b.press,
                border_normal: b.border,
                border_hover: b.border_hover,
            },
            b.action,
            ChildOf(parent),
        ))
        .id();
    let t = commands
        .spawn((
            Text::new(b.label),
            TextFont {
                font: font(a, b.face),
                font_size: b.px,
                ..default()
            },
            TextColor(b.text),
            Pickable::IGNORE,
            ChildOf(e),
        ))
        .id();
    let _ = t;
    e
}

/// Run the action of a button when the pointer presses it.
fn button_actions(
    mut q: Query<(&Interaction, &Action), (Changed<Interaction>, With<Button>)>,
    mut game: ResMut<Game>,
) {
    for (interaction, action) in &mut q {
        if *interaction == Interaction::Pressed {
            if game.trace {
                info!(target: "nucleon::trace", "BUTTON {:?}", action);
            }
            game.dispatch(*action);
        }
    }
}

fn button_visuals(
    mut q: Query<
        (&Interaction, &ButtonVisual, &mut BackgroundColor, &mut BorderColor),
        Changed<Interaction>,
    >,
) {
    for (interaction, v, mut bg, mut border) in &mut q {
        match interaction {
            Interaction::Pressed => {
                bg.0 = v.press;
                border.0 = v.border_hover;
            }
            Interaction::Hovered => {
                bg.0 = v.hover;
                border.0 = v.border_hover;
            }
            Interaction::None => {
                bg.0 = v.normal;
                border.0 = v.border_normal;
            }
        }
    }
}

/// Small status lamp + optional text.
fn dot(commands: &mut Commands, parent: Entity, kind: UiDot) -> Entity {
    commands
        .spawn((
            Node {
                width: Val::Px(9.0),
                height: Val::Px(9.0),
                border: UiRect::all(Val::Px(1.0)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(Color::srgba(0.2, 0.2, 0.2, 0.6)),
            BorderColor(line_col()),
            BorderRadius::all(Val::Px(5.0)),
            kind,
            Pickable::IGNORE,
            ChildOf(parent),
        ))
        .id()
}

/// Horizontal meter. Returns the fill entity; wrap it in a fixed-width row.
fn meter(commands: &mut Commands, parent: Entity, kind: UiBar, width: Val, accent: Color) -> Entity {
    let track = commands
        .spawn((
            Node {
                width,
                height: Val::Px(6.0),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.45)),
            BorderRadius::all(Val::Px(3.0)),
            Pickable::IGNORE,
            ChildOf(parent),
        ))
        .id();
    let fill = commands
        .spawn((
            Node {
                width: Val::Percent(0.0),
                height: Val::Percent(100.0),
                ..default()
            },
            BackgroundColor(accent),
            BorderRadius::all(Val::Px(3.0)),
            kind,
            Pickable::IGNORE,
            ChildOf(track),
        ))
        .id();
    fill
}

/// Label + live value pair (vertical stack).
fn stat(
    commands: &mut Commands,
    parent: Entity,
    a: &UiAssets,
    cap: &str,
    val: UiVal,
    px: f32,
    color: Color,
) -> Entity {
    let c = node(
        commands,
        parent,
        gap(col(), 1.0),
    );
    caption(commands, c, a, cap);
    dyn_label(commands, c, a, "—", px, Face::MonoBold, color, val);
    c
}

// ===========================================================================
// Startup: persistent layers
// ===========================================================================

fn setup_ui(
    mut commands: Commands,
    mut font_assets: ResMut<Assets<Font>>,
    mut images: ResMut<Assets<Image>>,
) {
    // Fonts are compiled into the binary, so the game needs no asset folder.
    let mut load = |bytes: &[u8]| -> Handle<Font> {
        font_assets.add(Font::try_from_bytes(bytes.to_vec()).expect("embedded UI font"))
    };
    let a = UiAssets {
        mono: load(include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf")),
        mono_semi: load(include_bytes!("../assets/fonts/IBMPlexMono-SemiBold.ttf")),
        mono_bold: load(include_bytes!("../assets/fonts/IBMPlexMono-Bold.ttf")),
        cond_med: load(include_bytes!("../assets/fonts/BarlowCondensed-Medium.ttf")),
        cond_semi: load(include_bytes!("../assets/fonts/BarlowCondensed-SemiBold.ttf")),
        cond_bold: load(include_bytes!("../assets/fonts/BarlowCondensed-Bold.ttf")),
        vignette: images.add(make_vignette()),
        menu_grad: images.add(make_menu_grad()),
        menu_bottom: images.add(make_menu_bottom()),
    };

    let root = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();

    // Filmic vignette under all UI.
    commands.spawn((
        ImageNode::new(a.vignette.clone()),
        abs_fill(),
        Pickable::IGNORE,
        ChildOf(root),
    ));

    commands.spawn((RebuildLayer, abs_fill(), Pickable::IGNORE, ChildOf(root)));

    let trans = commands
        .spawn((abs_fill(), Pickable::IGNORE, ChildOf(root)))
        .id();

    // ---- Crosshair, focus prompt and toast in the transient layer ---------
    let prompt = commands
        .spawn((PromptLayer, abs_fill(), Pickable::IGNORE, ChildOf(trans)))
        .id();
    let centre = node(
        &mut commands,
        prompt,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            top: Val::Px(0.0),
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            display: Display::Flex,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        },
    );
    let ring = commands
        .spawn((
            CrosshairRing,
            Node {
                width: Val::Px(22.0),
                height: Val::Px(22.0),
                display: Display::Flex,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                border: UiRect::all(Val::Px(1.5)),
                ..default()
            },
            BorderColor(Color::srgba(1.0, 0.95, 0.85, 0.38)),
            BorderRadius::all(Val::Px(11.0)),
            Pickable::IGNORE,
            ChildOf(centre),
        ))
        .id();
    commands.spawn((
        CrosshairDot,
        Node {
            width: Val::Px(3.0),
            height: Val::Px(3.0),
            ..default()
        },
        BackgroundColor(Color::srgba(1.0, 0.95, 0.85, 0.85)),
        BorderRadius::all(Val::Px(2.0)),
        Pickable::IGNORE,
        ChildOf(ring),
    ));

    let pill_row = node(
        &mut commands,
        prompt,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            top: Val::Percent(57.0),
            width: Val::Percent(100.0),
            display: Display::Flex,
            justify_content: JustifyContent::Center,
            ..default()
        },
    );
    let pill = commands
        .spawn((
            PromptPill,
            Node {
                display: Display::Flex,
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: Val::Px(10.0),
                padding: UiRect::new(Val::Px(8.0), Val::Px(16.0), Val::Px(7.0), Val::Px(7.0)),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.03, 0.038, 0.044, 0.88)),
            BorderColor(Color::srgba(0.91, 0.53, 0.25, 0.55)),
            BorderRadius::all(Val::Px(8.0)),
            Visibility::Hidden,
            Pickable::IGNORE,
            ChildOf(pill_row),
        ))
        .id();
    let keycap = box_node(
        &mut commands,
        pill,
        {
            let mut n = size(Node::default(), Val::Px(26.0), Val::Px(26.0));
            n.display = Display::Flex;
            n.align_items = AlignItems::Center;
            n.justify_content = JustifyContent::Center;
            n
        },
        Color::srgb(0.91, 0.53, 0.25),
        Color::srgb(1.0, 0.78, 0.55),
        5.0,
    );
    let kt = label(&mut commands, keycap, &a, "E", 15.0, Face::MonoBold, dark_text());
    commands.entity(kt).insert(PromptKeyText);
    let pt = label(&mut commands, pill, &a, "", 14.5, Face::MonoBold, ink());
    commands.entity(pt).insert(PromptText);

    // ---- Toast ----------------------------------------------------------
    let toast_row = node(
        &mut commands,
        trans,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            top: Val::Px(88.0),
            width: Val::Percent(100.0),
            display: Display::Flex,
            justify_content: JustifyContent::Center,
            ..default()
        },
    );
    let toast_box = commands
        .spawn((
            ToastBox,
            Node {
                max_width: Val::Px(780.0),
                padding: UiRect::axes(Val::Px(18.0), Val::Px(10.0)),
                border: UiRect::left(Val::Px(3.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.03, 0.038, 0.044, 0.92)),
            BorderColor(line_col()),
            BorderRadius::all(Val::Px(6.0)),
            Visibility::Hidden,
            Pickable::IGNORE,
            ChildOf(toast_row),
        ))
        .id();
    let tt = commands
        .spawn((
            ToastText,
            Text::new(""),
            TextFont {
                font: font(&a, Face::MonoSemi),
                font_size: 13.0,
                ..default()
            },
            TextColor(ink()),
            Pickable::IGNORE,
            ChildOf(toast_box),
        ))
        .id();
    let _ = tt;

    commands.insert_resource(a);
}

// ===========================================================================
// Rebuild dispatcher
// ===========================================================================

fn rebuild_ui(
    mut commands: Commands,
    game: Res<Game>,
    assets: Option<Res<UiAssets>>,
    mut layers: Query<Entity, With<RebuildLayer>>,
    mut last: Local<Option<u64>>,
) {
    let Some(a) = assets else {
        return;
    };
    if *last == Some(game.ui_revision) {
        return;
    }
    let Ok(layer) = layers.single_mut() else {
        return;
    };
    *last = Some(game.ui_revision);
    commands.entity(layer).despawn_related::<Children>();
    match game.mode {
        AppMode::Menu(page) => build_menu_page(&mut commands, layer, &a, &game, page),
        AppMode::Playing => {
            if game.hud_visible {
                build_hud(&mut commands, layer, &a, &game);
            }
            if game.tutorial.active {
                build_tutorial(&mut commands, layer, &a, &game, false);
            }
        }
        AppMode::Station(station) => {
            if game.hud_visible {
                build_hud(&mut commands, layer, &a, &game);
            }
            build_station(&mut commands, layer, &a, &game, station);
            // Keep the tour step visible above the station dock.
            if game.tutorial.active {
                build_tutorial(&mut commands, layer, &a, &game, true);
            }
        }
        AppMode::Paused(page) => build_pause_page(&mut commands, layer, &a, &game, page),
    }
}

// ===========================================================================
// HUD
// ===========================================================================

fn build_hud(commands: &mut Commands, layer: Entity, a: &UiAssets, game: &Game) {
    let bar = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Percent(100.0),
                height: Val::Px(78.0),
                display: Display::Flex,
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::SpaceBetween,
                padding: UiRect::axes(Val::Px(20.0), Val::Px(7.0)),
                column_gap: Val::Px(12.0),
                border: UiRect::bottom(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.014, 0.019, 0.023, 0.88)),
            BorderColor(Color::srgba(0.86, 0.82, 0.72, 0.14)),
            Pickable::IGNORE,
            ChildOf(layer),
        ))
        .id();

    // ---- Left: brand, scenario, alarm summary -----------------------------
    let left = node(commands, bar, gap(col(), 2.0));
    let brand_row = node(commands, left, gap(row(), 9.0));
    let mark = node(commands, brand_row, size(Node::default(), Val::Px(5.0), Val::Px(21.0)));
    commands.entity(mark).insert(BackgroundColor(orange()));
    label(commands, brand_row, a, "NUCLEON", 24.0, Face::CondBold, ink());
    let tag = box_node(
        commands,
        brand_row,
        {
            let mut n = Node::default();
            n.padding = UiRect::axes(Val::Px(6.0), Val::Px(1.0));
            n
        },
        with_alpha(scenario_color(game.scenario.tag()), 0.20),
        with_alpha(scenario_color(game.scenario.tag()), 0.55),
        3.0,
    );
    label(commands, tag, a, game.scenario.tag(), 9.5, Face::MonoBold, scenario_color(game.scenario.tag()));
    label(commands, brand_row, a, game.scenario.title(), 11.0, Face::MonoBold, dim());
    let alarm_row = node(commands, left, gap(row(), 6.0));
    caption(commands, alarm_row, a, "ALARMS");
    dyn_label(
        commands,
        alarm_row,
        a,
        "—",
        11.5,
        Face::MonoBold,
        amber(),
        UiVal::HudAlarm,
    );

    // ---- Centre: key telemetry chips ---------------------------------------
    let centre = node(commands, bar, gap(row(), 20.0));
    let chips: [(&str, &str, UiVal, Color); 6] = [
        ("THERMAL", "MW", UiVal::HudThermal, ink()),
        ("ELECTRIC", "MW", UiVal::HudElec, ink()),
        ("DRUM PRESS", "MPa", UiVal::HudDrumP, ink()),
        ("DRUM LEVEL", "m", UiVal::HudDrumL, ink()),
        ("CORE FLOW", "kg/s", UiVal::HudFlow, ink()),
        ("ORM", "rods", UiVal::HudOrm, amber()),
    ];
    for (cap, _, val, color) in chips {
        let c = node(commands, centre, gap(col(), 0.0));
        caption(commands, c, a, cap);
        dyn_label(commands, c, a, "—", 17.5, Face::MonoBold, color, val);
    }

    // ---- Right: clock, ack, stations, pause --------------------------------
    let right = node(
        commands,
        bar,
        {
            let mut n = gap(col(), 4.0);
            n.align_items = AlignItems::FlexEnd;
            n
        },
    );
    let r1 = node(commands, right, gap(row(), 4.0));
    let hold_active = game.time_scale <= 0.0;
    button(commands, r1, a, Btn::toggle("HOLD", ToggleHold, hold_active, amber()).h(26.0, 10.5).pad_x(8.0));
    for s in [1u32, 2, 5, 10] {
        let active = (game.time_scale - s as f64).abs() < 0.01;
        button(
            commands,
            r1,
            a,
            Btn::toggle(format!("{}×", s), SetClock(s), active, orange())
                .h(26.0, 10.5)
                .pad_x(8.0),
        );
    }
    let mut ack = Btn::new("ACK  [X]", Ack).h(26.0, 11.0).pad_x(11.0);
    ack.bg = with_alpha(amber(), 0.92);
    ack.hover = Color::srgb(1.0, 0.82, 0.44);
    ack.press = Color::srgb(0.78, 0.56, 0.20);
    ack.border = with_alpha(amber(), 0.9);
    ack.border_hover = Color::srgb(1.0, 0.9, 0.7);
    ack.text = dark_text();
    button(commands, r1, a, ack);

    let r2 = node(commands, right, gap(row(), 4.0));
    for (i, st) in Station::ALL.iter().enumerate() {
        let active = matches!(game.mode, AppMode::Station(cur) if cur == *st);
        let col = station_color(*st);
        button(
            commands,
            r2,
            a,
            Btn::toggle(format!("F{} {}", i + 1, st.short()), OpenStation(*st), active, col)
                .h(24.0, 10.0)
                .pad_x(8.0),
        );
    }
    button(commands, r2, a, Btn::new("HUD", ToggleHud).h(24.0, 10.0).pad_x(8.0));
    if matches!(game.mode, AppMode::Playing) {
        button(commands, r2, a, Btn::new("MENU", Pause).h(24.0, 10.0).pad_x(8.0));
    }
}

// ===========================================================================
// Tutorial bar
// ===========================================================================

fn build_tutorial(commands: &mut Commands, layer: Entity, a: &UiAssets, game: &Game, top: bool) {
    let wrap = node(
        commands,
        layer,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            // Station screens cover the bottom of the view, so the bar moves
            // under the HUD there.
            top: if top { Val::Px(86.0) } else { Val::Auto },
            bottom: if top { Val::Auto } else { Val::Px(16.0) },
            width: Val::Percent(100.0),
            display: Display::Flex,
            justify_content: JustifyContent::Center,
            ..default()
        },
    );
    let panel = box_node(
        commands,
        wrap,
        {
            let mut n = gap(row(), 18.0);
            n.width = Val::Px(900.0);
            n.padding = UiRect::axes(Val::Px(18.0), Val::Px(14.0));
            n.align_items = AlignItems::Center;
            n.border = UiRect::all(Val::Px(1.0));
            n
        },
        Color::srgba(0.028, 0.036, 0.042, 0.93),
        line_col(),
        10.0,
    );

    let t = &game.tutorial;
    let step_def = &TUTORIAL_STEPS[t.step.min(TUTORIAL_STEPS.len() - 1)];

    // Left block.
    let left = node(commands, panel, gap(col(), 3.0));
    caption(commands, left, a, "GUIDED TOUR");
    if t.finished {
        label(commands, left, a, "COMPLETE", 24.0, Face::CondBold, green());
    } else {
        label(
            commands,
            left,
            a,
            &format!("STEP {} / {}", t.step + 1, TUTORIAL_STEPS.len()),
            24.0,
            Face::CondBold,
            orange(),
        );
        label(commands, left, a, step_def.target, 11.0, Face::MonoBold, dim());
    }

    // Middle block.
    let mid = node(
        commands,
        panel,
        {
            let mut n = gap(col(), 4.0);
            n.flex_grow = 1.0;
            n.flex_basis = Val::Px(0.0);
            n
        },
    );
    if t.finished {
        label(commands, mid, a, "Tour complete — you have the controls.", 21.0, Face::CondSemi, ink());
        label(
            commands,
            mid,
            a,
            "The operator's card in the pause menu (ESC) lists the full cold start-up sequence.",
            12.0,
            Face::Mono,
            dim(),
        );
    } else {
        label(commands, mid, a, step_def.instruction, 21.0, Face::CondSemi, ink());
        let hint = label(commands, mid, a, step_def.hint, 12.0, Face::Mono, dim());
        commands.entity(hint).insert(Node {
            max_width: Val::Px(540.0),
            ..default()
        });
        if t.done {
            label(commands, mid, a, "DONE - ADVANCING...", 11.0, Face::MonoBold, green());
        }
    }

    // Right buttons.
    let right = node(commands, panel, gap(row(), 6.0));
    if t.finished {
        button(commands, right, a, Btn::primary("CLOSE", CloseTutorial).h(32.0, 11.5));
        button(commands, right, a, Btn::new("RESTART", RestartTutorial).h(32.0, 11.5));
    } else {
        button(commands, right, a, Btn::new("SKIP", SkipTutorial).h(30.0, 11.0).pad_x(9.0));
        button(commands, right, a, Btn::new("CLOSE", CloseTutorial).h(30.0, 11.0).pad_x(9.0));
    }
}

// ===========================================================================
// Transient layer (prompt, crosshair, toast) + overlay image painters
// ===========================================================================

fn update_transient(
    game: Res<Game>,
    mut prompt_layer: Query<&mut Visibility, (With<PromptLayer>, Without<PromptPill>, Without<ToastBox>)>,
    mut rings: Query<&mut BorderColor, (With<CrosshairRing>, Without<ToastBox>)>,
    mut pills: Query<&mut Visibility, (With<PromptPill>, Without<PromptLayer>, Without<ToastBox>)>,
    mut pill_text: Query<&mut Text, (With<PromptText>, Without<ToastText>)>,
    mut toast_box: Query<(&mut Visibility, &mut BackgroundColor, &mut BorderColor), With<ToastBox>>,
    mut toast_text: Query<(&mut Text, &mut TextColor), (With<ToastText>, Without<PromptText>)>,
) {
    let playing = matches!(game.mode, AppMode::Playing);
    if let Ok(mut v) = prompt_layer.single_mut() {
        *v = if playing { Visibility::Visible } else { Visibility::Hidden };
    }
    if let Ok(mut ring) = rings.single_mut() {
        ring.0 = if game.focus.is_some() {
            with_alpha(orange(), 0.95)
        } else {
            Color::srgba(1.0, 0.95, 0.85, 0.36)
        };
    }
    if let Ok(mut v) = pills.single_mut() {
        *v = if playing && game.focus.is_some() {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
    if let Some(focus) = &game.focus {
        if let Ok(mut txt) = pill_text.single_mut() {
            if txt.0 != focus.prompt {
                txt.0 = focus.prompt.to_string();
            }
        }
    }

    // Toast.
    let Ok((mut vis, mut bg, mut border)) = toast_box.single_mut() else {
        return;
    };
    if let Some(toast) = &game.toast {
        *vis = if playing { Visibility::Visible } else { Visibility::Hidden };
        let accent = match toast.tone {
            Tone::Info => Color::srgb(0.80, 0.80, 0.74),
            Tone::Success => green(),
            Tone::Warn => amber(),
            Tone::Danger => red(),
        };
        let fade = (toast.remaining / 0.45).clamp(0.0, 1.0);
        bg.0 = Color::srgba(0.03, 0.038, 0.044, 0.92 * fade.max(0.25));
        border.0 = with_alpha(accent, fade);
        if let Ok((mut txt, mut color)) = toast_text.single_mut() {
            if txt.0 != toast.text {
                txt.0 = toast.text.clone();
            }
            color.0 = with_alpha(ink(), 0.35 + 0.65 * fade);
        }
    } else {
        *vis = Visibility::Hidden;
    }
}

fn make_vignette() -> Image {
    let (w, h) = (320usize, 200usize);
    let mut c = Canvas::new(w, h, [0, 0, 0, 0]);
    for y in 0..h {
        for x in 0..w {
            let u = x as f32 / w as f32 * 2.0 - 1.0;
            let v = y as f32 / h as f32 * 2.0 - 1.0;
            let d = ((u * u * 0.82 + v * v * 0.92).sqrt()).clamp(0.0, 1.6);
            let edge = gfx::smoothstep(0.55, 1.25, d);
            let top = gfx::smoothstep(0.55, 1.0, y as f32 / h as f32) * 0.28;
            let a = (edge * 0.62 + top).clamp(0.0, 0.85);
            let i = (y * w + x) * 4;
            c.px[i] = 4;
            c.px[i + 1] = 6;
            c.px[i + 2] = 8;
            c.px[i + 3] = (a * 255.0) as u8;
        }
    }
    gfx::image_srgb(&c, false)
}

fn make_menu_grad() -> Image {
    let (w, h) = (256usize, 8usize);
    let mut c = Canvas::new(w, h, [0, 0, 0, 0]);
    for y in 0..h {
        for x in 0..w {
            let u = x as f32 / (w - 1) as f32;
            let a = if u < 0.36 {
                0.95
            } else if u < 0.60 {
                0.95 - (u - 0.36) / 0.24 * 0.42
            } else if u < 0.86 {
                0.53 * (1.0 - (u - 0.60) / 0.26)
            } else {
                0.0
            };
            let i = (y * w + x) * 4;
            c.px[i] = 5;
            c.px[i + 1] = 7;
            c.px[i + 2] = 9;
            c.px[i + 3] = (a * 255.0) as u8;
        }
    }
    gfx::image_srgb(&c, false)
}

fn make_menu_bottom() -> Image {
    let (w, h) = (8usize, 128usize);
    let mut c = Canvas::new(w, h, [0, 0, 0, 0]);
    for y in 0..h {
        let v = y as f32 / (h - 1) as f32;
        let a = gfx::smoothstep(0.35, 1.0, v) * 0.78;
        for x in 0..w {
            let i = (y * w + x) * 4;
            c.px[i] = 4;
            c.px[i + 1] = 6;
            c.px[i + 2] = 8;
            c.px[i + 3] = (a * 255.0) as u8;
        }
    }
    gfx::image_srgb(&c, false)
}

// ===========================================================================
// Main menu
// ===========================================================================

fn build_menu_page(commands: &mut Commands, layer: Entity, a: &UiAssets, game: &Game, page: MenuPage) {
    match page {
        MenuPage::Home => build_menu_home(commands, layer, a, game),
        MenuPage::Scenarios => build_scenarios(commands, layer, a, game, false),
        MenuPage::Settings => build_settings(commands, layer, a, game, false),
        MenuPage::Controls => build_controls(commands, layer, a, game, false),
    }
}

fn build_menu_home(commands: &mut Commands, layer: Entity, a: &UiAssets, game: &Game) {
    let _ = game;
    commands.spawn((
        ImageNode::new(a.menu_grad.clone()),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            top: Val::Px(0.0),
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
        Pickable::IGNORE,
        ChildOf(layer),
    ));
    commands.spawn((
        ImageNode::new(a.menu_bottom.clone()),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            bottom: Val::Px(0.0),
            width: Val::Percent(100.0),
            height: Val::Px(340.0),
            ..default()
        },
        Pickable::IGNORE,
        ChildOf(layer),
    ));

    let left = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(64.0),
                top: Val::Px(44.0),
                bottom: Val::Px(28.0),
                width: Val::Px(620.0),
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(layer),
        ))
        .id();

    // Kicker.
    let kicker = node(commands, left, gap(row(), 10.0));
    let mark = node(commands, kicker, size(Node::default(), Val::Px(30.0), Val::Px(3.0)));
    commands.entity(mark).insert(BackgroundColor(orange()));
    label(commands, kicker, a, "NUCLEON WORKS · UNIT 4 · SHIFT C", 12.0, Face::MonoBold, orange());

    // Title.
    let title = node(
        commands,
        left,
        {
            let mut n = col();
            n.margin = UiRect::top(Val::Px(26.0));
            n.row_gap = Val::Px(0.0);
            n
        },
    );
    let t1 = label(commands, title, a, "NUCLEON", 150.0, Face::CondBold, ink());
    commands.entity(t1).insert(Node {
        margin: UiRect::new(Val::Px(0.0), Val::Px(0.0), Val::Px(-18.0), Val::Px(0.0)),
        ..default()
    });
    let sub = node(commands, title, gap(row(), 320.0));
    let sub_row = node(
        commands,
        sub,
        {
            let mut n = gap(row(), 12.0);
            n.margin = UiRect::top(Val::Px(0.0));
            n
        },
    );
    label(commands, sub_row, a, "RBMK-1000", 30.0, Face::CondSemi, orange());
    let sep = node(commands, sub_row, size(Node::default(), Val::Px(1.0), Val::Px(22.0)));
    commands.entity(sep).insert(BackgroundColor(line_col()));
    label(commands, sub_row, a, "CONTROL ROOM SIMULATOR", 13.5, Face::MonoBold, dim());

    // Blurb.
    let blurb = label(
        commands,
        left,
        a,
        "Take the operator's chair in an aged RBMK-1000 control room. Every dial, rod and pump answers to the real reactor physics of the NucleonWeb engine.",
        14.5,
        Face::Mono,
        Color::srgb(0.78, 0.76, 0.70),
    );
    commands.entity(blurb).insert(Node {
        max_width: Val::Px(520.0),
        margin: UiRect::top(Val::Px(22.0)),
        ..default()
    });

    // Buttons.
    let btns = node(
        commands,
        left,
        {
            let mut n = gap(col(), 10.0);
            n.margin = UiRect::top(Val::Px(30.0));
            n.align_items = AlignItems::FlexStart;
            n
        },
    );
    button(
        commands,
        btns,
        a,
        Btn::primary("ENTER THE CONTROL ROOM", EnterShift)
            .w(Val::Px(440.0))
            .h(58.0, 21.0)
            .face(Face::CondBold),
    );
    for (text, action) in [
        ("SCENARIOS", OpenMenuPage(MenuPage::Scenarios)),
        ("SETTINGS", OpenMenuPage(MenuPage::Settings)),
        ("OPERATOR'S CARD & CONTROLS", OpenMenuPage(MenuPage::Controls)),
    ] {
        button(
            commands,
            btns,
            a,
            Btn::new(text, action)
                .w(Val::Px(440.0))
                .h(46.0, 16.0)
                .face(Face::CondSemi),
        );
    }
    button(
        commands,
        btns,
        a,
        Btn::new("QUIT", Quit).w(Val::Px(150.0)).h(36.0, 12.5),
    );

    // Footer.
    let footer = node(
        commands,
        left,
        {
            let mut n = gap(col(), 5.0);
            n.margin = UiRect::top(Val::Auto);
            n
        },
    );
    label(
        commands,
        footer,
        a,
        "WASD move · Mouse look · E interact · F1-F3 stations · X ACK · 1-4 clock · ESC pause",
        12.0,
        Face::MonoSemi,
        dim(),
    );
    label(
        commands,
        footer,
        a,
        &format!(
            "NUCLEON v{} · Reactor simulation ported from NucleonWeb · procedural textures, models and audio in pure Rust",
            env!("CARGO_PKG_VERSION")
        ),
        10.5,
        Face::Mono,
        faint(),
    );
}

fn header_block(
    commands: &mut Commands,
    parent: Entity,
    a: &UiAssets,
    kicker: &str,
    title: &str,
    subtitle: &str,
    back: Action,
) {
    let kicker_row = node(commands, parent, gap(row(), 9.0));
    let mark = node(commands, kicker_row, size(Node::default(), Val::Px(22.0), Val::Px(3.0)));
    commands.entity(mark).insert(BackgroundColor(orange()));
    label(commands, kicker_row, a, kicker, 11.5, Face::MonoBold, orange());
    label(commands, parent, a, title, 52.0, Face::CondBold, ink());
    if !subtitle.is_empty() {
        label(commands, parent, a, subtitle, 13.0, Face::Mono, dim());
    }
    // Back button pinned to the right of the header area.
    let holder = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(0.0),
                top: Val::Px(8.0),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(parent),
        ))
        .id();
    button(commands, holder, a, Btn::new("< BACK  [ESC]", back).h(38.0, 13.0).pad_x(16.0));
}

fn page_backdrop(commands: &mut Commands, layer: Entity, alpha: f32) {
    box_node(commands, layer, abs_fill(), bg_solid(alpha), Color::NONE, 0.0);
}

fn overlay_root(
    commands: &mut Commands,
    layer: Entity,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
) -> Entity {
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(left),
                right: Val::Px(right),
                top: Val::Px(top),
                bottom: Val::Px(bottom),
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(16.0),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(layer),
        ))
        .id()
}

// ===========================================================================
// Scenarios
// ===========================================================================

fn build_scenarios(commands: &mut Commands, layer: Entity, a: &UiAssets, game: &Game, in_pause: bool) {
    page_backdrop(commands, layer, 0.88);
    let root = overlay_root(commands, layer, 56.0, 56.0, 40.0, 32.0);
    let back = if in_pause { GoPausedPage(PausePage::Home) } else { MenuBack };
    header_block(
        commands,
        root,
        a,
        "SCENARIO LIBRARY",
        "CHOOSE YOUR SHIFT",
        "Eight starting states built on the NucleonWeb plant model. Pick a card to load it immediately.",
        back,
    );
    let _ = game;
    let grid = node(
        commands,
        root,
        {
            let mut n = gap(col(), 12.0);
            n.margin = UiRect::top(Val::Px(10.0));
            n.flex_grow = 1.0;
            n
        },
    );
    for pair in ScenarioId::ALL.chunks(2) {
        let row_e = node(commands, grid, gap(row(), 12.0));
        for id in pair {
            build_scenario_card(commands, row_e, a, *id);
        }
        if pair.len() == 1 {
            let filler = node(commands, row_e, Node { flex_grow: 1.0, flex_basis: Val::Px(0.0), ..default() });
            let _ = filler;
        }
    }
}

fn build_scenario_card(commands: &mut Commands, parent: Entity, a: &UiAssets, id: ScenarioId) {
    let accent = scenario_color(id.tag());
    let card = commands
        .spawn((
            Button,
            Node {
                flex_grow: 1.0,
                flex_basis: Val::Px(0.0),
                height: Val::Px(128.0),
                display: Display::Flex,
                flex_direction: FlexDirection::Row,
                padding: UiRect::all(Val::Px(0.0)),
                border: UiRect::all(Val::Px(1.0)),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(panel_bg()),
            BorderColor(line_col()),
            BorderRadius::all(Val::Px(8.0)),
            ButtonVisual {
                normal: panel_bg(),
                hover: Color::srgba(0.11, 0.125, 0.135, 0.97),
                press: Color::srgba(0.15, 0.15, 0.14, 0.98),
                border_normal: line_col(),
                border_hover: with_alpha(accent, 0.9),
            },
            LoadScenario(id),
            ChildOf(parent),
        ))
        .id();
    // Left accent strip.
    let strip = node(commands, card, size(Node::default(), Val::Px(6.0), Val::Percent(100.0)));
    commands.entity(strip).insert(BackgroundColor(accent));
    // Body.
    let body = node(
        commands,
        card,
        {
            let mut n = gap(col(), 5.0);
            n.padding = UiRect::axes(Val::Px(16.0), Val::Px(11.0));
            n.flex_grow = 1.0;
            n.flex_basis = Val::Px(0.0);
            n
        },
    );
    let head = node(commands, body, gap(row(), 10.0));
    label(commands, head, a, id.title(), 28.0, Face::CondBold, ink());
    let chip = box_node(
        commands,
        head,
        {
            let mut n = Node::default();
            n.padding = UiRect::axes(Val::Px(7.0), Val::Px(2.0));
            n
        },
        with_alpha(accent, 0.18),
        with_alpha(accent, 0.5),
        3.0,
    );
    label(commands, chip, a, id.tag(), 9.5, Face::MonoBold, accent);
    let desc = label(commands, body, a, id.desc(), 12.5, Face::Mono, Color::srgb(0.72, 0.71, 0.65));
    commands.entity(desc).insert(Node {
        max_width: Val::Px(580.0),
        ..default()
    });
    let foot = node(commands, body, gap(row(), 8.0));
    caption(commands, foot, a, "CLICK TO LOAD THIS PLANT STATE");
}

// ===========================================================================
// Settings
// ===========================================================================

fn build_settings(commands: &mut Commands, layer: Entity, a: &UiAssets, game: &Game, in_pause: bool) {
    page_backdrop(commands, layer, 0.88);
    let root = overlay_root(commands, layer, 64.0, 64.0, 44.0, 36.0);
    let back = if in_pause { GoPausedPage(PausePage::Home) } else { MenuBack };
    header_block(
        commands,
        root,
        a,
        "SYSTEM",
        "SETTINGS",
        "Audio, controls and graphics. Changes apply immediately.",
        back,
    );
    let cols = node(
        commands,
        root,
        {
            let mut n = gap(row(), 14.0);
            n.margin = UiRect::top(Val::Px(16.0));
            n.align_items = AlignItems::FlexStart;
            n
        },
    );
    let left = node(
        commands,
        cols,
        {
            let mut n = gap(col(), 10.0);
            n.flex_grow = 1.0;
            n.flex_basis = Val::Px(0.0);
            n
        },
    );
    let right = node(
        commands,
        cols,
        {
            let mut n = gap(col(), 10.0);
            n.flex_grow = 1.0;
            n.flex_basis = Val::Px(0.0);
            n
        },
    );
    label(commands, left, a, "AUDIO & VIEW", 12.0, Face::MonoBold, teal());
    label(commands, right, a, "GRAPHICS", 12.0, Face::MonoBold, orange());

    setting_row(
        commands,
        left,
        a,
        "MASTER VOLUME",
        "Mains hum, coolant, turbine, alarms and interface cues. All synthesised at start-up.",
        UiVal::SetMaster,
        UiBar::Master,
        orange(),
        SettingKind::Master,
        0.05,
        SettingKind::Master,
    );
    setting_row(
        commands,
        left,
        a,
        "MOUSE SENSITIVITY",
        "How far the view turns per mouse count while the cursor is locked.",
        UiVal::SetSens,
        UiBar::Sens,
        teal(),
        SettingKind::Sensitivity,
        0.1,
        SettingKind::Sensitivity,
    );
    setting_row(
        commands,
        left,
        a,
        "FIELD OF VIEW",
        "Vertical field of view while walking the room. The menu camera uses its own lens.",
        UiVal::SetFov,
        UiBar::Fov,
        violet(),
        SettingKind::Fov,
        1.0,
        SettingKind::Fov,
    );
    setting_row(
        commands,
        right,
        a,
        "QUALITY PRESET",
        "LOW: no shadows, SSAO or reflections. MEDIUM: add shadows and low SSAO. HIGH: add reflections. ULTRA: full SSAO.",
        UiVal::SetQuality,
        UiBar::Quality,
        orange(),
        SettingKind::Quality,
        1.0,
        SettingKind::Quality,
    );
    setting_row(
        commands,
        right,
        a,
        "BRIGHTNESS · EXPOSURE",
        "Overall image brightness in stops. Positive values are brighter.",
        UiVal::SetExposure,
        UiBar::Exposure,
        amber(),
        SettingKind::Exposure,
        0.25,
        SettingKind::Exposure,
    );
    setting_row(
        commands,
        right,
        a,
        "BLOOM · LAMP GLOW",
        "Glow around lamps, annunciators and lit text. 0% turns bloom off.",
        UiVal::SetBloom,
        UiBar::Bloom,
        teal(),
        SettingKind::Bloom,
        0.1,
        SettingKind::Bloom,
    );

    // HUD toggle.
    let hud_panel = box_node(
        commands,
        root,
        {
            let mut n = gap(row(), 16.0);
            n.margin = UiRect::top(Val::Px(14.0));
            n.padding = UiRect::axes(Val::Px(16.0), Val::Px(12.0));
            n.align_items = AlignItems::Center;
            n.border = UiRect::all(Val::Px(1.0));
            n
        },
        panel_bg(),
        line_col(),
        8.0,
    );
    let hud_text = node(commands, hud_panel, gap(col(), 2.0));
    label(commands, hud_text, a, "TELEMETRY BAR", 15.0, Face::CondSemi, ink());
    label(commands, hud_text, a, "Show the top telemetry bar, clock controls and ACK button. Hotkey: H.", 11.5, Face::Mono, dim());
    let spacer = node(commands, hud_panel, Node { flex_grow: 1.0, ..default() });
    let _ = spacer;
    button(
        commands,
        hud_panel,
        a,
        Btn::toggle("HUD VISIBLE", ToggleHud, game.hud_visible, green()).h(34.0, 12.0).pad_x(14.0),
    );

    let note = label(
        commands,
        root,
        a,
        "Rendering: Bevy deferred PBR on Metal, HDR bloom, FXAA, Tony McMapface tonemapping. SSAO, screen-space reflections and shadows follow the quality preset. No hardware ray tracing. Settings are saved for the next run.",
        11.5,
        Face::Mono,
        faint(),
    );
    commands.entity(note).insert(Node {
        margin: UiRect::top(Val::Auto),
        max_width: Val::Px(1080.0),
        ..default()
    });
}

#[allow(clippy::too_many_arguments)]
fn setting_row(
    commands: &mut Commands,
    parent: Entity,
    a: &UiAssets,
    title: &str,
    hint: &str,
    val_kind: UiVal,
    bar_kind: UiBar,
    accent: Color,
    step_kind: SettingKind,
    step: f32,
    _same: SettingKind,
) {
    let panel = box_node(
        commands,
        parent,
        {
            let mut n = gap(col(), 8.0);
            n.padding = UiRect::axes(Val::Px(16.0), Val::Px(12.0));
            n.border = UiRect::all(Val::Px(1.0));
            n
        },
        panel_bg(),
        line_col(),
        8.0,
    );
    let head = node(commands, panel, row());
    let text = node(commands, head, gap(col(), 2.0));
    label(commands, text, a, title, 15.0, Face::CondSemi, ink());
    label(commands, text, a, hint, 11.5, Face::Mono, dim());
    let spacer = node(commands, head, Node { flex_grow: 1.0, ..default() });
    let _ = spacer;
    dyn_label(commands, head, a, "—", 20.0, Face::MonoBold, accent, val_kind);
    let row_e = node(commands, panel, gap(row(), 10.0));
    button(
        commands,
        row_e,
        a,
        Btn::new("−", SettingStep(step_kind, -step)).w(Val::Px(44.0)).h(32.0, 17.0).pad_x(0.0),
    );
    let track = node(
        commands,
        row_e,
        Node {
            flex_grow: 1.0,
            height: Val::Px(8.0),
            ..default()
        },
    );
    let _track = track;
    // Meter track: build a wrapper background and the fill as its child.
    let _track = {
        let bg = box_node(commands, track, Node { width: Val::Percent(100.0), height: Val::Px(8.0), ..default() }, Color::srgba(0.0, 0.0, 0.0, 0.5), Color::srgba(0.0, 0.0, 0.0, 0.0), 4.0);
        let fill = commands
            .spawn((
                Node {
                    width: Val::Percent(0.0),
                    height: Val::Percent(100.0),
                    ..default()
                },
                BackgroundColor(accent),
                BorderRadius::all(Val::Px(4.0)),
                bar_kind,
                Pickable::IGNORE,
                ChildOf(bg),
            ))
            .id();
        fill
    };
    let _ = track;
    button(
        commands,
        row_e,
        a,
        Btn::new("+", SettingStep(step_kind, step)).w(Val::Px(44.0)).h(32.0, 17.0).pad_x(0.0),
    );
}

// ===========================================================================
// Operator's card and controls
// ===========================================================================

fn key_chip(commands: &mut Commands, parent: Entity, a: &UiAssets, text: &str) -> Entity {
    let chip = box_node(
        commands,
        parent,
        {
            let mut n = Node::default();
            n.padding = UiRect::axes(Val::Px(8.0), Val::Px(2.0));
            n.min_width = Val::Px(58.0);
            n.display = Display::Flex;
            n.justify_content = JustifyContent::Center;
            n
        },
        Color::srgba(1.0, 1.0, 1.0, 0.055),
        line_col(),
        4.0,
    );
    label(commands, chip, a, text, 11.0, Face::MonoBold, ink());
    chip
}

fn build_controls(commands: &mut Commands, layer: Entity, a: &UiAssets, _game: &Game, in_pause: bool) {
    page_backdrop(commands, layer, 0.90);
    let root = overlay_root(commands, layer, 56.0, 56.0, 38.0, 28.0);
    let back = if in_pause { GoPausedPage(PausePage::Home) } else { MenuBack };
    header_block(
        commands,
        root,
        a,
        "REFERENCE",
        "OPERATOR'S CARD & CONTROLS",
        "How to move around the room, and how to take Unit 4 from cold shutdown to the grid.",
        back,
    );
    let cols = node(
        commands,
        root,
        {
            let mut n = gap(row(), 14.0);
            n.margin = UiRect::top(Val::Px(12.0));
            n.flex_grow = 1.0;
            n.align_items = AlignItems::Stretch;
            n
        },
    );

    // Column 1: controls.
    let c1 = section(commands, cols, a, "CONTROLS", orange());
    commands.entity(c1).insert(Node {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(8.0),
        padding: UiRect::axes(Val::Px(12.0), Val::Px(11.0)),
        width: Val::Px(360.0),
        flex_grow: 0.0,
        flex_shrink: 0.0,
        overflow: Overflow::clip(),
        ..default()
    });
    let keys: [(&str, &str); 11] = [
        ("W A S D", "Walk around the control room"),
        ("MOUSE", "Look around (cursor locks in play)"),
        ("E", "Use the focused pad, button or object"),
        ("F1 F2 F3", "Open SIUR / COOLANT / SIUT stations"),
        ("1 2 3 4", "Plant clock: 1×, 2×, 5×, 10×"),
        ("SPACE", "Hold or resume the plant clock"),
        ("X", "Acknowledge and silence alarms"),
        ("H", "Show or hide the HUD"),
        ("ESC", "Pause, or close the open station"),
        ("CLICK", "Operate station buttons and menus"),
        ("DOORS", "Locked. You stay inside the room"),
    ];
    for (k, desc) in keys {
        let r = node(commands, c1, gap(row(), 10.0));
        key_chip(commands, r, a, k);
        let d = label(commands, r, a, desc, 12.0, Face::Mono, Color::srgb(0.76, 0.75, 0.69));
        commands.entity(d).insert(Node {
            max_width: Val::Px(230.0),
            ..default()
        });
    }
    let tips = label(
        commands,
        c1,
        a,
        "Stand near a desk pad and look at it: a prompt appears when a pad, the AZ-5 button, the clipboard, a door, the window or the notice board is in reach.",
        11.5,
        Face::Mono,
        dim(),
    );
    commands.entity(tips).insert(Node {
        margin: UiRect::top(Val::Auto),
        max_width: Val::Px(330.0),
        ..default()
    });

    // Column 2: start-up card.
    let c2 = section(commands, cols, a, "COLD START-UP CARD · UNIT 4", teal());
    let steps: [(&str, &str); 12] = [
        ("Prepare", "Set clock 1×. Acknowledge alarms. Check all rods seated and interlocks normal."),
        ("Reset protection", "On SIUR, press RESET AZ-5. Set the AR-2 setpoint to 1%."),
        ("Start MCPs", "On COOLANT, start MCP 1-4 and watch core flow rise toward 10,000 kg/s."),
        ("Feedwater and bypass", "Start FW 1-2, switch FEED AUTO and BRU-K AUTO on."),
        ("Condenser vacuum", "Start CONDENSATE and CIRCULATING water pumps."),
        ("Reactivity margin", "Keep ORM at 15 rods or more. Withdraw RR only in small steps."),
        ("Withdraw rods", "Drive RR out in steps (about 0.3 → 0.6 → 0.9) and watch period and power."),
        ("Engage AR-2", "Above 0.5% power, switch AR-2 AUTO on so the regulator trims the bank."),
        ("Heat up", "Let fuel heat and drum pressure build; BRU-K holds pressure on bypass."),
        ("Roll turbine", "On SIUT, open TSV 1. Raise GVP 1 until TG-1 reaches 3,000 rpm."),
        ("Synchronise", "Trim GVP 1 to hold 3,000 rpm (50 Hz), then close breaker 1."),
        ("Load the unit", "Raise GVP 1 to load the generator; trim power with AR-2 and log readings."),
    ];
    for (i, (title, detail)) in steps.iter().enumerate() {
        let r = node(commands, c2, gap(row(), 10.0));
        let num = label(commands, r, a, &format!("{:02}", i + 1), 15.0, Face::MonoBold, teal());
        commands.entity(num).insert(Node {
            margin: UiRect::top(Val::Px(1.0)),
            ..default()
        });
        let body = node(commands, r, gap(col(), 1.0));
        label(commands, body, a, title, 15.5, Face::CondSemi, ink());
        let d = label(commands, body, a, detail, 11.5, Face::Mono, Color::srgb(0.70, 0.69, 0.64));
        commands.entity(d).insert(Node {
            max_width: Val::Px(360.0),
            ..default()
        });
    }

    // Column 3: safety notes.
    let c3 = section(commands, cols, a, "SAFETY NOTES", amber());
    let notes: [(&str, &str); 4] = [
        ("ORM", "Operating reactivity margin must stay at 15 rods or more. Below that the core is unstable and AZ-5 can add reactivity before it removes it."),
        ("VOID", "Steam voids add positive reactivity. Loss of flow at power raises void, then power, then void again."),
        ("AZ-5", "AZ-5 is the last line of defence, not a working shutdown. After a scram, wait for xenon and cool the core before restart."),
        ("INTERLOCKS", "Bypassing automatic protection disables trips for low drum level, low core flow at power and both turbines tripped. The plant will not protect itself."),
    ];
    for (title, body) in notes {
        let b = node(commands, c3, gap(col(), 2.0));
        label(commands, b, a, title, 15.0, Face::CondBold, amber());
        let t = label(commands, b, a, body, 12.0, Face::Mono, Color::srgb(0.74, 0.73, 0.67));
        commands.entity(t).insert(Node {
            max_width: Val::Px(420.0),
            ..default()
        });
    }
    let footer = label(
        commands,
        c3,
        a,
        "UNIT 4 · BLAST DOORS SEALED · SHIFT C\nThe room is yours to learn in. Nothing outside these walls is simulated in real time.",
        11.5,
        Face::Mono,
        faint(),
    );
    commands.entity(footer).insert(Node {
        margin: UiRect::top(Val::Auto),
        max_width: Val::Px(420.0),
        ..default()
    });
}

// ===========================================================================
// Pause overlay
// ===========================================================================

fn build_pause_page(commands: &mut Commands, layer: Entity, a: &UiAssets, game: &Game, page: PausePage) {
    match page {
        PausePage::Home => build_pause_home(commands, layer, a, game),
        PausePage::Scenarios => build_scenarios(commands, layer, a, game, true),
        PausePage::Settings => build_settings(commands, layer, a, game, true),
        PausePage::Controls => build_controls(commands, layer, a, game, true),
    }
}

fn build_pause_home(commands: &mut Commands, layer: Entity, a: &UiAssets, game: &Game) {
    box_node(commands, layer, abs_fill(), bg_solid(0.72), Color::NONE, 0.0);
    commands.spawn((
        ImageNode::new(a.menu_grad.clone()),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            top: Val::Px(0.0),
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
        Pickable::IGNORE,
        ChildOf(layer),
    ));
    let left = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(72.0),
                top: Val::Px(64.0),
                bottom: Val::Px(36.0),
                width: Val::Px(560.0),
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(layer),
        ))
        .id();
    let kicker = node(commands, left, gap(row(), 10.0));
    let mark = node(commands, kicker, size(Node::default(), Val::Px(28.0), Val::Px(3.0)));
    commands.entity(mark).insert(BackgroundColor(orange()));
    label(commands, kicker, a, "SHIFT HELD · PLANT CLOCK STOPPED", 12.0, Face::MonoBold, orange());
    label(commands, left, a, "PAUSED", 112.0, Face::CondBold, ink());
    let scenario_row = node(commands, left, gap(row(), 10.0));
    let chip = box_node(
        commands,
        scenario_row,
        {
            let mut n = Node::default();
            n.padding = UiRect::axes(Val::Px(7.0), Val::Px(2.0));
            n
        },
        with_alpha(scenario_color(game.scenario.tag()), 0.2),
        with_alpha(scenario_color(game.scenario.tag()), 0.55),
        3.0,
    );
    label(commands, chip, a, game.scenario.tag(), 10.0, Face::MonoBold, scenario_color(game.scenario.tag()));
    label(commands, scenario_row, a, game.scenario.title(), 17.0, Face::CondSemi, ink());
    let info = label(
        commands,
        left,
        a,
        &format!(
            "{}",
            game.scenario.desc()
        ),
        13.0,
        Face::Mono,
        dim(),
    );
    commands.entity(info).insert(Node {
        max_width: Val::Px(500.0),
        margin: UiRect::top(Val::Px(10.0)),
        ..default()
    });

    let btns = node(
        commands,
        left,
        {
            let mut n = gap(col(), 10.0);
            n.margin = UiRect::top(Val::Px(28.0));
            n.align_items = AlignItems::FlexStart;
            n
        },
    );
    button(
        commands,
        btns,
        a,
        Btn::primary("RESUME SHIFT", Resume)
            .w(Val::Px(420.0))
            .h(54.0, 20.0)
            .face(Face::CondBold),
    );
    for (text, action) in [
        ("SCENARIOS", GoPausedPage(PausePage::Scenarios)),
        ("SETTINGS", GoPausedPage(PausePage::Settings)),
        ("OPERATOR'S CARD & CONTROLS", GoPausedPage(PausePage::Controls)),
    ] {
        button(
            commands,
            btns,
            a,
            Btn::new(text, action)
                .w(Val::Px(420.0))
                .h(44.0, 15.5)
                .face(Face::CondSemi),
        );
    }
    let row2 = node(commands, btns, gap(row(), 10.0));
    button(
        commands,
        row2,
        a,
        Btn::new("RESTART SCENARIO", LoadScenario(game.scenario)).h(38.0, 12.0).pad_x(14.0),
    );
    button(
        commands,
        row2,
        a,
        Btn::new("MAIN MENU", GoMainMenu).h(38.0, 12.0).pad_x(14.0),
    );
    button(
        commands,
        btns,
        a,
        Btn::new("QUIT TO DESKTOP", Quit).w(Val::Px(180.0)).h(34.0, 11.5),
    );

    let footer = label(
        commands,
        left,
        a,
        "ESC resumes · The simulation is frozen while this overlay is open",
        11.5,
        Face::Mono,
        faint(),
    );
    commands.entity(footer).insert(Node {
        margin: UiRect::top(Val::Auto),
        ..default()
    });
}

// ===========================================================================
// Station overlays
// ===========================================================================

fn build_station(commands: &mut Commands, layer: Entity, a: &UiAssets, game: &Game, station: Station) {
    let accent = station_color(station);
    let dock = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(16.0),
                right: Val::Px(16.0),
                bottom: Val::Px(14.0),
                height: Val::Px(404.0),
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                border: UiRect::all(Val::Px(1.0)),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(Color::srgba(0.032, 0.040, 0.046, 0.965)),
            BorderColor(with_alpha(accent, 0.38)),
            BorderRadius::all(Val::Px(10.0)),
            Pickable::IGNORE,
            ChildOf(layer),
        ))
        .id();

    // ---- Header with station tabs ------------------------------------------
    let head = node(
        commands,
        dock,
        {
            let mut n = gap(row(), 12.0);
            n.height = Val::Px(50.0);
            n.flex_shrink = 0.0;
            n.padding = UiRect::axes(Val::Px(16.0), Val::Px(0.0));
            n.border = UiRect::bottom(Val::Px(1.0));
            n
        },
    );
    commands.entity(head).insert((
        BackgroundColor(with_alpha(accent, 0.07)),
        BorderColor(line_col()),
    ));
    let bar = node(commands, head, size(Node::default(), Val::Px(5.0), Val::Px(26.0)));
    commands.entity(bar).insert(BackgroundColor(accent));
    label(commands, head, a, station.title(), 25.0, Face::CondBold, ink());
    label(commands, head, a, station.tagline(), 11.5, Face::Mono, dim());
    let spacer = node(commands, head, Node { flex_grow: 1.0, ..default() });
    let _ = spacer;
    for (i, st) in Station::ALL.iter().enumerate() {
        let active = *st == station;
        button(
            commands,
            head,
            a,
            Btn::toggle(
                format!("F{}  {}", i + 1, st.short()),
                OpenStation(*st),
                active,
                station_color(*st),
            )
            .h(30.0, 11.5)
            .pad_x(11.0),
        );
    }
    button(
        commands,
        head,
        a,
        Btn::new("CLOSE  [ESC]", CloseStation).h(30.0, 11.5).pad_x(11.0),
    );

    // ---- Body -----------------------------------------------------------
    let body = node(
        commands,
        dock,
        {
            let mut n = gap(row(), 11.0);
            n.flex_grow = 1.0;
            n.padding = UiRect::axes(Val::Px(11.0), Val::Px(10.0));
            n.align_items = AlignItems::Stretch;
            n
        },
    );
    match station {
        Station::Siur => station_siur(commands, body, a, game),
        Station::Coolant => station_coolant(commands, body, a, game),
        Station::Siut => station_siut(commands, body, a, game),
    }
}

fn small_step(label: &str, action: Action) -> Btn {
    Btn::new(label, action).w(Val::Px(30.0)).h(25.0, 14.0).pad_x(0.0)
}

fn hgap(commands: &mut Commands, parent: Entity) -> Entity {
    node(commands, parent, Node { flex_grow: 1.0, ..default() })
}

/// A compact caption + live value + spacer + meter row.
fn meter_line(
    commands: &mut Commands,
    parent: Entity,
    a: &UiAssets,
    cap: &str,
    val: UiVal,
    bar: UiBar,
    accent: Color,
) -> Entity {
    let r = node(commands, parent, gap(row(), 8.0));
    caption(commands, r, a, cap);
    dyn_label(commands, r, a, "—", 12.5, Face::MonoBold, ink(), val);
    hgap(commands, r);
    meter(commands, r, bar, Val::Px(120.0), accent);
    r
}

// ---- SIUR ----------------------------------------------------------------

fn station_siur(commands: &mut Commands, body: Entity, a: &UiAssets, game: &Game) {
    let accent = orange();
    let c = &game.controls;

    // Column A: rods and AR-2.
    let ca = section(commands, body, a, "CONTROL RODS · RR / AR / USP", accent);
    commands.entity(ca).insert(Node {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(6.0),
        padding: UiRect::axes(Val::Px(11.0), Val::Px(9.0)),
        width: Val::Px(360.0),
        flex_grow: 0.0,
        flex_shrink: 0.0,
        overflow: Overflow::clip(),
        ..default()
    });
    let groups: [(usize, &str, &str); 3] = [
        (0, "RR", "manual bank"),
        (1, "AR", "AR-2 regulator"),
        (3, "USP", "shortened absorber"),
    ];
    for (g, name, desc) in groups {
        let block = node(commands, ca, gap(col(), 3.0));
        let top = node(commands, block, gap(row(), 7.0));
        label(commands, top, a, name, 17.0, Face::CondBold, ink());
        label(commands, top, a, desc, 10.5, Face::Mono, faint());
        hgap(commands, top);
        caption(commands, top, a, "INSERTED");
        dyn_label(commands, top, a, "—", 14.0, Face::MonoBold, accent, UiVal::RodPct(g as u8));
        meter(commands, block, UiBar::Rod(g as u8), Val::Percent(100.0), accent);
        let rowb = node(commands, block, gap(row(), 5.0));
        for (label, cmd) in [
            ("WITHDRAW", RodCommand::Withdraw),
            ("HOLD", RodCommand::Stop),
            ("INSERT", RodCommand::Insert),
        ] {
            let on = c.rods[g] == cmd;
            button(
                commands,
                rowb,
                a,
                Btn::toggle(label, RodCmd(g, cmd), on, accent)
                    .w(Val::Percent(33.0))
                    .h(24.0, 10.5)
                    .pad_x(0.0),
            );
        }
    }
    // AR-2 automatic regulator.
    let ar = node(commands, ca, gap(col(), 4.0));
    let ar_row = node(commands, ar, gap(row(), 6.0));
    button(
        commands,
        ar_row,
        a,
        Btn::toggle("AR-2 AUTO", ToggleArAuto, c.ar_auto, teal()).h(27.0, 11.0).pad_x(10.0),
    );
    caption(commands, ar_row, a, "SETPOINT");
    hgap(commands, ar_row);
    button(commands, ar_row, a, small_step("−", ArSetpointStep(-0.05)));
    dyn_label(commands, ar_row, a, "—", 13.0, Face::MonoBold, teal(), UiVal::ArSet);
    button(commands, ar_row, a, small_step("+", ArSetpointStep(0.05)));
    let ar_presets = node(commands, ar, gap(row(), 5.0));
    caption(commands, ar_presets, a, "PRESETS");
    for (lbl, v) in [("1%", 0.01_f32), ("25%", 0.25), ("50%", 0.5), ("75%", 0.75), ("100%", 1.0)] {
        button(
            commands,
            ar_presets,
            a,
            Btn::new(lbl, ArSetpointSet(v)).h(23.0, 10.5).pad_x(8.0),
        );
    }
    let _ = meter(commands, ar, UiBar::ArSet, Val::Percent(100.0), teal());
    let hint = dyn_label(commands, ar, a, "—", 10.5, Face::Mono, dim(), UiVal::ArHint);
    commands.entity(hint).insert(Node { max_width: Val::Px(335.0), ..default() });

    // Column B: live reactor readouts.
    let cb = section(commands, body, a, "REACTOR · LIVE READOUTS", teal());
    let big = node(commands, cb, gap(row(), 8.0));
    for (cap, val, color) in [
        ("THERMAL MW", UiVal::SiurThermal, ink()),
        ("ELECTRIC MW", UiVal::SiurElec, ink()),
        ("PERIOD s", UiVal::SiurPeriod, ink()),
        ("ORM rods", UiVal::SiurOrm, amber()),
    ] {
        let cell = node(commands, big, gap(col(), 0.0));
        commands.entity(cell).insert(Node { flex_grow: 1.0, flex_basis: Val::Px(0.0), display: Display::Flex, flex_direction: FlexDirection::Column, ..default() });
        caption(commands, cell, a, cap);
        dyn_label(commands, cell, a, "—", 21.0, Face::MonoBold, color, val);
    }
    hline(commands, cb);
    let small = node(commands, cb, gap(row(), 8.0));
    for (cap, val, color) in [
        ("REACTIVITY pcm", UiVal::SiurReactivity, ink()),
        ("VOID %", UiVal::SiurVoid, red()),
        ("FUEL °C", UiVal::SiurFuel, amber()),
        ("GRAPHITE °C", UiVal::SiurGraph, amber()),
    ] {
        let cell = node(commands, small, gap(col(), 0.0));
        commands.entity(cell).insert(Node { flex_grow: 1.0, flex_basis: Val::Px(0.0), display: Display::Flex, flex_direction: FlexDirection::Column, ..default() });
        caption(commands, cell, a, cap);
        dyn_label(commands, cell, a, "—", 15.0, Face::MonoBold, color, val);
    }
    hline(commands, cb);
    caption(commands, cb, a, "REACTIVITY BUDGET · pcm");
    let budget = node(commands, cb, gap(col(), 1.0));
    for (name, val, color) in [
        ("RODS RR+AR+USP", UiVal::SiurRhoRod, orange()),
        ("VOID (positive)", UiVal::SiurRhoVoid, red()),
        ("DOPPLER (negative)", UiVal::SiurRhoDoppler, teal()),
        ("XENON-135", UiVal::SiurRhoXenon, violet()),
        ("COOLANT + GRAPHITE", UiVal::SiurRhoOther, dim()),
    ] {
        let r = node(commands, cb, gap(row(), 6.0));
        let name_e = label(commands, r, a, name, 11.5, Face::Mono, dim());
        commands.entity(name_e).insert(Node { width: Val::Px(150.0), ..default() });
        hgap(commands, r);
        dyn_label(commands, r, a, "—", 12.5, Face::MonoBold, color, val);
        let _ = &budget;
    }

    // Column C: emergency protection.
    let cc = section(commands, body, a, "EMERGENCY PROTECTION · AZ-5", red());
    commands.entity(cc).insert(Node {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(7.0),
        padding: UiRect::axes(Val::Px(11.0), Val::Px(9.0)),
        width: Val::Px(350.0),
        flex_grow: 0.0,
        flex_shrink: 0.0,
        overflow: Overflow::clip(),
        ..default()
    });
    button(
        commands,
        cc,
        a,
        Btn::danger("AZ-5  ·  SCRAM", Az5)
            .w(Val::Percent(100.0))
            .h(56.0, 25.0)
            .face(Face::CondBold),
    );
    let azrow = node(commands, cc, gap(row(), 8.0));
    button(
        commands,
        azrow,
        a,
        Btn::new("RESET AZ-5", AzReset).h(31.0, 11.5).pad_x(11.0),
    );
    let state = dyn_label(commands, azrow, a, "—", 12.0, Face::MonoBold, green(), UiVal::AzState);
    commands.entity(state).insert(Node { flex_grow: 1.0, ..default() });
    button(
        commands,
        cc,
        a,
        Btn::toggle(
            if c.interlocks_bypass {
                "INTERLOCKS: BYPASSED"
            } else {
                "INTERLOCKS: NORMAL"
            },
            ToggleInterlocks,
            c.interlocks_bypass,
            red(),
        )
        .w(Val::Percent(100.0))
        .h(29.0, 11.5),
    );
    caption(commands, cc, a, "PROTECTION CAUSES");
    let causes = dyn_label(commands, cc, a, "—", 11.5, Face::Mono, dim(), UiVal::AzCauses);
    commands.entity(causes).insert(Node { max_width: Val::Px(325.0), ..default() });
    let note = label(
        commands,
        cc,
        a,
        "AZ-5 drives every rod into the core, including the AZ bank. Reset clears the latch only after the trip cause has gone.",
        10.5,
        Face::Mono,
        faint(),
    );
    commands.entity(note).insert(Node {
        margin: UiRect::top(Val::Auto),
        max_width: Val::Px(325.0),
        ..default()
    });
}

// ---- COOLANT ---------------------------------------------------------------

fn station_coolant(commands: &mut Commands, body: Entity, a: &UiAssets, game: &Game) {
    let c = &game.controls;
    let accent = teal();

    // Column A: main circulation pumps.
    let ca = section(commands, body, a, "MAIN CIRCULATION PUMPS · MCP 1-8", accent);
    commands.entity(ca).insert(Node {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(8.0),
        padding: UiRect::axes(Val::Px(11.0), Val::Px(9.0)),
        width: Val::Px(330.0),
        flex_grow: 0.0,
        flex_shrink: 0.0,
        overflow: Overflow::clip(),
        ..default()
    });
    for grp in 0..2 {
        let r = node(commands, ca, gap(row(), 6.0));
        for k in 0..4 {
            let i = grp * 4 + k;
            button(
                commands,
                r,
                a,
                Btn::toggle(format!("MCP {}", i + 1), ToggleMcp(i), c.mcp_run[i], green())
                    .w(Val::Percent(25.0))
                    .h(36.0, 12.5)
                    .pad_x(0.0),
            );
        }
    }
    hline(commands, ca);
    let stats = node(commands, ca, gap(row(), 6.0));
    for (cap, val, colr) in [
        ("CORE FLOW kg/s", UiVal::CoFlow, ink()),
        ("MCP SPEED %", UiVal::CoMcpAvg, ink()),
        ("RUNNING", UiVal::CoMcpCount, ink()),
    ] {
        let cell = node(commands, stats, gap(col(), 0.0));
        commands.entity(cell).insert(Node { flex_grow: 1.0, flex_basis: Val::Px(0.0), display: Display::Flex, flex_direction: FlexDirection::Column, ..default() });
        caption(commands, cell, a, cap);
        dyn_label(commands, cell, a, "—", 17.0, Face::MonoBold, colr, val);
    }
    let note = label(
        commands,
        ca,
        a,
        "Nominal core flow is 10,000 kg/s with four MCPs at full speed. Stopped pumps coast down; low flow at power is a trip cause.",
        10.5,
        Face::Mono,
        faint(),
    );
    commands.entity(note).insert(Node { max_width: Val::Px(305.0), ..default() });

    // Column B: drum separators and steam/feedwater.
    let cb = section(commands, body, a, "DRUM SEPARATORS · STEAM & FEEDWATER", accent);
    let grid = node(commands, cb, gap(col(), 6.0));
    let vals1: [(&str, UiVal, Color); 4] = [
        ("DRUM PRESS MPa", UiVal::CoDrumP, ink()),
        ("DRUM LEVEL m", UiVal::CoDrumL, ink()),
        ("STEAM PROD kg/s", UiVal::CoSteam, ink()),
        ("FEEDWATER kg/s", UiVal::CoFeed, ink()),
    ];
    let vals2: [(&str, UiVal, Color); 4] = [
        ("BYPASS kg/s", UiVal::CoBypass, teal()),
        ("RELIEF kg/s", UiVal::CoRelief, red()),
        ("DEAERATOR %", UiVal::CoDeaer, ink()),
        ("VACUUM %", UiVal::CoVac, ink()),
    ];
    for pair in [vals1, vals2] {
        let r = node(commands, grid, gap(row(), 8.0));
        for (cap, val, colr) in pair {
            let cell = node(commands, r, gap(col(), 0.0));
            commands.entity(cell).insert(Node { flex_grow: 1.0, flex_basis: Val::Px(0.0), display: Display::Flex, flex_direction: FlexDirection::Column, ..default() });
            caption(commands, cell, a, cap);
            dyn_label(commands, cell, a, "—", 18.0, Face::MonoBold, colr, val);
        }
    }
    hline(commands, cb);
    meter_line(commands, cb, a, "DRUM LEVEL", UiVal::CoDrumL, UiBar::DrumLevel, accent);
    meter_line(commands, cb, a, "DEAERATOR", UiVal::CoDeaer, UiBar::Deaer, accent);
    let note = label(
        commands,
        cb,
        a,
        "Drum level below 0.30 m trips the AZ-5 protection. Feedwater must replace the steam that leaves the drums.",
        10.5,
        Face::Mono,
        faint(),
    );
    commands.entity(note).insert(Node {
        margin: UiRect::top(Val::Auto),
        max_width: Val::Px(420.0),
        ..default()
    });

    // Column C: feedwater, bypass, auxiliaries.
    let cc = section(commands, body, a, "FEEDWATER · BYPASS · AUXILIARY", accent);
    commands.entity(cc).insert(Node {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(6.0),
        padding: UiRect::axes(Val::Px(11.0), Val::Px(9.0)),
        width: Val::Px(480.0),
        flex_grow: 0.0,
        flex_shrink: 0.0,
        overflow: Overflow::clip(),
        ..default()
    });
    let fw = node(commands, cc, gap(row(), 6.0));
    for i in 0..4 {
        button(
            commands,
            fw,
            a,
            Btn::toggle(format!("FW {}", i + 1), ToggleFw(i), c.feed_pump_run[i], green())
                .w(Val::Percent(25.0))
                .h(28.0, 11.5)
                .pad_x(0.0),
        );
    }
    let feed = node(commands, cc, gap(row(), 6.0));
    button(
        commands,
        feed,
        a,
        Btn::toggle("FEED AUTO", ToggleFeedAuto, c.feed_valve_auto, accent).h(27.0, 11.0).pad_x(10.0),
    );
    caption(commands, feed, a, "VALVE");
    dyn_label(commands, feed, a, "—", 12.5, Face::MonoBold, ink(), UiVal::CoFeedValve);
    button(commands, feed, a, small_step("−", FeedValveStep(-0.05)));
    button(commands, feed, a, small_step("+", FeedValveStep(0.05)));

    let bruk = node(commands, cc, gap(row(), 6.0));
    button(
        commands,
        bruk,
        a,
        Btn::toggle("BRU-K AUTO", ToggleBrukAuto, c.bruk_auto, amber()).h(27.0, 11.0).pad_x(10.0),
    );
    caption(commands, bruk, a, "SETPOINT MPa");
    dyn_label(commands, bruk, a, "—", 12.5, Face::MonoBold, ink(), UiVal::CoBrukSp);
    button(commands, bruk, a, small_step("−", BrukSetpointStep(-0.05)));
    button(commands, bruk, a, small_step("+", BrukSetpointStep(0.05)));
    let valve = node(commands, cc, gap(row(), 6.0));
    caption(commands, valve, a, "BYPASS VALVE");
    dyn_label(commands, valve, a, "—", 12.5, Face::MonoBold, ink(), UiVal::CoBrukValve);
    button(commands, valve, a, small_step("−", BrukValveStep(-0.05)));
    button(commands, valve, a, small_step("+", BrukValveStep(0.05)));
    let aux = node(commands, cc, gap(row(), 6.0));
    button(
        commands,
        aux,
        a,
        Btn::toggle("CONDENSATE", ToggleCondensate, c.condensate_pumps, green())
            .w(Val::Percent(50.0))
            .h(28.0, 11.0),
    );
    button(
        commands,
        aux,
        a,
        Btn::toggle("CIRCULATING", ToggleCirculating, c.circulating_water, green())
            .w(Val::Percent(50.0))
            .h(28.0, 11.0),
    );
    let hint = dyn_label(commands, cc, a, "—", 10.5, Face::Mono, dim(), UiVal::CoBrukHint);
    commands.entity(hint).insert(Node {
        margin: UiRect::top(Val::Auto),
        max_width: Val::Px(455.0),
        ..default()
    });
}

// ---- SIUT -------------------------------------------------------------------

fn station_siut(commands: &mut Commands, body: Entity, a: &UiAssets, game: &Game) {
    let c = &game.controls;
    let accent = violet();
    for unit in 0..2usize {
        let u = unit as u8;
        let title = format!("TURBOGENERATOR TG-{}", unit + 1);
        let sec = section(commands, body, a, &title, accent);
        let big = node(commands, sec, gap(row(), 8.0));
        for (cap, val, colr) in [
            ("SPEED rpm", UiVal::TgRpm(u), ink()),
            ("LOAD MW", UiVal::TgMw(u), ink()),
            ("FREQ Hz", UiVal::TgFreq(u), ink()),
        ] {
            let cell = node(commands, big, gap(col(), 0.0));
            commands.entity(cell).insert(Node { flex_grow: 1.0, flex_basis: Val::Px(0.0), display: Display::Flex, flex_direction: FlexDirection::Column, ..default() });
            caption(commands, cell, a, cap);
            dyn_label(commands, cell, a, "—", 21.0, Face::MonoBold, colr, val);
        }
        hline(commands, sec);
        let brk_closed = (game.reactor.tele().tg_state & (if unit == 0 { tg::BRK1 } else { tg::BRK2 })) != 0;
        let r1 = node(commands, sec, gap(row(), 6.0));
        button(
            commands,
            r1,
            a,
            Btn::toggle(
                format!("TSV {} OPEN", unit + 1),
                ToggleTsv(unit),
                c.tsv_open[unit],
                teal(),
            )
            .w(Val::Percent(50.0))
            .h(31.0, 11.5),
        );
        button(
            commands,
            r1,
            a,
            Btn::toggle(
                format!("BREAKER {}", unit + 1),
                ToggleBreaker(unit),
                brk_closed,
                green(),
            )
            .w(Val::Percent(50.0))
            .h(31.0, 11.5),
        );
        let r2 = node(commands, sec, gap(row(), 6.0));
        caption(commands, r2, a, &format!("GVP {}", unit + 1));
        hgap(commands, r2);
        dyn_label(commands, r2, a, "—", 13.5, Face::MonoBold, ink(), UiVal::TgGvp(u));
        button(commands, r2, a, small_step("−", GvpStep(unit, -0.02)));
        button(commands, r2, a, small_step("+", GvpStep(unit, 0.02)));
        meter(commands, sec, UiBar::Gvp(u), Val::Percent(100.0), accent);
        let r3 = node(commands, sec, gap(row(), 7.0));
        dot(commands, r3, UiDot::Sync(unit));
        caption(commands, r3, a, "SYNCHRONISER");
        dyn_label(commands, r3, a, "—", 12.0, Face::MonoBold, ink(), UiVal::TgSyncState(u));
        hgap(commands, r3);
        dyn_label(commands, r3, a, "—", 11.5, Face::MonoBold, dim(), UiVal::TgBrkState(u));
        let note = label(
            commands,
            sec,
            a,
            "Open the stop valve, raise the governor valve to 3,000 rpm, trim within ±12 rpm, then close the breaker. Load follows GVP.",
            10.5,
            Face::Mono,
            faint(),
        );
        commands.entity(note).insert(Node {
            margin: UiRect::top(Val::Auto),
            max_width: Val::Px(450.0),
            ..default()
        });
    }

    // Column C: grid and synchroniser.
    let cc = section(commands, body, a, "GRID & SYNCHRONISER", amber());
    commands.entity(cc).insert(Node {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(7.0),
        padding: UiRect::axes(Val::Px(11.0), Val::Px(9.0)),
        width: Val::Px(330.0),
        flex_grow: 0.0,
        flex_shrink: 0.0,
        overflow: Overflow::clip(),
        ..default()
    });
    let big = node(commands, cc, gap(row(), 8.0));
    for (cap, val, colr) in [
        ("GRID LOAD MW", UiVal::GridMw, ink()),
        ("VACUUM %", UiVal::GridVac, ink()),
    ] {
        let cell = node(commands, big, gap(col(), 0.0));
        commands.entity(cell).insert(Node { flex_grow: 1.0, flex_basis: Val::Px(0.0), display: Display::Flex, flex_direction: FlexDirection::Column, ..default() });
        caption(commands, cell, a, cap);
        dyn_label(commands, cell, a, "—", 19.0, Face::MonoBold, colr, val);
    }
    button(
        commands,
        cc,
        a,
        Btn::new("TURBINE RESET", TurbineReset)
            .w(Val::Percent(100.0))
            .h(34.0, 13.0)
            .face(Face::CondSemi),
    );
    for unit in 0..2u8 {
        let r = node(commands, cc, gap(row(), 7.0));
        dot(commands, r, UiDot::Sync(unit as usize));
        label(commands, r, a, &format!("TG-{} SYNC LAMP", unit + 1), 11.5, Face::MonoBold, dim());
        hgap(commands, r);
        dyn_label(commands, r, a, "—", 11.5, Face::MonoBold, ink(), UiVal::TgSyncState(unit));
    }
    hline(commands, cc);
    caption(commands, cc, a, "SYNCHRONISING SEQUENCE");
    let steps = [
        "1  Open TSV 1 (steam admitted)",
        "2  Raise GVP 1: TG-1 rolls up",
        "3  Trim to 3,000 rpm (50 Hz)",
        "4  Close BREAKER 1 in band",
        "5  Raise GVP 1 to load the grid",
        "6  Repeat on TG-2 for 2 × 500 MW",
    ];
    for s in steps {
        label(commands, cc, a, s, 11.5, Face::Mono, Color::srgb(0.74, 0.73, 0.67));
    }
    let hint = dyn_label(commands, cc, a, "—", 10.5, Face::Mono, dim(), UiVal::GridHint);
    commands.entity(hint).insert(Node {
        margin: UiRect::top(Val::Auto),
        max_width: Val::Px(305.0),
        ..default()
    });
}

// ===========================================================================
// Live values, bars and lamps
// ===========================================================================

fn update_values(game: Res<Game>, mut q: Query<(&UiVal, &mut Text, &mut TextColor)>) {
    if q.is_empty() {
        return;
    }
    let t = game.reactor.tele();
    for (kind, mut text, mut color) in &mut q {
        let (s, col) = fmt_value(*kind, &game, &t);
        if text.0 != s {
            text.0 = s;
        }
        if let Some(c) = col {
            if color.0 != c {
                color.0 = c;
            }
        }
    }
}

fn signed0(v: f32) -> String {
    if v.abs() < 0.5 {
        "0".to_string()
    } else {
        format!("{:+.0}", v)
    }
}

fn fmt_value(v: UiVal, game: &Game, t: &Telemetry) -> (String, Option<Color>) {
    let c = &game.controls;
    match v {
        UiVal::HudThermal => (format!("{:.0}", t.p_thermal_mw), None),
        UiVal::HudElec => (format!("{:.0}", t.p_electric_mw), None),
        UiVal::HudDrumP => (format!("{:.2}", t.drum_press_mpa), None),
        UiVal::HudDrumL => (format!("{:.2}", t.drum_level_m), None),
        UiVal::HudFlow => (format!("{:.0}", t.core_flow_kgs), None),
        UiVal::HudOrm => {
            let low = t.orm_rods < 15.0;
            (format!("{:.1}", t.orm_rods), Some(if low { red() } else { amber() }))
        }
        UiVal::HudAlarm => match alarm_summary(t) {
            Some(name) => (
                format!("{} · {} ACTIVE", name.to_uppercase(), t.alarms.count_ones()),
                Some(if game.flash_mask != 0 && game.flash_mask & 0x7fff != 0 { red() } else { amber() }),
            ),
            None => ("NONE · ALL QUIET".to_string(), Some(dim())),
        },
        UiVal::RodPct(g) => {
            let x = match g {
                0 => t.rod_rr,
                1 => t.rod_ar,
                _ => t.rod_usp,
            };
            (format!("{:.0}%", x.clamp(0.0, 1.0) * 100.0), None)
        }
        UiVal::ArSet => (format!("{:.1}%", c.ar_setpoint_rel * 100.0), None),
        UiVal::ArHint => {
            let s = if c.ar_auto {
                if t.n_rel < 0.005 {
                    "ON · waiting for 0.5% power. Withdraw RR to start the chain reaction."
                } else {
                    "ON · AR-2 is trimming the AR bank toward the setpoint."
                }
            } else {
                "OFF · AR bank holds position. Set 0.5-1.0% and switch on before withdrawing RR."
            };
            (s.to_string(), None)
        }
        UiVal::SiurThermal => (format!("{:.0}", t.p_thermal_mw), None),
        UiVal::SiurElec => (format!("{:.0}", t.p_electric_mw), None),
        UiVal::SiurPeriod => {
            let p = t.period_s;
            if p.abs() > 500.0 {
                ("LONG".to_string(), Some(dim()))
            } else {
                (format!("{:+.1}", p), Some(if p > 0.0 && p < 20.0 { amber() } else { ink() }))
            }
        }
        UiVal::SiurOrm => {
            let low = t.orm_rods < 15.0;
            (format!("{:.1}", t.orm_rods), Some(if low { red() } else { amber() }))
        }
        UiVal::SiurReactivity => {
            let r = t.reactivity_pcm;
            (signed0(r), Some(if r > 25.0 { amber() } else { ink() }))
        }
        UiVal::SiurVoid => (format!("{:.1}", t.void_frac * 100.0), None),
        UiVal::SiurFuel => {
            let hot = t.fuel_temp_c > 750.0;
            (format!("{:.0}", t.fuel_temp_c), Some(if hot { red() } else { amber() }))
        }
        UiVal::SiurGraph => (format!("{:.0}", t.graphite_temp_c), None),
        UiVal::SiurRhoRod => (signed0(t.rho_rod_pcm), None),
        UiVal::SiurRhoVoid => (signed0(t.rho_void_pcm), None),
        UiVal::SiurRhoDoppler => (signed0(t.rho_doppler_pcm), None),
        UiVal::SiurRhoXenon => (signed0(t.rho_xenon_pcm), None),
        UiVal::SiurRhoOther => (signed0(t.rho_coolant_pcm + t.rho_graphite_pcm), None),
        UiVal::AzState => {
            if (t.flags & flags::AZ_ACTIVE) != 0 {
                ("AZ-5 ACTIVE · RODS DRIVING IN".to_string(), Some(red()))
            } else if c.interlocks_bypass {
                ("ARMED · INTERLOCKS BYPASSED".to_string(), Some(amber()))
            } else {
                ("PROTECTION ARMED".to_string(), Some(green()))
            }
        }
        UiVal::AzCauses => {
            let p = &game.reactor.p;
            let mut causes: Vec<&str> = Vec::new();
            if (t.drum_level_m as f64) < p.trip_level_low {
                causes.push("drum level low");
            }
            if (t.n_rel as f64) > p.trip_flow_power
                && (t.core_flow_kgs as f64) < p.m_flow_nom * p.trip_flow_frac
            {
                causes.push("core flow low at power");
            }
            if (t.n_rel as f64) > p.trip_both_tg_power
                && (t.tg_state & tg::TRIP1) != 0
                && (t.tg_state & tg::TRIP2) != 0
            {
                causes.push("both turbogenerators tripped");
            }
            if causes.is_empty() {
                if (t.flags & flags::AZ_ACTIVE) != 0 {
                    ("Cause cleared · press RESET AZ-5 to release the latch".to_string(), Some(green()))
                } else if c.interlocks_bypass {
                    ("None present · interlocks bypassed by operator".to_string(), Some(amber()))
                } else {
                    ("None present · automatic AZ-5 armed".to_string(), None)
                }
            } else {
                let s = format!("Tripped on: {}", causes.join(", "));
                (s, Some(red()))
            }
        }
        UiVal::CoFlow => (format!("{:.0}", t.core_flow_kgs), None),
        UiVal::CoMcpAvg => (format!("{:.0}", t.mcp_speed_avg * 100.0), None),
        UiVal::CoMcpCount => (format!("{} / 8", t.mcp_mask.count_ones()), None),
        UiVal::CoDrumP => {
            let hi = t.drum_press_mpa > 6.6;
            (format!("{:.2}", t.drum_press_mpa), Some(if hi { red() } else { ink() }))
        }
        UiVal::CoDrumL => {
            let low = t.drum_level_m < 0.45;
            (format!("{:.2}", t.drum_level_m), Some(if low { red() } else { ink() }))
        }
        UiVal::CoSteam => (format!("{:.0}", t.steam_prod_kgs), None),
        UiVal::CoFeed => (format!("{:.0}", t.feedwater_kgs), None),
        UiVal::CoBypass => (format!("{:.0}", t.bypass_kgs), None),
        UiVal::CoRelief => (format!("{:.0}", t.relief_kgs), None),
        UiVal::CoDeaer => (format!("{:.0}", t.deaerator_level_pct), None),
        UiVal::CoVac => (format!("{:.0}", t.vacuum_pct), None),
        UiVal::CoFeedValve => {
            if c.feed_valve_auto {
                (format!("AUTO · {:.0}%", (t.feedwater_kgs / 16.0).clamp(0.0, 100.0)), Some(teal()))
            } else {
                (format!("{:.0}%", c.feed_valve * 100.0), None)
            }
        }
        UiVal::CoBrukSp => (format!("{:.2}", c.bruk_setpoint_mpa), None),
        UiVal::CoBrukValve => {
            if c.bruk_auto {
                (format!("AUTO · {:.0}%", (t.bypass_kgs / 12.0).clamp(0.0, 100.0)), Some(amber()))
            } else {
                (format!("{:.0}%", c.bruk_valve * 100.0), None)
            }
        }
        UiVal::CoBrukHint => {
            let s = if c.bruk_auto {
                format!(
                    "AUTO holds drum pressure near {:.2} MPa by dumping surplus steam to the condenser. Setpoint range 0.08-7.2 MPa.",
                    c.bruk_setpoint_mpa
                )
            } else if c.bruk_valve > 0.02 {
                format!(
                    "MANUAL bypass at {:.0}%. Switch AUTO on to hold pressure at a setpoint.",
                    c.bruk_valve * 100.0
                )
            } else {
                "Bypass shut. Without turbine or bypass flow, drum pressure climbs and the relief valves lift.".to_string()
            };
            (s, None)
        }
        UiVal::TgRpm(u) => {
            let rpm = if u == 0 { t.rpm_tg1 } else { t.rpm_tg2 };
            (format!("{:.0}", rpm), None)
        }
        UiVal::TgMw(u) => {
            let mw = if u == 0 { t.mwe_tg1 } else { t.mwe_tg2 };
            (format!("{:.0}", mw), None)
        }
        UiVal::TgFreq(u) => {
            let rpm = if u == 0 { t.rpm_tg1 } else { t.rpm_tg2 };
            (format!("{:.2}", rpm / 3000.0 * 50.0), None)
        }
        UiVal::TgGvp(u) => (format!("{:.0}%", c.gvp[(u as usize).min(1)] * 100.0), None),
        UiVal::TgBrkState(u) => {
            let (brk, trip) = if u == 0 {
                ((t.tg_state & tg::BRK1) != 0, (t.tg_state & tg::TRIP1) != 0)
            } else {
                ((t.tg_state & tg::BRK2) != 0, (t.tg_state & tg::TRIP2) != 0)
            };
            if brk {
                ("ON GRID".to_string(), Some(green()))
            } else if trip {
                ("TRIPPED".to_string(), Some(red()))
            } else {
                ("OPEN".to_string(), Some(dim()))
            }
        }
        UiVal::TgSyncState(u) => {
            let (rpm, brk, tsv) = if u == 0 {
                (
                    t.rpm_tg1,
                    (t.tg_state & tg::BRK1) != 0,
                    (t.tg_state & tg::TSV1) != 0,
                )
            } else {
                (
                    t.rpm_tg2,
                    (t.tg_state & tg::BRK2) != 0,
                    (t.tg_state & tg::TSV2) != 0,
                )
            };
            if brk {
                ("ON GRID".to_string(), Some(teal()))
            } else if (rpm - 3000.0).abs() <= 12.0 {
                ("IN BAND · CLOSE BREAKER".to_string(), Some(green()))
            } else if !tsv && rpm < 30.0 {
                ("STOPPED".to_string(), Some(dim()))
            } else {
                ("OFF BAND · TRIM GVP".to_string(), Some(amber()))
            }
        }
        UiVal::GridMw => (format!("{:.0}", t.mwe_tg1 + t.mwe_tg2), None),
        UiVal::GridVac => (format!("{:.0}", t.vacuum_pct), None),
        UiVal::GridHint => {
            let s = if (t.tg_state & (tg::BRK1 | tg::BRK2)) != 0 {
                "A unit is on the grid. Add load with GVP; watch speed, vacuum and drum pressure."
            } else if c.tsv_open[0] || c.tsv_open[1] {
                "A stop valve is open. Raise GVP in small steps; the synchroniser takes ±12 rpm around 3,000."
            } else {
                "Open TSV 1 to admit steam. Without turbine or bypass flow, drum pressure climbs."
            };
            (s.to_string(), None)
        }
        UiVal::SetMaster => (format!("{:.0}%", game.settings.master * 100.0), None),
        UiVal::SetSens => (format!("{:.2}×", game.settings.sensitivity), None),
        UiVal::SetFov => (format!("{:.0}°", game.settings.fov), None),
        UiVal::SetQuality => (game.settings.quality_name().to_string(), None),
        UiVal::SetExposure => {
            let e = game.settings.exposure;
            let s = if e > 0.01 {
                format!("+{:.2} EV", e)
            } else {
                format!("{:.2} EV", e)
            };
            (s, None)
        }
        UiVal::SetBloom => (format!("{:.0}%", game.settings.bloom * 100.0), None),
    }
}

fn update_bars_and_dots(
    game: Res<Game>,
    mut bars: Query<(&UiBar, &mut Node)>,
    mut dots: Query<(&UiDot, &mut BackgroundColor, &mut BorderColor)>,
) {
    if bars.is_empty() && dots.is_empty() {
        return;
    }
    let t = game.reactor.tele();
    let c = &game.controls;
    for (bar, mut node) in &mut bars {
        let pct: f32 = match *bar {
            UiBar::Rod(g) => {
                let x = match g {
                    0 => t.rod_rr,
                    1 => t.rod_ar,
                    2 => t.rod_az,
                    _ => t.rod_usp,
                };
                x * 100.0
            }
            UiBar::ArSet => (c.ar_setpoint_rel as f32) * 100.0,
            UiBar::DrumLevel => (t.drum_level_m / 2.0) * 100.0,
            UiBar::Deaer => t.deaerator_level_pct,
            UiBar::FeedValve => {
                if c.feed_valve_auto {
                    (t.feedwater_kgs / 16.0).clamp(0.0, 100.0)
                } else {
                    (c.feed_valve as f32) * 100.0
                }
            }
            UiBar::BrukValve => {
                if c.bruk_auto {
                    (t.bypass_kgs / 12.0).clamp(0.0, 100.0)
                } else {
                    (c.bruk_valve as f32) * 100.0
                }
            }
            UiBar::Gvp(u) => (c.gvp[(u as usize).min(1)] as f32) * 100.0,
            UiBar::Void => t.void_frac * 100.0,
            UiBar::Master => game.settings.master * 100.0,
            UiBar::Sens => (game.settings.sensitivity - 0.3) / 2.2 * 100.0,
            UiBar::Fov => (game.settings.fov - 55.0) / 30.0 * 100.0,
            UiBar::Quality => game.settings.quality as f32 / 3.0 * 100.0,
            UiBar::Exposure => (game.settings.exposure + 2.0) / 4.0 * 100.0,
            UiBar::Bloom => game.settings.bloom / 2.0 * 100.0,
        };
        let w = Val::Percent(pct.clamp(0.0, 100.0));
        if node.width != w {
            node.width = w;
        }
    }
    for (dot, mut bg, mut border) in &mut dots {
        let UiDot::Sync(u) = *dot;
        let (rpm, brk) = if u == 0 {
            (t.rpm_tg1, (t.tg_state & tg::BRK1) != 0)
        } else {
            (t.rpm_tg2, (t.tg_state & tg::BRK2) != 0)
        };
        let (fill, edge) = if brk {
            (Color::srgb(0.30, 0.78, 0.82), Color::srgb(0.7, 0.95, 1.0))
        } else if (rpm - 3000.0).abs() <= 12.0 {
            (Color::srgb(0.36, 0.86, 0.46), Color::srgb(0.72, 1.0, 0.78))
        } else {
            (Color::srgba(0.55, 0.42, 0.18, 0.75), Color::srgba(0.96, 0.72, 0.30, 0.5))
        };
        if bg.0 != fill {
            bg.0 = fill;
        }
        if border.0 != edge {
            border.0 = edge;
        }
    }
}

// Silence unused helper warnings for palette pieces kept for tuning.
#[allow(dead_code)]
fn _ui_palette_keepalive() -> (Color, Color, Color, FontKind, Align, Rgba, RBMKParams) {
    (bg_solid(0.5), panel_bg(), sub_bg(), FontKind::Mono, Align::Left, gfx::CREAM, RBMKParams::standard())
}

