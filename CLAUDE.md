# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project

CoffeeVisual is a Rust application built on the Bevy game engine (pinned to 0.18.1, edition 2024). It renders a procedural 3D scene: a Probat P12-2 coffee roaster (2016 generation, black and stainless) with its cyclone, a coffee bag and a coffee bean, plus an animated roast cycle. Everything is built in Rust code; there are no external models or textures.

Scene conventions: units are metres, +Y up, +Z toward the operator, +X to the operator's right, and the roaster's root sits at the floor under the main cabinet.

Bevy is held at 0.18.x because the installed Rust toolchain is 1.93.1 and Bevy 0.20 requires Rust 1.97+. Upgrade the toolchain before bumping Bevy. Bevy's API changes between minor versions, so check the docs for the pinned version rather than relying on memory.

The project is MIT licensed (`LICENSE`) and `README.md` is the public GitHub front page (screenshot in `docs/screenshot.png`); keep the README's controls table and `docs/environment.md` (the env variables) in step with the code.

## Commands

- Run: `cargo run`
- Type-check (faster than a build): `cargo check`
- Lint: `cargo clippy`
- Format: `cargo fmt`
- Tests: `cargo test`, or a subset with `cargo test <name>` (for example `cargo test roaster`).

The first build compiles all of Bevy and takes several minutes. `Cargo.toml` sets `opt-level = 3` for dependencies and `opt-level = 1` for this crate in the dev profile, so later rebuilds stay fast and the app runs at a usable frame rate without `--release`.

## CI

