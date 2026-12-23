//! Coolant-channel mathematics: flow aggregation, quality→void, node states.
//!
//! The core is represented as one average channel discretised into 4 axial
//! nodes carrying enthalpy, transported by the main circulation flow, fed by
//! the axial heat-deposition shape. Void follows quality through a slip
//! correlation whose slip ratio *decays* with quality — this saturates void
//! growth at high steam content and is what makes the net power coefficient
//! cross zero near nominal power (the model's single most important property).

use crate::sim::params::RBMKParams;
use crate::sim::state::ReactorState;

/// Total core coolant flow [kg/s] from pump speeds + natural circulation.
pub fn core_flow(s: &ReactorState, p: &RBMKParams) -> f64 {
    let sum: f64 = s.mcp_n.iter().sum();
    let forced = (sum / p.mcp_ref_count).max(0.0).powf(p.flow_exp).min(1.45);
    let hot = ((s.t_graph - 500.0) / p.nat_circ_span).clamp(0.0, 1.0);
    p.m_flow_nom * forced + p.m_flow_nom * p.nat_circ_frac * hot
}

/// Steam void fraction from quality `x` at drum pressure `p` [Pa].
///
/// Drift-flux style: `α = 1/(1 + ((1−x)/x)·(ρ_g/ρ_f)·S(x))` with slip
/// `S(x) = 1 + 1.6·exp(−x/0.06)` — generous slip (high void) at low quality,
/// homogeneous (S→1) as the mixture develops.
pub fn void_from_quality(x: f64, _p: f64, sat_rho_f: f64, sat_rho_g: f64) -> f64 {
    if x <= 1.0e-9 {
        return 0.0;
    }
    let x = x.min(0.98);
    let slip = 1.0 + 1.6 * (-x / 0.06).exp();
    let r = ((1.0 - x) / x) * (sat_rho_g / sat_rho_f) * slip;
    1.0 / (1.0 + r)
}

/// Per-node effective coolant mass [kg] — void collapses stored inventory.
pub fn node_mass(p: &RBMKParams, alpha: f64) -> f64 {
    (p.m_water_core / 4.0 * (1.0 - p.node_void_mass_frac * alpha)).max(p.node_mass_floor)
}

/// Fuel→coolant conductance multiplier from void + flow conditions.
pub fn fuel_cooling_factor(s: &ReactorState, p: &RBMKParams) -> f64 {
    let void_mult = (1.0 - p.g_fuel_void_loss * s.void_core).max(p.g_fuel_void_floor);
    let flow_rel = s.flow / p.m_flow_nom;
    let flow_mult = (0.25 + p.g_fuel_flow_gain * flow_rel)
        .clamp(p.g_fuel_flow_floor, p.g_fuel_flow_ceiling);
    void_mult * flow_mult
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::steam::sat;

    #[test]
    fn void_rises_with_quality_and_saturates() {
        let s = sat(6.9e6);
        let a1 = void_from_quality(0.02, 0.0, s.rho_f, s.rho_g);
        let a2 = void_from_quality(0.08, 0.0, s.rho_f, s.rho_g);
        let a3 = void_from_quality(0.16, 0.0, s.rho_f, s.rho_g);
        let a4 = void_from_quality(0.40, 0.0, s.rho_f, s.rho_g);
        assert!(0.0 < a1 && a1 < a2 && a2 < a3 && a3 < a4 && a4 < 1.0);
        // Exit void at nominal quality should sit in the believable band.
        assert!(a3 > 0.55 && a3 < 0.95, "a3 = {a3}");
    }

    #[test]
    fn flow_scales_with_pumps() {
        let p = RBMKParams::standard();
        let mut s = ReactorState::new();
        s.mcp_n = [1.0; 8];
        s.t_graph = 900.0;
        let f8 = core_flow(&s, &p);
        s.mcp_n = [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0];
        let f6 = core_flow(&s, &p);
        // Six pumps give nominal forced flow; natural circulation adds a few %.
        assert!(f6 >= p.m_flow_nom && f6 < p.m_flow_nom * 1.06, "f6 = {f6}");
        assert!(f8 > f6 * 1.2 && f8 < f6 * 1.45, "f8 = {f8}");
        // Stopped pumps leave natural circulation only.
        s.mcp_n = [0.0; 8];
        let f0 = core_flow(&s, &p);
        assert!(f0 > 0.0 && f0 < p.m_flow_nom * 0.06, "f0 = {f0}");
    }
}
