//! Physics verification suite: startup, scram, the iodine pit, the positive
//! void coefficient, the graphite-tip scram signature, and determinism.
//!
//! These tests are the acceptance criteria for the plant model — the tutorial
//! (Phase 4) will walk a player through exactly the `cold_start_to_grid`
//! sequence scripted here.

use crate::sim::params::RBMKParams;
use crate::sim::reactor::Reactor;
use crate::sim::state::{ControlInputs, RodCommand, Telemetry};

const DT: f64 = 0.05;

fn run(r: &mut Reactor, c: &ControlInputs, secs: f64) {
    let steps = (secs / DT).round() as usize;
    for _ in 0..steps {
        r.step(DT, c);
    }
}

// ===========================================================================
// Constructors & steady states
// ===========================================================================

#[test]
fn shutdown_states_are_subcritical() {
    let p = RBMKParams::standard();

    let cold = Reactor::new_cold_shutdown(p.clone());
    let t = cold.tele();
    assert!(
        t.reactivity_pcm < -4_000.0 && t.reactivity_pcm > -5_500.0,
        "cold shutdown rho = {} pcm",
        t.reactivity_pcm
    );

    let hot = Reactor::new_hot_standby(p.clone());
    let t = hot.tele();
    assert!(
        t.reactivity_pcm < -2_500.0,
        "hot standby rho = {} pcm",
        t.reactivity_pcm
    );
    assert!(hot.s.flow > 5_000.0, "hot standby should have MCP flow");
}

#[test]
fn steady_power_states_are_consistent() {
    let p = RBMKParams::standard();
    for frac in [0.06, 0.3, 0.6, 1.0] {
        let r = Reactor::new_steady_power(p.clone(), frac);
        let t = r.tele();
        let expect_mw = (3200.0 * frac) as f32;
        assert!(
            (t.p_thermal_mw - expect_mw).abs() < expect_mw * 0.02,
            "frac {frac}: thermal {} MW",
            t.p_thermal_mw
        );
        assert!(t.reactivity_pcm.abs() < 30.0, "frac {frac}: rho {} pcm", t.reactivity_pcm);
        assert!(r.state_is_finite(), "frac {frac}: non-finite state");
        if frac >= 0.2 {
            assert!(t.p_electric_mw > (300.0 * frac) as f32, "frac {frac}: MWe {}", t.p_electric_mw);
            assert!((t.rpm_tg1 - 3000.0).abs() < 1.0);
        }
        // Nominal ORM must sit in the historical operating band (tens of rods).
        if frac == 1.0 {
            assert!(
                t.orm_rods > 35.0 && t.orm_rods < 90.0,
                "nominal ORM = {}",
                t.orm_rods
            );
        }
    }
}

#[test]
fn steady_power_energy_balance() {
    let p = RBMKParams::standard();
    for frac in [0.06, 1.0] {
        let mut r = Reactor::new_steady_power(p.clone(), frac);
        let c = r.suggested_controls();
        let t0 = r.tele();
        run(&mut r, &c, 300.0);
        let t = r.tele();

        assert!(r.state_is_finite());
        assert!(
            (t.p_thermal_mw - t0.p_thermal_mw).abs() < t0.p_thermal_mw * 0.03,
            "frac {frac}: thermal drifted {} -> {}",
            t0.p_thermal_mw,
            t.p_thermal_mw
        );
        assert!(
            (t.drum_press_mpa - t0.drum_press_mpa).abs() < 0.15,
            "frac {frac}: drum pressure drifted"
        );
        assert!(
            (t.drum_level_m - t0.drum_level_m).abs() < 0.10,
            "frac {frac}: level drifted to {}",
            t.drum_level_m
        );
        assert!(t.alarms & 0xFFFF == 0, "frac {frac}: alarms {:#x}", t.alarms);
    }
}

// ===========================================================================
// Kinetics behaviour
// ===========================================================================

