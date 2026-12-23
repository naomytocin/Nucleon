# NUCLEON

A first-person 3D RBMK-1000 control room simulator, written in Rust with Bevy.
You stand at the operator's console of an aged Soviet reactor hall: every dial,
switch, alarm tile and valve answers to a real plant physics model.

## Download

Get the latest release from [Releases](https://github.com/naomytocin/nucleon/releases):

| Platform | File |
|---|---|
| macOS 11+ (Apple silicon and Intel) | `NUCLEON-<version>-macos-universal.dmg` |
| Linux x86_64 | `NUCLEON-<version>-linux-x86_64.AppImage` |
| Windows x64 | `NUCLEON-<version>-windows-x64-setup.exe` (or the portable `.zip`) |

## What you do

- **10-step guided tutorial** from cold shutdown to first power.
- **8 scenarios**: cold start, hot standby, full power, load follow, MCP trip,
  turbine trip, loss of feedwater, and a 1986-configuration xenon transient.
- **Three operator stations** (F1 reactor, F2 coolant, F3 turbine) plus the
  main console, an alarm annunciator, and a telemetry bar.
- **Controls**: `WASD` move, mouse look, `E` interact, `F1`-`F3` stations,
  `X` acknowledge, `1`-`4` time clock, `Space` hold, `Esc` pause.

## Tech

### Physics (ported from the NucleonWeb engine, ~2,900 lines of Rust)

- **Point kinetics**: 6 delayed neutron groups, prompt jump, RK4 integration
  with sub-steps down to 8.3 ms; 3-group decay heat.
- **Reactivity budget**: Doppler (fuel), positive void coefficient with power
  gain, graphite temperature, coolant temperature, xenon-135/iodine-135 with
  burnout (the iodine pit), and excess reactivity.
- **Control rods**: 4 groups (RR, AR, AZ, USP). S-curve worth, graphite
  displacer tip effect (positive scram), drive speeds, automatic AR-2
  regulator, ORM margin.
- **Thermal-hydraulics**: 4-node coolant channel, slip-correlated void model,
  saturated steam/water tables, drum separators, 8 main circulation pumps,
  4 feedwater pumps, BRU-K bypass, deaerator, condenser.
- **Turbogenerators**: 2 x 500 MW units with shaft inertia, governor valves,
  synchronisation window, breaker load rejection, overspeed trip, vacuum.
- **Protections and scenarios**: automatic AZ-5 trips, interlocks, alarm
  bits, two parameter sets (retrofitted and legacy 1986).
- Deterministic `f64` state; 20 physics tests cover startup, scram, the
  positive scram spike, the iodine pit and reproducibility.

### Graphics (Bevy 0.16 PBR, deferred renderer)

- Full control room built in code: desks, panels, mimic board, gauges, doors,
  windows, ceiling lights, props.
- **Procedural materials**: every texture, normal map, dial face, poster and
  sign is painted into RGBA buffers at startup (fBm noise, height-to-normal).
  No bitmap art files.
- **Post-processing**: HDR bloom, FXAA, Tony McMapface tonemapping, SSAO,
  screen-space reflections, shadows; quality presets LOW to ULTRA.
- Live settings for quality, exposure, bloom and FOV. No hardware ray tracing.

### Audio (no audio files)

- Every sound is synthesised into 16-bit 44.1 kHz PCM at startup.
- Six looping beds (mains hum, ventilation, coolant roar, turbine whine, alarm
  horn, klaxon) mixed live from plant telemetry.
- Cues for switches, relays, footsteps, alarms and the AZ-5 scram.

### Game and interface

- First-person movement with collision, interaction raycast and focus prompts.
- HUD, station screens, tutorial bar, pause menu, settings, operator's card.
- All UI drawn with Bevy UI from code; fonts embedded (IBM Plex Mono, Barlow
  Condensed, SIL OFL). Settings save between runs as a plain text file.

## Build

```sh
cargo build --release
cargo test            # physics checks
```

Versioning follows SemVer in `Cargo.toml`. A push of a `vX.Y.Z` tag builds
macOS (universal DMG), Linux (AppImage) and Windows (setup EXE + portable ZIP)
and publishes a GitHub release. Packaging files live in `packaging/`.

## License

MIT. Fonts are under the SIL Open Font License; see `assets/licenses/`.
