//! Procedural control-room soundscape.
//!
//! All sounds are synthesised into 16-bit PCM WAV buffers at startup and played
//! through Bevy's audio plugin. Looping beds (mains hum, ventilation, coolant
//! roar, turbine whine, alarm horns) are mixed live from plant telemetry.

use std::collections::HashMap;
use std::f32::consts::TAU;

use bevy::audio::{AudioSink, AudioSinkPlayback, AudioSource, Volume};
use bevy::prelude::*;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};

use crate::game::{Game, SoundCue};
use crate::sim::state::alm;

pub const SAMPLE_RATE: u32 = 44_100;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum LoopKind {
    Hum,
    Hvac,
    Coolant,
    Turbine,
    Alarm,
    Klaxon,
}

impl LoopKind {
    pub const ALL: [LoopKind; 6] = [
        LoopKind::Hum,
        LoopKind::Hvac,
        LoopKind::Coolant,
        LoopKind::Turbine,
        LoopKind::Alarm,
        LoopKind::Klaxon,
    ];
    fn index(self) -> usize {
        match self {
            LoopKind::Hum => 0,
            LoopKind::Hvac => 1,
            LoopKind::Coolant => 2,
            LoopKind::Turbine => 3,
            LoopKind::Alarm => 4,
            LoopKind::Klaxon => 5,
        }
    }
}

#[derive(Component)]
pub struct LoopSink(pub LoopKind);

#[derive(Resource)]
pub struct AudioBank {
    pub enabled: bool,
    pub loops: HashMap<LoopKind, Handle<AudioSource>>,
    pub cues: HashMap<SoundCue, Handle<AudioSource>>,
    pub smoothed: [f32; 6],
}

impl Default for AudioBank {
    fn default() -> Self {
        Self {
            enabled: false,
            loops: HashMap::new(),
            cues: HashMap::new(),
            smoothed: [0.0; 6],
        }
    }
}

pub struct NucleonAudioPlugin;

impl Plugin for NucleonAudioPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AudioBank>()
            .add_systems(Startup, setup_audio)
            .add_systems(Update, (update_loop_mix, play_cues).in_set(crate::GameSet::Audio));
    }
}

fn setup_audio(
    mut commands: Commands,
    mut sources: ResMut<Assets<AudioSource>>,
    mut bank: ResMut<AudioBank>,
    game: Res<Game>,
) {
    if game.audio_disabled {
        bank.enabled = false;
        return;
    }
    bank.enabled = true;

    let mut add_wav = |bytes: Vec<u8>, sources: &mut Assets<AudioSource>| -> Handle<AudioSource> {
        sources.add(AudioSource { bytes: bytes.into() })
    };

    for kind in LoopKind::ALL {
        let samples = match kind {
            LoopKind::Hum => synth_hum(6.0),
            LoopKind::Hvac => synth_hvac(8.0),
            LoopKind::Coolant => synth_coolant(6.0),
            LoopKind::Turbine => synth_turbine(4.0),
            LoopKind::Alarm => synth_alarm(0.3, 620.0, 465.0, 2.4, false),
            LoopKind::Klaxon => synth_alarm(0.2, 760.0, 560.0, 2.4, true),
        };
        let handle = add_wav(wav_mono(&samples), &mut sources);
        commands.spawn((
            AudioPlayer::new(handle.clone()),
            PlaybackSettings::LOOP.with_volume(Volume::Linear(0.0)),
            LoopSink(kind),
        ));
        bank.loops.insert(kind, handle);
    }

    let mut add_cue = |cue: SoundCue, samples: Vec<f32>, bank: &mut AudioBank, sources: &mut Assets<AudioSource>| {
        let handle = add_wav(wav_mono(&samples), sources);
        bank.cues.insert(cue, handle);
    };
    add_cue(SoundCue::Click, synth_click(), &mut bank, &mut sources);
    add_cue(SoundCue::Relay, synth_relay(), &mut bank, &mut sources);
    add_cue(SoundCue::HeavySwitch, synth_heavy_switch(), &mut bank, &mut sources);
    add_cue(SoundCue::Valve, synth_servo(), &mut bank, &mut sources);
    add_cue(SoundCue::Scram, synth_scram(), &mut bank, &mut sources);
    add_cue(SoundCue::Door, synth_door(), &mut bank, &mut sources);
    add_cue(SoundCue::Success, synth_success(), &mut bank, &mut sources);
    add_cue(SoundCue::Ack, synth_ack(), &mut bank, &mut sources);
    add_cue(SoundCue::SyncFail, synth_sync_fail(), &mut bank, &mut sources);
    add_cue(SoundCue::Paper, synth_paper(), &mut bank, &mut sources);
    add_cue(SoundCue::Footstep, synth_footstep(), &mut bank, &mut sources);
    add_cue(SoundCue::Steam, synth_steam(), &mut bank, &mut sources);
    add_cue(SoundCue::Beep, synth_beep(), &mut bank, &mut sources);
}

