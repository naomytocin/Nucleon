//! Calibrated RBMK-1000 plant parameters.
//!
//! Every constant of the physics model lives here, SI units throughout.
//! [`RBMKParams::standard`] is the playable, "retrofitted" plant;
//! [`RBMKParams::legacy_1986`] is the meaner pre-accident configuration
//! (lower β_eff, stronger positive void coefficient, longer generation time).
//!
//! Calibration targets (each enforced somewhere in `tests.rs`):
//!
//! * all-rods-in cold shutdown margin ≈ −3 % Δk/k;
//! * equilibrium xenon worth ≈ −2 500 pcm at 100 % power;
//! * total control-rod worth ≈ −11.5 % Δk/k; nominal ORM ≈ 110 rod-equivalents;
//! * net power coefficient crosses zero near nominal power (positive below).

/// Complete parameter set for one plant simulation.
#[derive(Debug, Clone)]
pub struct RBMKParams {
    // ---- thermal rating ---------------------------------------------------
    /// Nominal fission+decay thermal power [W]. (RBMK-1000: 3200 MWt.)
    pub p_nominal_w: f64,
    /// Nominal gross electric output of both turbogenerators [W].
    pub p_electric_nominal_w: f64,

    // ---- point kinetics ---------------------------------------------------
    /// Prompt neutron generation time Λ [s] (graphite core: ~1 ms).
    pub gen_time: f64,
    /// Total effective delayed neutron fraction β_eff.
    pub beta_eff: f64,
    /// Delayed neutron fractions per group (Σ = `beta_eff`).
    pub beta_i: [f64; 6],
    /// Delayed precursor decay constants λ_i [1/s].
    pub lambda_i: [f64; 6],
    /// Intrinsic neutron source strength [normalized n/s] (start-up sources).
    pub source_n: f64,
    /// Hard cap on normalized fission power (numerical + gameplay guard).
    pub n_cap: f64,

    // ---- reactivity budget ------------------------------------------------
    /// Built-in core excess reactivity with all rods fully withdrawn [Δk/k].
    pub rho_excess: f64,
    /// Fuel temperature (Doppler) coefficient [Δk/k per K], linear form.
    pub alpha_doppler: f64,
    /// Doppler reference fuel temperature [K].
    pub t_ref_fuel: f64,
    /// Steam void coefficient [Δk/k per unit void fraction] — **positive**.
    pub alpha_void: f64,
    /// Pressure-scaling exponent for the void worth (low-pressure steam is
    /// voluminous; the per-void worth is damped near atmospheric).
    pub void_press_exp: f64,
    /// Floor of the void-worth pressure scaling factor.
    pub void_press_floor: f64,
    /// Void-coefficient power gain: multiplier at zero power.
    pub void_gain_hi: f64,
    /// Void-coefficient power gain: multiplier at ≥100 % power.
    pub void_gain_lo: f64,
    /// Graphite stack temperature coefficient [Δk/k per K] (slow, positive).
    pub alpha_graphite: f64,
    /// Graphite reference temperature [K].
    pub t_ref_graphite: f64,
    /// Subcooled coolant temperature coefficient [Δk/k per K] (positive).
    pub alpha_coolant: f64,
    /// Coolant reference temperature [K] (cold refuelling floor).
    pub t_ref_coolant: f64,

    // ---- xenon-135 / iodine-135 -------------------------------------------
    /// I-135 decay constant [1/s] (t½ = 6.57 h).
    pub lambda_i135: f64,
    /// Xe-135 decay constant [1/s] (t½ = 9.17 h).
    pub lambda_xe135: f64,
    /// Direct Xe-135 fission yield relative to I-135 yield (γ_X/γ_I).
    pub xe_direct_yield: f64,
    /// Neutron burnout rate of Xe-135 at 100 % flux, σφ₀ [1/s].
    pub xe_burnout_rate: f64,
    /// Equilibrium xenon reactivity worth at 100 % power [Δk/k].
    pub w_xenon: f64,

    // ---- decay heat ---------------------------------------------------------
    /// Decay-heat group fractions of steady fission power (Σ ≈ 0.065).
    pub decay_frac: [f64; 3],
    /// Decay-heat group time constants [s].
    pub decay_tau: [f64; 3],

