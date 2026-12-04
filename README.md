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

## Playing

The app opens as a hands-off demo. Click **Play the game** (top left) to play the loop: choose a lot of green coffee, roast it, weigh and bag it, cup it, read the result card, then roast again or change lot. Stations open as their input arrives (a greyed tab says why when you point at it), and **Quit to demo** leaves.

At **Buy** two lots are on sale, each with a card (green score, moisture, density, how it roasts, and a price that is only a label): Colombia, the easy one, and Brazil, wet and slow. The sacks stencilled with that origin light up when you point at them or their card; click either to pick, or use `←` `→`, then press **Buy** or `Enter`. The sack is "carried to the hopper" for about a second (any key or click skips) and the camera flies to the roaster. You can come back and swap lots until the roast starts. With the scenery off the cards do everything.

At the **Bench** you close the batch in three confirms, each a button, `Enter` or a click on the scale: **Weigh** (the scale and the panel count up to the roasted weight, then show the weight loss and whether it is in the normal 12-20%), **Bag it** (340 g retail bags stack up on the bench, up to 12 of them; the panel gives the exact count and the grams left over) and **Done**, which takes you to the cupping tray. The bags stay on the bench until the next batch.

At the **Cupping** tray your batch is poured beside a cup roasted to the target colour: pick your cup (click it, or `Left`/`Right` and `Enter`), then reveal.

The **result card** sums up the batch: one thing to change next time, in large type, then the cup score and the four parts of the roast quality, the roast curve with first crack and any defect marked, development, weight in, out and lost, bags, tasting notes and how the roast ended, with your last score for the same lot beside the new one. **Roast again** (`Enter`) loads the same lot on a clean machine; **Change lot** (`O`) goes back to Buy. The card takes keys after about a second, so an `Enter` still being pressed from the cups cannot skip it.

The **Room** view (`5`, open at any stage) has the day summary: every batch cupped or thrown out this session, with its score, weights, bags and main defect, and the day's totals. Point at the sacks, roaster, bench or cupping tray (or their signs) and click to go there; **Back** returns you to where you were; **End day** (`E`, twice) clears the list. Nothing is saved.

- Aborting (`Esc`) while preheating keeps the beans; aborting or hitting the emergency stop while the beans roast throws that batch out and reloads the lot.
- After the drop the roast is yours: aborting the cooling just sends it to the bench.
- A roast that gets too hot or runs 20 minutes is dropped for you and kept.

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
| Drag a console knob, or scroll over it | Set gas or airflow (drag right or up to raise; the wheel moves 5% a notch). Like the arrow keys, this turns Auto roast off |
| `Z` `X` `C` `V` `N` | Hopper gate, discharge gate, trier, drum motor, agitator motor |
| `Space` | Emergency stop (stops drum and agitator, closes both gates) |
| `Backspace` | Reset the machine to its startup state |
| `←` `→`, `Enter` (at Buy, while choosing a lot) | Pick a lot, buy it. There they do not touch the airflow or start a roast |
| `Enter` (at the Bench station) | Weigh, bag, done: one step per press (a second press skips the scale's count-up) |
| `Enter` (or the big Skip button) | Start the roast, skip a wait (preheat, charge, drop, cooling), or start a new roast after Done. It never drops the roast |
| `D` (or the Drop button) | Drop the roast. Nothing in any other phase |
| `Up` `Down` | Gas up / down by 5% |
| `Right` `Left` | Airflow up / down by 5% |
| `Left` `Right`, `Enter` or click | At the Cupping station in the game: choose a cup, then reveal the score (the arrows leave gas and airflow alone there) |
| `Enter`, `O` (on the result card) | Roast the same lot again, or change lot |
| Click, `E` (at the Room in the game) | Fly to the object or sign clicked; end the day (press again to confirm) |
| `.` | Pause / resume the roast clock |
| `M` | Show or hide the roast graph: bean and air temperature and rate of rise against a target, warnings and development (at the Roast station, or on demand in Photo mode) |
| `[` `]` | Slower / faster game speed (1x, 3x, 6x, 12x) |
| `Esc` | Abort the roast (with an emergency stop); closes the help panel first if it is open |
| `S` | Settings pop-up: bean count, bean physics, game speed (1x to 12x), pause, auto roast, roastery scenery on/off, reduce motion, roast graph, FPS counter, help hint. Bean count and physics change only in Idle or Done. |
| `F3` | Show or hide the FPS counter |
| `H` | Help |

The roast runs on a heat model: bean temperature, first crack and colour come from your gas and airflow. By default the game runs at 3x (buttons above the roast graph: Pause, 1x, 3x, 6x, 12x). While you play only the roast takes that time: preheat and charge together, and drop and cooling with the move to the Bench, take under eight seconds each whatever the speed (settings row "Quick waits"), and a fast roast you steer is slowed to 3x just before first crack (row "Slow at 1st crack"). With Auto roast on (the default until you touch the gas or airflow) the machine follows a built-in recipe and drops at 9:00, which at 12x takes about 77 seconds for a full cycle. Steer yourself and the roast runs until you drop it (`D`, or open the discharge gate); a safety limit drops it at 235 °C or 20 minutes.

## Configuration

CoffeeVisual can be tuned with environment variables (bean count, physics, headless capture, benchmarking): see [docs/environment.md](docs/environment.md).

## Performance

Run `COFFEEVISUAL_BENCH=20 cargo run` for a 20 second benchmark that prints average and 1%-low fps. For a repeatable ladder across bean counts and phases use `scripts/bench.py` (headless; `--help` explains it); the committed reference results are in `bench-results/baseline.json`.

## Licence

MIT, see [LICENSE](LICENSE). The bundled Fira Mono font (`assets/fonts/`) is under the SIL Open Font License, see its licence file.

## Disclaimer

Probat is a trademark of its owner. This is an unofficial, fan-made model and is not affiliated with or endorsed by Probat.
