//! Core game state: scenario management, operator actions, tutorial, and the
//! first-person interaction model.

use bevy::prelude::*;

use crate::sim::params::RBMKParams;
use crate::sim::reactor::Reactor;
use crate::sim::state::{alm, flags, tg, ControlInputs, RodCommand, Telemetry};

// ===========================================================================
// Small enums shared across modules
// ===========================================================================

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Station {
    Siur,
    Coolant,
    Siut,
}

impl Station {
    pub const ALL: [Station; 3] = [Station::Siur, Station::Coolant, Station::Siut];

    pub fn title(self) -> &'static str {
        match self {
            Station::Siur => "SIUR — REACTOR & RODS",
            Station::Coolant => "COOLANT — PUMPS & FEEDWATER",
            Station::Siut => "SIUT — TURBINE & GRID",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Station::Siur => "SIUR",
            Station::Coolant => "COOLANT",
            Station::Siut => "SIUT",
        }
    }

    pub fn tagline(self) -> &'static str {
        match self {
            Station::Siur => "Reactor control · rods · emergency protection",
            Station::Coolant => "Primary circuit · feedwater · steam pressure",
            Station::Siut => "Turbogenerators · excitation · grid synchronisation",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScenarioId {
    ColdShutdown,
    HotStandby,
    Nominal100,
    LoadFollow50,
    McpTrip,
    TurbineTrip,
    LossOfFeedwater,
    XenonTransient,
}

impl ScenarioId {
    pub const ALL: [ScenarioId; 8] = [
        ScenarioId::ColdShutdown,
        ScenarioId::HotStandby,
        ScenarioId::Nominal100,
        ScenarioId::LoadFollow50,
        ScenarioId::McpTrip,
        ScenarioId::TurbineTrip,
        ScenarioId::LossOfFeedwater,
        ScenarioId::XenonTransient,
    ];

    pub fn title(self) -> &'static str {
        match self {
            ScenarioId::ColdShutdown => "COLD SHUTDOWN",
            ScenarioId::HotStandby => "HOT STANDBY",
            ScenarioId::Nominal100 => "NOMINAL 100%",
            ScenarioId::LoadFollow50 => "LOAD FOLLOW 50%",
            ScenarioId::McpTrip => "MCP TRIP",
            ScenarioId::TurbineTrip => "TURBINE TRIP",
            ScenarioId::LossOfFeedwater => "LOSS OF FEEDWATER",
            ScenarioId::XenonTransient => "XENON TRANSIENT",
        }
    }

    pub fn tag(self) -> &'static str {
        match self {
            ScenarioId::ColdShutdown => "COLD START",
            ScenarioId::HotStandby => "STANDBY",
            ScenarioId::Nominal100 => "POWER",
            ScenarioId::LoadFollow50 => "POWER",
            ScenarioId::McpTrip => "TRANSIENT",
            ScenarioId::TurbineTrip => "TRANSIENT",
            ScenarioId::LossOfFeedwater => "TRANSIENT",
            ScenarioId::XenonTransient => "LEGACY 1986",
        }
    }

    pub fn desc(self) -> &'static str {
        match self {
            ScenarioId::ColdShutdown => "Refuelling-floor cold shutdown. 22 °C, atmospheric drums, every rod seated. The room is yours.",
            ScenarioId::HotStandby => "Saturated coolant, four MCPs running, vacuum established. All rods inserted; steam is on bypass.",
            ScenarioId::Nominal100 => "Steady full power. 3,200 MW thermal, roughly 1,000 MWe on the grid, xenon at equilibrium.",
            ScenarioId::LoadFollow50 => "Half power with both turbogenerators online and the AR-2 regulator trimming the bank.",
            ScenarioId::McpTrip => "Full power with MCP 1 tripped. Flow falls, voids grow, and the positive void coefficient pushes power up.",
            ScenarioId::TurbineTrip => "Both turbogenerators trip at full load. Automatic protection takes the reactor down. Recover the unit.",
            ScenarioId::LossOfFeedwater => "Feedwater is lost at full power. Watch drum level while the reactor and bypass fight over pressure.",
            ScenarioId::XenonTransient => "Half power on the 1986 parameter set: lower β_eff, stronger void coefficient. Handle with respect.",
        }
    }

    /// Build the reactor and a matching control frame for this scenario.
    pub fn build(self) -> (Reactor, ControlInputs) {
        let p = RBMKParams::standard();
        match self {
            ScenarioId::ColdShutdown => {
                let reactor = Reactor::new_cold_shutdown(p);
                (reactor, ControlInputs::default())
            }
            ScenarioId::HotStandby => {
                let reactor = Reactor::new_hot_standby(p);
                let mut c = reactor.suggested_controls();
                c.feed_pump_run = [false; 4];
                c.feed_valve_auto = false;
                c.tsv_open = [false, false];
                c.breaker_close = [false, false];
                c.gvp = [0.0, 0.0];
                c.ar_auto = false;
                c.ar_setpoint_rel = 0.0;
                c.bruk_auto = true;
                (reactor, c)
            }
            ScenarioId::Nominal100 => {
                let reactor = Reactor::new_steady_power(p, 1.0);
                let c = reactor.suggested_controls();
                (reactor, c)
            }
            ScenarioId::LoadFollow50 => {
                let reactor = Reactor::new_steady_power(p, 0.5);
                let c = reactor.suggested_controls();
                (reactor, c)
            }
            ScenarioId::McpTrip => {
                let reactor = Reactor::new_steady_power(p, 1.0);
                let mut c = reactor.suggested_controls();
                c.mcp_run[0] = false;
                let mut reactor = reactor;
                reactor.s.mcp_n[0] = 0.0;
                (reactor, c)
            }
            ScenarioId::TurbineTrip => {
                let mut reactor = Reactor::new_steady_power(p.clone(), 1.0);
                let mut c = reactor.suggested_controls();
                c.tsv_open = [false, false];
                c.gvp = [0.0, 0.0];
                c.breaker_close = [false, false];
                c.breaker_open = [false, false];
                reactor.s.tsv_open = [false, false];
                reactor.s.breaker = [false, false];
                reactor.s.trip = [true, true];
                reactor.s.omega = [p.tg_omega0 * 0.98, p.tg_omega0 * 0.98];
                (reactor, c)
            }
            ScenarioId::LossOfFeedwater => {
                let mut reactor = Reactor::new_steady_power(p.clone(), 1.0);
                let mut c = reactor.suggested_controls();
                c.feed_pump_run = [false; 4];
                c.feed_valve_auto = false;
                c.feed_valve = 0.0;
                reactor.s.feed_n = [0.0; 4];
                (reactor, c)
            }
            ScenarioId::XenonTransient => {
                let reactor = Reactor::new_steady_power(RBMKParams::legacy_1986(), 0.5);
                let c = reactor.suggested_controls();
                (reactor, c)
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MenuPage {
    Home,
    Scenarios,
    Settings,
    Controls,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PausePage {
    Home,
    Scenarios,
    Settings,
    Controls,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AppMode {
    Menu(MenuPage),
    Playing,
    Station(Station),
    Paused(PausePage),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SettingKind {
    Master,
    Sensitivity,
    Fov,
    Quality,
    Exposure,
    Bloom,
}

#[derive(Component, Clone, Copy, Debug)]
pub enum Action {
    // Navigation
    EnterShift,
    OpenMenuPage(MenuPage),
    MenuBack,
    Quit,
    Resume,
    GoPausedPage(PausePage),
    CloseStation,
    OpenStation(Station),
    LoadScenario(ScenarioId),
    RestartTutorial,
    GoMainMenu,
    OpenControlsCard,
    Pause,
    // Clock / HUD
    SetClock(u32), // 1, 2, 5, 10, or 0 = hold
    ToggleHold,
    Ack,
    ToggleHud,
    ToggleInterlocks,
    // Tutorial
    SkipTutorial,
    CloseTutorial,
    // SIUR
    Az5,
    AzReset,
    RodCmd(usize, RodCommand),
    ToggleArAuto,
    ArSetpointStep(f32),
    ArSetpointSet(f32),
    // COOLANT
    ToggleMcp(usize),
    ToggleFw(usize),
    ToggleCondensate,
    ToggleCirculating,
    ToggleFeedAuto,
    FeedValveStep(f32),
    ToggleBrukAuto,
    BrukValveStep(f32),
    BrukSetpointStep(f32),
    // SIUT
    ToggleTsv(usize),
    TurbineReset,
    ToggleBreaker(usize),
    GvpStep(usize, f32),
    GvpSet(usize, f32),
    // Settings
    SettingStep(SettingKind, f32),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SoundCue {
    Click,
    Relay,
    HeavySwitch,
    Valve,
    Scram,
    Door,
    Success,
    Ack,
    SyncFail,
    Paper,
    Footstep,
    Steam,
    Beep,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Info,
    Success,
    Warn,
    Danger,
}

#[derive(Clone)]
pub struct Toast {
    pub text: String,
    pub tone: Tone,
    pub remaining: f32,
    pub total: f32,
}

#[derive(Clone)]
pub struct Settings {
    pub master: f32,
    pub sensitivity: f32,
    pub fov: f32,
    /// Graphics preset: 0 LOW, 1 MEDIUM, 2 HIGH, 3 ULTRA.
    pub quality: u8,
    /// Exposure offset in stops. Positive is brighter.
    pub exposure: f32,
    /// Bloom multiplier. 0 turns bloom off.
    pub bloom: f32,
}

pub const QUALITY_NAMES: [&str; 4] = ["LOW", "MEDIUM", "HIGH", "ULTRA"];

impl Settings {
    pub fn quality_name(&self) -> &'static str {
        QUALITY_NAMES[(self.quality as usize).min(QUALITY_NAMES.len() - 1)]
    }

    /// Path of the small text file that keeps settings between runs.
    fn path() -> Option<std::path::PathBuf> {
        let base = if cfg!(target_os = "windows") {
            std::env::var_os("APPDATA").map(std::path::PathBuf::from)
        } else if cfg!(target_os = "macos") {
            std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join("Library/Application Support"))
        } else {
            std::env::var_os("XDG_CONFIG_HOME")
                .map(std::path::PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))
        };
        base.map(|b| b.join("nucleon").join("settings.txt"))
    }

    /// Load saved settings. Missing or bad values fall back to the defaults.
    pub fn load() -> Self {
        let mut s = Self::default();
        let Some(path) = Self::path() else {
            return s;
        };
        let Ok(text) = std::fs::read_to_string(path) else {
            return s;
        };
        for line in text.lines() {
            let Some((key, val)) = line.split_once('=') else {
                continue;
            };
            let val = val.trim();
            match key.trim() {
                "master" => {
                    if let Ok(v) = val.parse::<f32>() {
                        s.master = v.clamp(0.0, 1.0);
                    }
                }
                "sensitivity" => {
                    if let Ok(v) = val.parse::<f32>() {
                        s.sensitivity = v.clamp(0.3, 2.5);
                    }
                }
                "fov" => {
                    if let Ok(v) = val.parse::<f32>() {
                        s.fov = v.clamp(55.0, 85.0);
                    }
                }
                "quality" => {
                    if let Ok(v) = val.parse::<i32>() {
                        s.quality = v.clamp(0, 3) as u8;
                    }
                }
                "exposure" => {
                    if let Ok(v) = val.parse::<f32>() {
                        s.exposure = v.clamp(-2.0, 2.0);
                    }
                }
                "bloom" => {
                    if let Ok(v) = val.parse::<f32>() {
                        s.bloom = v.clamp(0.0, 2.0);
                    }
                }
                _ => {}
            }
        }
        s
    }

    /// Write settings to disk. Errors are ignored: the game still runs with
    /// the values held in memory.
    pub fn save(&self) {
        let Some(path) = Self::path() else {
            return;
        };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let text = format!(
            "master={:.3}\nsensitivity={:.3}\nfov={:.2}\nquality={}\nexposure={:.3}\nbloom={:.3}\n",
            self.master, self.sensitivity, self.fov, self.quality, self.exposure, self.bloom
        );
        let _ = std::fs::write(path, text);
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            master: 0.80,
            sensitivity: 1.0,
            fov: 68.0,
            quality: 1,
            exposure: 0.0,
            bloom: 1.0,
        }
    }
}

// ===========================================================================
// Tutorial
// ===========================================================================

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TutorialCheck {
    Speed,
    Ack,
    Az5,
    AzResetAr,
    Mcp,
    Feedwater,
    BrukAuto,
    Aux,
    Tsv,
    Gvp,
}

pub struct TutorialDef {
    pub instruction: &'static str,
    pub hint: &'static str,
    pub target: &'static str,
    pub check: TutorialCheck,
}

pub const TUTORIAL_STEPS: [TutorialDef; 10] = [
    TutorialDef {
        instruction: "Set the plant clock to 2×, 5× or 10×.",
        hint: "Press 2, 3 or 4. A faster clock speeds up heat-up and rod travel. Space holds or resumes the clock.",
        target: "PLANT CLOCK",
        check: TutorialCheck::Speed,
    },
    TutorialDef {
        instruction: "Acknowledge the annunciators.",
        hint: "Press X (or click ACK) to steady the flashing tiles and silence the alarm.",
        target: "ACK / SILENCE",
        check: TutorialCheck::Ack,
    },
    TutorialDef {
        instruction: "Open SIUR and press the AZ-5 SCRAM button.",
        hint: "Press F1 to open SIUR, or walk to the left desk pad and press E. AZ-5 drives every rod into the core.",
        target: "SIUR · AZ-5",
        check: TutorialCheck::Az5,
    },
    TutorialDef {
        instruction: "Reset AZ-5, then switch AR AUTO on.",
        hint: "Reset clears the trip latch. AR AUTO hands power control to the AR-2 regulator once the reactor is above 0.5% power.",
        target: "SIUR · RESET + AR AUTO",
        check: TutorialCheck::AzResetAr,
    },
    TutorialDef {
        instruction: "On COOLANT, start MCP 1, 2, 3 and 4.",
        hint: "Press F2 to open COOLANT. Four running main circulation pumps establish core flow.",
        target: "COOLANT · MCP 1–4",
        check: TutorialCheck::Mcp,
    },
    TutorialDef {
        instruction: "Start feedwater pumps FW 1 and FW 2.",
        hint: "Feedwater must replace the steam that leaves the separator drums.",
        target: "COOLANT · FW 1–2",
        check: TutorialCheck::Feedwater,
    },
    TutorialDef {
        instruction: "Switch BRU-K AUTO on.",
        hint: "The bypass regulator dumps surplus steam to the condenser and holds drum pressure.",
        target: "COOLANT · BRU-K AUTO",
        check: TutorialCheck::BrukAuto,
    },
    TutorialDef {
        instruction: "Start Condensate and Circulating Water.",
        hint: "These pumps establish condenser vacuum, so the turbine can roll cleanly.",
        target: "COOLANT · AUXILIARY",
        check: TutorialCheck::Aux,
    },
    TutorialDef {
        instruction: "On SIUT, open TSV 1 and TSV 2.",
        hint: "Press F3 to open SIUT. The stop valves admit steam to both turbogenerators.",
        target: "SIUT · TSV 1–2",
        check: TutorialCheck::Tsv,
    },
    TutorialDef {
        instruction: "Raise a governor valve above 10%.",
        hint: "Set GVP 1 above 10% with the + button: each press adds 2%, so six presses from zero. From here you can run the full cold-start procedure on the operator's card.",
        target: "SIUT · GVP 1–2",
        check: TutorialCheck::Gvp,
    },
];

#[derive(Clone, Debug)]
pub struct TutorialRun {
    pub active: bool,
    pub finished: bool,
    pub step: usize,
    pub done: bool,
    pub advance_timer: f32,
    pub speed_base_tick: u64,
    pub ack_base_tick: u64,
}

impl TutorialRun {
    pub fn on(game: &Game) -> Self {
        Self {
            active: true,
            finished: false,
            step: 0,
            done: false,
            advance_timer: 0.0,
            speed_base_tick: game.speed_tick,
            ack_base_tick: game.ack_tick,
        }
    }

    pub fn off() -> Self {
        Self {
            active: false,
            finished: false,
            step: 0,
            done: false,
            advance_timer: 0.0,
            speed_base_tick: 0,
            ack_base_tick: 0,
        }
    }
}

// ===========================================================================
// Player + interaction
// ===========================================================================

#[derive(Clone)]
pub struct Player {
    pub pos: Vec3, // feet position on the floor
    pub yaw: f32,
    pub pitch: f32,
    pub vel: Vec2,
    pub bob: f32,
    pub step_accum: f32,
}

impl Default for Player {
    fn default() -> Self {
        Self {
            pos: Vec3::new(0.0, 0.0, 2.60),
            yaw: 0.0,
            pitch: -0.035,
            vel: Vec2::ZERO,
            bob: 0.0,
            step_accum: 0.0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FocusKind {
    Station(Station),
    Az5,
    DoorLeft,
    DoorRight,
    Window,
    Clipboard,
    NoticeBoard,
}

#[derive(Clone, Debug)]
pub struct Focus {
    pub kind: FocusKind,
    pub prompt: &'static str,
}

// ===========================================================================
// Game resource
// ===========================================================================

#[derive(Resource)]
pub struct Game {
    pub reactor: Reactor,
    pub controls: ControlInputs,
    pub scenario: ScenarioId,
    pub time_scale: f64,
    pub last_scale: f64,
    pub mode: AppMode,
    pub player: Player,
    pub station: Station,
    pub focus: Option<Focus>,
    pub tutorial: TutorialRun,
    pub ack_tick: u64,
    pub speed_tick: u64,
    pub settings: Settings,
    pub ui_revision: u64,
    pub hud_visible: bool,
    pub sync_phase_deg: f32,
    pub prev_breaker: [bool; 2],
    pub prev_az: bool,
    pub flash_mask: u32,
    pub prev_tiles_active: u32,
    pub ui_time: f32,
    pub menu_time: f32,
    pub mode_time: f32,
    pub sim_acc: f64,
    pub toast: Option<Toast>,
    pub audio_events: Vec<SoundCue>,
    pub shake: f32,
    pub cam_fov: f32,
    pub audio_disabled: bool,
    pub auto_shot: bool,
    pub trace: bool,
    pub free_cursor: bool,
    pub quit_requested: bool,
}

impl Game {
    pub fn new() -> Self {
        let (reactor, controls) = ScenarioId::Nominal100.build();
        let mut g = Self {
            reactor,
            controls,
            scenario: ScenarioId::Nominal100,
            time_scale: 1.0,
            last_scale: 1.0,
            mode: AppMode::Menu(MenuPage::Home),
            player: Player::default(),
            station: Station::Siur,
            focus: None,
            tutorial: TutorialRun::off(),
            ack_tick: 0,
            speed_tick: 0,
            settings: Settings::load(),
            ui_revision: 0,
            hud_visible: true,
            sync_phase_deg: 0.0,
            prev_breaker: [false, false],
            prev_az: false,
            flash_mask: 0,
            prev_tiles_active: 0,
            ui_time: 0.0,
            menu_time: 0.0,
            mode_time: 0.0,
            sim_acc: 0.0,
            toast: None,
            audio_events: Vec::new(),
            shake: 0.0,
            cam_fov: 60.0f32.to_radians(),
            audio_disabled: false,
            auto_shot: false,
            trace: false,
            free_cursor: false,
            quit_requested: false,
        };
        g.prev_breaker = g.reactor.s.breaker;
        g.prev_az = g.reactor.s.az_active;
        g
    }

    pub fn touch_ui(&mut self) {
        self.ui_revision = self.ui_revision.wrapping_add(1);
    }

    pub fn push_cue(&mut self, cue: SoundCue) {
        self.audio_events.push(cue);
    }

    pub fn toast(&mut self, text: impl Into<String>, tone: Tone) {
        self.toast = Some(Toast {
            text: text.into(),
            tone,
            remaining: 4.2,
            total: 4.2,
        });
    }

    pub fn reset_player(&mut self) {
        self.player = Player::default();
    }

    pub fn current_scale(&self) -> f64 {
        self.time_scale
    }

    pub fn ensure_clock_running(&mut self) {
        if self.time_scale <= 0.0 {
            self.time_scale = self.last_scale.max(1.0);
        }
    }

    pub fn set_clock(&mut self, scale: u32) {
        match scale {
            0 => {
                if self.time_scale > 0.0 {
                    self.last_scale = self.time_scale;
                }
                self.time_scale = 0.0;
                self.toast("Plant clock held. Press Space to resume.", Tone::Info);
            }
            1 | 2 | 5 | 10 => {
                self.time_scale = scale as f64;
                self.last_scale = scale as f64;
                self.speed_tick = self.speed_tick.wrapping_add(1);
            }
            _ => {}
        }
        self.touch_ui();
    }

    pub fn toggle_hold(&mut self) {
        if self.time_scale > 0.0 {
            self.set_clock(0);
        } else {
            let s = self.last_scale.max(1.0);
            self.time_scale = s;
            self.toast("Plant clock resumed.", Tone::Info);
            self.touch_ui();
        }
    }

    pub fn acknowledge(&mut self) {
        self.ack_tick = self.ack_tick.wrapping_add(1);
        self.flash_mask = 0;
        self.push_cue(SoundCue::Ack);
        self.touch_ui();
    }

    /// Replace the plant with a scenario. Does not change the app mode.
    pub fn load_scenario(&mut self, id: ScenarioId, tutorial_on: bool) {
        let (reactor, controls) = id.build();
        self.reactor = reactor;
        self.controls = controls;
        self.scenario = id;
        self.time_scale = 1.0;
        self.last_scale = 1.0;
        self.sim_acc = 0.0;
        self.sync_phase_deg = 0.0;
        self.prev_breaker = self.reactor.s.breaker;
        self.prev_az = self.reactor.s.az_active;
        self.flash_mask = 0;
        self.prev_tiles_active = 0;
        self.station = Station::Siur;
        self.focus = None;
        self.tutorial = if tutorial_on {
            TutorialRun::on(self)
        } else {
            TutorialRun::off()
        };
        self.reset_player();
        self.ui_time = 0.0;
        self.mode_time = 0.0;
        self.touch_ui();
    }

    pub fn enter_shift_from_menu(&mut self) {
        self.load_scenario(ScenarioId::ColdShutdown, true);
        self.mode = AppMode::Playing;
        self.mode_time = 0.0;
        self.toast(
            "Cold shutdown. Open a console with F1–F3 or walk to a desk pad and press E.",
            Tone::Info,
        );
        self.touch_ui();
    }

    pub fn start_scenario(&mut self, id: ScenarioId) {
        self.load_scenario(id, false);
        self.mode = AppMode::Playing;
        self.mode_time = 0.0;
        self.prev_breaker = self.reactor.s.breaker;
        let text = format!("Scenario loaded: {} — {}", id.title(), id.desc());
        self.toast(text, Tone::Info);
        self.touch_ui();
    }

    pub fn go_main_menu(&mut self) {
        self.load_scenario(ScenarioId::Nominal100, false);
        self.mode = AppMode::Menu(MenuPage::Home);
        self.mode_time = 0.0;
        self.toast = None;
        self.touch_ui();
    }

    pub fn open_station(&mut self, station: Station) {
        self.station = station;
        self.mode = AppMode::Station(station);
        self.mode_time = 0.0;
        self.focus = None;
        self.touch_ui();
    }

    pub fn close_station(&mut self) {
        if let AppMode::Station(_) = self.mode {
            self.mode = AppMode::Playing;
            self.mode_time = 0.0;
            self.touch_ui();
        }
    }

    pub fn pause(&mut self, page: PausePage) {
        if !matches!(self.mode, AppMode::Paused(_)) {
            if self.time_scale > 0.0 {
                self.last_scale = self.time_scale;
            }
            self.time_scale = 0.0;
        }
        self.mode = AppMode::Paused(page);
        self.mode_time = 0.0;
        self.focus = None;
        self.touch_ui();
    }

    pub fn switch_pause_page(&mut self, page: PausePage) {
        self.mode = AppMode::Paused(page);
        self.mode_time = 0.0;
        self.touch_ui();
    }

    pub fn resume_from_pause(&mut self) {
        self.mode = AppMode::Playing;
        self.time_scale = self.last_scale.max(1.0);
        self.mode_time = 0.0;
        self.touch_ui();
    }

    pub fn set_menu_page(&mut self, page: MenuPage) {
        self.mode = AppMode::Menu(page);
        self.mode_time = 0.0;
        self.touch_ui();
    }

    pub fn telemetry(&self) -> Telemetry {
        self.reactor.tele()
    }

    pub fn tile_states(&self) -> ([bool; 20], [bool; 20]) {
        let t = self.reactor.tele();
        let active = alarm_tiles(&t, &self.controls);
        let mut flash = [false; 20];
        let blink_on = ((self.ui_time * 3.0) as i32) % 2 == 0;
        for i in 0..20 {
            let bit = 1u32 << i;
            if self.flash_mask & bit != 0 && active[i] {
                flash[i] = blink_on;
            }
        }
        (active, flash)
    }

    pub fn tutorial_step_done(&self, step: &TutorialDef) -> bool {
        let t = self.reactor.tele();
        match step.check {
            TutorialCheck::Speed => {
                self.time_scale >= 2.0 && self.speed_tick > self.tutorial.speed_base_tick
            }
            TutorialCheck::Ack => self.ack_tick > self.tutorial.ack_base_tick,
            TutorialCheck::Az5 => (t.flags & flags::AZ_ACTIVE) != 0,
            TutorialCheck::AzResetAr => (t.flags & flags::AZ_ACTIVE) == 0 && self.controls.ar_auto,
            TutorialCheck::Mcp => self.controls.mcp_run[0]
                && self.controls.mcp_run[1]
                && self.controls.mcp_run[2]
                && self.controls.mcp_run[3],
            TutorialCheck::Feedwater => {
                self.controls.feed_pump_run[0] && self.controls.feed_pump_run[1]
            }
            TutorialCheck::BrukAuto => self.controls.bruk_auto,
            TutorialCheck::Aux => {
                self.controls.condensate_pumps && self.controls.circulating_water
            }
            TutorialCheck::Tsv => self.controls.tsv_open[0] && self.controls.tsv_open[1],
            TutorialCheck::Gvp => self.controls.gvp[0] > 0.1 || self.controls.gvp[1] > 0.1,
        }
    }

    pub fn advance_tutorial_step(&mut self) {
        if !self.tutorial.active {
            return;
        }
        if self.tutorial.step + 1 >= TUTORIAL_STEPS.len() {
            self.tutorial.finished = true;
            self.tutorial.done = true;
            self.push_cue(SoundCue::Success);
            self.toast(
                "Tour complete. You are at the controls — the operator's card in ESC has the full start-up sequence.",
                Tone::Success,
            );
        } else {
            self.tutorial.step += 1;
            self.tutorial.done = false;
            self.tutorial.advance_timer = 0.0;
            self.tutorial.speed_base_tick = self.speed_tick;
            self.tutorial.ack_base_tick = self.ack_tick;
            self.push_cue(SoundCue::Beep);
        }
        self.touch_ui();
    }

    pub fn tick_tutorial(&mut self, dt: f32) {
        if !self.tutorial.active || self.tutorial.finished {
            return;
        }
        let step_def = &TUTORIAL_STEPS[self.tutorial.step];
        if !self.tutorial.done {
            if self.tutorial_step_done(step_def) {
                self.tutorial.done = true;
                self.tutorial.advance_timer = 0.80;
                self.push_cue(SoundCue::Success);
                self.touch_ui();
            }
        } else {
            self.tutorial.advance_timer -= dt;
            if self.tutorial.advance_timer <= 0.0 {
                self.advance_tutorial_step();
            }
        }
    }

    /// Apply an operator action from a UI button or hotkey.
    pub fn dispatch(&mut self, action: Action) {
        match action {
            Action::EnterShift => self.enter_shift_from_menu(),
            Action::OpenMenuPage(p) => {
                self.push_cue(SoundCue::Click);
                self.set_menu_page(p);
            }
            Action::MenuBack => {
                self.push_cue(SoundCue::Click);
                if let AppMode::Menu(p) = self.mode {
                    if p != MenuPage::Home {
                        self.set_menu_page(MenuPage::Home);
                    }
                }
            }
            Action::Quit => {
                self.push_cue(SoundCue::Click);
                self.quit_requested = true;
            }
            Action::Pause => {
                self.push_cue(SoundCue::Click);
                self.pause(PausePage::Home);
            }
            Action::Resume => self.resume_from_pause(),
            Action::GoPausedPage(p) => {
                self.push_cue(SoundCue::Click);
                self.switch_pause_page(p);
            }
            Action::CloseStation => {
                self.push_cue(SoundCue::Click);
                self.close_station();
            }
            Action::OpenStation(s) => {
                self.push_cue(SoundCue::Click);
                self.open_station(s);
            }
            Action::LoadScenario(id) => {
                self.push_cue(SoundCue::Click);
                self.start_scenario(id);
            }
            Action::RestartTutorial => {
                self.push_cue(SoundCue::Click);
                self.load_scenario(ScenarioId::ColdShutdown, true);
                self.mode = AppMode::Playing;
                self.mode_time = 0.0;
                self.toast("Fresh cold shutdown. Follow the guided tour at the bottom of the screen.", Tone::Info);
                self.touch_ui();
            }
            Action::GoMainMenu => {
                self.push_cue(SoundCue::Click);
                self.go_main_menu();
            }
            Action::OpenControlsCard => {
                self.push_cue(SoundCue::Paper);
                if let AppMode::Station(_) = self.mode {
                    self.mode = AppMode::Playing;
                }
                self.pause(PausePage::Controls);
            }
            Action::SetClock(scale) => {
                self.push_cue(SoundCue::Click);
                self.set_clock(scale);
            }
            Action::ToggleHold => {
                self.push_cue(SoundCue::Click);
                self.toggle_hold();
            }
            Action::Ack => {
                self.acknowledge();
            }
            Action::ToggleHud => {
                self.push_cue(SoundCue::Click);
                self.hud_visible = !self.hud_visible;
                self.touch_ui();
            }
            Action::ToggleInterlocks => {
                self.push_cue(SoundCue::Relay);
                self.controls.interlocks_bypass = !self.controls.interlocks_bypass;
                let t = self.controls.interlocks_bypass;
                self.toast(
                    if t {
                        "Automatic AZ-5 interlocks BYPASSED. The plant will not protect itself."
                    } else {
                        "Automatic AZ-5 interlocks restored."
                    },
                    if t { Tone::Warn } else { Tone::Info },
                );
                self.touch_ui();
            }
            Action::SkipTutorial => {
                self.push_cue(SoundCue::Click);
                if self.tutorial.finished {
                    self.tutorial.active = false;
                    self.touch_ui();
                } else if !TUTORIAL_STEPS.is_empty() {
                    self.advance_tutorial_step();
                }
            }
            Action::CloseTutorial => {
                self.push_cue(SoundCue::Click);
                self.tutorial.active = false;
                self.touch_ui();
            }
            Action::Az5 => {
                self.ensure_clock_running();
                self.controls.az5 = true;
                self.push_cue(SoundCue::Scram);
                self.toast("AZ-5 ACTUATED — every control rod is driving into the core.", Tone::Danger);
                self.shake = 0.55;
                self.touch_ui();
            }
            Action::AzReset => {
                self.ensure_clock_running();
                self.controls.az_reset = true;
                self.push_cue(SoundCue::Relay);
                if !self.reactor.protection_demand_public() {
                    self.toast("AZ-5 latch reset. All banks may be driven again.", Tone::Info);
                } else {
                    self.toast("AZ-5 cause is still present — the latch will re-seat immediately.", Tone::Warn);
                }
                self.touch_ui();
            }
            Action::RodCmd(group, cmd) => {
                if group < 4 && group != 2 {
                    self.controls.rods[group] = cmd;
                    self.push_cue(SoundCue::Relay);
                    self.touch_ui();
                }
            }
            Action::ToggleArAuto => {
                self.controls.ar_auto = !self.controls.ar_auto;
                self.push_cue(SoundCue::Click);
                if self.controls.ar_auto {
                    if self.reactor.s.n <= 0.005 {
                        self.toast("AR-2 regulator ON. It engages above 0.5% power — withdraw RR to start the chain reaction.", Tone::Info);
                    } else {
                        self.toast("AR-2 regulator engaged. It will trim power toward the setpoint.", Tone::Info);
                    }
                } else {
                    self.toast("AR-2 regulator in manual. AR bank holds its last position.", Tone::Info);
                }
                self.touch_ui();
            }
            Action::ArSetpointStep(delta) => {
                self.controls.ar_setpoint_rel = (self.controls.ar_setpoint_rel + delta as f64).clamp(0.0, 1.0);
                self.push_cue(SoundCue::Click);
                self.touch_ui();
            }
            Action::ArSetpointSet(v) => {
                self.controls.ar_setpoint_rel = (v as f64).clamp(0.0, 1.0);
                self.push_cue(SoundCue::Click);
                self.touch_ui();
            }
            Action::ToggleMcp(i) => {
                if i < 8 {
                    self.controls.mcp_run[i] = !self.controls.mcp_run[i];
                    self.push_cue(SoundCue::HeavySwitch);
                    self.touch_ui();
                }
            }
            Action::ToggleFw(i) => {
                if i < 4 {
                    self.controls.feed_pump_run[i] = !self.controls.feed_pump_run[i];
                    self.push_cue(SoundCue::HeavySwitch);
                    self.touch_ui();
                }
            }
            Action::ToggleCondensate => {
                self.controls.condensate_pumps = !self.controls.condensate_pumps;
                self.push_cue(SoundCue::HeavySwitch);
                self.touch_ui();
            }
            Action::ToggleCirculating => {
                self.controls.circulating_water = !self.controls.circulating_water;
                self.push_cue(SoundCue::HeavySwitch);
                self.touch_ui();
            }
            Action::ToggleFeedAuto => {
                self.controls.feed_valve_auto = !self.controls.feed_valve_auto;
                self.push_cue(SoundCue::Click);
                self.touch_ui();
            }
            Action::FeedValveStep(delta) => {
                self.controls.feed_valve = (self.controls.feed_valve + delta as f64).clamp(0.0, 1.0);
                self.push_cue(SoundCue::Valve);
                self.touch_ui();
            }
            Action::ToggleBrukAuto => {
                self.controls.bruk_auto = !self.controls.bruk_auto;
                self.push_cue(SoundCue::Click);
                if self.controls.bruk_auto {
                    if self.controls.bruk_setpoint_mpa < 0.08 {
                        self.toast("BRU-K AUTO on. Setpoint is at minimum (0.1 MPa): the valve will dump surplus steam.", Tone::Info);
                    } else {
                        self.toast(
                            format!(
                                "BRU-K AUTO on. Holding drum pressure near {:.2} MPa.",
                                self.controls.bruk_setpoint_mpa
                            ),
                            Tone::Info,
                        );
                    }
                }
                self.touch_ui();
            }
            Action::BrukValveStep(delta) => {
                self.controls.bruk_valve = (self.controls.bruk_valve + delta as f64).clamp(0.0, 1.0);
                self.push_cue(SoundCue::Valve);
                self.touch_ui();
            }
            Action::BrukSetpointStep(delta) => {
                let cur = self.controls.bruk_setpoint_mpa;
                self.controls.bruk_setpoint_mpa = (cur + delta as f64).clamp(0.08, 7.2);
                self.push_cue(SoundCue::Click);
                self.touch_ui();
            }
            Action::ToggleTsv(i) => {
                if i < 2 {
                    self.controls.tsv_open[i] = !self.controls.tsv_open[i];
                    self.push_cue(SoundCue::Valve);
                    self.touch_ui();
                }
            }
            Action::TurbineReset => {
                self.ensure_clock_running();
                self.controls.turbine_reset = [true, true];
                self.push_cue(SoundCue::Relay);
                self.toast("Turbine trip reset requested. Latches clear below 105% speed.", Tone::Info);
                self.touch_ui();
            }
            Action::ToggleBreaker(i) => {
                if i >= 2 {
                    return;
                }
                self.ensure_clock_running();
                let t = self.reactor.tele();
                if self.reactor.s.breaker[i] {
                    self.controls.breaker_open[i] = true;
                    self.push_cue(SoundCue::HeavySwitch);
                    self.toast(format!("TG-{} breaker OPEN — load rejected. Watch shaft speed.", i + 1), Tone::Warn);
                } else if self.reactor.s.trip[i] {
                    self.push_cue(SoundCue::SyncFail);
                    self.toast(format!("TG-{} trip latch is active — press TURBINE RESET first.", i + 1), Tone::Warn);
                } else {
                    let rpm = if i == 0 { t.rpm_tg1 } else { t.rpm_tg2 };
                    if (rpm - 3000.0).abs() <= 12.0 {
                        self.controls.breaker_close[i] = true;
                        self.push_cue(SoundCue::HeavySwitch);
                        self.toast(format!("TG-{} synchroniser engaged — closing breaker…", i + 1), Tone::Info);
                    } else {
                        self.push_cue(SoundCue::SyncFail);
                        self.toast(
                            format!("SYNCHRONISER: TG-{} speed mismatch ({:.0} rpm). Trim GVP to 3,000 rpm.", i + 1, rpm),
                            Tone::Warn,
                        );
                    }
                }
                self.touch_ui();
            }
            Action::GvpStep(i, delta) => {
                if i < 2 {
                    self.controls.gvp[i] = (self.controls.gvp[i] + delta as f64).clamp(0.0, 1.0);
                    self.push_cue(SoundCue::Valve);
                    self.touch_ui();
                }
            }
            Action::GvpSet(i, v) => {
                if i < 2 {
                    self.controls.gvp[i] = (v as f64).clamp(0.0, 1.0);
                    self.push_cue(SoundCue::Click);
                    self.touch_ui();
                }
            }
            Action::SettingStep(kind, delta) => {
                match kind {
                    SettingKind::Master => {
                        self.settings.master = (self.settings.master + delta).clamp(0.0, 1.0);
                    }
                    SettingKind::Sensitivity => {
                        self.settings.sensitivity = (self.settings.sensitivity + delta).clamp(0.3, 2.5);
                    }
                    SettingKind::Fov => {
                        self.settings.fov = (self.settings.fov + delta).clamp(55.0, 85.0);
                    }
                    SettingKind::Quality => {
                        let q = self.settings.quality as i32 + delta.round() as i32;
                        self.settings.quality = q.clamp(0, 3) as u8;
                    }
                    SettingKind::Exposure => {
                        self.settings.exposure = (self.settings.exposure + delta).clamp(-2.0, 2.0);
                    }
                    SettingKind::Bloom => {
                        self.settings.bloom = (self.settings.bloom + delta).clamp(0.0, 2.0);
                    }
                }
                self.push_cue(SoundCue::Click);
                self.settings.save();
                self.touch_ui();
            }
        }
    }

    /// Execute the focused interaction while walking the room.
    pub fn interact(&mut self) {
        let Some(focus) = self.focus.clone() else {
            return;
        };
        match focus.kind {
            FocusKind::Station(s) => {
                self.push_cue(SoundCue::Click);
                self.open_station(s);
            }
            FocusKind::Az5 => {
                self.dispatch(Action::Az5);
            }
            FocusKind::DoorLeft | FocusKind::DoorRight => {
                self.push_cue(SoundCue::Door);
                self.shake = 0.32;
                self.toast("DOOR BOLTED FROM OUTSIDE — plant security lockdown is in force.", Tone::Warn);
            }
            FocusKind::Window => {
                self.push_cue(SoundCue::Click);
                self.toast("Turbine hall, 02:40. Sodium lamps burn over cold steel. Nothing moves out there.", Tone::Info);
            }
            FocusKind::Clipboard => {
                self.push_cue(SoundCue::Paper);
                self.toast("Start-up card: 1 Start services · 2 Withdraw RR · 3 Heat up · 4 Roll TG-1 · 5 Sync at 3,000 rpm. Full card: ESC → OPERATOR'S CARD.", Tone::Info);
            }
            FocusKind::NoticeBoard => {
                self.push_cue(SoundCue::Paper);
                self.pause(PausePage::Controls);
            }
        }
    }
}

// Helper used by dispatch without exposing internals of the reactor facade.
impl Reactor {
    pub fn protection_demand_public(&self) -> bool {
        let p = &self.p;
        let s = &self.s;
        if s.l_drum < p.trip_level_low {
            return true;
        }
        if s.n > p.trip_flow_power && s.flow < p.m_flow_nom * p.trip_flow_frac {
            return true;
        }
        if s.n > p.trip_both_tg_power && s.trip[0] && s.trip[1] {
            return true;
        }
        false
    }
}

// ===========================================================================
// Alarm fascia helpers
// ===========================================================================

pub const ALARM_TILES: [&str; 20] = [
    "AZ-5 SCRAM",
    "PERIOD < 10S",
    "POWER HIGH",
    "VOID COEFF +",
    "XENON PIT",
    "DRUM LVL LOW",
    "DRUM LVL HIGH",
    "DRUM PRESS HI",
    "CORE FLOW LOW",
    "MCP TRIP",
    "FEEDWATER LOW",
    "BRU-K OPEN",
    "TSV CLOSED",
    "TURBINE TRIP",
    "OVERSPEED",
    "GRID SYNC OK",
    "AR IN AUTO",
    "INTERLOCKS BYP",
    "CONDENSATE OK",
    "CIRC WATER OK",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TileTone {
    Alarm,
    Ok,
    Status,
    Warn,
}

pub fn tile_tone(i: usize) -> TileTone {
    match i {
        15 | 18 | 19 => TileTone::Ok,
        16 => TileTone::Status,
        17 => TileTone::Warn,
        _ => TileTone::Alarm,
    }
}

pub fn alarm_tiles(t: &Telemetry, c: &ControlInputs) -> [bool; 20] {
    let a = t.alarms;
    let breaker_closed = (t.tg_state & (tg::BRK1 | tg::BRK2)) != 0;
    [
        (a & alm::AZ_ACTIVE) != 0,
        (a & alm::PERIOD_SHORT) != 0,
        (a & alm::POWER_HIGH) != 0,
        (a & alm::VOID_HI) != 0,
        (a & alm::ORM_LOW) != 0,
        (a & alm::DRUM_LVL_LO) != 0,
        (a & alm::DRUM_LVL_HI) != 0,
        (a & alm::DRUM_P_HI) != 0,
        (a & alm::CORE_FLOW_LO) != 0,
        (a & alm::CORE_FLOW_LO) != 0,
        (a & alm::FW_MISMATCH) != 0,
        (a & alm::RELIEF_OPEN) != 0 || t.bypass_kgs > 0.5,
        (a & alm::TURB_TRIP) != 0,
        (a & alm::TURB_TRIP) != 0,
        (a & alm::OVERSPEED) != 0,
        breaker_closed,
        t.ar_auto == 1,
        c.interlocks_bypass,
        c.condensate_pumps,
        c.circulating_water,
    ]
}

pub fn alarm_tiles_mask(tiles: &[bool; 20]) -> u32 {
    let mut mask = 0u32;
    for (i, &on) in tiles.iter().enumerate() {
        if on {
            mask |= 1 << i;
        }
    }
    mask
}

pub fn static_alarm_like_mask() -> u32 {
    let mut mask = 0u32;
    for i in 0..20 {
        if matches!(tile_tone(i), TileTone::Alarm | TileTone::Warn) {
            mask |= 1 << i;
        }
    }
    mask
}

// ===========================================================================
// World-space interaction points (must agree with scene.rs placement)
// ===========================================================================

/// Curved operator console bank: five desk segments on an arc around the
/// operator. Must agree with `scene::build_consoles`.
pub const CONSOLE_PIVOT: (f32, f32) = (0.0, 0.9);
pub const CONSOLE_RADIUS: f32 = 4.8;
pub const CONSOLE_ANGLES_DEG: [f32; 5] = [-52.0, -26.0, 0.0, 26.0, 52.0];
/// Half width and half depth of one desk segment [m].
pub const CONSOLE_SEG_HW: f32 = 1.10;
pub const CONSOLE_SEG_HD: f32 = 0.42;
/// Top surface of the desk [m].
pub const DESK_TOP_Y: f32 = 1.0;

/// Center (x, z) and yaw of console segment `i` (0 = far left, 4 = far right).
pub fn console_seg_xform(i: usize) -> (Vec3, f32) {
    let a = CONSOLE_ANGLES_DEG[i.min(4)].to_radians();
    let x = CONSOLE_PIVOT.0 + CONSOLE_RADIUS * a.sin();
    let z = CONSOLE_PIVOT.1 - CONSOLE_RADIUS * a.cos();
    (Vec3::new(x, 0.0, z), -a)
}

/// Segment index that carries a station: SIUR left, COOLANT centre, SIUT right.
pub fn station_seg_index(station: Station) -> usize {
    match station {
        Station::Siur => 1,
        Station::Coolant => 2,
        Station::Siut => 3,
    }
}

/// Transform a point in segment-local space (+X right along the desk, +Y up,
/// +Z toward the operator) into world space.
pub fn seg_to_world(seg: usize, local: Vec3) -> Vec3 {
    let (c, yaw) = console_seg_xform(seg);
    let (s, co) = yaw.sin_cos();
    c + Vec3::new(local.x * co + local.z * s, local.y, -local.x * s + local.z * co)
}

pub fn station_to_world(station: Station, local: Vec3) -> Vec3 {
    seg_to_world(station_seg_index(station), local)
}

pub fn az5_world_pos() -> Vec3 {
    seg_to_world(0, Vec3::new(0.50, 1.09, 0.02))
}

/// Center of the station's OPEN button on the desk face.
pub fn station_focus_pos(station: Station) -> Vec3 {
    station_to_world(station, Vec3::new(-0.62, 1.05, 0.17))
}

pub struct WorldTarget {
    pub kind: FocusKind,
    pub pos: Vec3,
    pub radius: f32,
    pub max_dist: f32,
    pub prompt: &'static str,
}

pub fn world_targets() -> Vec<WorldTarget> {
    vec![
        WorldTarget {
            kind: FocusKind::Az5,
            pos: az5_world_pos(),
            radius: 0.17,
            max_dist: 5.2,
            prompt: "PRESS AZ-5 SCRAM",
        },
        WorldTarget {
            kind: FocusKind::Station(Station::Siur),
            pos: station_focus_pos(Station::Siur),
            radius: 0.42,
            max_dist: 5.2,
            prompt: "OPEN SIUR · REACTOR & RODS",
        },
        WorldTarget {
            kind: FocusKind::Station(Station::Coolant),
            pos: station_focus_pos(Station::Coolant),
            radius: 0.42,
            max_dist: 5.2,
            prompt: "OPEN COOLANT · PUMPS & FEEDWATER",
        },
        WorldTarget {
            kind: FocusKind::Station(Station::Siut),
            pos: station_focus_pos(Station::Siut),
            radius: 0.42,
            max_dist: 5.2,
            prompt: "OPEN SIUT · TURBINE & GRID",
        },
        WorldTarget {
            kind: FocusKind::Clipboard,
            pos: Vec3::new(6.2, 1.02, -0.4),
            radius: 0.22,
            max_dist: 6.0,
            prompt: "READ START-UP CHECKLIST",
        },
        WorldTarget {
            kind: FocusKind::DoorLeft,
            pos: Vec3::new(-10.88, 1.32, -2.4),
            radius: 0.95,
            max_dist: 8.0,
            prompt: "TRY LEFT BLAST DOOR",
        },
        WorldTarget {
            kind: FocusKind::DoorRight,
            pos: Vec3::new(10.88, 1.32, 2.8),
            radius: 0.95,
            max_dist: 8.0,
            prompt: "TRY RIGHT BLAST DOOR",
        },
        WorldTarget {
            kind: FocusKind::Window,
            pos: Vec3::new(10.92, 2.22, -2.0),
            radius: 1.1,
            max_dist: 8.0,
            prompt: "LOOK OUT AT THE TURBINE HALL",
        },
        WorldTarget {
            kind: FocusKind::NoticeBoard,
            pos: Vec3::new(-10.92, 2.10, 0.90),
            radius: 1.0,
            max_dist: 8.0,
            prompt: "READ NOTICE BOARD & OPERATOR'S CARD",
        },
    ]
}

/// Ray-sphere pick from the camera. Returns the nearest target under the cursor.
pub fn pick_focus(cam_pos: Vec3, forward: Vec3, targets: &[WorldTarget]) -> Option<Focus> {
    let mut best: Option<(f32, &WorldTarget)> = None;
    for target in targets {
        let oc = cam_pos - target.pos;
        let b = oc.dot(forward);
        let c = oc.dot(oc) - target.radius * target.radius;
        let disc = b * b - c;
        if disc < 0.0 {
            continue;
        }
        let sq = disc.sqrt();
        let t = -b - sq;
        let t = if t > 0.05 { t } else { -b + sq };
        if t < 0.05 || t > target.max_dist {
            continue;
        }
        if best.map_or(true, |(bt, _)| t < bt) {
            best = Some((t, target));
        }
    }
    best.map(|(_, t)| Focus {
        kind: t.kind,
        prompt: t.prompt,
    })
}

pub fn focus_targets() -> Vec<WorldTarget> {
    world_targets()
}

/// Clamp a proposed foot position against the room and its few obstacles.
/// Foot radius used against walls, the console and the furniture.
pub const PLAYER_RADIUS: f32 = 0.36;

/// Room inner half width, inner back and front wall z.
pub const ROOM_HALF_W: f32 = 11.0;
pub const ROOM_BACK_Z: f32 = -6.0;
pub const ROOM_FRONT_Z: f32 = 6.0;
/// Clamp a proposed foot position against the room, the curved console bank
/// and its props.
pub fn resolve_player_position(old: Vec3, desired: Vec3) -> Vec3 {
    let r = PLAYER_RADIUS;
    let mut x = desired.x.clamp(-ROOM_HALF_W + r, ROOM_HALF_W - r);
    let mut z = desired.z.clamp(ROOM_BACK_Z + 0.5, ROOM_FRONT_Z - 0.42);
    // Curved console bank: push out of each desk segment (oriented box).
    for i in 0..5usize {
        let (c, yaw) = console_seg_xform(i);
        let (s, co) = yaw.sin_cos();
        let dx = x - c.x;
        let dz = z - c.z;
        let lx = dx * co - dz * s;
        let lz = dx * s + dz * co;
        let hw = CONSOLE_SEG_HW + r;
        let hd = CONSOLE_SEG_HD + r;
        if lx.abs() < hw && lz.abs() < hd {
            let ox = hw - lx.abs();
            let oz = hd - lz.abs();
            let (nx, nz) = if ox < oz {
                (if lx < 0.0 { -hw } else { hw }, lz)
            } else {
                (lx, if lz < 0.0 { -hd } else { hd })
            };
            x = c.x + nx * co + nz * s;
            z = c.z - nx * s + nz * co;
        }
    }
    // Chairs, the side table, the waste bin and the workbench.
    let obstacles = [
        (0.35f32, -2.55f32, 0.50f32),
        (4.95, 0.35, 0.50),
        (6.20, -0.40, 0.62),
        (5.0, -3.0, 0.28),
        (0.0, 5.45, 1.15),
    ];
    for (ox, oz, rr) in obstacles {
        let dx = x - ox;
        let dz = z - oz;
        let d2 = dx * dx + dz * dz;
        if d2 < rr * rr {
            let d = d2.sqrt().max(0.001);
            x = ox + dx / d * rr;
            z = oz + dz / d * rr;
        }
    }
    let _ = old;
    Vec3::new(x, desired.y, z)
}

pub fn alarm_summary(t: &Telemetry) -> Option<String> {
    if t.alarms == 0 {
        return None;
    }
    for i in 0..23u32 {
        if t.alarms & (1 << i) != 0 {
            if let Some(name) = crate::sim::alarm_name(1 << i) {
                return Some(name.to_string());
            }
        }
    }
    None
}
