# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project

CoffeeVisual is a Rust application built on the Bevy game engine (pinned to 0.18.1, edition 2024). It renders a procedural 3D scene: a Probat P12-2 coffee roaster (2016 generation, black and stainless) with its cyclone, a coffee bag and a coffee bean, plus an animated roast cycle. Everything is built in Rust code; there are no external models or textures.

Scene conventions: units are metres, +Y up, +Z toward the operator, +X to the operator's right, and the roaster's root sits at the floor under the main cabinet.

Bevy is held at 0.18.x because the installed Rust toolchain is 1.93.1 and Bevy 0.20 requires Rust 1.97+. Upgrade the toolchain before bumping Bevy. Bevy's API changes between minor versions, so check the docs for the pinned version rather than relying on memory.

## Commands

- Run: `cargo run`
- Type-check (faster than a build): `cargo check`
- Lint: `cargo clippy`
- Format: `cargo fmt`
- Tests: `cargo test`, or a subset with `cargo test <name>` (for example `cargo test roaster`).

The first build compiles all of Bevy and takes several minutes. `Cargo.toml` sets `opt-level = 3` for dependencies and `opt-level = 1` for this crate in the dev profile, so later rebuilds stay fast and the app runs at a usable frame rate without `--release`.

## Architecture

The app follows Bevy's ECS pattern. `src/main.rs` builds the `App` with `DefaultPlugins`, adds `RoasterPlugin` and `BagPlugin`, and itself spawns the coffee bean (a slowly spinning `Spin` entity, scaled to a real ~11 mm bean and resting on the floor beside the bag).

- `src/bean.rs`: `coffee_bean_mesh`, the procedural bean mesh.
- `src/bag.rs`: `BagPlugin` and `coffee_bag_mesh`, the stand-up pouch (rounded-rectangle cross-sections, crimped top seal, vertex-colour label band), spawned beside the bean and gently swaying.
- `src/roaster/`: `RoasterPlugin` (`mod.rs`) adds three sub-plugins and spawns the machine.
  - `parts.rs`: the roaster as plain data, a flat `Vec<Spec>` from `build_parts()`. Each `Spec` has a name, a parent index (parents always come before children), a local transform, an optional mesh, a shared material and a `Group` (`Roaster` or `Cyclone`). It touches no ECS, so it is unit-testable.
  - `mesh.rs`: geometry helpers (lathe, arc lathe, extrusion of a convex profile, rounded slab and rect) with a `test_util` for validity checks.
  - `materials.rs`: the handful of shared materials, referred to by the `Mat` enum.
  - `mod.rs`: `spawn_roaster` turns the specs into entities (`Name`, `ChildOf`). Moving parts are named pivot nodes tagged with marker components: `Agitator`, `Drum`, `HopperGate`, `DischargeGate`, `Trier`, `ConsoleButton(1..=3)`. To make a part movable, give its spec a pivot node and add its name to the match in `spawn_roaster`.
  - `demo.rs` (`DemoPlugin`): floor, lights and a hand-written orbit camera (`OrbitCamera`).
  - `controls.rs` (`ControlsPlugin`): `RoasterControls` (resource, the commanded state: hopper gate, discharge gate, trier, drum and agitator motors) and `RoasterCommand` (message that changes it: five toggles, `EmergencyStop`, `Reset`). This is the single control interface. Input, mouse picking and the cycle all send commands; systems ease the parts toward the commanded state. Nothing else should move parts directly. It also draws the help overlay and lit console buttons.
  - `cycle.rs` (`CyclePlugin`): the `RoastPhase` state machine (Idle, Preheat, Charge, Roast, Drop, Cool, Done) in the `RoastCycle` resource. It drives the machine only by sending `RoasterCommand`s and reading `RoasterControls`. It also owns the beans (one shared mesh, a small material pool, scripted kinematic paths, no physics), the temperature and timer readout, and the env switches below. Demo speed is `TIME_SCALE` = 12 simulated seconds per real second, and temperatures are for looks only.

Roaster part sizes are artistic estimates tuned to fit within the seller-reported envelope (X 1.0668, Y 1.9558, Z 1.9304 m for the roaster, cyclone excluded; the cyclone is checked against its own listing size). The tests enforce this, so re-run them after changing dimensions in `parts.rs`.