fn synth_loop_mix(game: &Game) -> [f32; 6] {
    let master = game.settings.master.clamp(0.0, 1.0);
    if master <= 0.001 {
        return [0.0; 6];
    }
    let in_menu = matches!(game.mode, crate::game::AppMode::Menu(_));
    let paused = matches!(game.mode, crate::game::AppMode::Paused(_));
    let amb = if in_menu { 0.6 } else if paused { 0.35 } else { 1.0 };
    let t = game.reactor.tele();

    let power = (t.p_thermal_mw / 3200.0).clamp(0.0, 1.4);
    let flow = (t.core_flow_kgs / 10_000.0).clamp(0.0, 1.35);
    let rpm = ((t.rpm_tg1 + t.rpm_tg2) * 0.5 / 3000.0).clamp(0.0, 1.25);

    let hum = (0.18 + 0.10 * power + 0.06 * flow) * master * amb;
    let hvac = 0.20 * master * amb;

    // Coolant roar builds with core flow; muted outside gameplay a little.
    let coolant = (flow * 0.34 + t.mcp_speed_avg * 0.12) * master * if in_menu { 0.25 } else { amb };

    // Turbine whine comes from far beyond the room, so it sits under everything.
    let turbine = (rpm * 0.33).powf(1.2) * master * if in_menu { 0.3 } else { 0.8 };

    let unacked = game.flash_mask;
    let critical_bits = alm::AZ_ACTIVE | alm::FUEL_DAMAGE | alm::OVERSPEED | alm::PLANT_CRITICAL;
    let critical_active = game.reactor.s.alarms & critical_bits != 0;
    let alarm_like_mask: u32 = 0x7fff; // tiles 0..=14 are alarm tones, 17 is warn
    let warn_bit = 1u32 << 17;
    let unacked_alarm = (unacked & (alarm_like_mask | warn_bit)) != 0;

    let alarm = if unacked_alarm && !critical_active {
        0.20 * master
    } else {
        0.0
    };
    let klaxon = if unacked_alarm && critical_active {
        0.34 * master
    } else {
        0.0
    };

    [hum, hvac, coolant, turbine, alarm, klaxon]
}

fn update_loop_mix(
    time: Res<Time>,
    game: Res<Game>,
    mut bank: ResMut<AudioBank>,
    mut sinks: Query<(&LoopSink, &mut AudioSink)>,
) {
    if !bank.enabled {
        return;
    }
    let target = synth_loop_mix(&game);
    let dt = time.delta_secs().clamp(0.0, 0.1);
    let k = 1.0 - (-dt * 5.0).exp();
    for i in 0..6 {
        bank.smoothed[i] += (target[i] - bank.smoothed[i]) * k;
    }
    let t = game.reactor.tele();
    let rpm = ((t.rpm_tg1 + t.rpm_tg2) * 0.5 / 3000.0).clamp(0.0, 1.25);
    let flow = (t.core_flow_kgs / 10_000.0).clamp(0.0, 1.35);
    for (sink, mut player) in &mut sinks {
        let kind = sink.0;
        let idx = kind.index();
        let vol = bank.smoothed[idx];
        player.set_volume(Volume::Linear(vol.clamp(0.0, 0.9)));
        match kind {
            LoopKind::Turbine => {
                let _ = player.set_speed((0.62 + rpm * 0.5).clamp(0.3, 1.8));
            }
            LoopKind::Coolant => {
                let _ = player.set_speed((0.74 + flow * 0.42).clamp(0.4, 1.7));
            }
            _ => {}
        }
    }
}