    // ---- control rods -------------------------------------------------------
    /// Inserted-worth scale per group [Δk/k]: [RR, AR, AZ, USP]. Σ = 0.115.
    pub rod_worth: [f64; 4],
    /// Graphite-displacer tip-bump amplitude per group [Δk/k] (positive scram).
    pub rod_tip_amp: [f64; 4],
    /// Normal drive speed per group [fraction of core height per second].
    pub rod_speed: [f64; 4],
    /// AZ-5 scram insertion speed [fraction/s] (full travel in ~18 s).
    pub rod_speed_scram: f64,
    /// Length of the bottom water gap displaced by the graphite tip,
    /// as a fraction of the S-curve travel domain.
    pub rod_tip_zone: f64,
    /// Automatic regulator (AR) proportional gain on log-power error.
    pub ar_kp: f64,
    /// AR integral gain [1/s].
    pub ar_ki: f64,
    /// AR drive speed [fraction/s] in automatic mode.
    pub ar_speed: f64,
    /// AR deadband on log-power error.
    pub ar_deadband: f64,

    // ---- fuel & graphite thermals -------------------------------------------
    /// Fuel node heat capacity [J/K] (~200 t UO₂).
    pub c_fuel: f64,
    /// Graphite stack heat capacity [J/K] (~1700 t).
    pub c_graphite: f64,
    /// Fuel→coolant conductance at nominal flow, zero void [W/K].
    pub g_fuel_0: f64,
    /// Conductance loss per unit void fraction (boiling deterioration).
    pub g_fuel_void_loss: f64,
    /// Conductance multiplier floor at full void.
    pub g_fuel_void_floor: f64,
    /// Conductance gain from forced flow: `0.25 + g·(ṁ/ṁ_nom)`.
    pub g_fuel_flow_gain: f64,
    /// Conductance multiplier floor at zero flow.
    pub g_fuel_flow_floor: f64,
    /// Conductance multiplier ceiling.
    pub g_fuel_flow_ceiling: f64,
    /// Fuel→graphite gap conductance [W/K].
    pub g_gap: f64,
    /// Graphite→coolant conductance [W/K].
    pub g_graphite: f64,
    /// Fuel temperature above which fuel damage is latched [K] (UO₂ melt).
    pub t_fuel_damage: f64,
    /// Fraction of fission energy deposited in the fuel (rest in graphite).
    pub fuel_share: f64,
    /// Fraction of decay heat deposited in the fuel.
    pub decay_to_fuel: f64,

    // ---- coolant channels (1D, 4 axial nodes) -------------------------------
    /// Nominal core coolant mass flow [kg/s].
    pub m_flow_nom: f64,
    /// Total coolant mass inside the core [kg].
    pub m_water_core: f64,
    /// Per-node coolant mass floor as void collapses inventory [kg].
    pub node_mass_floor: f64,
    /// Node mass loss per unit node void fraction.
    pub node_void_mass_frac: f64,
    /// Water specific heat at 300 K [J/(kg·K)] (linear in T, see `steam`).
    pub cp_water_base: f64,
    /// Water specific heat slope [J/(kg·K²)].
    pub cp_water_slope: f64,
    /// Axial heat-deposition shape (Σ = 1).
    pub heat_shape: [f64; 4],
    /// Axial neutron-importance weights for core-average void (Σ = 1).
    pub void_weight: [f64; 4],
    /// Pump-curve flow exponent: `ṁ ∝ (Σn/n_ref)^flow_exp`.
    pub flow_exp: f64,
    /// Natural-circulation fraction of nominal flow (fully developed).
    pub nat_circ_frac: f64,
    /// Graphite temperature rise over which natural circulation develops [K].
    pub nat_circ_span: f64,
    /// Clamp on channel exit quality (dryout guard).
    pub quality_max: f64,

    // ---- main circulation pumps (8, 6 normally running) ---------------------
    /// Reference pump count for the flow curve.
    pub mcp_ref_count: f64,
    /// Pump run-up time constant [s] (large flywheel).
    pub mcp_start_tau: f64,
    /// Pump coast-down time constant [s].
    pub mcp_coast_tau: f64,