#[test]
fn reactivity_step_gives_positive_period() {
    let p = RBMKParams::standard();
    let mut r = Reactor::new_steady_power(p, 0.5);
    let mut c = r.suggested_controls();
    c.ar_auto = false; // freeze the regulator so the step is clean
    run(&mut r, &c, 60.0);
    let n0 = r.s.n;

    // Withdraw RR by a sliver: ~ +0.1 β worth of reactivity.
    let x = r.s.rod_x[0];
    r.debug_set_rods([x - 0.006, r.s.rod_x[1], r.s.rod_x[2], r.s.rod_x[3]]);
    let rho_jump = r.s.rho;
    assert!(rho_jump > 1.0e-4 && rho_jump < 1.5e-3, "jump = {rho_jump}");

    // Mid-rise: the period meter must read a positive, sane period.
    run(&mut r, &c, 12.0);
    let period_mid = r.s.period_s;
    assert!(
        period_mid > 5.0 && period_mid < 2_000.0,
        "mid-rise period = {period_mid}"
    );

    // And the excursion is bounded by feedbacks, not runaway.
    run(&mut r, &c, 18.0);
    let growth = r.s.n / n0;
    assert!(
        growth > 1.05 && growth < 1.6,
        "30 s growth after +{:.0} pcm: {growth:.3}",
        rho_jump * 1.0e5
    );
}

// ===========================================================================
// Control rods
// ===========================================================================

#[test]
fn scram_terminates_power_from_full_load() {
    let p = RBMKParams::standard();
    let mut r = Reactor::new_steady_power(p, 1.0);
    let mut c = r.suggested_controls();
    run(&mut r, &c, 60.0);
    assert!(r.s.n > 0.85, "plant failed to hold power: n = {}", r.s.n);

    let t_fuel_0 = r.s.t_fuel;
    c.az5 = true;
    r.step(DT, &c);
    c.az5 = false;

    run(&mut r, &c, 20.0);
    let t20 = r.tele();
    assert!(r.s.az_active);
    assert!(
        r.s.rod_x.iter().all(|&x| x > 0.999),
        "rods not fully inserted"
    );
    assert!(t20.n_rel < 0.05, "n at 20 s = {}", t20.n_rel);

    run(&mut r, &c, 40.0);
    let t60 = r.tele();
    assert!(t60.n_rel < 0.01, "n at 60 s = {}", t60.n_rel);
    // Decay heat keeps the boilers fed: ~4-7 % of nominal.
    assert!(
        t60.p_thermal_mw > 90.0 && t60.p_thermal_mw < 280.0,
        "thermal at 60 s = {} MW",
        t60.p_thermal_mw
    );
    assert!(r.s.t_fuel < t_fuel_0, "fuel should be cooling");
    assert!(!r.s.fuel_damage);
    assert!(r.state_is_finite());
}

#[test]
fn positive_scram_effect_fires_from_withdrawn_bank() {
    let p = RBMKParams::standard();
    let mut r = Reactor::new_steady_power(p, 1.0);
    let mut c = r.suggested_controls();

    // 1) Shut down and let temps/voids settle.
    c.az5 = true;
    r.step(DT, &c);
    c.az5 = false;
    run(&mut r, &c, 400.0);

    // 2) Recreate the 01:23:04 state: xenon pit loaded, bank nearly withdrawn,
    //    reactor barely critical on the tip zone alone. Trim the xenon load
    //    until the plant sits at criticality with the bank at the tip zone.
    c.az_reset = true;
    r.step(DT, &c);
    c.az_reset = false;
    r.s.xe135 = 0.576;
    r.debug_set_rods([0.02, 0.02, 0.0, 0.02]);
    for _ in 0..80 {
        if r.s.rho.abs() < 3.0e-4 {
            break;
        }
        // rho > 0 -> need more poison (raise X); under-relaxed fixed point.
        r.s.xe135 += r.s.rho / r.p.w_xenon * 0.7;
        r.step(DT, &c);
    }
    run(&mut r, &c, 4.0);
    let n0 = r.s.n;
    let rho0 = r.s.rho;
    assert!(rho0.abs() < 1.5e-3, "should be near critical, rho = {rho0}");
    assert!(n0 > 1.0e-6, "needs RK4 range, n = {n0}");
    assert!(r.s.rod_x[0] < 0.05, "bank must sit in the tip zone");

    // 3) AZ-5. The graphite tips displace bottom water: reactivity must RISE
    //    and power must increase before the boron column arrives.
    c.az5 = true;
    r.step(DT, &c);
    c.az5 = false;

    let mut max_rho = rho0;
    let mut max_n = n0;
    for _ in 0..60 {
        // 3 s
        r.step(DT, &c);
        max_rho = max_rho.max(r.s.rho);
        max_n = max_n.max(r.s.n);
    }
    assert!(
        max_rho > rho0 + 5.0e-4,
        "no positive scram spike: rho {rho0:.2e} -> {max_rho:.2e}"
    );
    assert!(max_n > n0 * 1.08, "power must rise first: {n0:.3e} -> {max_n:.3e}");

    run(&mut r, &c, 10.0);
    assert!(
        r.s.rho < -2.0e-2,
        "boron must take over: rho = {}",
        r.s.rho
    );
    assert!(r.s.n < n0 * 0.5, "power must ultimately fall");
}

