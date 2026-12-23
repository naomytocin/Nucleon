//! Simulation state, player/operator controls, telemetry snapshot, annunciators.

/// A control-rod drive command for one rod group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RodCommand {
    /// Hold position.
    #[default]
    Stop,
    /// Drive out of the core (toward x = 0).
    Withdraw,
    /// Drive into the core (toward x = 1).
    Insert,
}

/// One operator input frame. The game fills this every tick; the simulation is
/// a pure function of `(state, controls, dt)`.
///
/// Rod groups are indexed `[RR, AR, AZ, USP]`; the dedicated AZ (scram) group
/// ignores its manual command — it is parked withdrawn and only driven by AZ-5.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ControlInputs {
    /// Momentary AZ-5 emergency protection button (edge-triggered).
    pub az5: bool,
    /// Manual rod commands per group.
    pub rods: [RodCommand; 4],
    /// Automatic regulator engaged (AR-2 power regulator).
    pub ar_auto: bool,
    /// AR fission-power setpoint (1.0 = nominal fission power).
    pub ar_setpoint_rel: f64,

    /// Main circulation pump run switches (8 pumps).
    pub mcp_run: [bool; 8],
    /// Feedwater pump run switches (4 pumps).
    pub feed_pump_run: [bool; 4],
    /// Drum level controller engaged for the feed valves.
    pub feed_valve_auto: bool,
    /// Manual feed-valve opening (0..1), used when not in automatic.
    pub feed_valve: f64,

    /// BRU-K bypass-to-condenser automatic pressure controller engaged.
    pub bruk_auto: bool,
    /// Manual BRU-K opening (0..1).
    pub bruk_valve: f64,
    /// BRU-K automatic pressure setpoint [Pa].
    pub bruk_setpoint_mpa: f64,

    /// Turbine stop valve (TSV) switches — steam admission per TG.
    pub tsv_open: [bool; 2],
    /// Governor (control) valve openings per TG (0..1).
    pub gvp: [f64; 2],
    /// Momentary generator breaker close request per TG.
    pub breaker_close: [bool; 2],
    /// Generator breaker open request per TG (load rejection).
    pub breaker_open: [bool; 2],
    /// Momentary turbine trip reset per TG.
    pub turbine_reset: [bool; 2],

    /// Condensate extraction pumps (feed the deaerator).
    pub condensate_pumps: bool,
    /// Turbine condenser circulating-water pumps.
    pub circulating_water: bool,
    /// Momentary AZ-5 latch reset (only accepted when trip causes are clear).
    pub az_reset: bool,
    /// Senior-engineer bypass of the automatic AZ-5 protections. Your call.
    pub interlocks_bypass: bool,
}

/// Complete plant state. Fields are public for tooling and tests; gameplay code
/// should read [`Telemetry`] and write [`ControlInputs`].
#[derive(Debug, Clone)]
pub struct ReactorState {
    /// Simulated plant time [s] since initialisation.
    pub t: f64,

    // ---- point kinetics -----------------------------------------------------
    /// Normalized fission power (1.0 = nominal fission power).
    pub n: f64,
    /// Delayed neutron precursor "concentrations" per group [normalized].
    pub c_prec: [f64; 6],
    /// Decay-heat group power [W].
    pub decay_heat: [f64; 3],
    /// Iodine-135 inventory [normalized: 1.0 = equilibrium at 100 % power].
    pub i135: f64,
    /// Xenon-135 inventory [same normalization as `i135`].
    pub xe135: f64,

    // ---- reactivity budget (last evaluated) ----------------------------------
    /// Total reactivity [Δk/k].
    pub rho: f64,
    /// Rod contribution (incl. tip effect) [Δk/k].
    pub rho_rod: f64,
    /// Doppler contribution [Δk/k].
    pub rho_dop: f64,
    /// Void contribution [Δk/k].
    pub rho_void: f64,
    /// Subcooled-coolant contribution [Δk/k].
    pub rho_cool: f64,
    /// Graphite contribution [Δk/k].
    pub rho_graph: f64,
    /// Xenon contribution [Δk/k] (negative).
    pub rho_xe: f64,
    /// Smoothed inverse period [1/s]; ±9999 s displayed as effectively infinite.
    pub period_s: f64,
    /// Smoothed d(ln n)/dt [1/s].
    pub dnln_rate: f64,

