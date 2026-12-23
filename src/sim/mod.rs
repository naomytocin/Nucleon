#![allow(unused_imports)]
//! # `nucleon::sim` — RBMK-1000 plant model (Phase 2)
//!
//! A 0D/1D lumped-parameter model of an RBMK-1000 unit, tuned to reproduce the
//! plant's *character* rather than to win a benchmark: stable at nominal power,
//! quietly unstable in the low-power boiling-onset band, violently positive on
//! void, slow to forgive, and unforgettable when scrammed from a low ORM state.
//!
//! ## Modules
//!
//! | module        | contents |
//! |---------------|----------|
//! | [`params`]    | every calibration constant + `standard()` / `legacy_1986()` presets |
//! | [`steam`]     | saturated steam/water property fits (no external tables) |
//! | [`state`]     | [`ReactorState`], [`ControlInputs`], [`Telemetry`], alarm bits |
//! | [`kinetics`]  | 6-group point kinetics (RK4) + 3-group decay heat + period meter |
//! | [`rods`]      | rod worth curves, graphite-displacer tip effect, drive logic |
//! | [`thermal`]   | coolant-node math, void model, pump/flow aggregation helpers |
//! | [`turbine`]   | 2×TG set: shaft dynamics, synchronisation, condenser vacuum |
//! | [`reactor`]   | the [`Reactor`] facade: stepping, reactivity budget, protections |
//! | `tests`       | physics verification (startup, scram, iodine pit, determinism) |
//!
//! ## Reactivity budget (Δk/k)
//!
//! ```text
//! ρ = ρ_excess + Σ_groups(−W_g·f(x_g) + A_g·g(x_g))      rods (S-curve + tip bump)
//!   + α_D·(T_fuel − T_ref)                                Doppler (fast, negative)
//!   + α_v·gain(P)·void_core                               steam void (positive!)
//!   + α_c·(T_in − T_ref)·(1 − 2·void_core)                subcooled coolant (positive)
//!   + α_g·(T_graphite − T_ref)                            graphite (slow, positive)
//!   − W_Xe·X(t)                                           xenon-135 poison
//! ```
//!
//! Key calibrated behaviour (all verified by tests):
//!
//! * net power coefficient ≈ 0 at nominal, **positive between ~15 % and ~85 %
//!   power** (the historical RBMK low-power hazard);
//! * AZ-5 from a fully-withdrawn bank injects a short **positive** reactivity
//!   spike (~+0.3 β) before the boron column arrives — the graphite-tip effect;
//! * trip from full power peaks xenon at ≈ 2.3× equilibrium, ~9 h later — the
//!   **iodine pit**;
//! * loss of main circulation flow at power produces a void-driven power run-up
//!   that only fuel-Doppler feedback can arrest.
//!
//! ## Numerics
//!
//! `step(dt)` splits `dt` into ≤ 0.25 s chunks, each chunk into sub-steps sized
//! from the prompt-kinetics rate (`h ≤ 8.3 ms` at power; coarser when the core
//! is dormant). Kinetics use classical RK4 with feedback frozen per sub-step
//! (operator splitting); thermal-hydraulics use semi-implicit Euler. Deeply
//! subcritical states (`n < 1e-6`, `ρ < 0`) jump to the exact source-driven
//! equilibrium, which keeps multi-hour xenon scenarios cheap and exact.
//!
//! All state is plain `f64` in `#[derive(Clone, Debug)]` structs — trivially
//! serialisable, trivially checkpointable, trivially reproducible.

#![allow(clippy::needless_range_loop)]

pub mod params;
pub mod reactor;
pub mod rods;
pub mod state;
pub mod steam;
pub mod thermal;
pub mod turbine;

mod kinetics;
#[cfg(test)]
mod tests;

pub use params::RBMKParams;
pub use reactor::Reactor;
pub use state::alm::{
    AZ_ACTIVE as AL_AZ_ACTIVE,
    CORE_FLOW_LO as AL_CORE_FLOW_LO,
    DEAERATOR_LO as AL_DEAERATOR_LO,
    DRUM_LVL_CRIT as AL_DRUM_LVL_CRIT,
    DRUM_LVL_HI as AL_DRUM_LVL_HI,
    DRUM_LVL_LO as AL_DRUM_LVL_LO,
    DRUM_P_HI as AL_DRUM_P_HI,
    DRUM_P_LO as AL_DRUM_P_LO,
    FUEL_DAMAGE as AL_FUEL_DAMAGE,
    FUEL_TEMP_HI as AL_FUEL_TEMP_HI,
    FW_MISMATCH as AL_FW_MISMATCH,
    GRAPHITE_HI as AL_GRAPHITE_HI,
    ORM_CRITICAL as AL_ORM_CRITICAL,
    ORM_LOW as AL_ORM_LOW,
    OVERSPEED as AL_OVERSPEED,
    PERIOD_SHORT as AL_PERIOD_SHORT,
    PLANT_CRITICAL as AL_PLANT_CRITICAL,
    POWER_HIGH as AL_POWER_HIGH,
    RELIEF_OPEN as AL_RELIEF_OPEN,
    SYNC_FAIL as AL_SYNC_FAIL,
    TURB_TRIP as AL_TURB_TRIP,
    VACUUM_LO as AL_VACUUM_LO,
    VOID_HI as AL_VOID_HI,
};
pub use state::flags::{
    AZ_ACTIVE as FLAG_AZ_ACTIVE,
    FUEL_DAMAGE as FLAG_FUEL_DAMAGE,
    RELIEF_OPEN as FLAG_RELIEF_OPEN,
};
pub use state::{alarm_name, ControlInputs, ReactorState, RodCommand, Telemetry};