// ===========================================================================
// Xenon-135
// ===========================================================================

#[test]
fn iodine_pit_after_trip() {
    let p = RBMKParams::standard();
    let mut r = Reactor::new_steady_power(p, 1.0);
    let mut c = r.suggested_controls();
    run(&mut r, &c, 60.0);
    let xe_eq = -r.s.rho_xe; // magnitude of equilibrium xenon worth

    c.az5 = true;
    r.step(DT, &c);
    c.az5 = false;
    run(&mut r, &c, 600.0);

    // Two weeks of ... 14 hours, at 2 s resolution (dormant core: cheap & exact).
    let dt = 2.0;
    let hours = 14.0;
    let mut peak_xe = 0.0f64;
    let mut peak_t = 0.0f64;
    let steps = (hours * 3600.0 / dt) as usize;
    for i in 0..steps {
        r.step(dt, &c);
        let x = -r.s.rho_xe;
        if x > peak_xe {
            peak_xe = x;
            peak_t = r.s.t;
        }
        if i % 2000 == 0 {
            assert!(r.state_is_finite());
        }
    }
    let factor = peak_xe / xe_eq;
    // Trip happened at t ≈ 60 s (after the hold).
    let t_from_trip_h = (peak_t - 60.0) / 3600.0;
    assert!(
        factor > 1.8 && factor < 2.8,
        "xenon peak factor = {factor:.2} (peak {peak_xe:.4}, eq {xe_eq:.4})"
    );
    assert!(
        t_from_trip_h > 6.0 && t_from_trip_h < 13.0,
        "pit peak at {t_from_trip_h:.1} h"
    );
    assert!(r.state_is_finite());
}

// ===========================================================================
// Thermal-hydraulics & feedbacks
// ===========================================================================

#[test]
fn pump_trip_excursion_contained_by_feedbacks() {
    let p = RBMKParams::standard();
    let mut r = Reactor::new_steady_power(p, 0.10);
    let mut c = r.suggested_controls();
    c.ar_auto = false; // pure plant physics: no regulator to save the day
    c.bruk_auto = false;
    c.bruk_valve = 1.0; // give the steam somewhere to go
    run(&mut r, &c, 60.0);
    let n0 = r.s.n;
    let void0 = r.s.void_core;

    // Trip two of six MCPs. Flow drops ~25 %, the channels boil harder, and
    // the positive void coefficient pushes power up — the 1983 Ignalina
    // signature. Doppler feedback must eventually contain it.
    c.mcp_run[0] = false;
    c.mcp_run[1] = false;
    let mut n_max = n0;
    for _ in 0..3600 {
        // 180 s
        r.step(DT, &c);
        n_max = n_max.max(r.s.n);
    }
    assert!(
        n_max > n0 * 1.2,
        "void-driven power rise expected: {n0:.3} -> {n_max:.3}"
    );
    assert!(n_max < 2.5, "excursion must stay sub-prompt: {n_max}");
    assert!(
        r.s.void_core > void0 * 1.2,
        "void must have grown: {void0:.3} -> {}",
        r.s.void_core
    );
    assert!(!r.s.fuel_damage, "Doppler must contain a 2-pump trip");
    assert!(r.state_is_finite());
}

#[test]
fn void_reactivity_scales_with_power() {
    let p = RBMKParams::standard();
    let mut prev = 0.0;
    for frac in [0.06, 0.3, 1.0] {
        let r = Reactor::new_steady_power(p.clone(), frac);
        let v = r.s.rho_void;
        assert!(v > prev, "void worth must grow with power: {frac}: {v} <= {prev}");
        prev = v;
    }
    // And it must be positive everywhere — the RBMK signature.
    assert!(prev > 5.0e-3);
}