As the project grows, prefer new `Plugin`s over growing `main`.

## Running it

- Camera: left-drag orbits, scroll zooms, `F`/`B`/`L`/`R` snap to front/rear/left/right views, `T` is a three-quarter view, `G` flies in to the coffee bean.
- Parts: click a part or console button, or press `1` hopper gate, `2` discharge gate, `3` trier, `4` drum, `5` agitator. `Space` is an emergency stop (stops drum and agitator, closes both gates, leaves the trier) and `Backspace` resets to startup state (motors on, gates closed, trier in). A press-release with more than a few pixels of mouse travel counts as a drag, not a click.
- FPS counter: `F3` toggles the bottom-right FPS and frame-time readout (on by default; green at 60+ fps, yellow 30-59, red below 30).
- Roast cycle: `Enter` starts the cycle, skips to the next phase mid-cycle, or resets after Done; `Esc` aborts to Idle with an emergency stop. A full cycle takes about 77 s of real time (924 simulated seconds at 12x).

## Env switches

All are read at startup (`cycle.rs`, except `COFFEEVISUAL_SHOTS` in `demo.rs`).

- `COFFEEVISUAL_BEANS=<n>`: bean count. Default 3,000; unset, invalid or 0 falls back to the default; values above 200,000 are clamped. The hopper pile height scales with the count.
- `COFFEEVISUAL_BENCH=<seconds>`: benchmark mode. Starts the cycle, holds one busy phase (`COFFEEVISUAL_BENCH_PHASE=cool` (default), `charge` or `drop`), turns vsync off, skips 60 warm-up frames, prints a `BENCH_TICK` line every second and one `BENCH_SUMMARY` line (avg fps, 1%-low fps, frame ms, bean animation ms), then exits.
- `COFFEEVISUAL_RECORD=<dir>`: runs one full cycle at a fixed 15 fps of virtual time, saves every frame as `<dir>/fNNNNN.png`, then exits.
- `COFFEEVISUAL_SHOTS=<dir>`: saves a screenshot of each standard view into `<dir>` and exits.

## Performance

Stress test on an M1 Pro, busiest phase (Cool), avg / 1%-low fps:

| Beans | avg fps | 1%-low fps |
|-------|---------|------------|
| 300 | 274 | 126 |
| 3,000 | 194 | 76 |
| 5,000 | 159 | 61 |
| 20,000 | 66 | 23 |
| 100,000 | 14 | 2.9 |

Peak memory stayed under 800 MB. The GPU is the bottleneck; the CPU-side bean animation is tiny. About 5,000 beans is the ceiling for a smooth 60 fps, which is why the default is 3,000. Reproduce with `COFFEEVISUAL_BEANS=5000 COFFEEVISUAL_BENCH=20 cargo run`.

## Testing

Tests live in the modules next to the code (`cargo test`, or `cargo test roaster`). They guard:

- Mesh validity: every roaster mesh and the lathe/extrusion helpers have valid indices and outward normals; the bean and bag meshes have unit, outward normals and matching vertex counts.
- The envelope: the roaster matches the seller dimensions and sits on the floor; the cyclone matches its listing.
- No floating parts: every part's bounding box connects to the rest, and parents come before children with all named pivots present.
- Controls: command semantics (toggles, emergency stop, reset) and damped-motion behaviour.
- Cycle: phase order and transitions, abort, the temperature curve, the cycle driving the machine only through commands, beans staying inside the pan and above the floor, the hopper pile staying inside the funnel (including while draining), and bean-count parsing.

## Gotchas

- Bevy's default font has no degree sign, so the temperature readout uses a plain "C".
- The app cannot record its own screen without a focused window. Agents wanting a screenshot or clip should drive the window with `herdr-desktop`, or use `COFFEEVISUAL_RECORD` / `COFFEEVISUAL_SHOTS`.
- Each git worktree builds its own ~5 GB `target/`. When disk is tight, set `CARGO_TARGET_DIR` to the main checkout's `target/` (for example `CARGO_TARGET_DIR=/Users/waltergibbons/CoffeeVisual/target`).