/// Play queued one-shot cues from the game state.
fn play_cues(mut commands: Commands, mut game: ResMut<Game>, bank: Res<AudioBank>) {
    let events: Vec<SoundCue> = game.audio_events.drain(..).collect();
    if !bank.enabled || events.is_empty() {
        return;
    }
    let master = game.settings.master.clamp(0.0, 1.0);
    for cue in events {
        let Some(handle) = bank.cues.get(&cue) else {
            continue;
        };
        let gain = match cue {
            SoundCue::Click => 0.50,
            SoundCue::Relay => 0.55,
            SoundCue::HeavySwitch => 0.70,
            SoundCue::Valve => 0.55,
            SoundCue::Scram => 0.95,
            SoundCue::Door => 0.85,
            SoundCue::Success => 0.55,
            SoundCue::Ack => 0.55,
            SoundCue::SyncFail => 0.55,
            SoundCue::Paper => 0.48,
            SoundCue::Footstep => 0.15,
            SoundCue::Steam => 0.55,
            SoundCue::Beep => 0.40,
        };
        let v = (gain * master).clamp(0.0, 1.0);
        if v <= 0.001 {
            continue;
        }
        commands.spawn((
            AudioPlayer::new(handle.clone()),
            PlaybackSettings::DESPAWN.with_volume(Volume::Linear(v)),
        ));
    }
}

// ===========================================================================
// WAV encoding
// ===========================================================================

pub fn wav_mono(samples: &[f32]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for &s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

fn n(seconds: f32) -> usize {
    (seconds * SAMPLE_RATE as f32).round() as usize
}

fn envelope(t: f32, dur: f32, attack: f32, release: f32) -> f32 {
    if t < 0.0 || t > dur {
        return 0.0;
    }
    let a = (t / attack.max(1e-4)).clamp(0.0, 1.0);
    let r = ((dur - t) / release.max(1e-4)).clamp(0.0, 1.0);
    a.min(r)
}

fn normalize(samples: &mut [f32], peak: f32) {
    let m = samples.iter().fold(0.0f32, |acc, v| acc.max(v.abs()));
    if m > 1e-6 {
        let g = peak / m;
        for s in samples.iter_mut() {
            *s *= g;
        }
    }
}

/// Crossfade the tail (extra `fade_s` generated at the end) into the head so
/// the buffer loops without a click.
fn loopify(samples: &mut Vec<f32>, loop_len: usize, fade_len: usize) {
    for i in 0..fade_len {
        let t = i as f32 / fade_len as f32;
        samples[i] = samples[i] * t + samples[loop_len + i] * (1.0 - t);
    }
    samples.truncate(loop_len);
}

// ===========================================================================
// Continuous beds
// ===========================================================================

fn synth_hum(seconds: f32) -> Vec<f32> {
    let len = n(seconds);
    let mut out = vec![0.0f32; len];
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let lfo = 0.92 + 0.08 * (TAU * 0.5 * t).sin();
        *s = lfo
            * (0.58 * (TAU * 50.0 * t).sin()
                + 0.24 * (TAU * 100.0 * t + 0.4).sin()
                + 0.09 * (TAU * 150.0 * t + 1.3).sin()
                + 0.04 * (TAU * 200.0 * t + 0.7).sin())
            + 0.04 * (TAU * 49.4 * t).sin();
    }
    normalize(&mut out, 0.72);
    out
}

fn synth_hvac(seconds: f32) -> Vec<f32> {
    let mut rng = StdRng::seed_from_u64(0x4856_4143);
    let loop_len = n(seconds);
    let fade = n(0.35);
    let mut buf = vec![0.0f32; loop_len + fade];
    let mut brown = 0.0f32;
    let mut lp = 0.0f32;
    for (i, s) in buf.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let white: f32 = rng.gen_range(-1.0..1.0);
        brown = brown * 0.992 + white * 0.025;
        let cutoff = 0.022;
        lp += (brown * 3.0 - lp) * cutoff;
        let lfo = 0.8 + 0.2 * (TAU * 0.125 * t).sin();
        let hum = 0.22 * (TAU * 28.0 * t).sin() + 0.09 * (TAU * 56.0 * t + 0.8).sin();
        *s = (lp * 2.2 * lfo + hum * 0.35) * 0.7 + 0.02 * white;
    }
    loopify(&mut buf, loop_len, fade);
    normalize(&mut buf, 0.55);
    buf
}