#[test]
fn fuel_damage_on_massive_overpower() {
    let p = RBMKParams::standard();
    let mut r = Reactor::new_steady_power(p, 0.35);
    let mut c = r.suggested_controls();
    c.ar_auto = false;
    run(&mut r, &c, 30.0);

    // yank the entire manual bank out at power: prompt excursion.
    r.debug_set_rods([0.0, 0.0, 0.0, 0.0]);
    let mut damaged = false;
    for _ in 0..600 {
        r.step(DT, &c);
        if r.s.fuel_damage {
            damaged = true;
            break;
        }
    }
    assert!(damaged, " overpower excursion must latch fuel damage");
    assert!(r.s.n <= r.p.n_cap + 1.0e-9);
    assert!(r.state_is_finite());
    let t = r.tele();
    assert!(t.flags & 1 != 0);
    assert!(t.alarms & crate::sim::AL_FUEL_DAMAGE != 0);
}

// ===========================================================================
// Full mission: cold start to grid synchronisation
// ===========================================================================

#[test]
fn cold_start_to_grid_synchronization() {
    let p = RBMKParams::standard();
    let mut r = Reactor::new_cold_shutdown(p);
    let mut c = ControlInputs::default();

    // Plant services.
    c.mcp_run = [true, true, true, true, false, false, false, false];
    c.feed_pump_run = [true, true, true, true];
    c.feed_valve_auto = true;
    c.condensate_pumps = true;
    c.circulating_water = true;
    c.bruk_auto = true;
    c.bruk_setpoint_mpa = 6.5;

    let mut phase = 0u8;
    let mut gvp = 0.0f64;
    let mut sp = 0.02f64;
    let t_end = 4200.0;
    while r.s.t < t_end {
        let t = r.tele();

        // RR supervisory trim for all power-operation phases: the manual bank
        // handles the big reactivity swings, the AR trims around the setpoint.
        if (2..=7).contains(&phase) {
            if r.s.n > sp + 0.02 {
                c.rods[0] = RodCommand::Insert;
            } else if r.s.n < sp - 0.02 {
                c.rods[0] = RodCommand::Withdraw;
            } else {
                c.rods[0] = RodCommand::Stop;
            }
        }

        match phase {
            // 0 — approach criticality on the manual bank.
            0 => {
                if r.s.rho < 7.0e-4 {
                    c.rods[0] = RodCommand::Withdraw;
                } else {
                    c.rods[0] = RodCommand::Stop;
                }
                if r.s.n > 2.0e-4 {
                    phase = 1;
                }
            }
            // 1 — ride the period up, then hand over to the AR with the bank
            //     (and the reactivity balance) settled near zero.
            1 => {
                if t.period_s < 60.0 {
                    c.rods[0] = RodCommand::Insert;
                } else if t.period_s > 130.0 {
                    c.rods[0] = RodCommand::Withdraw;
                } else {
                    c.rods[0] = RodCommand::Stop;
                }
                if r.s.n > 0.02 && r.s.rho < 3.0e-4 {
                    phase = 2;
                    c.ar_auto = true;
                    c.ar_setpoint_rel = r.s.n;
                    c.bruk_setpoint_mpa = 2.0; // vent steam while the plant heats
                }
            }
            // 2 — heatup: ~12 % power, BRU-K holding ~20 bar, drums warming.
            //     RR supervises the big reactivity swings (coolant heatup
            //     releases positive reactivity); the AR trims.
            2 => {
                if r.s.n > sp - 0.015 && sp < 0.12 {
                    sp += 0.0004 * DT;
                }
                c.ar_setpoint_rel = sp;
                if t.coolant_temp_c > 195.0 && t.drum_press_mpa > 1.8 {
                    phase = 3;
                }
            }
            // 3 — pressurise toward nominal while raising power together.
            3 => {
                c.bruk_setpoint_mpa = (c.bruk_setpoint_mpa + 0.008 * DT).min(6.5);
                if r.s.n > sp - 0.015 && sp < 0.30 {
                    sp += 0.0008 * DT;
                }
                c.ar_setpoint_rel = sp;
                if t.drum_press_mpa > 4.6 && t.p_thermal_mw > 700.0 {
                    phase = 4;
                }
            }
            // 4 — turbine roll on TG-1.
            4 => {
                c.tsv_open[0] = true;
                if t.rpm_tg1 < 2900.0 {
                    gvp = (gvp + 0.004).min(0.9);
                } else {
                    let err = (t.rpm_tg1 - 3000.0) as f64 / 3000.0;
                    gvp = (gvp - 30.0 * err * DT).clamp(0.0, 0.12);
                }
                c.gvp[0] = gvp;
                if (t.rpm_tg1 - 3000.0).abs() < 11.0 {
                    phase = 5;
                }
            }
            // 5 — synchronise.
            5 => {
                c.gvp[0] = gvp;
                c.breaker_close[0] = true;
                if t.tg_state & 0b010 != 0 {
                    phase = 6;
                }
            }
            // 6 — load up: steam flow + reactor power.
            6 => {
                c.gvp[0] = (c.gvp[0] + 0.002).min(0.85);
                if r.s.n > sp - 0.015 && sp < 0.50 {
                    sp += 0.0008 * DT;
                }
                c.ar_setpoint_rel = sp;
                if t.p_electric_mw > 200.0 {
                    phase = 7;
                }
            }
            // 7 — stabilise: full drum pressure, ~50 % electrical load.
            7 => {
                c.bruk_setpoint_mpa = (c.bruk_setpoint_mpa + 0.008 * DT).min(6.5);
                c.gvp[0] = (c.gvp[0] + 0.002).min(0.85);
                if r.s.n > sp - 0.015 && sp < 0.50 {
                    sp += 0.0008 * DT;
                }
                c.ar_setpoint_rel = sp;
                if t.drum_press_mpa > 6.3 && t.p_electric_mw > 280.0 {
                    phase = 8;
                }
            }
            _ => break,
        }
        r.step(DT, &c);
        assert!(r.state_is_finite(), "non-finite at t = {}", r.s.t);
    }

    let t = r.tele();
    assert!(phase >= 8, "startup stalled in phase {phase} at t = {}", r.s.t);
    assert!(r.s.t < 4100.0, "startup took too long");
    assert!(!r.s.fuel_damage);
    assert!(t.fuel_temp_c < 1500.0, "fuel {} C", t.fuel_temp_c);
    assert!(t.drum_press_mpa > 5.9 && t.drum_press_mpa < 7.15, "P = {}", t.drum_press_mpa);
    assert!(t.drum_level_m > 0.5 && t.drum_level_m < 1.95, "level = {}", t.drum_level_m);
    assert!(t.p_electric_mw > 280.0, "MWe = {}", t.p_electric_mw);
    assert!((t.rpm_tg1 - 3000.0).abs() < 1.0, "rpm = {}", t.rpm_tg1);
    assert!(t.void_frac < 0.75, "void = {}", t.void_frac);
    assert!(t.reactivity_pcm.abs() < 350.0, "rho = {} pcm", t.reactivity_pcm);
    assert!(t.orm_rods > 25.0, "ORM = {}", t.orm_rods);
}