    // ---- feedwater & deaerator ----------------------------------------------
    /// Feedwater pump capacity [kg/s] each.
    pub feed_pump_cap: f64,
    /// Feed pump run-up time constant [s].
    pub feed_start_tau: f64,
    /// Feed pump coast-down time constant [s].
    pub feed_coast_tau: f64,
    /// Drum-level controller proportional gain [1/m].
    pub fw_kp: f64,
    /// Drum-level controller integral gain [1/(m·s)].
    pub fw_ki: f64,
    /// Drum-level controller steam-flow feedforward fraction.
    pub fw_ff: f64,
    /// Deaerator nominal pressure [Pa].
    pub deaer_p_nom: f64,
    /// Deaerator nominal level [m].
    pub deaer_level_nom: f64,
    /// Deaerator pressure relaxation time constant [s].
    pub deaer_tau: f64,
    /// Deaerator storage area [m²].
    pub deaer_area: f64,
    /// Condensate pump capacity [kg/s].
    pub condensate_cap: f64,
    /// Automatic make-up flow when the deaerator is low [kg/s].
    pub makeup_cap: f64,
    /// Deaerator level below which make-up starts [m].
    pub makeup_level: f64,
    /// Feed pumps lose suction below this deaerator level [m].
    pub feed_npsh_level: f64,

    // ---- steam drums (4, lumped) ---------------------------------------------
    /// Nominal drum pressure [Pa].
    pub p_drum_nom: f64,
    /// Drum water inventory (energy node) [kg] — 4 separators, lumped.
    pub m_drum_water: f64,
    /// Drum + secondary energy capacitance [J/Pa].
    pub drum_energy_cap: f64,
    /// Drum water-surface area (level response) [m²].
    pub drum_area: f64,
    /// Shrink/swell coefficient [m/Pa] (level rise per falling pressure).
    pub swell_coeff: f64,
    /// Main safety-valve opening pressure [Pa].
    pub relief_p_open: f64,
    /// Main safety-valve reseating pressure [Pa].
    pub relief_p_close: f64,
    /// Safety-valve combined capacity at nominal pressure [kg/s].
    pub relief_cap: f64,
    /// Nominal drum water level [m].
    pub level_nom: f64,
    /// Drum level range (0..`level_max`) [m].
    pub level_max: f64,

    // ---- turbogenerators (2 × 500 MW) ----------------------------------------
    /// Steam capacity of one TG at nominal pressure, wide-open valve [kg/s].
    pub tg_steam_cap: f64,
    /// Effective specific work extracted per kg of steam [J/kg] at nominal P.
    pub tg_work_jkg: f64,
    /// Shaft inertia of one TG line [kg·m²].
    pub tg_inertia: f64,
    /// Grid synchronous speed [rad/s] (3000 rpm @ 50 Hz).
    pub tg_omega0: f64,
    /// Generator efficiency.
    pub tg_gen_eff: f64,
    /// Shaft friction/windage loss at synchronous speed [W].
    pub tg_fric_w: f64,
    /// Overspeed trip threshold (fraction of ω₀).
    pub tg_overspeed: f64,
    /// Synchronisation speed window (fraction of ω₀).
    pub tg_sync_window: f64,
    /// BRU-K bypass-to-condenser capacity at nominal pressure [kg/s].
    pub bruk_cap: f64,
    /// BRU-K automatic pressure controller proportional gain [1/Pa].
    pub bruk_kp: f64,
    /// BRU-K automatic pressure controller integral gain [1/(Pa·s)].
    pub bruk_ki: f64,
    /// Condenser vacuum pull-down time constant [s].
    pub vacuum_tau: f64,
    /// Turbine efficiency multiplier floor at zero vacuum.
    pub vac_eff_floor: f64,

    // ---- automatic protections (bypassable by the senior engineer) -----------
    /// Drum level below which AZ-5 trips [m].
    pub trip_level_low: f64,
    /// Core flow fraction below which AZ-5 trips…
    pub trip_flow_frac: f64,
    /// …when fission power exceeds this fraction.
    pub trip_flow_power: f64,
    /// Fission power above which loss of both TGs trips AZ-5.
    pub trip_both_tg_power: f64,