    // ---- control rods ---------------------------------------------------------
    /// Group positions, 0 = fully withdrawn, 1 = fully inserted.
    pub rod_x: [f64; 4],
    /// AZ-5 latch is active (all rods driving in at scram speed).
    pub az_active: bool,
    /// Previous AZ-5 input (edge detection).
    pub last_az5: bool,
    /// Automatic regulator engaged (mirrored from controls for telemetry).
    pub ar_auto: bool,
    /// AR fission-power setpoint (mirrored from controls for telemetry).
    pub ar_setpoint_rel: f64,
    /// Automatic regulator integral term.
    pub ar_integral: f64,
    /// BRU-K pressure controller integral term.
    pub bruk_integral: f64,
    /// Feedwater level controller integral term.
    pub fw_integral: f64,
    /// Operational reactivity margin [rod-equivalents, inserted-worth basis].
    pub orm: f64,

    // ---- core thermal ----------------------------------------------------------
    /// Fuel (lumped pellet+clad) temperature [K].
    pub t_fuel: f64,
    /// Graphite stack temperature [K].
    pub t_graph: f64,
    /// Channel-node coolant enthalpies [J/kg] (4 axial nodes, inlet→outlet).
    pub h_node: [f64; 4],
    /// Channel-node coolant temperatures [K].
    pub t_node: [f64; 4],
    /// Channel-node exit qualities [kg/kg].
    pub x_node: [f64; 4],
    /// Channel-node void fractions.
    pub a_node: [f64; 4],
    /// Neutron-importance-weighted core void fraction.
    pub void_core: f64,
    /// Core exit quality.
    pub x_exit: f64,
    /// Mean coolant temperature [K].
    pub t_cool_avg: f64,
    /// Feedwater/return mixing temperature at core inlet [K].
    pub t_in: f64,
    /// Fuel→coolant heat flow [W] (last sub-step).
    pub q_fuel_cool: f64,
    /// Graphite→coolant heat flow [W] (last sub-step).
    pub q_graph_cool: f64,

    // ---- primary circuit ---------------------------------------------------------
    /// Steam-drum pressure [Pa].
    pub p_drum: f64,
    /// Steam-drum water level [m].
    pub l_drum: f64,
    /// Steam-drum water enthalpy [J/kg] (the downcomer supplies this).
    pub h_dw: f64,
    /// Main safety valves open (hysteresis latch).
    pub relief_open: bool,
    /// Total core coolant flow [kg/s].
    pub flow: f64,
    /// Normalized pump speeds (0..1).
    pub mcp_n: [f64; 8],

    // ---- steam & water flows [kg/s] ------------------------------------------------
    /// Steam production at core exit.
    pub g_steam_prod: f64,
    /// Steam to turbines.
    pub g_turbine: f64,
    /// Steam through BRU-K bypass.
    pub g_bypass: f64,
    /// Steam through safety valves.
    pub g_relief: f64,
    /// Leak flow (only after fuel damage).
    pub g_leak: f64,
    /// Feedwater into drums.
    pub g_fw: f64,
    /// Condensate into deaerator.
    pub g_cond: f64,

    // ---- secondary circuit ------------------------------------------------------------
    /// Feed pump speeds (0..1).
    pub feed_n: [f64; 4],
    /// Deaerator level [m].
    pub l_deaer: f64,
    /// Deaerator pressure [Pa].
    pub p_deaer: f64,
    /// Feedwater temperature [K].
    pub t_fw: f64,

    // ---- turbogenerators ------------------------------------------------------------------
    /// Shaft speeds [rad/s].
    pub omega: [f64; 2],
    /// Player stop-valve switches.
    pub tsv_open: [bool; 2],
    /// Breaker states (true = synchronised to grid).
    pub breaker: [bool; 2],
    /// Turbine trip latches.
    pub trip: [bool; 2],
    /// Condenser vacuum (0..1).
    pub vacuum: f64,
    /// Mechanical shaft power [W].
    pub p_mech: [f64; 2],
    /// Electrical output [W] (zero unless breaker closed).
    pub p_elec: [f64; 2],
    /// Remaining sync-failure annunciation time [s].
    pub sync_fail_t: f64,

    // ---- plant flags -------------------------------------------------------------------------
    /// Fuel damage latched (melt threshold exceeded): degraded cooling + leak.
    pub fuel_damage: bool,
    /// Current annunciator bit-set (see `AL_*` constants).
    pub alarms: u32,
}

impl Default for ReactorState {
    fn default() -> Self {
        Self::new()
    }
}