fn synth_coolant(seconds: f32) -> Vec<f32> {
    let mut rng = StdRng::seed_from_u64(0x434f_4f4c);
    let loop_len = n(seconds);
    let fade = n(0.3);
    let mut buf = vec![0.0f32; loop_len + fade];
    // State-variable bandpass around 210 Hz + low pump drone.
    let mut low = 0.0f32;
    let mut band = 0.0f32;
    let f = 2.0 * (std::f32::consts::PI * 210.0 / SAMPLE_RATE as f32).sin();
    let q = 0.55f32;
    for (i, s) in buf.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let white: f32 = rng.gen_range(-1.0..1.0);
        let high = white - low - q * band;
        band += f * high;
        low += f * band;
        let lfo = 0.84 + 0.16 * (TAU * 0.3333 * t + 0.6).sin();
        let drone = 0.32 * (TAU * 98.0 * t).sin()
            + 0.18 * (TAU * 196.0 * t + 0.3).sin()
            + 0.07 * (TAU * 294.0 * t + 1.2).sin();
        let rumble = 0.26 * (TAU * 49.0 * t).sin();
        *s = (band * 0.62 + drone * 0.48 + rumble * 0.35) * lfo;
    }
    loopify(&mut buf, loop_len, fade);
    normalize(&mut buf, 0.72);
    buf
}

fn synth_turbine(seconds: f32) -> Vec<f32> {
    let mut rng = StdRng::seed_from_u64(0x5455_5242);
    let loop_len = n(seconds);
    let fade = n(0.25);
    let mut buf = vec![0.0f32; loop_len + fade];
    let mut low = 0.0f32;
    let mut band = 0.0f32;
    let f = 2.0 * (std::f32::consts::PI * 760.0 / SAMPLE_RATE as f32).sin();
    let q = 0.9f32;
    for (i, s) in buf.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let white: f32 = rng.gen_range(-1.0..1.0);
        let high = white - low - q * band;
        band += f * high;
        low += f * band;
        let am = 0.72 + 0.28 * (TAU * 25.0 * t).sin();
        let whine = 0.42 * (TAU * 300.0 * t).sin()
            + 0.26 * (TAU * 600.0 * t + 0.4).sin()
            + 0.16 * (TAU * 900.0 * t + 1.1).sin()
            + 0.12 * (TAU * 1200.0 * t + 0.2).sin()
            + 0.08 * (TAU * 1800.0 * t + 0.9).sin()
            + 0.16 * (TAU * 301.3 * t + 0.7).sin();
        let body = 0.25 * (TAU * 100.0 * t).sin() + 0.1 * (TAU * 200.0 * t).sin();
        *s = whine * am * 0.55 + band * 0.26 + body;
    }
    loopify(&mut buf, loop_len, fade);
    normalize(&mut buf, 0.68);
    buf
}

fn synth_alarm(half_period: f32, hi: f32, lo: f32, seconds: f32, harsh: bool) -> Vec<f32> {
    let len = n(seconds);
    let mut out = vec![0.0f32; len];
    let period = half_period * 2.0;
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let phase = t % period;
        let is_hi = phase < half_period;
        let freq = if is_hi { hi } else { lo };
        let local_t = if is_hi { phase } else { phase - half_period };
        let env = envelope(local_t, half_period, 0.008, 0.035) * 0.92;
        let th = TAU * freq * t;
        let mut v = th.sin();
        if harsh {
            v += 0.34 * (3.0 * th).sin() + 0.2 * (5.0 * th).sin() + 0.12 * (7.0 * th).sin();
            v *= 0.8 + 0.2 * (TAU * 38.0 * t).sin();
            v *= 0.75;
        } else {
            v += 0.22 * (2.0 * th).sin() + 0.08 * (3.0 * th).sin();
            v *= 0.62;
        }
        *s = v * env;
    }
    // Short crossfade to avoid a loop click.
    let fade = n(0.02);
    if len > fade * 2 {
        for i in 0..fade {
            let k = i as f32 / fade as f32;
            out[len - fade + i] *= 1.0 - k;
        }
    }
    out
}