    // ---- annunciator thresholds ----------------------------------------------
    /// Reactor period [s] below which the short-period alarm sounds (rising).
    pub alm_period: f64,
    /// Fission power fraction for the high-power alarm.
    pub alm_power_high: f64,
    /// ORM below which the margin alarm sounds [rod-equivalents].
    pub alm_orm_low: f64,
    /// ORM below which the critical-margin alarm sounds [rod-equivalents].
    pub alm_orm_crit: f64,
    /// Drum level low alarm [m].
    pub alm_level_lo: f64,
    /// Drum level critical-low alarm [m].
    pub alm_level_lo_crit: f64,
    /// Drum level high alarm [m].
    pub alm_level_hi: f64,
    /// Drum level critical-high alarm [m].
    pub alm_level_hi_crit: f64,
    /// Drum pressure high alarm [Pa].
    pub alm_p_hi: f64,
    /// Drum pressure low alarm (only when the core is hot) [Pa].
    pub alm_p_lo_hot: f64,
    /// "Hot core" graphite temperature for pressure-low gating [K].
    pub alm_hot_t: f64,
    /// Core flow low alarm [kg/s].
    pub alm_flow_lo: f64,
    /// Core void high alarm (fraction).
    pub alm_void_hi: f64,
    /// Fission power fraction gating the void alarm.
    pub alm_void_power: f64,
    /// Fuel temperature high alarm [K].
    pub alm_fuel_hi: f64,
    /// Graphite temperature high alarm [K].
    pub alm_graph_hi: f64,
    /// Condenser vacuum low alarm (fraction), only when a TG is synced.
    pub alm_vac_lo: f64,
}

impl Default for RBMKParams {
    fn default() -> Self {
        RBMKParams::standard()
    }
}

