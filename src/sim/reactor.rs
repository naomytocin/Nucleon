//! The [`Reactor`] facade: deterministic stepping, reactivity budget,
//! thermal-hydraulic integration, protections, and plant constructors.

use crate::sim::kinetics;
use crate::sim::params::RBMKParams;
use crate::sim::rods;
use crate::sim::state::alm;
use crate::sim::state::flags;
use crate::sim::state::tg;
use crate::sim::state::{ControlInputs, ReactorState, Telemetry};
use crate::sim::steam::{self, sat};
use crate::sim::thermal;
use crate::sim::turbine;

/// Largest single `step()` chunk [s] — the internal loop splits anything
/// bigger (time acceleration) into chunks of at most this size.
const MAX_CHUNK: f64 = 0.25;
/// Hard ceiling on `dt` per call [s] (call in a loop for longer jumps).
const MAX_DT: f64 = 5.0;

/// An RBMK-1000 unit. Owns the parameter set and the mutable plant state.
///
/// The simulation is stepped with [`Reactor::step`]; visuals read
/// [`Reactor::tele`]. All heavy state is public for tooling and tests.
#[derive(Debug, Clone)]
pub struct Reactor {
    /// Plant parameters (calibration constants).
    pub p: RBMKParams,
    /// Mutable plant state.
    pub s: ReactorState,
}

impl Reactor {
    // =====================================================================
    // Constructors
    // =====================================================================

    /// Refuelling-floor cold shutdown: 22 °C, atmospheric drums, every rod in,
    /// pumps stopped, turbines offline. The tutorial's starting point.
    pub fn new_cold_shutdown(p: RBMKParams) -> Self {
        let mut s = ReactorState::new();
        s.n = 1.0e-8;
        s.c_prec = kinetics::precursors_at_equilibrium(&p, s.n);
        s.rod_x = [1.0; 4];
        s.t_fuel = 293.0;
        s.t_graph = 293.0;
        s.p_drum = 0.105e6;
        s.l_drum = p.level_nom;
        s.h_dw = 8.4e4;
        s.h_node = [8.4e4; 4];
        for t in s.t_node.iter_mut() {
            *t = steam::t_from_enthalpy(8.4e4, s.p_drum, p.cp_water_base, p.cp_water_slope);
        }
        s.t_cool_avg = s.t_node.iter().sum::<f64>() / 4.0;
        s.t_in = s.t_cool_avg;
        s.p_deaer = 0.105e6;
        s.t_fw = steam::sat(s.p_deaer).t_sat;
        s.l_deaer = p.deaer_level_nom;
        let mut r = Reactor { p, s };
        r.s.orm = rods::operational_reactivity_margin(&r.p, &r.s.rod_x);
        r.update_reactivity();
        r
    }

    /// Hot shutdown/standby: coolant at saturation, four MCPs running,
    /// condenser vacuum established, all rods (including AZ) inserted.
    pub fn new_hot_standby(p: RBMKParams) -> Self {
        let mut s = ReactorState::new();
        s.n = 1.0e-8;
        s.c_prec = kinetics::precursors_at_equilibrium(&p, s.n);
        s.rod_x = [1.0; 4];
        s.p_drum = 4.0e6;
        s.l_drum = p.level_nom;
        let sd = sat(s.p_drum);
        s.h_node = [sd.h_f; 4];
        s.t_node = [sd.t_sat; 4];
        s.t_cool_avg = sd.t_sat;
        s.t_in = sd.t_sat;
        s.t_fuel = sd.t_sat + 10.0;
        s.t_graph = sd.t_sat + 5.0;
        for i in 0..4 {
            s.mcp_n[i] = 1.0;
        }
        s.flow = thermal::core_flow(&s, &p);
        s.p_deaer = p.deaer_p_nom;
        s.t_fw = sat(p.deaer_p_nom).t_sat;
        s.l_deaer = p.deaer_level_nom;
        s.vacuum = 1.0;
        s.h_dw = sd.h_f;
        let mut r = Reactor { p, s };
        r.s.orm = rods::operational_reactivity_margin(&r.p, &r.s.rod_x);
        r.update_reactivity();
        r
    }