impl ReactorState {
    /// Neutral, all-zero state (constructors in `reactor` layer it further).
    pub fn new() -> Self {
        ReactorState {
            t: 0.0,
            n: 1.0e-8,
            c_prec: [0.0; 6],
            decay_heat: [0.0; 3],
            i135: 0.0,
            xe135: 0.0,
            rho: -0.1,
            rho_rod: 0.0,
            rho_dop: 0.0,
            rho_void: 0.0,
            rho_cool: 0.0,
            rho_graph: 0.0,
            rho_xe: 0.0,
            period_s: 9999.0,
            dnln_rate: 0.0,
            rod_x: [1.0; 4],
            az_active: false,
            last_az5: false,
            ar_auto: false,
            ar_setpoint_rel: 0.0,
            ar_integral: 0.0,
            bruk_integral: 0.0,
            fw_integral: 0.0,
            orm: 211.0,
            t_fuel: 293.0,
            t_graph: 293.0,
            h_node: [8.4e4; 4],
            t_node: [293.0; 4],
            x_node: [0.0; 4],
            a_node: [0.0; 4],
            void_core: 0.0,
            x_exit: 0.0,
            t_cool_avg: 293.0,
            t_in: 293.0,
            q_fuel_cool: 0.0,
            q_graph_cool: 0.0,
            p_drum: 0.105e6,
            l_drum: 1.2,
            h_dw: 8.4e4,
            relief_open: false,
            flow: 0.0,
            mcp_n: [0.0; 8],
            g_steam_prod: 0.0,
            g_turbine: 0.0,
            g_bypass: 0.0,
            g_relief: 0.0,
            g_leak: 0.0,
            g_fw: 0.0,
            g_cond: 0.0,
            feed_n: [0.0; 4],
            l_deaer: 1.0,
            p_deaer: 0.105e6,
            t_fw: 319.0,
            omega: [0.0; 2],
            tsv_open: [false; 2],
            breaker: [false; 2],
            trip: [false; 2],
            vacuum: 0.0,
            p_mech: [0.0; 2],
            p_elec: [0.0; 2],
            sync_fail_t: 0.0,
            fuel_damage: false,
            alarms: 0,
        }
    }
}

/// Annunciator bits. `alarms` is an instantaneous evaluation each sub-step;
/// latched conditions (AZ, trips, damage, relief) are represented both here
/// and as explicit state flags.
pub mod alm {
    pub const AZ_ACTIVE: u32 = 1 << 0;
    pub const FUEL_DAMAGE: u32 = 1 << 1;
    pub const PERIOD_SHORT: u32 = 1 << 2;
    pub const POWER_HIGH: u32 = 1 << 3;
    pub const ORM_LOW: u32 = 1 << 4;
    pub const ORM_CRITICAL: u32 = 1 << 5;
    pub const DRUM_LVL_LO: u32 = 1 << 6;
    pub const DRUM_LVL_HI: u32 = 1 << 7;
    pub const DRUM_LVL_CRIT: u32 = 1 << 8;
    pub const DRUM_P_HI: u32 = 1 << 9;
    pub const DRUM_P_LO: u32 = 1 << 10;
    pub const CORE_FLOW_LO: u32 = 1 << 11;
    pub const FW_MISMATCH: u32 = 1 << 12;
    pub const DEAERATOR_LO: u32 = 1 << 13;
    pub const VACUUM_LO: u32 = 1 << 14;
    pub const TURB_TRIP: u32 = 1 << 15;
    pub const OVERSPEED: u32 = 1 << 16;
    pub const SYNC_FAIL: u32 = 1 << 17;
    pub const VOID_HI: u32 = 1 << 18;
    pub const FUEL_TEMP_HI: u32 = 1 << 19;
    pub const GRAPHITE_HI: u32 = 1 << 20;
    pub const RELIEF_OPEN: u32 = 1 << 21;
    /// Aggregate of immediately-dangerous conditions (HUD turns red).
    pub const PLANT_CRITICAL: u32 = 1 << 22;
}

/// Human-readable annunciator text for the HUD ticker.
pub fn alarm_name(bit: u32) -> Option<&'static str> {
    Some(match bit {
        alm::AZ_ACTIVE => "AZ-5 EMERGENCY PROTECTION ACTUATED",
        alm::FUEL_DAMAGE => "FUEL ASSEMBLY DAMAGE — CHANNEL INTEGRITY LOST",
        alm::PERIOD_SHORT => "REACTOR PERIOD SHORT",
        alm::POWER_HIGH => "REACTOR POWER HIGH",
        alm::ORM_LOW => "OPERATIONAL REACTIVITY MARGIN LOW",
        alm::ORM_CRITICAL => "OPERATIONAL REACTIVITY MARGIN CRITICAL",
        alm::DRUM_LVL_LO => "SEPARATOR DRUM LEVEL LOW",
        alm::DRUM_LVL_HI => "SEPARATOR DRUM LEVEL HIGH",
        alm::DRUM_LVL_CRIT => "SEPARATOR DRUM LEVEL CRITICAL",
        alm::DRUM_P_HI => "SEPARATOR DRUM PRESSURE HIGH",
        alm::DRUM_P_LO => "SEPARATOR DRUM PRESSURE LOW",
        alm::CORE_FLOW_LO => "PRIMARY CIRCUIT FLOW LOW",
        alm::FW_MISMATCH => "FEEDWATER FLOW MISMATCH",
        alm::DEAERATOR_LO => "DEAERATOR LEVEL LOW",
        alm::VACUUM_LO => "CONDENSER VACUUM LOW",
        alm::TURB_TRIP => "TURBINE GENERATOR TRIP",
        alm::OVERSPEED => "TURBINE OVERSPEED",
        alm::SYNC_FAIL => "SYNCHRONISER: SPEED MISMATCH",
        alm::VOID_HI => "CORE VOID FRACTION HIGH",
        alm::FUEL_TEMP_HI => "FUEL TEMPERATURE HIGH",
        alm::GRAPHITE_HI => "GRAPHITE STACK TEMPERATURE HIGH",
        alm::RELIEF_OPEN => "MAIN SAFETY VALVES OPEN",
        alm::PLANT_CRITICAL => "*** PLANT IN CRITICAL CONDITION ***",
        _ => return None,
    })
}

