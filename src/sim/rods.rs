//! Control-rod kinematics, worth curves, and the graphite-displacer tip effect.
//!
//! RBMK rods are 7 m boron absorbers followed by ~4.5 m graphite displacers
//! hanging in a water-filled channel. Two consequences define the plant's
//! infamy and both are modelled here:
//!
//! 1. **Inserted worth is S-shaped** — differential worth is small at the top,
//!    peaks mid-core. `rod_worth_curve(x)` is the classic
//!    `f(x) = x − sin(2πx)/2π` integral-worth shape.
//! 2. **The tip effect** — a fully withdrawn rod leaves the bottom ~1.25 m of
//!    its channel filled with water, which in a graphite lattice is a net
//!    absorber. Driving the rod in first replaces that water with graphite
//!    (**adds** reactivity), and only then does the boron column arrive. This
//!    is the "+0.2 β on AZ-5" positive scram effect, modelled as a smooth bump
//!    `rod_tip_bump(x)` over the first `rod_tip_zone` of travel, so the worth
//!    is a pure function of position (path-independent, deterministic).
//!
//! Group semantics (positions normalized 0 = fully withdrawn, 1 = inserted):
//!
//! * **RR** (manual, 139 rods) — player-driven workhorses.
//! * **AR** (automatic, 12 rods) — manual, or slaved to the AR-2 power regulator.
//! * **AZ** (scram, 36 rods) — parked withdrawn, moves only on AZ-5.
//! * **USP** (short, bottom-entry, 24 rods) — player-driven bottom absorbers.

use crate::sim::params::RBMKParams;
use crate::sim::state::{ControlInputs, ReactorState, RodCommand};

/// Rod group indices.
pub const RR: usize = 0;
pub const AR: usize = 1;
pub const AZ: usize = 2;
pub const USP: usize = 3;
pub const GROUPS: usize = 4;

/// Inserted-worth fraction of a rod at position `x` (S-curve, 0..1).
#[inline]
pub fn rod_worth_curve(x: f64) -> f64 {
    x - (2.0 * std::f64::consts::PI * x).sin() / (2.0 * std::f64::consts::PI)
}

/// Graphite-tip bump for a rod at position `x`: peaks mid-way through
/// displacing the bottom water gap, zero once the tip zone is passed.
#[inline]
pub fn rod_tip_bump(x: f64, tip_zone: f64) -> f64 {
    if x <= 0.0 || x >= tip_zone {
        0.0
    } else {
        let s = (std::f64::consts::PI * x / tip_zone).sin();
        s * s
    }
}

/// Reactivity contribution of group `g` at position `x` [Δk/k].
#[inline]
pub fn group_reactivity(p: &RBMKParams, g: usize, x: f64) -> f64 {
    -p.rod_worth[g] * rod_worth_curve(x) + p.rod_tip_amp[g] * rod_tip_bump(x, p.rod_tip_zone)
}

/// Operational Reactivity Margin: total *inserted* worth expressed in
/// rod-equivalents (211 rods total). Pulling rods out reduces ORM; the
/// historical minimum was 30 rods, with 15 as the absolute floor.
pub fn operational_reactivity_margin(p: &RBMKParams, rod_x: &[f64; GROUPS]) -> f64 {
    let n_rods_total = 211.0f64;
    let w_rod_avg = n_rods_total.recip() * p.rod_worth.iter().sum::<f64>();
    let inserted: f64 = rod_x
        .iter()
        .enumerate()
        .map(|(g, &x)| p.rod_worth[g] * rod_worth_curve(x))
        .sum();
    inserted / w_rod_avg
}

/// Advance rod positions by `h` seconds: manual commands, AR regulator, AZ-5.
pub fn drive(s: &mut ReactorState, p: &RBMKParams, h: f64, c: &ControlInputs) {
    // --- AZ-5 edge detection & protections --------------------------------
    if c.az5 && !s.last_az5 {
        s.az_active = true;
    }
    s.last_az5 = c.az5;
    if c.az_reset {
        s.az_active = false; // re-latched immediately if a trip cause persists
    }

    // --- AR regulator ------------------------------------------------------
    // Active only above source range; the regulator does not chase the
    // start-up source (operators bring the reactor critical by hand).
    if c.ar_auto && !s.az_active && s.n > 0.005 {
        let set = c.ar_setpoint_rel.max(1.0e-9);
        let err = set.ln() - s.n.max(1.0e-9).ln();
        if err.abs() > p.ar_deadband {
            s.ar_integral = (s.ar_integral + h * p.ar_ki * err).clamp(-0.6, 0.6);
        }
        let u = (p.ar_kp * err + s.ar_integral).clamp(-1.0, 1.0);
        s.rod_x[AR] = (s.rod_x[AR] - u * p.ar_speed * h).clamp(0.0, 1.0);
        // u > 0 means power low -> withdraw (x decreases).
    } else {
        s.ar_integral = 0.0;
    }

    // --- manual + scram drives ---------------------------------------------
    for (g, x) in s.rod_x.iter_mut().enumerate() {
        let (cmd, speed) = if s.az_active {
            (RodCommand::Insert, p.rod_speed_scram)
        } else if g == AZ {
            (RodCommand::Stop, 0.0) // scram bank: no manual motion
        } else if g == AR && c.ar_auto {
            (RodCommand::Stop, 0.0) // already driven above
        } else {
            (c.rods[g], p.rod_speed[g])
        };
        match cmd {
            RodCommand::Stop => {}
            RodCommand::Withdraw => *x -= speed * h,
            RodCommand::Insert => *x += speed * h,
        }
        *x = x.clamp(0.0, 1.0);
    }

    // AZ latch releases only on explicit reset (handled above); the drive keeps
    // the bank seated while the latch is on.

    s.orm = operational_reactivity_margin(p, &s.rod_x);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::params::RBMKParams;

    #[test]
    fn s_curve_endpoints_and_monotonicity() {
        assert_eq!(rod_worth_curve(0.0), 0.0);
        assert!((rod_worth_curve(1.0) - 1.0).abs() < 1e-12);
        let mut prev = -1.0;
        for i in 0..=100 {
            let v = rod_worth_curve(i as f64 / 100.0);
            assert!(v > prev, "curve not monotonic at {i}");
            assert!(v >= 0.0 && v <= 1.0);
            prev = v;
        }
    }

    #[test]
    fn tip_bump_positive_scram_signature() {
        let p = RBMKParams::standard();
        // Aggregate bank reactivity: withdrawing (x decreasing) through the tip
        // zone must *drop* reactivity less than inserting raises it — i.e. the
        // curve must rise above zero just after x leaves 0.
        let mut peak = f64::MIN;
        for i in 1..40 {
            let x = i as f64 / 200.0; // 0..0.2
            let rho: f64 = (0..GROUPS).map(|g| group_reactivity(&p, g, x)).sum();
            peak = peak.max(rho);
        }
        assert!(peak > 8.0e-4 && peak < 2.0e-3, "peak = {peak:+.3e}");
        // And at full insertion the bank is worth the full negative scale.
        let full: f64 = (0..GROUPS).map(|g| group_reactivity(&p, g, 1.0)).sum();
        let w_total: f64 = p.rod_worth.iter().sum();
        assert!((full + w_total).abs() < 1.0e-12);
    }
}