    /// Consistent steady state at `frac` of nominal *thermal* power:
    /// thermal nodes, channel profile, void, xenon/iodine, decay heat, drum
    /// pressure/level, pump speeds and rod bank all solved for criticality.
    ///
    /// Above 20 % power the turbogenerators are online, synchronised and
    /// loaded; below, steam is dumped through the BRU-K bypass. Use
    /// [`Reactor::suggested_controls`] to obtain a matching `ControlInputs`.
    pub fn new_steady_power(p: RBMKParams, frac: f64) -> Self {
        let frac = frac.clamp(0.005, 1.10);
        let p_th = frac * p.p_nominal_w;
        let decay_sum: f64 = p.decay_frac.iter().sum();
        let p_fiss = p_th / (1.0 + decay_sum);
        let n = p_fiss / p.p_nominal_w;
        let p_drum = 1.0e6 + 5.9e6 * (frac / 0.5).clamp(0.0, 1.0).powf(0.8);

        let mut s = ReactorState::new();
        s.n = n;
        s.c_prec = kinetics::precursors_at_equilibrium(&p, n);
        for j in 0..3 {
            s.decay_heat[j] = p.decay_frac[j] * p_fiss;
        }
        let (i135, xe135) = kinetics::xenon_at_equilibrium(&p, n);
        s.i135 = i135;
        s.xe135 = xe135;
        s.p_drum = p_drum;
        s.l_drum = p.level_nom;
        for i in 0..6 {
            s.mcp_n[i] = 1.0;
        }
        s.vacuum = 1.0;
        s.p_deaer = p.deaer_p_nom;
        s.t_fw = sat(p.deaer_p_nom).t_sat;
        s.ar_auto = true;
        s.ar_setpoint_rel = n;

        let sd = sat(p_drum);
        let h_fw = sat(p.deaer_p_nom).h_f;
        // Feedwater flow iterates to the loop's own fixed point: at steady
        // state it must exactly replace the steam produced in the channels.
        let mut g_fw = p_th / (sd.h_g - h_fw).max(1.0e3);
        let mut h_dw = sd.h_f;
        let decay_tot: f64 = s.decay_heat.iter().sum();

        // Fixed-point solve of fuel / graphite / channel profile / void.
        let mut t_cool = sd.t_sat;
        let mut t_fuel = sd.t_sat + 200.0;
        let mut t_graph = sd.t_sat + 150.0;
        let mut void_core = 0.0;
        let mut x_exit = 0.0;
        let mut t_in = sd.t_sat;

        for _ in 0..16 {
            s.t_graph = t_graph;
            s.flow = thermal::core_flow(&s, &p);
            let m = s.flow.max(1.0);
            let h_in = h_dw;
            t_in = steam::t_from_enthalpy(h_in, p_drum, p.cp_water_base, p.cp_water_slope);

            let void_mult = (1.0 - p.g_fuel_void_loss * void_core).max(p.g_fuel_void_floor);
            let flow_mult = (0.25 + p.g_fuel_flow_gain * (m / p.m_flow_nom))
                .clamp(p.g_fuel_flow_floor, p.g_fuel_flow_ceiling);
            let g_f = p.g_fuel_0 * void_mult * flow_mult;
            let g_g = p.g_graphite;

            // Steady two-node solve:
            //   q_fs = g_f (t_f − t_c) + g_gap (t_f − t_g)
            //   q_gs + g_gap (t_f − t_g) = g_g (t_g − t_c)
            let q_fs = p.fuel_share * p_fiss + p.decay_to_fuel * decay_tot;
            let q_gs = (1.0 - p.fuel_share) * p_fiss + (1.0 - p.decay_to_fuel) * decay_tot;
            let denom = (g_f + p.g_gap) - p.g_gap * p.g_gap / (g_g + p.g_gap);
            let numer = q_fs + g_f * t_cool + p.g_gap * (q_gs + g_g * t_cool) / (g_g + p.g_gap);
            t_fuel = numer / denom;
            t_graph = (q_gs + p.g_gap * t_fuel + g_g * t_cool) / (g_g + p.g_gap);

            let q_fc = g_f * (t_fuel - t_cool);
            let q_gc = g_g * (t_graph - t_cool);
            let q_cool = q_fc + q_gc;

            let mut h_prev = h_in;
            let mut t_sum = 0.0;
            let mut void_sum = 0.0;
            for k in 0..4 {
                let hk = (h_prev + p.heat_shape[k] * q_cool / m).clamp(2.0e4, 3.0e6);
                if hk < sd.h_f {
                    s.x_node[k] = 0.0;
                    s.a_node[k] = 0.0;
                    s.t_node[k] =
                        steam::t_from_enthalpy(hk, p_drum, p.cp_water_base, p.cp_water_slope);
                } else {
                    let x = ((hk - sd.h_f) / sd.h_fg).min(p.quality_max);
                    s.x_node[k] = x;
                    s.t_node[k] = sd.t_sat;
                    s.a_node[k] = thermal::void_from_quality(x, p_drum, sd.rho_f, sd.rho_g);
                }
                s.h_node[k] = hk;
                h_prev = hk;
                t_sum += s.t_node[k];
                void_sum += p.void_weight[k] * s.a_node[k];
                if k == 3 {
                    x_exit = s.x_node[k];
                }
            }
            t_cool = t_sum / 4.0;
            void_core = void_sum.clamp(0.0, 1.0);

            // Drum water mix + feedwater fixed point (g_fw = steam production).
            let g_ret = m * (1.0 - x_exit.max(0.0));
            let h_ret = if x_exit > 1.0e-9 { sd.h_f } else { s.h_node[3] };
            h_dw = (g_fw * h_fw + g_ret * h_ret) / (g_fw + g_ret).max(1.0);
            let g_new = m * x_exit.max(0.0);
            g_fw += 0.5 * (g_new - g_fw);
        }

        s.t_fuel = t_fuel.clamp(250.0, 6000.0);
        s.t_graph = t_graph.clamp(250.0, 3200.0);
        s.t_cool_avg = t_cool;
        s.t_in = t_in;
        s.void_core = void_core;
        s.x_exit = x_exit;
        s.h_dw = h_dw;

        s.g_steam_prod = s.flow * x_exit.max(0.0);
        s.g_fw = g_fw;
        s.g_cond = g_fw.min(p.condensate_cap);
        s.feed_n = [1.0; 4];
        let online = frac >= 0.2;
        if online {
            s.tsv_open = [true, true];
            s.g_turbine = g_fw;
            s.omega = [p.tg_omega0, p.tg_omega0];
            s.breaker = [true, true];
            let w_eff = p.tg_work_jkg * (p_drum / p.p_drum_nom).powf(0.6);
            let pm = g_fw / 2.0 * w_eff;
            s.p_mech = [pm, pm];
            s.p_elec = [(pm - p.tg_fric_w).max(0.0) * p.tg_gen_eff; 2];
        } else {
            s.g_bypass = g_fw;
        }

        // Rod bank solved for exact criticality.
        let mut r = Reactor { p, s };
        {
            let p = &r.p;
            let dop = p.alpha_doppler * (r.s.t_fuel - p.t_ref_fuel);
            let prel = (1.0 + decay_sum) * n;
            let gain = Self::void_gain(p, prel);
            let vr = p.alpha_void * gain * r.s.void_core;
            let cool = p.alpha_coolant * (r.s.t_in - p.t_ref_coolant);
            let gr = p.alpha_graphite * (r.s.t_graph - p.t_ref_graphite);
            let xe = -p.w_xenon * r.s.xe135;
            let need_rod = -(p.rho_excess + dop + vr + cool + gr + xe);
            let w_total: f64 = p.rod_worth.iter().sum();
            let f_target = ((-need_rod) / w_total).clamp(0.0, 1.0);
            let x0 = invert_worth_curve(f_target);
            r.s.rod_x = [x0; 4];
        }
        r.s.orm = rods::operational_reactivity_margin(&r.p, &r.s.rod_x);
        r.update_reactivity();

        // Settle-and-trim: let the fast states (drum water mix, controller
        // integrals, channel profile) relax, then re-trim the bank to exact
        // criticality so the state is genuinely stationary.
        let c = r.suggested_controls();
        for _ in 0..1800 {
            r.step(0.05, &c);
        }
        for _ in 0..3 {
            let rho_err = r.s.rho;
            let mut w_eff = 0.0;
            for (g, &x) in r.s.rod_x.iter().enumerate() {
                if g == rods::AZ {
                    continue; // the scram bank stays parked
                }
                let fp = 1.0 - (2.0 * std::f64::consts::PI * x).cos();
                w_eff += r.p.rod_worth[g] * fp;
            }
            let dx = (rho_err / w_eff.max(1.0e-6)).clamp(-0.05, 0.05);
            for (g, x) in r.s.rod_x.iter_mut().enumerate() {
                if g != rods::AZ {
                    *x = (*x + dx).clamp(0.0, 1.0);
                }
            }
            r.s.orm = rods::operational_reactivity_margin(&r.p, &r.s.rod_x);
            r.update_reactivity();
            for _ in 0..40 {
                r.step(0.05, &c);
            }
        }
        r
    }