`.github/workflows/ci.yml` runs on pushes to main and on pull requests (Ubuntu, Rust 1.93.1 as in `rust-version`, Bevy's Linux build dependencies, `Swatinem/rust-cache`): `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` and `python3 scripts/test_bench.py`. No test needs a GPU or display. The `physics-engine` feature is not built in CI. Keep clippy warning-free: CI fails on any warning. When the toolchain pin changes, update `ci.yml`, `rust-version` and this file together.

## Architecture

The app follows Bevy's ECS pattern. `src/main.rs` builds the `App` with `DefaultPlugins`, adds `RoasterPlugin`, `BagPlugin`, `BeanPlugin` and `UiPlugin` (main only adds plugins).

- `src/bean.rs`: `coffee_bean_mesh`, the procedural bean mesh, and `BeanPlugin`, the hero bean (a slowly spinning entity, scaled to a real ~11 mm bean, resting on the floor beside the bag; `BEAN_SCALE`, `BEAN_POSITION`).
- `src/bag.rs`: `BagPlugin` and `coffee_bag_mesh`, the stand-up pouch (rounded-rectangle cross-sections, crimped top seal, cream label band as vertex colours over a procedural kraft-paper texture), spawned beside the bean and gently swaying.
- `src/roaster/`: `RoasterPlugin` (`mod.rs`) adds three sub-plugins and spawns the machine.
  - `parts.rs`: the roaster as plain data, a flat `Vec<Spec>` from `build_parts()`. Each `Spec` has a name, a parent index (parents always come before children), a local transform, an optional mesh, a shared material and a `Group` (`Roaster` or `Cyclone`). It touches no ECS, so it is unit-testable.
  - `mesh.rs`: geometry helpers (lathe, arc lathe, extrusion of a convex profile, rounded slab and rect) with a `test_util` for validity checks.
  - `materials.rs`: the handful of shared materials, referred to by the `Mat` enum. Stainless (`Brushed`, `Steel`) uses a procedural brushed-grain metallic-roughness map; the black powder coat has a faint clearcoat. Do not enable `anisotropy_strength` on the roaster meshes: without an environment map it blows the steel out to pure white.
  - `textures.rs`: procedural, tileable, mipmapped textures generated at startup (brushed metal roughness, kraft paper). `build` makes the mip chain by hand.
  - `mod.rs`: `spawn_roaster` turns the specs into entities (`Name`, `ChildOf`). Moving parts are named pivot nodes. It tags nothing: **`controls.rs::setup_controls` is the one name-to-part table** (its `match` on the node name binds the marker components `Agitator`, `Drum`, `HopperGate` and `ConsoleButton(1..=3)`, which live in `controls.rs`, plus rest pose, joint, rotor, click observer and hover; also `Selector`, `EStopButton` and `EStopCollar`, which have no marker). To make a part movable, give its spec a named pivot node and add its name to that match (and a `Kind` if it is a new joint). `Agitator`, `Drum` and `ConsoleButton` are read by the rotors and lamps, `HopperGate` by the physics (the gate plate).
  - `demo.rs` (`DemoPlugin`): the hand-written orbit camera (`OrbitCamera`) and the screenshot tour. `CameraView` (message: Front, Back, Left, Right, ThreeQuarter, Bean) is what the F/B/L/R/T/G keys and the view buttons send.
  - `look.rs`: lighting and rendering look. A procedural studio cubemap (generated in code, no asset) feeds `GeneratedEnvironmentMapLight` on the camera so the metals reflect softboxes; key (shadowed, 4 cascades, 2048 map), fill and rim directional lights; a procedural concrete floor texture; linear distance fog to a horizon colour; camera with `Hdr`, AgX tonemapping, gentle `Bloom` and SMAA. Tune the environment's `intensity` against the directional lights.
  - `controls.rs` (`ControlsPlugin`): `RoasterControls` (resource, the commanded state: hopper gate, discharge gate, trier, drum and agitator motors) and `RoasterCommand` (message that changes it: five toggles, `EmergencyStop`, `Reset`). This is the single control interface. Input, mouse picking and the cycle all send commands; systems ease the parts toward the commanded state. Nothing else should move parts directly. `drive_joints` writes a joint's Transform only while it is moving (it snaps exactly to its target when settled). It also lights the console buttons.
  - `settings.rs`: the settings pop-up's rules, no ECS and unit-tested: `BEAN_STEPS` (300, 1,000, 3,000, 5,000), `SPEED_STEPS` (6, 12, 24, 48), `Settings` (bean count, speed, `locked` for bench/record runs), `SettingsRequest` (message: `Beans`, `Physics`, `Speed`) and `apply`, which allows bean and physics changes only in Idle or Done, not while `BeanSettling`, only for counts on `BEAN_STEPS` (so never above the 8,000 physics cap), and not above the physics cap for the physics switch. Physics on/off is the `PhysicsMode` resource (`Custom` <-> `Off`).
  - `cycle/` (`CyclePlugin`; `mod.rs` has `CycleAction`, the keys and `drive_cycle`; `phase.rs` the `RoastPhase` clock, `RoastCycle`, temperature curve and colour ramp; `script.rs` the scripted `Bean` paths; `beans.rs` the bean entities, shared material and `animate_beans`; `respawn.rs` `apply_settings`; `modes.rs` the bench and record plans). Nothing under `cycle/` imports `physics/`: what both need (`RoastPhase`, `TIME_SCALE`, `DOOR_POS`, `hash01`, the bean count, `PhysicsMode`, `PHYSICS_MAX_BEANS`, the physics timing counters) is in `roaster/shared.rs`, and `src/util.rs` has `smoothstep`. The cycle is the `RoastPhase` state machine (Idle, Preheat, Charge, Roast, Drop, Cool, Done) in the `RoastCycle` resource. It drives the machine only by sending `RoasterCommand`s and reading `RoasterControls`. `CycleAction` (message: `Next` = Enter, `Abort` = Esc) is how keys and the on-screen buttons drive it. `apply_settings` handles `SettingsRequest`s: a new count or physics mode despawns the beans, rebuilds the mesh and material pool, spawns the new batch (hidden while the physics settles), sets `BeanSettling` (physics on), resets the cycle to Idle and sends `RespawnBeans`; the physics `rebuild_custom` is ordered `.after(apply_settings)`, so the old driver is dropped in the same frame the new batch appears (`Driver::pose_at` also returns `None` for an out-of-range bean). `physics/mod.rs` then settles the new pile on a background task (`AsyncComputeTaskPool`, `BeanSettling` is true meanwhile, the cycle ignores input) and installs the driver. It also owns the beans (one shared mesh and ONE shared `BeanMaterial` (`bean_material.rs`, `ExtendedMaterial<StandardMaterial, BeanExt>` plus `bean_material.wgsl`): each bean's `MeshTag` indexes a palette uniform of `COLOR_STEPS` x `BEAN_VARIANTS` entries (colour, roughness, reflectance: each bean keeps a fixed brightness/roughness variant; roasted steps are glossier), so all beans batch into few draws; with physics on, the drawn size follows the collision radius (`Driver::visual_scale`, `pile_r / BEAN_R` while in the hopper, 1 in the pan; `apply_custom` writes the scale), so a pile shrunk to fit the funnel is not drawn overlapping, while `off` keeps `BEAN_DEMO_SCALE` (2.5x real); beans carry `NotShadowCaster` and their `Transform`s are written only when the pose changed; it also holds the scripted kinematic paths used when physics is `off`), the temperature curve and the env switches below. Demo speed is a setting (`Settings::speed`, 6/12/24/48x, default 12x = `TIME_SCALE`, the reference every scripted timing is written against, so the choreography simply scales with the phase), and temperatures are for looks only.

Roaster part sizes are artistic estimates tuned to fit within the seller-reported envelope (X 1.0668, Y 1.9558, Z 1.9304 m for the roaster, cyclone excluded; the cyclone is checked against its own listing size). The tests enforce this, so re-run them after changing dimensions in `parts.rs`.

- `src/ui/` (`UiPlugin`): the control screen, Bevy built-in UI only, one shared style. `style.rs` (palette, sizes, `panel`/`text`/`button`/`chip_button`/`key_chip` helpers, `ButtonState` lit/disabled look, the embedded Fira Mono as `UiFont`), `help.rs` (the `H  Help` hint, `HelpOpen`, centred help panel built from the `HELP` table), `progress.rs` (top-centre phase strip, timer, temperature, FIRST CRACK badge; redraws only when the shown values change), `controlbar.rs` (bottom-centre buttons; `BarAction::dispatch` maps each to the `CycleAction` / `RoasterCommand` / `CameraView` its key sends, so there is no duplicate logic), `mod.rs` (`UiSlots` containers, `UiPointer`). `settings.rs` (the gear button, key `S`, and the pop-up: bean count, physics, demo speed, FPS counter, help hint; it holds no rules, it sends `SettingsRequest`s and flips `ShowFps` / `ShowHelpHint`). `mod.rs` documents how to add more panels. `src/fps.rs` is the F3 counter in the same style. `UiPointer::over_ui` / `press_on_ui` keep clicks on panels from orbiting the camera or picking parts behind them.

As the project grows, prefer new `Plugin`s over growing `main`.

## Headless mode (use it for every check)

**Agents: run every bench, screenshot and recording headless. Never open the windowed app in the person's session for checks, and never drive it with `herdr-desktop`**: a window jumping to the foreground disturbs them. Headless needs no window and never activates the app.

- On with `COFFEEVISUAL_HEADLESS=1`, and automatically when `COFFEEVISUAL_BENCH`, `COFFEEVISUAL_RECORD` or `COFFEEVISUAL_SHOTS` is set. `COFFEEVISUAL_HEADLESS=0` forces a window (only for a deliberate windowed comparison). Plain `cargo run` is unchanged.
- `COFFEEVISUAL_SIZE=WxH` sets the off-screen image size (default 1280x720, the default window's logical size; clip recordings default to 640x360). A windowed run on a retina screen is 2x that in pixels, so use `COFFEEVISUAL_SIZE=2560x1440` for pixel-for-pixel comparisons.
- How it works (`main.rs`, `roaster/demo.rs`): no `primary_window`, `WinitPlugin` disabled (so the app is never a GUI app and cannot take focus), `ScheduleRunnerPlugin` loops with zero wait (no vsync, no idling). The `OrbitCamera` entity is the same one as in windowed mode; only two components are added to it: `RenderTarget::Image(..)` (an `Rgba8UnormSrgb` image with `COPY_SRC`, resource `HeadlessTarget`) and `IsDefaultUiCamera`, so the help text, roast readout and FPS counter render onto that image. Shots and recordings read the image back (`demo::capture`, `Screenshot::image`) with the same file names and formats as before.
- **For the lighting/materials work:** put every camera setting (`Hdr`, `Tonemapping`, `Bloom`, `Msaa`/AA, SSAO, environment map light...) on the `OrbitCamera` entity in `spawn_stage` as normal; do not make them conditional on windowed mode. They carry over to the image target unchanged. Checked locally (not committed) with `Hdr` + `Tonemapping::TonyMcMapface` + `Bloom::NATURAL` + `Msaa::Sample4`: headless and windowed shots match (RMSE about 1% after scaling to the same size). HDR renders in an `Rgba16Float` intermediate and tonemaps into the 8-bit target, so the target format needs no change. SSAO and the environment map were not tried; if one needs a different target format or `Msaa::Off`, the fix belongs on the camera, not in a headless-only branch.
- Window-only features are harmless: no mouse or keyboard events arrive, so orbit input and picking never fire.
- Frame rate is still bound by real GPU work (the render world applies back-pressure even without a swapchain): bench fps at 3,000 beans in Cool falls with image size (640x360: 210, 1280x720: 200, 3840x2160: 142, 7680x4320: 55).
- Confirming no window appeared: poll `osascript -e 'tell application "System Events" to get name of every application process whose name contains "coffee_visual"'` during a run; it stays empty headless (the process never registers as an app).

## Running it

- Camera: left-drag orbits, scroll zooms, `F`/`B`/`L`/`R` snap to front/rear/left/right views, `T` is a three-quarter view, `G` flies in to the coffee bean.
- Help: `H` (or the `H Help` hint, top left) opens a centred panel listing every key; `Esc` or a click outside closes it (`Esc` closes it *before* it can abort a roast).
- Control screen: the strip along the top shows the roast phases, timer, bean temperature and a FIRST CRACK badge (Idle shows "Ready — press Enter or Start"); the bar along the bottom has buttons for every key below (Start/Next, Abort, the five toggles, E-STOP, Reset, and the six camera views). Toggles light up from the machine state; Abort is greyed out while Idle.
- Parts: click a part or console button, or press `1` hopper gate, `2` discharge gate, `3` trier, `4` drum, `5` agitator. `Space` is an emergency stop (stops drum and agitator, closes both gates, leaves the trier) and `Backspace` resets to startup state (motors on, gates closed, trier in). A press-release with more than a few pixels of mouse travel counts as a drag, not a click.
- Settings: `S` (or the gear button, top right) opens a compact panel; `Esc` or a click outside closes it. `-`/`+` steps the bean count (300, 1,000, 3,000, 5,000) and the demo speed (6x, 12x, 24x, 48x, live, any time); the physics switch and bean count change only in Idle or Done (greyed out with a hint otherwise) and respawn the beans live with a short "Settling beans…" note (about 1 s at 3,000). It also switches the FPS counter and the help hint. Settings are not saved; `COFFEEVISUAL_BEANS` / `COFFEEVISUAL_PHYSICS` give the starting values, and bench and record runs ignore the pop-up.
- FPS counter: `F3` toggles the bottom-right FPS and frame-time readout (on by default; green at 60+ fps, yellow 30-59, red below 30).
- Roast cycle: `Enter` starts the cycle, skips to the next phase mid-cycle, or resets after Done; `Esc` aborts to Idle with an emergency stop (a no-op while Idle). Start/Next and Abort are greyed out, and Enter/Esc ignored, while beans settle. A full cycle takes about 77 s of real time (924 simulated seconds at 12x).

## Env switches

The user-facing reference is `docs/environment.md` (keep it in step with this list).

`COFFEEVISUAL_HEADLESS` and `COFFEEVISUAL_SIZE` (see "Headless mode") apply to everything below.

All are read at startup. Most are in `cycle/` (`modes.rs`, `shared.rs`); `COFFEEVISUAL_SIZE`, `COFFEEVISUAL_SHOTS` and `COFFEEVISUAL_HEADLESS` are in `demo.rs`/`main.rs`, `COFFEEVISUAL_UI_STATE` in `ui/mod.rs`, `COFFEEVISUAL_UI_HELP` in `ui/help.rs`, `COFFEEVISUAL_UI_SETTINGS` in `ui/settings.rs`, `COFFEEVISUAL_PHYSICS` also in `physics/mod.rs`.

- `COFFEEVISUAL_BEANS=<n>`: bean count. Default 3,000; unset, invalid or 0 falls back to the default; values above 200,000 are clamped. The hopper pile height scales with the count.
- `COFFEEVISUAL_BENCH=<seconds>`: benchmark mode. Starts the cycle, holds one busy phase (`COFFEEVISUAL_BENCH_PHASE=cool` (default), `charge` or `drop`), turns vsync off, skips 60 warm-up frames, prints a `BENCH_TICK` line every second and one `BENCH_SUMMARY` line (avg fps, 1%-low fps, frame ms, bean animation ms), then exits.
- `COFFEEVISUAL_PHYSICS=custom|off`: bean model (see "Bean physics" below). Default (unset or unrecognised, including the removed `engine`, which warns) is `custom`, simulated beans. `off` gives the old scripted beans exactly. Above 8,000 beans `custom` switches itself to `off` with a warning (the funnel cannot hold more).
- `COFFEEVISUAL_RECORD=<dir>`: runs one full cycle at a fixed 15 fps of virtual time, saves every frame as `<dir>/fNNNNN.png`, then exits.
- `COFFEEVISUAL_SHOTS=<dir>`: saves a screenshot of each standard view into `<dir>` and exits.
- `COFFEEVISUAL_UI_STATE=idle|preheat|charge|roast|drop|cool|done` pins the roast cycle to that phase (`roast` is just past first crack) and `COFFEEVISUAL_UI_HELP=1` starts with the help panel open, `COFFEEVISUAL_UI_SETTINGS=1` with the settings pop-up open; both are for headless UI screenshots (for example `COFFEEVISUAL_UI_STATE=roast COFFEEVISUAL_SIZE=1920x1080 COFFEEVISUAL_SHOTS=<dir>`, then look at `default.png`).
- `COFFEEVISUAL_RECORD_PHASE=drop|cool|charge`, `COFFEEVISUAL_RECORD_SECS=<n>`, `COFFEEVISUAL_RECORD_FPS=<n>` (with `COFFEEVISUAL_RECORD`; fps defaults to 15, secs to 15): clip mode. Starts in that phase with a close-up of the cooling pan in a small window, records `n` seconds, exits.

- `COFFEEVISUAL_SETTLE_LOG=1` (any value): debug aid in `physics/driver.rs`. Prints one `SETTLE steps=<n> awake=<n>` line when the starting hopper pile has settled (after every bean-count or physics change as well as at startup).

## Look switches

Read at startup (`look.rs`): `COFFEEVISUAL_LOOK=old` restores the previous flat look (for before/after comparisons), `COFFEEVISUAL_AA=smaa|msaa|taa|off` (default `smaa`), `COFFEEVISUAL_SSAO=1` turns on screen-space AO (off by default: about 9 ms a frame under load; it forces MSAA off), `COFFEEVISUAL_BLOOM=0` turns bloom off. Benchmark on a quiet machine: other apps and the other worktree's runs skew fps a lot, so compare `old` and the new look in the same session.

## Bean physics

On by default (`COFFEEVISUAL_PHYSICS=custom`); `off` keeps the scripted beans. `cycle/` still owns bean colour and the bean entities; in simulated phases `animate_beans` only recolours and `physics/` poses and shows them. Roast hides the beans (they are in the drum). `src/roaster/physics/`:

- `custom`, no extra crates: each bean is a sphere (r about 9 mm, +-8%), position-based dynamics, 4 sub-steps of 2 projection rounds in `FixedUpdate` (64 Hz), uniform counting-sort grid, restitution, position-level Coulomb friction, sleeping (a sleeper wakes when a neighbour within 3 mm moves, or a moving part touches it). The contact pair list is built once per sub-step from the grid (13 forward neighbour cells), then the rounds walk only that list.
  - `sim.rs`: generic `Sim<S: Scene>`. A `Scene` is the vessel: fixed contacts, one moving part driven by one number, an exit, an audit for the stability report. `pan.rs` (`PanScene`: floor, wall, hub, dome, agitator bars, blades and outer paddles as boxes; the bars reach 0.405 m so the paddles sweep the wall at 0.412 m, blades and paddles are slanted to turn beans inward, and the wall has its own low friction `MU_WALL`) and `hopper.rs` (`HopperScene`: the funnel's real inner lathe profile from `parts.rs`, a neck below the throat, the sliding gate plate).
  - `hopper.rs`: beans keep half a bean length (13.75 mm) from the funnel wall whatever their orientation, so none pokes through; a bean found outside is pushed back in. The bean radius shrinks with the count so the lattice pile fits (about 6 mm at 3,000). Beans below y 1.515 have dropped into the drum and are deactivated. The gate plate follows the real `HopperGate` joint.
  - Robustness (`sim.rs`, `hopper.rs`): a bean that moves more than 0.6 radii in a sub-step has its path swept for contacts and stops at the first one, so top-speed beans cannot tunnel through floor, wall, bars or the gate plate. A bean whose position or velocity goes NaN/inf is reset to its last good position, counted (`nonfinite=` in `PHYS_TICK`) and logged once. If a pile does not fit the funnel even at half the bean radius (about 7,400 of 8,000), the extra beans stay out of the starting pile (warning at startup) instead of stacking on one spot.
  - `driver.rs`: `Driver`, plain data (no ECS, headless-testable). Picks the scene from the phase (Idle/Preheat/Charge hopper, Drop/Cool/Done pan, Roast hidden), pours beans from the discharge door, settles the starting pile at startup (about 1 s at 3,000) and keeps it as the reset state. Publishes world poses plus the previous tick's, and `pose_at(i, alpha)` interpolates (Update draws with `Time<Fixed>::overstep_fraction`; teleports are not blended).
  - Reset: Esc (any time), Backspace while Idle, entering Idle (after Done or abort) and a restarting Charge put every bean back on the settled pile. After an abort the gate is ignored until seen shut.
  - `geometry.rs`, `grid.rs` are pure and unit-tested.
- History: an avian3d 0.6.1 backend (`COFFEEVISUAL_PHYSICS=engine`) was tried and removed; it was too slow (640 ms per frame in Cool at 3,000 beans), so don't retry it blindly.
- `door_state` (a 12-column lattice at the door so a 700 beans/s pour does not overlap itself) is shared; bench mode prints a `PHYS_TICK` stability line each second (beans below the floor/gate, outside the wall, inside a moving part, max speed). `BENCH_SUMMARY` has `physics_ms` (per rendered frame).
- Parallel solve (`sim.rs`, `grid.rs`): each sub-step the active beans are packed into `bodies` in grid-cell order and split into 8 fixed slabs of cells (fixed, not per thread, so results do not depend on the machine). The pair list is built per slab (pairs that cross a slab boundary go in a short `cross` list). Each projection round is one pass: the cross pairs first on one thread, then every slab in parallel (its inner pairs, then its beans against the colliders, so the pan stays the hard limit), via `par_each` on Bevy's `ComputeTaskPool`. The grid only covers as many y layers as the highest bean needs (`Grid::rebuild`). Cost per 64 Hz step in the ignored `bench_cool_step_cost` test (`cargo test bench_cool_step_cost -- --ignored --nocapture`, prints `STAGES` and `STEPMS`): 3,000 beans about 7.3 -> 3.0 ms, 5,000 about 12.2 -> 4.4 ms (a loaded machine; not the `bench.py` `physics_ms`).
- Physics caps `Time<Virtual>` catch-up at 100 ms so a slow simulation slows down instead of spiralling.

## Performance

Numbers come from `scripts/bench.py` (headless) and the committed `bench-results/baseline.json`; read that file for the full ladder rather than copying numbers here. Do not compare them with older windowed figures. Headline, headless, dev profile, M1 Pro, default physics (`custom`), 20 s, median of 3, measured 2026-11-30 (commit b090fc7): 3,000 beans in Cool 164 avg fps / 75 1%-low; 5,000 beans in Cool 99 / 47. About 5,000 beans is the ceiling for a smooth 60 fps. Peak RSS in the baseline varies a lot between rows (279 to 1,622 MB) and is not a reliable per-row comparison.

### Performance testing

`scripts/bench.py` (Python 3 standard library only, `--help` explains everything) builds once, then runs the binary in bench mode one point at a time with a watchdog that kills the app on high memory (`--max-rss`, default 3G), macOS memory pressure, a stalled or 2 s+ frame, or a run past secs + 30 s. Runs are headless (`COFFEEVISUAL_HEADLESS=1`, no window; `--windowed` forces a window for one deliberate comparison) and each row records its mode. It waits while any other `coffee_visual` is running (another agent's bench), so runs do not skew each other, and stops climbing the bean ladder under `--min-fps` 10 1%-low fps. Each row records avg and 1%-low fps, frame ms, physics ms, peak RSS, CPU and GPU %, stability counts, and is marked noisy when the load average was over the core count (`--wait-quiet` waits for it to drop). Results go to `bench-results/<timestamp>.json` (git-ignored) plus a Markdown table on stdout. The binary is copied before running, so another build into a shared `CARGO_TARGET_DIR` cannot swap it mid-run.

```
export CARGO_TARGET_DIR=/Users/waltergibbons/CoffeeVisual/target     # optional
scripts/bench.py --beans 300,3000 --phases cool --secs 8              # quick check
scripts/bench.py --beans 300,1000,3000,5000 --repeat 3 --wait-quiet   # full ladder, median of 3
scripts/bench.py --baseline bench-results/baseline.json --fail-over 10  # compare: exit 1 if 1%-low fps drops >10%
scripts/bench.py --physics custom,off --release                        # compare physics modes, release build
scripts/bench.py --save-baseline bench-results/baseline.json           # record a new baseline (commit it)
python3 scripts/test_bench.py                                          # unit tests of the script's pure parts
```

`bench-results/baseline.json` is committed (headless, dev profile, physics `custom`, 300/3,000/5,000 beans, cool and drop, 20 s, median of 3). Compare like with like: same profile, same `--secs`, and a quiet machine. Other tasks benchmarking on the same GPU skew results.

## Testing

Tests live in the modules next to the code (`cargo test`, or `cargo test roaster`). They guard:

- Mesh validity: every roaster mesh and the lathe/extrusion helpers have valid indices and outward normals; the bean and bag meshes have unit, outward normals and matching vertex counts.
- The envelope: the roaster matches the seller dimensions and sits on the floor; the cyclone matches its listing.
- No floating parts: every part's bounding box connects to the rest, and parents come before children with all named pivots present.
- Controls: command semantics (toggles, emergency stop, reset) and damped-motion behaviour.
- Physics: hopper pile inside the funnel through Charge (300 and 3,000 beans), no leaks in Drop/Cool, mid-pour skip, interpolation between states, abort/reset back to the start, a second roast, grid pair search vs brute force.
- Cycle: phase order and transitions, abort, the temperature curve, the cycle driving the machine only through commands, beans staying inside the pan and above the floor, the hopper pile staying inside the funnel (including while draining), and bean-count parsing.

- Smoke tests (`roaster/smoke.rs`): build the real app as `main` does headless (`crate::headless_plugins()` + `crate::add_game(app, true)`) with `RenderPlugin` `WgpuSettings::backends = None`, so no GPU or display is needed and CI runs them: they check the roaster parts and markers, bean count, UI roots and the camera's image target, and run one full cycle at 48x (Idle to Done to Idle, beans back on the pile). Frames use `TimeUpdateStrategy::ManualDuration`. `smoke_with_gpu` is `#[ignore]`: run it locally with `cargo test smoke_with_gpu -- --ignored`. `textures.rs` and `materials.rs` have tests for texture size/format/mips/determinism and every `Mat` building. The new smoke tests add about 4 s.

## Gotchas

- Worktrees that share one `CARGO_TARGET_DIR` also share the output file `debug/coffee_visual`: whichever worktree built last owns it, so a headless run can silently be another branch's code. After `cargo build`, copy the binary somewhere and run the copy (and check it, for example `grep -a -c "<a string only your build has>" copy`).
- Bevy's default font has no degree sign, so every UI text uses the embedded full Fira Mono Medium (`assets/fonts/`, SIL OFL licence beside it, `include_bytes!` in `ui/style.rs`, resource `UiFont`). It has no check mark glyph (`style.rs` has a test over the glyphs the panels use); build UI text with `style::text`.
- The app cannot record its own screen without a focused window. For screenshots or clips, prefer `COFFEEVISUAL_RECORD` / `COFFEEVISUAL_SHOTS`: `herdr-desktop` can focus and capture the window, but its key presses do not reach the Bevy window.
- Each git worktree builds its own ~5 GB `target/`. When disk is tight, set `CARGO_TARGET_DIR` to the main checkout's `target/` (for example `CARGO_TARGET_DIR=/Users/waltergibbons/CoffeeVisual/target`).