// ===========================================================================
// Determinism & layout
// ===========================================================================

#[test]
fn deterministic_replay() {
    let script = |r: &mut Reactor| -> Vec<u8> {
        let mut c = r.suggested_controls();
        let mut trace = Vec::new();
        for i in 0..1200 {
            let t = i as f64 * DT;
            if t < 15.0 {
                c.rods[0] = RodCommand::Withdraw;
            } else if t < 30.0 {
                c.rods[0] = RodCommand::Insert;
            } else {
                c.rods[0] = RodCommand::Stop;
            }
            if (t - 30.0).abs() < DT * 0.5 {
                c.mcp_run[2] = false;
            }
            r.step(DT, &c);
            if i % 200 == 0 {
                trace.extend_from_slice(r.tele().as_bytes());
            }
        }
        trace
    };

    let mut a = Reactor::new_steady_power(RBMKParams::standard(), 0.5);
    let mut b = Reactor::new_steady_power(RBMKParams::standard(), 0.5);
    let ta = script(&mut a);
    let tb = script(&mut b);
    assert_eq!(ta.len(), tb.len());
    assert_eq!(ta, tb, "identical scripts must produce identical telemetry");
}

#[test]
fn telemetry_layout_is_gpu_friendly() {
    assert_eq!(std::mem::size_of::<Telemetry>(), Telemetry::SIZE);
    assert_eq!(Telemetry::SIZE, 200);
    let t = Telemetry::default();
    assert_eq!(t.as_bytes().len(), Telemetry::SIZE);
}
