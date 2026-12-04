# Environment variables

CoffeeVisual reads these environment variables at startup. Anything that takes screenshots, recordings or benchmarks runs headless (no window).

## Scene

| Variable | What it does |
| --- | --- |
| `COFFEEVISUAL_BEANS=<n>` | Starting number of beans (default 3,000; max 200,000; the pop-up steps 300 to 5,000 live). About 5,000 is the ceiling for a smooth 60 fps. |
| `COFFEEVISUAL_PHYSICS=custom\|off` | Bean model: `custom` simulated beans (default), `off` scripted beans. |
| `COFFEEVISUAL_SCENERY=0` | Leave out the roastery room (brick walls, beams, exhaust duct, pendant lamps, window). On by default; the settings pop-up switches it live. |
| `COFFEEVISUAL_LOOK=old` | Restore the earlier flat look, for comparisons. |
| `COFFEEVISUAL_AA=smaa\|msaa\|taa\|off` | Anti-aliasing mode (default `smaa`). |
| `COFFEEVISUAL_BLOOM=0` | Turn bloom off. |
| `COFFEEVISUAL_SSAO=1` | Turn on screen-space ambient occlusion (off by default; costs frame rate). |
| `COFFEEVISUAL_UI_STATE=idle\|preheat\|charge\|roast\|drop\|cool\|done` | Pin the roast cycle to a phase (handy with `COFFEEVISUAL_SHOTS`). |
| `COFFEEVISUAL_UI_HELP=1` | Start with the help panel open (for headless UI screenshots). |
| `COFFEEVISUAL_UI_SETTINGS=1` | Start with the settings pop-up open. |
| `COFFEEVISUAL_HUD=0\|photo` | Roast graph at start: `0` switched off, `photo` asked for in Photo mode. Default: on at the Roast station only. |
| `COFFEEVISUAL_SETTLE_LOG=1` | Debug: print a `SETTLE steps=… awake=…` line when the starting bean pile has settled. |

## Headless and capture

| Variable | What it does |
| --- | --- |
| `COFFEEVISUAL_HEADLESS=1` | Render off-screen with no window (`0` forces a window). Implied by the bench, record and shots variables. |
| `COFFEEVISUAL_SIZE=WxH` | Off-screen image size when headless (default 1280x720). |
| `COFFEEVISUAL_STATION=buy\|roast\|bench\|cupping\|room\|photo` | Start locked at that station camera (no fly-over), or in Photo mode. Default: Photo mode (the free orbit camera). Ignored by bench, record and shots runs. |
| `COFFEEVISUAL_STATIONS=<dir>` | Headless station tour: one screenshot per station (`station_1_buy.png` ..), `photo.png`, 25 frames of the Roast to Bench fly-over (`flight_0.png` ..) and the reduce-motion fade, then exit. Pair with `COFFEEVISUAL_SIZE=1920x1080`. |
| `COFFEEVISUAL_WAIT_SHOTS=<dir>` | With `COFFEEVISUAL_HEADLESS=1`: plays the game at 3x with quick waits off and then on, printing a `WAIT_TIME` line of wall-clock seconds per phase, films the drop and cooling (`film_NN.png`, every half second), then shoots the Skip button, Drop button and speed controls in every phase (`wait_*.png`), and exits. |
| `COFFEEVISUAL_GAME_TOUR=<dir>` | Headless walk of the whole game loop (choose a lot at Buy, including hovered, picked and carried states, roast, weigh and bag, cup, result card, roast again and a second batch, change lot, an emergency stop, the Room's day summary and End day, back to the demo), one screenshot per stage (`00_demo.png` .. `12_back_to_demo.png`), then exit. Pair with `COFFEEVISUAL_SIZE=1920x1080`. |
| `COFFEEVISUAL_ROOM_SHOTS=<dir>` | With `COFFEEVISUAL_HEADLESS=1`: the Room station at 48x through fourteen batches (empty day, each object hovered, one batch, scrapped batches, many batches, End day refused, asked and done), a screenshot of each, then exits. `COFFEEVISUAL_SCENERY=0` shows it without the room. |
| `COFFEEVISUAL_CUP_SHOTS=<dir>` | With `COFFEEVISUAL_HEADLESS=1`: roasts six batches (great, baked, underdeveloped, scorched, too hot, timed out) at 48x and shoots each at the Cupping tray, poured and picked, then its result card, then exits. `COFFEEVISUAL_SCENERY=0` shows the panels on their own. |
| `COFFEEVISUAL_SHOTS=<dir>` | Save a screenshot of each standard view into `<dir>`, then exit. |
| `COFFEEVISUAL_RECORD=<dir>` | Record one full cycle as numbered PNG frames into `<dir>`, then exit. |
| `COFFEEVISUAL_RECORD_PHASE=drop\|cool\|charge` | With `COFFEEVISUAL_RECORD`: record a close-up clip of that phase in a small window (640x360) instead of a full cycle. |
| `COFFEEVISUAL_RECORD_SECS=<n>` | With `COFFEEVISUAL_RECORD_PHASE`: clip length in seconds (default 15). |
| `COFFEEVISUAL_STEER=<script>` | Scripts the gas and airflow for a headless run, as if a player held the dials: `gas=75@0,gas=55@200,air=80@330,drop@480` (times are roast seconds since the charge; 0 applies before the charge; `drop` drops the roast). The first command switches Auto roast off, as a key press does. |
| `COFFEEVISUAL_RECORD_FPS=<n>` | With `COFFEEVISUAL_RECORD`: frame rate (default 15, also for full-cycle recordings). |
| `COFFEEVISUAL_HUD_SHOTS=<dir>` | With `COFFEEVISUAL_HEADLESS=1`: one roast watched from the Roast station at 12x, saving `hud_before.png`, `hud_roast_<s>.png` and `hud_after.png`, then exit. Works with `COFFEEVISUAL_STEER`. |
| `COFFEEVISUAL_HUD_AT=<s,s,…>` | With `COFFEEVISUAL_HUD_SHOTS`: the roast seconds to capture (default `150,330,510`). |

For example, to take a Cool-phase screenshot: `COFFEEVISUAL_UI_STATE=cool COFFEEVISUAL_SHOTS=out cargo run`.

## Benchmarking

| Variable | What it does |
| --- | --- |
| `COFFEEVISUAL_BENCH=<seconds>` | Benchmark mode: hold a busy phase, print fps and timings, then exit. |
| `COFFEEVISUAL_BENCH_PHASE=charge\|drop\|cool` | With `COFFEEVISUAL_BENCH`: the phase to hold (default `cool`). |
| `COFFEEVISUAL_HUD_COST=1` | With `COFFEEVISUAL_HEADLESS=1`: time the frames of one 12x roast at the Roast station, print a `HUD_COST` line, then exit. Compare with `COFFEEVISUAL_HUD=0`. |

For a repeatable ladder across bean counts and phases, use `scripts/bench.py`.
