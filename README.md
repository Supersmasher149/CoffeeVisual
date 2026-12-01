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

### Native macOS app

To build a double-clickable app, make sure Python 3 is installed, then run `scripts/package-macos.sh` (or double-click `scripts/package-macos.command` in Finder). It produces `dist/CoffeeVisual.app`, which runs without a terminal; open it from Finder or with `open dist/CoffeeVisual.app`. Pass `--out DIR` to choose another output directory. The script builds in release mode using a separate Cargo cache at `target/macos-package`, so the first run takes a while; pass `--debug` for a quicker dev-profile build. The app is ad-hoc signed for local use and is not notarized.

## Controls

The control bar along the bottom has a button for every key below, and the strip along the top shows the roast phase, timer and bean temperature. Press `H` (or click the Help hint) to see every key in the app.

| Keys | What they do |
| --- | --- |
| `1` `2` `3` `4` `5` | Fly to a station: Buy, Roast, Bench, Cupping, Room (the station tabs under the top strip do the same). Orbit and zoom are locked at a station. |
| `Tab` | Next station |
| `P` | Photo mode (free camera); `P` again goes back to the last station |
| Any key or click | Skips a fly-over (Settings has a "Reduce motion" switch that makes moves a short fade) |
| Left-drag, scroll | Orbit the camera, zoom (Photo mode) |
| `F` `B` `L` `R` | Front, back, left and right views (Photo mode; at a station they switch to it) |
| `T`, `G` | Three-quarter view, fly in to the coffee bean (Photo mode) |
| Click a part or console button | Toggle it |
| `Z` `X` `C` `V` `N` | Hopper gate, discharge gate, trier, drum motor, agitator motor |
| `Space` | Emergency stop (stops drum and agitator, closes both gates) |
| `Backspace` | Reset the machine to its startup state |
| `Enter` | Start the roast, skip to the next phase, or start a new roast after Done |
| `Esc` | Abort the roast (with an emergency stop); closes the help panel first if it is open |
| `S` | Settings pop-up: bean count, bean physics, demo speed (6x to 48x), roastery scenery on/off, reduce motion, FPS counter, help hint. Bean count and physics change only in Idle or Done. |
| `F3` | Show or hide the FPS counter |
| `H` | Help |

A full cycle takes about 77 seconds of real time (the demo runs at 12x).

## Configuration

CoffeeVisual can be tuned with environment variables (bean count, physics, headless capture, benchmarking): see [docs/environment.md](docs/environment.md).

## Performance

Run `COFFEEVISUAL_BENCH=20 cargo run` for a 20 second benchmark that prints average and 1%-low fps. For a repeatable ladder across bean counts and phases use `scripts/bench.py` (headless; `--help` explains it); the committed reference results are in `bench-results/baseline.json`.

## Licence

MIT, see [LICENSE](LICENSE). The bundled Fira Mono font (`assets/fonts/`) is under the SIL Open Font License, see its licence file.

## Disclaimer

Probat is a trademark of its owner. This is an unofficial, fan-made model and is not affiliated with or endorsed by Probat.
