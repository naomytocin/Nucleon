//! Saturated steam/water properties — compact table fits, no external crates.
//!
//! A 12-point saturated-water table (0.1–10 MPa) with linear interpolation:
//! ~1 % accuracy in the operating band of an RBMK drum (5–7.5 MPa), which is
//! far inside what any gauge in the room can display. Good physics per byte.

/// Saturated water/steam properties at pressure `p`.
#[derive(Debug, Clone, Copy)]
pub struct SatProps {
    /// Saturation temperature [K].
    pub t_sat: f64,
    /// Saturated liquid enthalpy h_f [J/kg].
    pub h_f: f64,
    /// Saturated vapour enthalpy h_g [J/kg].
    pub h_g: f64,
    /// Latent heat h_fg [J/kg].
    pub h_fg: f64,
    /// Saturated liquid density ρ_f [kg/m³].
    pub rho_f: f64,
    /// Saturated vapour density ρ_g [kg/m³].
    pub rho_g: f64,
}

// pressure [MPa], T_sat [K], h_f, h_g [kJ/kg], ρ_f, ρ_g [kg/m³]
const P_MPA: [f64; 12] = [0.1, 0.5, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0];
const T_SAT: [f64; 12] = [
    372.76, 424.98, 453.03, 485.53, 507.01, 523.50, 537.09, 548.63, 558.84, 568.16, 576.95,
    584.15,
];
const H_F: [f64; 12] = [
    417.44, 640.10, 762.68, 908.79, 1008.40, 1087.30, 1154.50, 1213.70, 1267.50, 1316.60, 1363.70,
    1407.60,
];
const H_G: [f64; 12] = [
    2675.5, 2748.7, 2778.1, 2799.5, 2804.2, 2801.4, 2794.3, 2784.6, 2772.6, 2758.0, 2742.9,
    2725.5,
];
const RHO_F: [f64; 12] = [
    958.4, 915.0, 887.0, 852.0, 822.0, 799.0, 775.0, 755.0, 737.0, 717.0, 702.0, 688.0,
];
const RHO_G: [f64; 12] = [
    0.5977, 2.669, 5.147, 10.04, 15.00, 20.09, 25.35, 30.83, 36.53, 42.51, 48.79, 55.46,
];

/// Linear interpolation inside a monotone table, clamped at both ends.
fn interp(x: f64, xs: &[f64; 12], ys: &[f64; 12]) -> f64 {
    if x <= xs[0] {
        return ys[0];
    }
    if x >= xs[11] {
        return ys[11];
    }
    let mut i = 0;
    while xs[i + 1] < x {
        i += 1;
    }
    let t = (x - xs[i]) / (xs[i + 1] - xs[i]);
    ys[i] + t * (ys[i + 1] - ys[i])
}

/// Saturated properties at pressure `p` [Pa].
pub fn sat(p: f64) -> SatProps {
    let pm = (p / 1.0e6).clamp(0.1, 10.0);
    let h_f = interp(pm, &P_MPA, &H_F) * 1.0e3;
    let h_g = interp(pm, &P_MPA, &H_G) * 1.0e3;
    SatProps {
        t_sat: interp(pm, &P_MPA, &T_SAT),
        h_f,
        h_g,
        h_fg: h_g - h_f,
        rho_f: interp(pm, &P_MPA, &RHO_F),
        rho_g: interp(pm, &P_MPA, &RHO_G),
    }
}

/// Liquid water specific heat [J/(kg·K)] — linear fit, 293–700 K.
pub fn cp_water(t: f64, cp_base: f64, cp_slope: f64) -> f64 {
    cp_base + cp_slope * (t - 300.0).clamp(0.0, 400.0)
}

/// Temperature [K] of subcooled liquid with enthalpy `h` at pressure `p`.
///
/// For `h ≥ h_f` the answer is simply `T_sat`. Below it we integrate backwards
/// with the (locally constant) specific heat.
pub fn t_from_enthalpy(h: f64, p: f64, cp_base: f64, cp_slope: f64) -> f64 {
    let s = sat(p);
    if h >= s.h_f {
        return s.t_sat;
    }
    // March down in 25 K slices so the varying cp stays honest.
    let mut t = s.t_sat;
    let mut h_rem = s.h_f - h;
    for _ in 0..64 {
        if h_rem <= 0.0 {
            break;
        }
        let cp = cp_water(t, cp_base, cp_slope);
        let step = (25.0_f64).min(h_rem / cp);
        t -= step;
        h_rem -= cp * step;
        if t < 260.0 {
            return 260.0;
        }
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchors_are_sane() {
        let a = sat(0.101_325e6);
        assert!((a.t_sat - 373.1).abs() < 1.5);
        let b = sat(6.9e6);
        assert!((b.t_sat - 558.5).abs() < 1.5, "got {}", b.t_sat);
        assert!((b.h_f - 1_263.0e3).abs() < 12.0e3);
        assert!((b.h_fg - 1_505.0e3).abs() < 25.0e3);
        let c = sat(9.0e6);
        assert!((c.t_sat - 577.0).abs() < 2.0);
    }

    #[test]
    fn subcooled_round_trip() {
        let p = 6.9e6;
        let s = sat(p);
        let h = s.h_f - 80.0e3; // 80 kJ subcooling
        let t = t_from_enthalpy(h, p, 4_300.0, 2.6);
        assert!(t < s.t_sat && t > s.t_sat - 25.0, "t = {t}");
    }
}