impl RBMKParams {
    /// Modernised, playable RBMK-1000 (retrofit-class void coefficient).
    pub fn standard() -> Self {
        // Classic U-235 thermal 6-group data, rescaled to β_eff.
        let beta_eff = 6.5e-3;
        let rel = [0.0331, 0.219, 0.196, 0.395, 0.1151, 0.042];
        let mut beta_i = [0.0; 6];
        for (b, r) in beta_i.iter_mut().zip(rel) {
            *b = beta_eff * r;
        }
        RBMKParams {
            p_nominal_w: 3.2e9,
            p_electric_nominal_w: 1.0e9,

            gen_time: 1.0e-3,
            beta_eff,
            beta_i,
            lambda_i: [0.0124, 0.0305, 0.111, 0.301, 1.14, 3.01],
            source_n: 1.0e-6,
            n_cap: 5.0,

            rho_excess: 4.5e-2,

            alpha_doppler: -1.6e-5,
            t_ref_fuel: 950.0,
            alpha_void: 2.2e-2,
            void_press_exp: 0.35,
            void_press_floor: 0.30,
            void_gain_hi: 1.7,
            void_gain_lo: 1.0,
            alpha_graphite: 3.0e-6,
            t_ref_graphite: 773.0,
            alpha_coolant: 4.0e-5,
            t_ref_coolant: 293.0,

            lambda_i135: 2.87e-5,
            lambda_xe135: 2.09e-5,
            xe_direct_yield: 0.0371,
            xe_burnout_rate: 1.06e-4,
            w_xenon: 0.1066,

            decay_frac: [0.015, 0.025, 0.025],
            decay_tau: [5.0, 100.0, 5000.0],

            rod_worth: [0.058, 0.008, 0.022, 0.012],
            rod_tip_amp: [9.0e-4, 1.2e-4, 6.0e-4, 1.8e-4],
            rod_speed: [0.03, 0.0286, 0.0, 0.03],
            rod_speed_scram: 0.0557,
            rod_tip_zone: 0.18,
            ar_kp: 4.0,
            ar_ki: 0.12,
            ar_speed: 0.05,
            ar_deadband: 0.003,

            c_fuel: 5.8e7,
            c_graphite: 1.2e9,
            g_fuel_0: 5.5e6,
            g_fuel_void_loss: 0.5,
            g_fuel_void_floor: 0.3,
            g_fuel_flow_gain: 0.75,
            g_fuel_flow_floor: 0.3,
            g_fuel_flow_ceiling: 1.1,
            g_gap: 3.0e5,
            g_graphite: 5.2e5,
            t_fuel_damage: 3073.0,
            fuel_share: 0.945,
            decay_to_fuel: 0.95,

            m_flow_nom: 10_000.0,
            m_water_core: 43_000.0,
            node_mass_floor: 2_000.0,
            node_void_mass_frac: 0.55,
            cp_water_base: 4_300.0,
            cp_water_slope: 2.6,
            heat_shape: [0.16, 0.27, 0.30, 0.27],
            void_weight: [0.14, 0.26, 0.30, 0.30],
            flow_exp: 0.85,
            nat_circ_frac: 0.045,
            nat_circ_span: 400.0,
            quality_max: 0.95,

            mcp_ref_count: 6.0,
            mcp_start_tau: 9.0,
            mcp_coast_tau: 16.0,

            feed_pump_cap: 480.0,
            feed_start_tau: 6.0,
            feed_coast_tau: 10.0,
            fw_kp: 2.0,
            fw_ki: 1.0,
            fw_ff: 1.0,
            deaer_p_nom: 0.69e6,
            deaer_level_nom: 1.0,
            deaer_tau: 60.0,
            deaer_area: 80.0,
            condensate_cap: 1_700.0,
            makeup_cap: 250.0,
            makeup_level: 0.45,
            feed_npsh_level: 0.25,

            p_drum_nom: 6.9e6,
            m_drum_water: 3.0e5,
            drum_energy_cap: 2.4e4,
            drum_area: 190.0,
            swell_coeff: 0.8e-6,
            relief_p_open: 7.35e6,
            relief_p_close: 7.0e6,
            relief_cap: 1_400.0,
            level_nom: 1.2,
            level_max: 2.4,

            tg_steam_cap: 830.0,
            tg_work_jkg: 660.0e3,
            tg_inertia: 6.08e7,
            tg_omega0: 314.159_265,
            tg_gen_eff: 0.985,
            tg_fric_w: 3.0e6,
            tg_overspeed: 1.12,
            tg_sync_window: 0.004,
            bruk_cap: 950.0,
            bruk_kp: 1.25e-5,
            bruk_ki: 5.0e-7,
            vacuum_tau: 90.0,
            vac_eff_floor: 0.7,

            trip_level_low: 0.30,
            trip_flow_frac: 0.35,
            trip_flow_power: 0.15,
            trip_both_tg_power: 0.25,

            alm_period: 20.0,
            alm_power_high: 1.05,
            alm_orm_low: 30.0,
            alm_orm_crit: 15.0,
            alm_level_lo: 0.60,
            alm_level_lo_crit: 0.35,
            alm_level_hi: 1.90,
            alm_level_hi_crit: 2.15,
            alm_p_hi: 7.30e6,
            alm_p_lo_hot: 1.50e6,
            alm_hot_t: 550.0,
            alm_flow_lo: 3_500.0,
            alm_void_hi: 0.65,
            alm_void_power: 0.30,
            alm_fuel_hi: 1_773.0,
            alm_graph_hi: 1_023.0,
            alm_vac_lo: 0.50,
        }
    }

    /// Pre-accident (1986) configuration: lower β_eff, stronger positive void
    /// coefficient, longer prompt generation time. Handle with respect.
    pub fn legacy_1986() -> Self {
        let mut p = Self::standard();
        p.beta_eff = 4.8e-3;
        let rel = [0.0331, 0.219, 0.196, 0.395, 0.1151, 0.042];
        for (b, r) in p.beta_i.iter_mut().zip(rel) {
            *b = p.beta_eff * r;
        }
        p.gen_time = 1.3e-3;
        p.alpha_void = 3.0e-2;
        p.void_gain_hi = 1.9;
        p.alpha_doppler = -1.3e-5;
        p
    }
}
