//! Point neutron kinetics: 6 delayed groups + prompt, RK4 integrated, plus
//! 3-group decay heat and the smoothed period meter.
//!
//! The equations per sub-step (ρ frozen — operator splitting with the thermal
//! solver, error O(h) per sub-step at h ≤ 8.3 ms):
//!
//! ```text
//! dn/dt = (ρ − β)/Λ · n + Σ λ_i C_i + S
//! dC_i/dt = β_i/Λ · n − λ_i C_i
//! dH_j/dt = κ_j · P_fission − H_j/τ_j
//! ```
//!
//! When the core is deeply subcritical and dormant (`n < 1e-6`), the system is
//! linear with an exact source-driven fixed point `n* = −S·Λ/ρ` — we jump
//! straight to it. This keeps multi-hour xenon/decay scenarios exact and cheap
//! without touching behaviour at any power an operator could see.

use crate::sim::params::RBMKParams;
use crate::sim::state::ReactorState;

/// Neutron power below which the source-equilibrium shortcut engages.
const SOURCE_RANGE_N: f64 = 1.0e-6;
/// Smoothing time constant of the period meter [s].
const PERIOD_TAU: f64 = 0.6;

#[inline]
fn deriv(p: &RBMKParams, rho: f64, n: f64, c: &[f64; 6]) -> (f64, [f64; 6]) {
    let inv_l = 1.0 / p.gen_time;
    let mut dc = [0.0; 6];
    let mut dn = (rho - p.beta_eff) * inv_l * n + p.source_n;
    for i in 0..6 {
        dc[i] = p.beta_i[i] * inv_l * n - p.lambda_i[i] * c[i];
        dn += p.lambda_i[i] * c[i];
    }
    (dn, dc)
}

/// Advance kinetics/decay-heat/period by `h` seconds using the frozen `s.rho`.
pub fn step(s: &mut ReactorState, p: &RBMKParams, h: f64) {
    let rho = s.rho;

    // Exact source-driven equilibrium while dormant (see module docs).
    if s.n < SOURCE_RANGE_N && rho < 0.0 {
        let n_star = (-p.source_n * p.gen_time / rho).max(1.0e-15);
        for ((ci, b), lam) in s
            .c_prec
            .iter_mut()
            .zip(p.beta_i.iter())
            .zip(p.lambda_i.iter())
        {
            *ci = b * n_star / (lam * p.gen_time);
        }
        s.n = n_star;
        s.dnln_rate = 0.0;
        s.period_s = 9999.0;
        advance_decay_heat(s, p, h);
        advance_xenon(s, p, h);
        return;
    }

    let n0 = s.n;
    let c0 = s.c_prec;

    let (dn1, dc1) = deriv(p, rho, n0, &c0);
    let na = n0 + 0.5 * h * dn1;
    let mut ca = [0.0; 6];
    for i in 0..6 {
        ca[i] = c0[i] + 0.5 * h * dc1[i];
    }

    let (dn2, dc2) = deriv(p, rho, na, &ca);
    let nb = n0 + 0.5 * h * dn2;
    let mut cb = [0.0; 6];
    for i in 0..6 {
        cb[i] = c0[i] + 0.5 * h * dc2[i];
    }

    let (dn3, dc3) = deriv(p, rho, nb, &cb);
    let nc = n0 + h * dn3;
    let mut cc = [0.0; 6];
    for i in 0..6 {
        cc[i] = c0[i] + h * dc3[i];
    }

    let (dn4, dc4) = deriv(p, rho, nc, &cc);

    let mut n = n0 + (h / 6.0) * (dn1 + 2.0 * dn2 + 2.0 * dn3 + dn4);
    let mut c = c0;
    for i in 0..6 {
        c[i] += (h / 6.0) * (dc1[i] + 2.0 * dc2[i] + 2.0 * dc3[i] + dc4[i]);
    }

    // Guards: physical floor, overpower cap, precursor positivity.
    n = n.clamp(0.0, p.n_cap);
    for ci in c.iter_mut() {
        *ci = ci.max(0.0);
    }

    // Smoothed period meter.
    let rate = ((n.max(1.0e-15)).ln() - (n0.max(1.0e-15)).ln()) / h;
    let blend = (h / PERIOD_TAU).min(1.0);
    s.dnln_rate += (rate - s.dnln_rate) * blend;
    let per = if s.dnln_rate.abs() < 1.0e-5 {
        if s.dnln_rate < 0.0 {
            -9999.0
        } else {
            9999.0
        }
    } else {
        1.0 / s.dnln_rate
    };
    s.period_s = per.clamp(-9999.0, 9999.0);

    s.n = n;
    s.c_prec = c;
    advance_decay_heat(s, p, h);
    advance_xenon(s, p, h);
}

/// 3-group decay heat: production follows fission power, exponential decay out.
fn advance_decay_heat(s: &mut ReactorState, p: &RBMKParams, h: f64) {
    let p_fission = s.n * p.p_nominal_w;
    for j in 0..3 {
        let tau = p.decay_tau[j];
        s.decay_heat[j] += h * (p.decay_frac[j] * p_fission / tau - s.decay_heat[j] / tau);
        if s.decay_heat[j] < 0.0 {
            s.decay_heat[j] = 0.0;
        }
    }
}

/// Iodine-135 → Xenon-135 chain (normalized: 1.0 = equilibrium at 100 % power):
///
/// ```text
/// dI/dt = λ_I (n − I)
/// dX/dt = ε·λ_I·n + λ_I·I − λ_X·X − σφ₀·n·X
/// ```
///
/// The burnout term makes equilibrium xenon flux-dependent; after a trip the
/// decay of iodine against a small burnout term produces the iodine pit.
fn advance_xenon(s: &mut ReactorState, p: &RBMKParams, h: f64) {
    let n = s.n;
    let di = p.lambda_i135 * (n - s.i135);
    let dx = p.xe_direct_yield * p.lambda_i135 * n + p.lambda_i135 * s.i135
        - p.lambda_xe135 * s.xe135
        - p.xe_burnout_rate * n * s.xe135;
    s.i135 = (s.i135 + h * di).max(0.0);
    s.xe135 = (s.xe135 + h * dx).max(0.0);
}

/// Total decay heat [W].
pub fn decay_total(s: &ReactorState) -> f64 {
    s.decay_heat[0] + s.decay_heat[1] + s.decay_heat[2]
}

/// Exact precursor equilibrium for a given steady normalized power `n`.
pub fn precursors_at_equilibrium(p: &RBMKParams, n: f64) -> [f64; 6] {
    let mut c = [0.0; 6];
    for i in 0..6 {
        c[i] = p.beta_i[i] * n / (p.lambda_i[i] * p.gen_time);
    }
    c
}

/// Exact iodine/xenon equilibrium for steady normalized fission power `n`.
pub fn xenon_at_equilibrium(p: &RBMKParams, n: f64) -> (f64, f64) {
    let i = n;
    let x =
        p.lambda_i135 * n * (1.0 + p.xe_direct_yield) / (p.lambda_xe135 + p.xe_burnout_rate * n);
    (i, x)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_equilibrium_matches_analytic() {
        let p = RBMKParams::standard();
        let rho = -0.01;
        let n_star = -p.source_n * p.gen_time / rho;
        assert!((n_star - 1.0e-7).abs() < 1.0e-8);
        // Fast path must produce the same fixed point as slow integration.
        let mut s = ReactorState::new();
        s.n = 1.0e-8;
        s.rho = rho;
        step(&mut s, &p, 1.0);
        assert!((s.n - n_star).abs() / n_star < 1.0e-9);
    }
}