    /// A `ControlInputs` frame consistent with a `new_steady_power` state:
    /// pumps, valves and regulator setpoints matching the solved condition.
    pub fn suggested_controls(&self) -> ControlInputs {
        let s = &self.s;
        let p = &self.p;
        let pr = (s.p_drum / p.p_drum_nom).max(0.0).powf(0.85);
        let mut c = ControlInputs::default();
        for i in 0..8 {
            c.mcp_run[i] = s.mcp_n[i] > 0.5;
        }
        c.feed_pump_run = [true; 4];
        c.feed_valve_auto = true;
        c.bruk_auto = true;
        c.bruk_setpoint_mpa = s.p_drum / 1.0e6;
        c.tsv_open = s.tsv_open;
        if pr > 1.0e-3 {
            let u = ((s.g_turbine + s.g_bypass) / 2.0 / (p.tg_steam_cap * pr)).clamp(0.0, 1.0);
            c.gvp = [u, u];
        }
        c.breaker_close = s.breaker;
        c.condensate_pumps = true;
        c.circulating_water = true;
        c.ar_auto = s.ar_auto;
        c.ar_setpoint_rel = s.ar_setpoint_rel.max(1.0e-6);
        c
    }

    // =====================================================================
    // Stepping
    // =====================================================================

    /// Advance the plant by `dt` seconds. Deterministic and chunked: internally
    /// splits into ≤ 0.25 s chunks, each further split into sub-steps sized by
    /// the prompt-kinetics rate. `dt` is clamped to [0, 5] s per call.
    pub fn step(&mut self, dt: f64, c: &ControlInputs) {
        let mut rem = dt.clamp(0.0, MAX_DT);
        while rem > 1.0e-9 {
            let chunk = rem.min(MAX_CHUNK);
            let n_sub = self.substep_count(chunk);
            let h = chunk / n_sub as f64;
            for _ in 0..n_sub {
                self.substep(h, c);
            }
            rem -= chunk;
        }
    }