// ===========================================================================
// One-shots
// ===========================================================================

fn synth_click() -> Vec<f32> {
    let mut rng = StdRng::seed_from_u64(0x434c_4943);
    let len = n(0.075);
    let mut out = vec![0.0f32; len];
    let mut bp = 0.0f32;
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let white: f32 = rng.gen_range(-1.0..1.0);
        let hp = white - bp * 0.92;
        bp += (white - bp) * 0.28;
        let noise = hp * (-t / 0.006).exp() * 0.7;
        let ping = (TAU * 1900.0 * t).sin() * (-t / 0.014).exp() * 0.5
            + (TAU * 3200.0 * t).sin() * (-t / 0.006).exp() * 0.25;
        let thunk = (TAU * 170.0 * t).sin() * (-t / 0.028).exp() * 0.55;
        *s = noise + ping + thunk;
    }
    normalize(&mut out, 0.8);
    out
}

fn synth_beep() -> Vec<f32> {
    let len = n(0.11);
    let mut out = vec![0.0f32; len];
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let env = envelope(t, 0.11, 0.004, 0.04);
        let th = TAU * 880.0 * t;
        *s = (th.sin() + 0.25 * (2.0 * th).sin()) * env * 0.5;
    }
    out
}

fn synth_relay() -> Vec<f32> {
    let mut rng = StdRng::seed_from_u64(0x5245_4c41);
    let len = n(0.14);
    let mut out = vec![0.0f32; len];
    let mut filt = 0.0f32;
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let white: f32 = rng.gen_range(-1.0..1.0);
        filt += (white - filt) * 0.45;
        let burst = |t0: f32, amp: f32| -> f32 {
            let d = t - t0;
            if d < 0.0 {
                0.0
            } else {
                let noise = (white - filt) * (-d / 0.006).exp() * 0.9;
                let ping = (TAU * 1250.0 * d).sin() * (-d / 0.018).exp() * 0.4;
                let low = (TAU * 140.0 * d).sin() * (-d / 0.025).exp() * 0.45;
                (noise + ping + low) * amp
            }
        };
        *s = burst(0.0, 1.0) + burst(0.048, 0.7);
    }
    normalize(&mut out, 0.78);
    out
}

fn synth_heavy_switch() -> Vec<f32> {
    let mut rng = StdRng::seed_from_u64(0x5357_4954);
    let len = n(0.34);
    let mut out = vec![0.0f32; len];
    let mut filt = 0.0f32;
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let white: f32 = rng.gen_range(-1.0..1.0);
        filt += (white - filt) * 0.25;
        let snap = (white - filt) * (-t / 0.015).exp() * 0.8;
        let clunk_f = 110.0 - 40.0 * (t / 0.34).min(1.0);
        let clunk = (TAU * clunk_f * t).sin() * (-t / 0.085).exp() * 0.95;
        let hum = (TAU * 100.0 * t).sin() * envelope(t, 0.34, 0.015, 0.16) * 0.14;
        let rattle = if t > 0.045 {
            (white - filt) * (-(t - 0.045) / 0.02).exp() * 0.3
        } else {
            0.0
        };
        *s = snap + clunk + hum + rattle;
    }
    normalize(&mut out, 0.86);
    out
}

fn synth_servo() -> Vec<f32> {
    let mut rng = StdRng::seed_from_u64(0x5345_5256);
    let dur = 0.56;
    let len = n(dur);
    let mut out = vec![0.0f32; len];
    let mut low = 0.0f32;
    let mut band = 0.0f32;
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let u = (t / dur).clamp(0.0, 1.0);
        let center = 320.0 + 1050.0 * u * u * (3.0 - 2.0 * u);
        let f = 2.0 * (std::f32::consts::PI * center / SAMPLE_RATE as f32).sin();
        let white: f32 = rng.gen_range(-1.0..1.0);
        let high = white - low - 0.5 * band;
        band += f * high;
        low += f * band;
        let env = envelope(t, dur, 0.03, 0.11);
        let motor = 0.3 * (TAU * 112.0 * t).sin() * (0.7 + 0.3 * (TAU * 24.0 * t).sin());
        let whirr = band * 0.42 + motor;
        *s = whirr * env;
    }
    normalize(&mut out, 0.62);
    out
}

