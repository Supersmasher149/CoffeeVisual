# CoffeeVisual

![CoffeeVisual: the roaster in the Cool phase, with roasted beans in the cooling pan](docs/screenshot.png)

CoffeeVisual is a procedural 3D model of a Probat P12-2 coffee roaster (2016 generation, black and stainless) with its cyclone, a coffee bag and thousands of simulated coffee beans. It is built in Rust with [Bevy](https://bevy.org) 0.18, and everything is generated in code: there are no external models or textures. A full animated roast cycle (preheat, charge, roast, drop, cool) runs on a control screen, with bean physics in the hopper and the cooling pan.

## Requirements and running

- Rust 1.93 or newer (edition 2024). Bevy is pinned to 0.18; Bevy 0.20 needs a newer Rust.
- A GPU with Metal, Vulkan or DirectX 12 support.

```sh
cargo run
```

The first build compiles all of Bevy and takes several minutes; later builds are fast. Release mode is not needed.

## Controls

The control bar along the bottom has a button for every key below, and the strip along the top shows the roast phase, timer and bean temperature. Press `H` (or click the Help hint) to see every key in the app.

| Keys | What they do |
| --- | --- |
| Left-drag, scroll | Orbit the camera, zoom |
| `F` `B` `L` `R` | Front, back, left and right views |
| `T`, `G` | Three-quarter view, fly in to the coffee bean |
| Click a part or console button | Toggle it |
| `1` `2` `3` `4` `5` | Hopper gate, discharge gate, trier, drum motor, agitator motor |
| `Space` | Emergency stop (stops drum and agitator, closes both gates) |
| `Backspace` | Reset the machine to its startup state |
| `Enter` | Start the roast, skip to the next phase, or start a new roast after Done |
| `Esc` | Abort the roast (with an emergency stop); closes the help panel first if it is open |
| `S` | Settings pop-up: bean count, bean physics, demo speed (6x to 48x), FPS counter, help hint. Bean count and physics change only in Idle or Done. |
| `F3` | Show or hide the FPS counter |
| `H` | Help |

A full cycle takes about 77 seconds of real time (the demo runs at 12x).

## Environment variables

All are read at startup. Anything that takes screenshots, recordings or benchmarks runs headless (no window).

| Variable | What it does |
| --- | --- |
| `COFFEEVISUAL_BEANS=<n>` | Starting number of beans (default 3,000; max 200,000; the pop-up steps 300 to 5,000 live). About 5,000 is the ceiling for a smooth 60 fps. |
| `COFFEEVISUAL_PHYSICS=custom\|off\|engine` | Bean model: `custom` simulated beans (default), `off` scripted beans, `engine` uses avian3d (needs `--features physics-engine`). |
| `COFFEEVISUAL_HEADLESS=1` | Render off-screen with no window (`0` forces a window). Implied by the bench, record and shots variables. |
| `COFFEEVISUAL_SIZE=WxH` | Off-screen image size when headless (default 1280x720). |
| `COFFEEVISUAL_SHOTS=<dir>` | Save a screenshot of each standard view into `<dir>`, then exit. |
| `COFFEEVISUAL_RECORD=<dir>` | Record one full cycle as numbered PNG frames into `<dir>`, then exit. |
| `COFFEEVISUAL_BENCH=<seconds>` | Benchmark mode: hold a busy phase, print fps and timings, then exit. |
| `COFFEEVISUAL_UI_STATE=idle\|preheat\|charge\|roast\|drop\|cool\|done` | Pin the roast cycle to a phase (handy with `COFFEEVISUAL_SHOTS`). |
| `COFFEEVISUAL_UI_HELP=1` | Start with the help panel open (for headless UI screenshots). |
| `COFFEEVISUAL_UI_SETTINGS=1` | Start with the settings pop-up open. |
| `COFFEEVISUAL_RECORD_PHASE=drop\|cool\|charge` | With `COFFEEVISUAL_RECORD`: record a close-up clip of that phase in a small window (640x360) instead of a full cycle. |
| `COFFEEVISUAL_RECORD_SECS=<n>`, `COFFEEVISUAL_RECORD_FPS=<n>` | Clip length (default 15 s) and frame rate (default 15, also for full-cycle recordings). |
| `COFFEEVISUAL_BENCH_PHASE=charge\|drop\|cool` | With `COFFEEVISUAL_BENCH`: the phase to hold (default `cool`). |
| `COFFEEVISUAL_SETTLE_LOG=1` | Debug: print a `SETTLE steps=… awake=…` line when the starting bean pile has settled. |
| `COFFEEVISUAL_SSAO=1` | Turn on screen-space ambient occlusion (off by default; costs frame rate). |
| `COFFEEVISUAL_LOOK=old` | Restore the earlier flat look, for comparisons. |
| `COFFEEVISUAL_AA=smaa\|msaa\|taa\|off`, `COFFEEVISUAL_BLOOM=0` | Choose the anti-aliasing mode (default `smaa`), turn bloom off. |

For example, to take a Cool-phase screenshot: `COFFEEVISUAL_UI_STATE=cool COFFEEVISUAL_SHOTS=out cargo run`.

## Performance

Run `COFFEEVISUAL_BENCH=20 cargo run` for a 20 second benchmark that prints average and 1%-low fps. For a repeatable ladder across bean counts and phases use `scripts/bench.py` (headless; `--help` explains it); the committed reference results are in `bench-results/baseline.json`.

## Licence

MIT, see [LICENSE](LICENSE). The bundled Fira Mono font (`assets/fonts/`) is under the SIL Open Font License, see its licence file.

## Disclaimer

Probat is a trademark of its owner. This is an unofficial, fan-made model and is not affiliated with or endorsed by Probat.