    fn substep_count(&self, chunk: f64) -> u32 {
        // Dormant, deeply subcritical core: kinetics jumps to the exact
        // source-driven equilibrium, so coarse sub-steps are exact too.
        if self.s.n < 1.0e-6 && self.s.rho < 0.0 {
            return ((chunk / 0.1).ceil() as u32).clamp(1, 64);
        }
        let rate = ((self.s.rho - self.p.beta_eff) / self.p.gen_time).abs().max(1.0);
        let h_max = (0.35 / rate).clamp(2.0e-3, 1.0 / 120.0);
        ((chunk / h_max).ceil() as u32).clamp(1, 512)
    }

    fn substep(&mut self, h: f64, c: &ControlInputs) {
        self.step_controls(h, c);
        rods::drive(&mut self.s, &self.p, h, c);
        self.update_reactivity();
        kinetics::step(&mut self.s, &self.p, h);
        self.step_thermal(h, c);
        turbine::step(&mut self.s, &self.p, h, c);
        self.step_safety();
        self.s.t += h;
    }

    // =====================================================================
    // Controls & protections
    // =====================================================================

    /// True when any bypassable automatic AZ-5 cause is present.
    fn protection_demand(&self) -> bool {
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

    fn step_controls(&mut self, h: f64, c: &ControlInputs) {
        let p = &self.p;
        let demand = self.protection_demand();
        let s = &mut self.s;

        // --- protections & AZ latch -----------------------------------------
        if !s.az_active && !c.interlocks_bypass && demand {
            s.az_active = true;
        }

        // --- mirror discrete switch state -------------------------------------
        s.tsv_open = c.tsv_open;
        s.ar_auto = c.ar_auto;
        s.ar_setpoint_rel = c.ar_setpoint_rel;

        // --- main circulation pumps -------------------------------------------
        for i in 0..8 {
            let target = if c.mcp_run[i] { 1.0 } else { 0.0 };
            let tau = if target > s.mcp_n[i] {
                p.mcp_start_tau
            } else {
                p.mcp_coast_tau
            };
            s.mcp_n[i] = (s.mcp_n[i] + (target - s.mcp_n[i]) * h / tau).clamp(0.0, 1.0);
        }
        s.flow = thermal::core_flow(s, p);

        // --- feed pumps --------------------------------------------------------
        for i in 0..4 {
            let target = if c.feed_pump_run[i] { 1.0 } else { 0.0 };
            let tau = if target > s.feed_n[i] {
                p.feed_start_tau
            } else {
                p.feed_coast_tau
            };
            s.feed_n[i] = (s.feed_n[i] + (target - s.feed_n[i]) * h / tau).clamp(0.0, 1.0);
        }

        // --- steam offtake -------------------------------------------------------
        let pr = (s.p_drum / p.p_drum_nom).max(0.0);
        let pr085 = pr.powf(0.85);
        s.g_turbine = 0.0;
        for i in 0..2 {
            if c.tsv_open[i] && !s.trip[i] {
                s.g_turbine += c.gvp[i].clamp(0.0, 1.0) * p.tg_steam_cap * pr085;
            }
        }

        let bruk_u = if c.bruk_auto {
            let set = c.bruk_setpoint_mpa.max(0.08) * 1.0e6;
            let err = s.p_drum - set;
            s.bruk_integral = (s.bruk_integral + h * p.bruk_ki * err).clamp(-0.5, 1.2);
            (p.bruk_kp * err + s.bruk_integral).clamp(0.0, 1.0)
        } else {
            s.bruk_integral = 0.0;
            c.bruk_valve.clamp(0.0, 1.0)
        };
        let vac_ok = (0.2 + 0.8 * s.vacuum).min(1.0);
        s.g_bypass = bruk_u * p.bruk_cap * pr085 * vac_ok;

        if s.p_drum > p.relief_p_open {
            s.relief_open = true;
        } else if s.p_drum < p.relief_p_close {
            s.relief_open = false;
        }
        s.g_relief = if s.relief_open { p.relief_cap * pr } else { 0.0 };
        s.g_leak = if s.fuel_damage { 500.0 * pr } else { 0.0 };

        // --- feedwater ------------------------------------------------------------
        let steam_demand = s.g_turbine + s.g_bypass + s.g_relief + s.g_leak;
        let avail: f64 = s.feed_n.iter().sum::<f64>() * p.feed_pump_cap;
        let npsh_ok = s.l_deaer > p.feed_npsh_level;
        let u_fw = if !npsh_ok {
            0.0
        } else if c.feed_valve_auto {
            let err = p.level_nom - s.l_drum;
            s.fw_integral = (s.fw_integral + h * p.fw_ki * err).clamp(-0.4, 1.2);
            let ff = if avail > 1.0 {
                p.fw_ff * steam_demand / avail
            } else {
                0.0
            };
            (p.fw_kp * err + s.fw_integral + ff).clamp(0.0, 1.0)
        } else {
            s.fw_integral = 0.0;
            c.feed_valve.clamp(0.0, 1.0)
        };
        s.g_fw = u_fw * avail;
    }

    // =====================================================================
    // Reactivity
    // =====================================================================

    /// Evaluate the full reactivity budget from the current plant state.
    pub fn update_reactivity(&mut self) {
        let p = &self.p;
        let s = &mut self.s;

        let mut rod = 0.0;
        for g in 0..rods::GROUPS {
            rod += rods::group_reactivity(&p, g, s.rod_x[g]);
        }
        let dop = p.alpha_doppler * (s.t_fuel - p.t_ref_fuel);
        let prel = (1.0 + p.decay_frac.iter().sum::<f64>()) * s.n;
        let gain = Self::void_gain(&p, prel);
        // Void worth scales with pressure: at atmospheric, steam displaces
        // volume violently but the worth per unit void is far lower than at
        // nominal. Without this, cold heatup is unplayably twitchy.
        let press_fac = (s.p_drum / p.p_drum_nom)
            .clamp(0.0, 1.0)
            .powf(p.void_press_exp)
            .max(p.void_press_floor);
        let vr = p.alpha_void * gain * press_fac * s.void_core;
        // Subcooled-water absorption: scales with inlet temperature only.
        // The water→void transition itself is owned by `rho_void` — fading
        // this term with void would double-count the absorption loss.
        let cool = p.alpha_coolant * (s.t_in - p.t_ref_coolant);
        let gr = p.alpha_graphite * (s.t_graph - p.t_ref_graphite);
        let xe = -p.w_xenon * s.xe135;

        s.rho_rod = rod;
        s.rho_dop = dop;
        s.rho_void = vr;
        s.rho_cool = cool;
        s.rho_graph = gr;
        s.rho_xe = xe;
        s.rho = (p.rho_excess + rod + dop + vr + cool + gr + xe).clamp(-0.2, 0.15);
    }

    /// Void-coefficient power gain multiplier (more positive at low power).
    fn void_gain(p: &RBMKParams, p_rel: f64) -> f64 {
        let x = p_rel.clamp(0.0, 1.0);
        (p.void_gain_hi - (p.void_gain_hi - p.void_gain_lo) * x)
            .clamp(p.void_gain_lo, p.void_gain_hi)
    }

    // =====================================================================
    // Thermal-hydraulics
    // =====================================================================

    fn step_thermal(&mut self, h: f64, c: &ControlInputs) {
        let p = &self.p;
        let s = &mut self.s;

        // ---- power ----------------------------------------------------------
        let p_fission = s.n * p.p_nominal_w;
        let p_decay = kinetics::decay_total(s);
        let _p_th = p_fission + p_decay;

        // ---- coolant inlet ---------------------------------------------------
        // The downcomer draws drum water; feedwater has already been mixed
        // into that water by the drum node below.
        let sd = sat(s.p_drum);
        let m = s.flow.max(1.0);
        let h_fw = sat(s.p_deaer).h_f;
        s.t_fw = sat(s.p_deaer).t_sat;
        let h_in = s.h_dw;
        s.t_in = steam::t_from_enthalpy(h_in, s.p_drum, p.cp_water_base, p.cp_water_slope);

        // ---- fuel & graphite nodes ---------------------------------------------
        let cool_fac = thermal::fuel_cooling_factor(s, p);
        let g_f = p.g_fuel_0 * cool_fac * if s.fuel_damage { 0.55 } else { 1.0 };
        let q_fc = g_f * (s.t_fuel - s.t_cool_avg);
        let q_gap = p.g_gap * (s.t_fuel - s.t_graph);
        let q_gc = p.g_graphite * (s.t_graph - s.t_cool_avg);

        let q_fuel_src = p.fuel_share * p_fission + p.decay_to_fuel * p_decay;
        let q_graph_src = (1.0 - p.fuel_share) * p_fission + (1.0 - p.decay_to_fuel) * p_decay;

        s.t_fuel = (s.t_fuel + h * (q_fuel_src - q_fc - q_gap) / p.c_fuel).clamp(250.0, 6000.0);
        s.t_graph = (s.t_graph + h * (q_graph_src + q_gap - q_gc) / p.c_graphite)
            .clamp(250.0, 3200.0);
        s.q_fuel_cool = q_fc;
        s.q_graph_cool = q_gc;

        // ---- channel nodes ---------------------------------------------------------
        let q_cool = q_fc + q_gc;
        let mut h_prev = h_in;
        for k in 0..4 {
            let q_k = p.heat_shape[k] * q_cool;
            let m_k = thermal::node_mass(p, s.a_node[k]);
            let dh = (m * (h_prev - s.h_node[k]) + q_k) / m_k;
            s.h_node[k] = (s.h_node[k] + h * dh).clamp(2.0e4, 3.0e6);
            h_prev = s.h_node[k];
        }

        let mut t_sum = 0.0;
        let mut void_sum = 0.0;
        for k in 0..4 {
            let hk = s.h_node[k];
            if hk < sd.h_f {
                s.x_node[k] = 0.0;
                s.a_node[k] = 0.0;
                s.t_node[k] =
                    steam::t_from_enthalpy(hk, s.p_drum, p.cp_water_base, p.cp_water_slope);
            } else {
                let x = ((hk - sd.h_f) / sd.h_fg).min(p.quality_max);
                s.x_node[k] = x;
                s.t_node[k] = sd.t_sat;
                s.a_node[k] = thermal::void_from_quality(x, s.p_drum, sd.rho_f, sd.rho_g);
            }
            t_sum += s.t_node[k];
            void_sum += p.void_weight[k] * s.a_node[k];
        }
        s.t_cool_avg = t_sum / 4.0;
        s.void_core = void_sum.clamp(0.0, 1.0);
        s.x_exit = s.x_node[3];
        s.g_steam_prod = m * s.x_exit.max(0.0);

        // ---- steam drum: water node, steam space, level ------------------------------
        let g_out = s.g_turbine + s.g_bypass + s.g_relief + s.g_leak;
        let prod = s.g_steam_prod;
        let g_ret = m * (1.0 - s.x_exit.max(0.0));
        let h_ret = if s.x_exit > 1.0e-9 { sd.h_f } else { s.h_node[3] };
        // Steam offtake exceeding production must flash off the drum water.
        let g_evap = (g_out - prod).max(0.0);
        let dh_dw = (s.g_fw * (h_fw - s.h_dw)
            + g_ret * (h_ret - s.h_dw)
            - g_evap * (sd.h_g - s.h_dw))
            / p.m_drum_water;
        s.h_dw = (s.h_dw + h * dh_dw).clamp(2.0e4, sd.h_f * 1.02);

        // Steam-space pressure: production vs offtake, latent-heat scaled.
        let dp_dt = (prod - g_out) * sd.h_g / p.drum_energy_cap;
        s.p_drum = (s.p_drum + h * dp_dt).clamp(0.08e6, 9.6e6);
        let dl_dt = (s.g_fw - g_out) / p.drum_area - p.swell_coeff * dp_dt;
        s.l_drum = (s.l_drum + h * dl_dt).clamp(0.0, p.level_max);

        // ---- deaerator / condensate ------------------------------------------------------
        s.g_cond = if c.condensate_pumps {
            (s.g_turbine + s.g_bypass).min(p.condensate_cap)
        } else {
            0.0
        };
        let makeup = if s.l_deaer < p.makeup_level && c.condensate_pumps {
            p.makeup_cap
        } else {
            0.0
        };
        s.l_deaer = (s.l_deaer + h * (s.g_cond + makeup - s.g_fw) / p.deaer_area).clamp(0.0, 1.6);
        let p_target = if c.condensate_pumps {
            p.deaer_p_nom
        } else {
            0.05e6
        };
        s.p_deaer = (s.p_deaer + (p_target - s.p_deaer) * h / p.deaer_tau).clamp(0.02e6, 1.0e6);

        // ---- fuel damage latch ---------------------------------------------------------------
        if !s.fuel_damage && (s.t_fuel > p.t_fuel_damage || s.n >= p.n_cap - 0.2) {
            s.fuel_damage = true;
        }
    }

    // =====================================================================
    // Protections & annunciators
    // =====================================================================

    fn step_safety(&mut self) {
        let p = &self.p;
        let s = &mut self.s;

        let mut a = 0u32;
        if s.az_active {
            a |= alm::AZ_ACTIVE;
        }
        if s.fuel_damage {
            a |= alm::FUEL_DAMAGE | alm::PLANT_CRITICAL;
        }
        if s.n > 1.0e-4 && s.period_s > 0.0 && s.period_s < p.alm_period {
            a |= alm::PERIOD_SHORT;
        }
        if s.n > p.alm_power_high {
            a |= alm::POWER_HIGH;
        }
        if s.orm < p.alm_orm_crit {
            a |= alm::ORM_LOW | alm::ORM_CRITICAL;
        } else if s.orm < p.alm_orm_low {
            a |= alm::ORM_LOW;
        }
        if s.l_drum < p.alm_level_lo_crit {
            a |= alm::DRUM_LVL_LO | alm::DRUM_LVL_CRIT;
        } else if s.l_drum < p.alm_level_lo {
            a |= alm::DRUM_LVL_LO;
        }
        if s.l_drum > p.alm_level_hi_crit {
            a |= alm::DRUM_LVL_HI | alm::DRUM_LVL_CRIT;
        } else if s.l_drum > p.alm_level_hi {
            a |= alm::DRUM_LVL_HI;
        }
        if s.p_drum > p.alm_p_hi {
            a |= alm::DRUM_P_HI;
        }
        if s.p_drum < p.alm_p_lo_hot && s.t_graph > p.alm_hot_t {
            a |= alm::DRUM_P_LO;
        }
        if s.n > p.trip_flow_power && s.flow < p.alm_flow_lo {
            a |= alm::CORE_FLOW_LO;
        }
        let steam_demand = (s.g_turbine + s.g_bypass + s.g_relief).max(1.0);
        if s.n > 0.2 && s.g_fw < 0.5 * steam_demand {
            a |= alm::FW_MISMATCH;
        }
        if s.l_deaer < 0.3 {
            a |= alm::DEAERATOR_LO;
        }
        if (s.breaker[0] || s.breaker[1]) && s.vacuum < p.alm_vac_lo {
            a |= alm::VACUUM_LO;
        }
        if s.trip[0] || s.trip[1] {
            a |= alm::TURB_TRIP;
        }
        let over = p.tg_omega0 * p.tg_overspeed;
        if s.omega[0] > over || s.omega[1] > over {
            a |= alm::OVERSPEED | alm::PLANT_CRITICAL;
        }
        if s.sync_fail_t > 0.0 {
            a |= alm::SYNC_FAIL;
        }
        if s.void_core > p.alm_void_hi && s.n > p.alm_void_power {
            a |= alm::VOID_HI;
        }
        if s.t_fuel > p.alm_fuel_hi {
            a |= alm::FUEL_TEMP_HI;
            if s.t_fuel > p.t_fuel_damage - 200.0 {
                a |= alm::PLANT_CRITICAL;
            }
        }
        if s.t_graph > p.alm_graph_hi {
            a |= alm::GRAPHITE_HI;
        }
        if s.relief_open {
            a |= alm::RELIEF_OPEN;
        }
        s.alarms = a;
    }

    // =====================================================================
    // Telemetry & helpers
    // =====================================================================

    /// Fixed-layout telemetry snapshot for the HUD/renderer.
    pub fn tele(&self) -> Telemetry {
        let s = &self.s;
        let p = &self.p;
        let rpm = |w: f64| (w * 60.0 / (2.0 * std::f64::consts::PI)) as f32;
        let mut tg_state = 0u32;
        for i in 0..2 {
            let (b_tsv, b_brk, b_trip) = if i == 0 {
                (tg::TSV1, tg::BRK1, tg::TRIP1)
            } else {
                (tg::TSV2, tg::BRK2, tg::TRIP2)
            };
            if s.tsv_open[i] {
                tg_state |= b_tsv;
            }
            if s.breaker[i] {
                tg_state |= b_brk;
            }
            if s.trip[i] {
                tg_state |= b_trip;
            }
        }
        let mut mask = 0u32;
        for (i, n) in s.mcp_n.iter().enumerate() {
            if *n > 0.5 {
                mask |= 1 << i;
            }
        }
        let mut fmask = 0u32;
        for (i, n) in s.feed_n.iter().enumerate() {
            if *n > 0.5 {
                fmask |= 1 << i;
            }
        }
        let mut fl = 0u32;
        if s.fuel_damage {
            fl |= flags::FUEL_DAMAGE;
        }
        if s.az_active {
            fl |= flags::AZ_ACTIVE;
        }
        if s.relief_open {
            fl |= flags::RELIEF_OPEN;
        }
        let mcp_avg = s.mcp_n.iter().sum::<f64>() / 8.0;
        Telemetry {
            t: s.t as f32,
            n_rel: s.n as f32,
            p_fission_mw: (s.n * p.p_nominal_w / 1.0e6) as f32,
            p_decay_mw: (kinetics::decay_total(s) / 1.0e6) as f32,
            p_thermal_mw: ((s.n * p.p_nominal_w + kinetics::decay_total(s)) / 1.0e6) as f32,
            p_electric_mw: ((s.p_elec[0] + s.p_elec[1]) / 1.0e6) as f32,
            mwe_tg1: (s.p_elec[0] / 1.0e6) as f32,
            mwe_tg2: (s.p_elec[1] / 1.0e6) as f32,
            rpm_tg1: rpm(s.omega[0]),
            rpm_tg2: rpm(s.omega[1]),
            period_s: s.period_s as f32,
            reactivity_pcm: (s.rho * 1.0e5) as f32,
            rho_rod_pcm: (s.rho_rod * 1.0e5) as f32,
            rho_doppler_pcm: (s.rho_dop * 1.0e5) as f32,
            rho_void_pcm: (s.rho_void * 1.0e5) as f32,
            rho_coolant_pcm: (s.rho_cool * 1.0e5) as f32,
            rho_graphite_pcm: (s.rho_graph * 1.0e5) as f32,
            rho_xenon_pcm: (s.rho_xe * 1.0e5) as f32,
            void_frac: s.void_core as f32,
            exit_quality: s.x_exit as f32,
            core_flow_kgs: s.flow as f32,
            inlet_temp_c: (s.t_in - 273.15) as f32,
            coolant_temp_c: (s.t_cool_avg - 273.15) as f32,
            fuel_temp_c: (s.t_fuel - 273.15) as f32,
            graphite_temp_c: (s.t_graph - 273.15) as f32,
            drum_press_mpa: (s.p_drum / 1.0e6) as f32,
            drum_level_m: s.l_drum as f32,
            steam_prod_kgs: s.g_steam_prod as f32,
            steam_out_kgs: (s.g_turbine + s.g_bypass + s.g_relief + s.g_leak) as f32,
            bypass_kgs: s.g_bypass as f32,
            relief_kgs: s.g_relief as f32,
            feedwater_kgs: s.g_fw as f32,
            feedwater_temp_c: (s.t_fw - 273.15) as f32,
            deaerator_level_pct: ((s.l_deaer / 1.6) * 100.0).clamp(0.0, 100.0) as f32,
            deaerator_press_mpa: (s.p_deaer / 1.0e6) as f32,
            condensate_kgs: s.g_cond as f32,
            mcp_speed_avg: mcp_avg as f32,
            orm_rods: s.orm as f32,
            rod_rr: s.rod_x[rods::RR] as f32,
            rod_ar: s.rod_x[rods::AR] as f32,
            rod_az: s.rod_x[rods::AZ] as f32,
            rod_usp: s.rod_x[rods::USP] as f32,
            ar_setpoint_rel: s.ar_setpoint_rel as f32,
            vacuum_pct: (s.vacuum * 100.0) as f32,
            mcp_mask: mask,
            feed_pump_mask: fmask,
            tg_state,
            alarms: s.alarms,
            flags: fl,
            ar_auto: s.ar_auto as u32,
        }
    }

    /// Annunciator texts currently active (for the HUD ticker).
    pub fn alarm_list(&self) -> Vec<&'static str> {
        (0..23)
            .filter(|i| self.s.alarms & (1 << i) != 0)
            .filter_map(|i| crate::sim::state::alarm_name(1 << i))
            .collect()
    }