fn synth_scram() -> Vec<f32> {
    let mut rng = StdRng::seed_from_u64(0x5343_5241);
    let dur = 1.8;
    let len = n(dur);
    let mut out = vec![0.0f32; len];
    let mut filt = 0.0f32;
    let clank_times = [0.06f32, 0.18, 0.31, 0.46, 0.64, 0.85];
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let white: f32 = rng.gen_range(-1.0..1.0);
        filt += (white - filt) * 0.35;
        // Deep impact thump with pitch drop.
        let f = 82.0 * (-t * 1.7).exp() + 36.0;
        let phase = TAU * (36.0 * t + (82.0 - 36.0) / 1.7 * (1.0 - (-t * 1.7).exp()));
        let _ = f;
        let thump = phase.sin() * (-t / 0.32).exp() * 1.0;
        let crack = (white - filt) * (-t / 0.022).exp() * 0.95;
        let mut v = thump + crack;
        // Heavy graphite rod clatter as the bank drives in.
        for &ct in &clank_times {
            let d = t - ct;
            if d >= 0.0 && d < 0.5 {
                let n_env = (-d / 0.045).exp();
                let ring = (TAU * (980.0 + ct * 700.0) * d).sin() * (-d / 0.085).exp();
                let body = (white - filt) * n_env * 0.55 + ring * 0.36 + (TAU * 145.0 * d).sin() * n_env * 0.5;
                v += body * (0.65 - ct * 0.35);
            }
        }
        // Low mechanical rumble lasting through the rod travel.
        let rumble = (white - filt) * envelope(t, dur, 0.05, 0.7) * 0.22;
        let low_drone = (TAU * 48.0 * t).sin() * envelope(t, dur, 0.08, 0.9) * 0.22;
        v += rumble + low_drone;
        *s = v;
    }
    normalize(&mut out, 0.96);
    out
}

fn synth_door() -> Vec<f32> {
    let mut rng = StdRng::seed_from_u64(0x444f_4f52);
    let len = n(0.62);
    let mut out = vec![0.0f32; len];
    let mut filt = 0.0f32;
    let hits = [(0.0f32, 1.0f32), (0.13, 0.8), (0.28, 0.55)];
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let white: f32 = rng.gen_range(-1.0..1.0);
        filt += (white - filt) * 0.4;
        let mut v = 0.0;
        for &(ht, amp) in &hits {
            let d = t - ht;
            if d >= 0.0 {
                let thud = (TAU * 68.0 * d).sin() * (-d / 0.075).exp() * 0.9;
                let knock = (TAU * 190.0 * d).sin() * (-d / 0.03).exp() * 0.45;
                let rattle = (white - filt) * (-d / 0.035).exp() * 0.4;
                v += (thud + knock + rattle) * amp;
                // bolt chain jangle
                if d > 0.02 && d < 0.25 {
                    let j = d - 0.02;
                    v += (TAU * 1550.0 * j).sin() * (-j / 0.06).exp() * 0.12 * amp;
                }
            }
        }
        *s = v;
    }
    normalize(&mut out, 0.88);
    out
}

fn synth_success() -> Vec<f32> {
    let dur = 0.95;
    let len = n(dur);
    let mut out = vec![0.0f32; len];
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let mut v = 0.0;
        for &(t0, f, amp) in &[(0.0f32, 587.33f32, 1.0f32), (0.16, 880.0, 0.9), (0.16, 1318.5, 0.25)] {
            let d = t - t0;
            if d >= 0.0 {
                let env = (-d / 0.22).exp() * (d / 0.008).min(1.0);
                v += amp * env * ((TAU * f * d).sin() + 0.3 * (TAU * 2.0 * f * d).sin() * (-d / 0.08).exp() + 0.12 * (TAU * 3.0 * f * d).sin() * (-d / 0.04).exp());
            }
        }
        *s = v;
    }
    normalize(&mut out, 0.58);
    out
}

