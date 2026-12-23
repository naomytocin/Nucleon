//! Turbogenerators: steam admission, shaft dynamics, synchronisation,
//! condenser vacuum. Two 500 MW TG lines, lumped as independent units.
//!
//! * Unsynchronised: `J·dω/dt = P_mech − P_fric(ω)` — the operator rolls the
//!   shaft with the governor valves; overspeed trips at +12 %.
//! * Synchronised: the shaft is locked to the grid (ω = ω₀) and electrical
//!   output equals mechanical power (minus generator losses). Opening the
//!   breaker under load is a full load rejection — watch the shaft.

use crate::sim::params::RBMKParams;
use crate::sim::state::{ControlInputs, ReactorState};

/// Per-TG steam draw [kg/s] for the current valve & drum state.
fn steam_draw(p: &RBMKParams, s: &ReactorState, c: &ControlInputs, i: usize) -> f64 {
    let admitted = s.tsv_open[i] && !s.trip[i];
    if !admitted {
        return 0.0;
    }
    let pr = (s.p_drum / p.p_drum_nom).max(0.0);
    c.gvp[i].clamp(0.0, 1.0) * p.tg_steam_cap * pr.powf(0.85)
}

/// Advance both turbogenerator lines by `h` seconds.
pub fn step(s: &mut ReactorState, p: &RBMKParams, h: f64, c: &ControlInputs) {
    for i in 0..2 {
        // --- trip reset (momentary, only below overspeed) -------------------
        if c.turbine_reset[i] && s.omega[i] < p.tg_omega0 * 1.05 {
            s.trip[i] = false;
        }

        // --- steam admission & mechanical power ------------------------------
        let g = steam_draw(p, s, c, i);
        let vac_fac = p.vac_eff_floor + (1.0 - p.vac_eff_floor) * s.vacuum;
        let w_eff = p.tg_work_jkg * (s.p_drum / p.p_drum_nom).max(0.0).powf(0.6) * vac_fac;
        let p_mech = g * w_eff;
        s.p_mech[i] = p_mech;

        // --- shaft dynamics ----------------------------------------------------
        if s.breaker[i] {
            s.omega[i] = p.tg_omega0;
            let gross = (p_mech - p.tg_fric_w).max(0.0);
            s.p_elec[i] = gross * p.tg_gen_eff;
        } else {
            s.p_elec[i] = 0.0;
            let ratio = s.omega[i] / p.tg_omega0;
            let fric = p.tg_fric_w * ratio * ratio * ratio;
            let dw = (p_mech - fric) / p.tg_inertia;
            s.omega[i] = (s.omega[i] + h * dw).max(0.0);
        }

        // --- protections ---------------------------------------------------------
        if !s.trip[i] && s.omega[i] > p.tg_omega0 * p.tg_overspeed {
            s.trip[i] = true;
        }

        // --- synchroniser ----------------------------------------------------------
        if c.breaker_open[i] {
            s.breaker[i] = false;
        }
        if c.breaker_close[i] && !s.breaker[i] && !s.trip[i] {
            let err = (s.omega[i] - p.tg_omega0).abs() / p.tg_omega0;
            if err <= p.tg_sync_window {
                s.breaker[i] = true;
            } else {
                s.sync_fail_t = 3.0;
            }
        }
    }

    // --- condenser vacuum ---------------------------------------------------
    let target = if c.circulating_water && c.condensate_pumps {
        1.0
    } else {
        0.0
    };
    s.vacuum += (target - s.vacuum) * h / p.vacuum_tau;
    s.vacuum = s.vacuum.clamp(0.0, 1.0);

    if s.sync_fail_t > 0.0 {
        s.sync_fail_t -= h;
    }
}