    /// Cheap sanity check used by tests: every float in the state is finite.
    pub fn state_is_finite(&self) -> bool {
        let s = &self.s;
        let mut ok = s.n.is_finite()
            && s.rho.is_finite()
            && s.t_fuel.is_finite()
            && s.t_graph.is_finite()
            && s.p_drum.is_finite()
            && s.l_drum.is_finite()
            && s.flow.is_finite()
            && s.void_core.is_finite()
            && s.i135.is_finite()
            && s.xe135.is_finite()
            && s.period_s.is_finite();
        for v in s.c_prec.iter().chain(s.decay_heat.iter()) {
            ok &= v.is_finite();
        }
        for v in s.h_node.iter().chain(s.t_node.iter()) {
            ok &= v.is_finite();
        }
        for v in s.omega.iter().chain(s.p_elec.iter()) {
            ok &= v.is_finite();
        }
        ok
    }

    /// Test/tooling hook: force rod positions directly.
    #[doc(hidden)]
    pub fn debug_set_rods(&mut self, x: [f64; 4]) {
        self.s.rod_x = x.map(|v| v.clamp(0.0, 1.0));
        self.s.orm = rods::operational_reactivity_margin(&self.p, &self.s.rod_x);
        self.update_reactivity();
    }
}

/// Invert the S-shaped worth curve on its monotone branch [0.25, 1.0].
fn invert_worth_curve(f_target: f64) -> f64 {
    let (mut lo, mut hi) = (0.25f64, 1.0f64);
    for _ in 0..60 {
        let mid = 0.5 * (lo + hi);
        if rods::rod_worth_curve(mid) < f_target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}