fn synth_ack() -> Vec<f32> {
    let len = n(0.16);
    let mut out = vec![0.0f32; len];
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let env = (-t / 0.05).exp();
        let blip = (TAU * 820.0 * t).sin() * env * 0.55 + (TAU * 410.0 * t).sin() * env * 0.25;
        let click = (TAU * 2100.0 * t).sin() * (-t / 0.004).exp() * 0.25;
        *s = blip + click;
    }
    normalize(&mut out, 0.55);
    out
}

fn synth_sync_fail() -> Vec<f32> {
    let dur = 0.42;
    let len = n(dur);
    let mut out = vec![0.0f32; len];
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let f = 330.0 - 110.0 * (t / dur);
        let env = envelope(t, dur, 0.006, 0.08);
        let rough = 0.6 + 0.4 * (TAU * 46.0 * t).sin().signum() * 0.5;
        let th = TAU * f * t;
        *s = ((th.sin()) + 0.35 * (3.0 * th).sin()) * rough * env * 0.6;
    }
    normalize(&mut out, 0.55);
    out
}

fn synth_paper() -> Vec<f32> {
    let mut rng = StdRng::seed_from_u64(0x5041_5045);
    let dur = 0.38;
    let len = n(dur);
    let mut out = vec![0.0f32; len];
    let mut lp = 0.0f32;
    let mut hp = 0.0f32;
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let white: f32 = rng.gen_range(-1.0..1.0);
        lp += (white - lp) * 0.35;
        hp = lp - hp * 0.2 - lp * 0.1;
        let u = t / dur;
        let env = (u * std::f32::consts::PI).sin().powf(1.6) * (0.65 + 0.35 * (TAU * 17.0 * t).sin());
        *s = (lp * 0.55 + (white - lp) * 0.12) * env;
    }
    normalize(&mut out, 0.45);
    out
}

fn synth_footstep() -> Vec<f32> {
    // Soft rubber sole on worn lino: a low body thump plus a short brushed
    // scuff. No click and no high-frequency hiss.
    let mut rng = StdRng::seed_from_u64(0x5354_4550);
    let dur = 0.24;
    let len = n(dur);
    let mut out = vec![0.0f32; len];
    let mut lp = 0.0f32;
    let mut lp2 = 0.0f32;
    let mut bp = 0.0f32;
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let white: f32 = rng.gen_range(-1.0..1.0);
        // Two-pole low-pass for the heavy body of the step.
        lp += (white - lp) * 0.045;
        lp2 += (lp - lp2) * 0.06;
        // Soft band-limited mid for the sole scuff.
        bp += (white - bp) * 0.10;
        let body_env = (1.0 - (-t / 0.004).exp()) * (-t / 0.060).exp();
        let pitch = 62.0 - 14.0 * (t / 0.09).min(1.0);
        let thump = (TAU * pitch * t).sin() * body_env * 0.78
            + (TAU * pitch * 2.0 * t).sin() * body_env * 0.14;
        let scuff_env = (1.0 - (-t / 0.014).exp()) * (-t / 0.080).exp();
        let scuff = (lp2 * 1.6 + bp * 0.08) * scuff_env * 0.32;
        *s = thump + scuff;
    }
    let fade = n(0.03);
    for k in 0..fade {
        let g = 1.0 - k as f32 / fade as f32;
        out[len - 1 - k] *= g;
    }
    normalize(&mut out, 0.42);
    out
}

fn synth_steam() -> Vec<f32> {
    let mut rng = StdRng::seed_from_u64(0x5354_4541);
    let dur = 0.8;
    let len = n(dur);
    let mut out = vec![0.0f32; len];
    let mut lp = 0.0f32;
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let white: f32 = rng.gen_range(-1.0..1.0);
        lp += (white - lp) * 0.55;
        let hiss = white - lp;
        let env = envelope(t, dur, 0.015, 0.55);
        *s = hiss * env * 0.7;
    }
    normalize(&mut out, 0.5);
    out
}
