# Nucleon

A first-person 3D RBMK-1000 control room simulator in Rust (Bevy 0.16).

## Download

Get the latest release from [Releases](https://github.com/naomytocin/nucleon/releases):

| Platform | File |
|---|---|
| macOS 11+ (Apple silicon and Intel) | `Nucleon-<version>-macos-universal.dmg` |
| Linux x86_64 | `Nucleon-<version>-linux-x86_64.AppImage` |
| Windows x64 | `Nucleon-<version>-windows-x64-setup.exe` (or `Nucleon-<version>-windows-x64-portable.zip`) |

## Features

- 10-step guided tutorial from cold shutdown to first power.
- 8 scenarios: cold start, hot standby, full power, load follow, MCP trip,
  turbine trip, loss of feedwater, 1986 xenon transient.
- Three operator stations (F1 reactor, F2 coolant, F3 turbine), the main
  console, alarm annunciators and a telemetry HUD.
- Controls: `WASD` move, mouse look, `E` interact, `F1`-`F3` stations,
  `X` acknowledge, `1`-`4` time clock, `Space` hold, `Esc` pause.

## Physics

Ported from the NucleonWeb engine (about 2,900 lines of Rust):

- Point kinetics with 6 delayed neutron groups, decay heat, Doppler, void,
  graphite and coolant reactivity, xenon-135/iodine-135 poisoning.
- Control rods in 4 groups (RR, AR, AZ, USP), graphite displacer tip effect,
  AR-2 regulator, ORM margin.
- 4-node coolant channels, drum separators, 8 MCPs, 4 feedwater pumps,
  BRU-K bypass, deaerator, condenser.
- 2 x 500 MW turbogenerators with governor, synchronisation window, breaker
  load rejection, overspeed trip and vacuum.
- Automatic AZ-5 trips, interlocks, alarms, retrofitted and legacy parameter
  sets. Deterministic `f64` state; 20 physics tests.

## Graphics and audio

- All art is procedural: the control room, curved console bank, panoramic mimic
  wall, reactor core map, dials, signs and textures are built in code at startup.
- Forward PBR renderer with HDR bloom, FXAA, Tony McMapface tonemapping and
  shadows. Quality presets LOW to ULTRA control bloom, shadows and MSAA.
  No hardware ray tracing.
- All audio is synthesised at startup: loop beds and cues mixed from telemetry.
- Fonts are embedded (IBM Plex Mono, Barlow Condensed, SIL OFL).
- Settings (quality, exposure, bloom, FOV, sensitivity, master volume) save
  between runs in a plain text file.

## Build

```sh
cargo build --release
cargo test            # physics checks
```

## Release

```sh
packaging/release.sh 1.1.0
```

The script bumps `Cargo.toml`, commits, tags `v1.1.0`, pushes `main` and the
tag, builds the universal macOS binary and DMG locally, installs
`~/Applications/Nucleon.app`, and creates the GitHub release with the DMG.
GitHub Actions then adds the Linux AppImage and Windows installer to the same
release. A tag push alone also triggers the workflow (macOS job on a GitHub
runner is best-effort and does not block the release).

## License

MIT. Fonts are under the SIL Open Font License; see `assets/licenses/`.