/// Plant status flag bits (HUD-side, mirrors latched booleans).
pub mod flags {
    pub const FUEL_DAMAGE: u32 = 1;
    pub const AZ_ACTIVE: u32 = 2;
    pub const RELIEF_OPEN: u32 = 4;
}

/// TG status bit-pack: bits 0..2 = TSV1/breaker1/trip1, bits 3..5 = TG2.
pub mod tg {
    pub const TSV1: u32 = 1 << 0;
    pub const BRK1: u32 = 1 << 1;
    pub const TRIP1: u32 = 1 << 2;
    pub const TSV2: u32 = 1 << 3;
    pub const BRK2: u32 = 1 << 4;
    pub const TRIP2: u32 = 1 << 5;
}

/// Fixed-layout telemetry snapshot (f32/u32 only, no padding) designed for
/// zero-copy upload to a GPU uniform/storage buffer for the HUD layer.
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(C)]
pub struct Telemetry {
    pub t: f32,
    pub n_rel: f32,
    pub p_fission_mw: f32,
    pub p_decay_mw: f32,
    pub p_thermal_mw: f32,
    pub p_electric_mw: f32,
    pub mwe_tg1: f32,
    pub mwe_tg2: f32,
    pub rpm_tg1: f32,
    pub rpm_tg2: f32,
    pub period_s: f32,
    pub reactivity_pcm: f32,
    pub rho_rod_pcm: f32,
    pub rho_doppler_pcm: f32,
    pub rho_void_pcm: f32,
    pub rho_coolant_pcm: f32,
    pub rho_graphite_pcm: f32,
    pub rho_xenon_pcm: f32,
    pub void_frac: f32,
    pub exit_quality: f32,
    pub core_flow_kgs: f32,
    pub inlet_temp_c: f32,
    pub coolant_temp_c: f32,
    pub fuel_temp_c: f32,
    pub graphite_temp_c: f32,
    pub drum_press_mpa: f32,
    pub drum_level_m: f32,
    pub steam_prod_kgs: f32,
    pub steam_out_kgs: f32,
    pub bypass_kgs: f32,
    pub relief_kgs: f32,
    pub feedwater_kgs: f32,
    pub feedwater_temp_c: f32,
    pub deaerator_level_pct: f32,
    pub deaerator_press_mpa: f32,
    pub condensate_kgs: f32,
    pub mcp_speed_avg: f32,
    pub orm_rods: f32,
    pub rod_rr: f32,
    pub rod_ar: f32,
    pub rod_az: f32,
    pub rod_usp: f32,
    pub ar_setpoint_rel: f32,
    pub vacuum_pct: f32,
    pub mcp_mask: u32,
    pub feed_pump_mask: u32,
    pub tg_state: u32,
    pub alarms: u32,
    pub flags: u32,
    pub ar_auto: u32,
}

// 45 × f32 + 5 × u32 = 50 words.
const TELEMETRY_WORDS: usize = 50;

impl Default for Telemetry {
    fn default() -> Self {
        // SAFETY: Telemetry is #[repr(C)] and consists solely of f32/u32, so
        // the all-zero bit pattern is a valid value (0.0 / 0).
        unsafe { std::mem::zeroed() }
    }
}

impl Telemetry {
    /// Total size in bytes — asserted equal to `4 * TELEMETRY_WORDS` in tests.
    pub const SIZE: usize = TELEMETRY_WORDS * 4;

    /// Byte view of the snapshot for buffer uploads (no copy, no serialisation).
    pub fn as_bytes(&self) -> &[u8] {
        debug_assert_eq!(std::mem::size_of::<Self>(), Self::SIZE);
        // SAFETY: #[repr(C)] POD of f32/u32 — any byte pattern is initialised
        // memory and every field is Copy.
        unsafe {
            std::slice::from_raw_parts(
                self as *const Self as *const u8,
                std::mem::size_of::<Self>(),
            )
        }
    }
}
