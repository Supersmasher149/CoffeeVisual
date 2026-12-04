# CoffeeVisual game design document

*Design only. No code was changed. Written 2026-11-30 against `main` (commit `e9bdaf2`). It builds on three research write-ups: [gameplay](gameplay-research.md), [economy](economy-research.md) and [performance](performance-research.md). Where a number comes from the economy research it says so; anything marked **Assumption** is new in this document and is a design guess to be tuned in play.*

**How to read this.** The text is written for someone who does not code. Sections marked **Technical notes** are for the people building it and can be skipped.

---

## Read this first

**Station flow (what the player does, in order):**

```
 1 BUY        2 ROAST        3 BENCH         4 CUPPING       5 ROOM        6 PHOTO
 sacks on     console,       scale + retail  cupping tray    brick-corner  free orbit
 the pallets  drum, trier    bags            (own station)   diorama       camera
    │            │              │                │              │
    │ lot data   │ roast curve  │ weight loss,   │ cup score,   │ end-of-day
    └──────────► └────────────► │ bags filled    │ tasting      │ ledger,
                                └──────────────► └─────────────►│ next orders
                                                                └──► back to 1
```

**The slice (first thing to build):** buy one lot, roast it by steering gas and airflow, weigh and bag it, cup it, see a result. No money maths beyond a price tag, no saving, no orders. Fourteen small tasks, listed in section 6.

**What the person needs to decide** (the full list is section 7): how real the roasting should feel, whether the roast runs at 3x or 12x by default, whether the cupping tray moves to its own spot in the room, and whether audio is in the slice.

---

## 1. Vision and pillars

**The game in one line.** You run a one-person roastery in a brick-walled loft: you pick the green coffee, roast it by hand on a big black-and-stainless drum roaster, pack it, taste it, and see what you did right and wrong.

**Who it is for.** Coffee-curious players who like cosy craft games and the satisfaction of getting better at something with their hands (the Potion Craft and PowerWash Simulator crowd), plus people who actually roast and will forgive a simplified model if it feels honest. It is not a spreadsheet tycoon and not a roasting textbook.

**How realistic.** *Believable, not accurate.* The roast follows the real shape (charge, turning point, drying, first crack, development) and real cause and effect (heat lags, a crash makes baked coffee). It leaves out whatever does not change a decision (heat exchange between beans, chaff fires, afterburner physics). A real roaster should nod at the graph, not audit it. (Gameplay research, "What could be modelled cheaply".)

**Pillars**

1. **The roast is the game.** Everything else exists to give a roast a reason, a lot, a customer and a verdict. Two levers (gas and airflow) and one irreversible decision (drop) must be enough to be interesting.
2. **See it, hear it, then read the graph.** Bean colour, the trier sample, first crack and the curve all report the same truth. Feedback is immediate; the delay of the heat is what the player learns to read.
3. **Every station is a place.** Each step happens at a real object in the room (sacks, console, bench, cupping tray) with its own camera, not in a menu. The room is the interface.
4. **One clear verdict per step.** Each station hands the next one a small, visible fact (lot card, curve, yield, cup score) and a plain-words reason for it. No hidden maths, no punishing surprises.
5. **Soft landing, long tail.** No hard fail state; a first roast is forgiving; mastery (tight briefs, hard lots, personal bests) keeps going for hours.

**What the fun is.** The "one more batch" loop of *roast, taste, learn what to change, roast again*. The business wraps around that later; it must never swallow it (gameplay research, lesson 5).

---

## 2. The core loop and the session loop

### 2.1 The two loops

- **Core loop (about 5 minutes).** Pick a lot, roast it, pack it, cup it, read the verdict, try again. This is the whole vertical slice.
- **Session loop (about 20 to 30 minutes).** A "day": look at the day's order cards (briefs), buy green if stock is low, roast two or three batches against the briefs, pack them, cup them, then view the room and end the day. The ledger and the next day's orders follow. (Economy research: a day is 3 to 5 minutes of play, 2 or 3 batches; the day is an action-based unit, not a clock.)

### 2.2 Station table

Camera positions are described against real objects in the scene (metres, +Z toward the operator, back wall at z = -2.3, left wall at x = -2.8). The existing `F/B/L/R/T/G` views stay as photo-mode shortcuts.

| # | Station | Where in the scene | Camera framing | Player sees | Player decides and does | HUD | What flows on |
|---|---------|--------------------|----------------|-------------|--------------------------|-----|---------------|
| 1 | **Buy** | The pallets and jute sacks in the left corner (four bays against the back and left walls, three to six sacks each, printed ETHIOPIA / COLOMBIA / BRAZIL / GUATEMALA) | Low, slightly above the sacks, looking into the corner; focus eases from one pallet to the next as the player cycles lots | Sacks with their printed origin; a lot card floating beside the highlighted sack | Choose a lot (and, later, how many sacks and how much to pay); the sack is "carried" to the hopper | Lot card, cash, stock list, "Buy" and "Continue to roast" | **Lot data**: origin, grade score, density, moisture, age, price paid |
| 2 | **Roast** | The machine: console on the right of the front, hopper above, drum and trier in the front, cooling pan below-front | Operator view at the console (the front view `F`, pushed in) with the drum and trier to the left; small moves to the cooling pan at drop | The beans pouring from the hopper, the drum glow and trier, the console lights, the cooling pan filling at drop | Set charge, steer gas and airflow, pull the trier to read colour, hear first crack, choose the drop moment, cool | Dials, live temperature and rate-of-rise graph with a ghost target, phase strip (exists), first-crack badge (exists), defect warning strip | **Roast curve**, drop temperature and time, development ratio, defect flags, final colour |
| 3 | **Bench** | The steel packing bench on the back wall (x 1.25 to 3.25, top 0.90 m) with the bench scale at its left end and the three retail bags | Close, from the front and above the bench, the scale and bag in the middle of the frame | The cooled beans arrive in a tub on the scale; empty bags beside it | Confirm the weigh-in, pick a bag size, confirm the count; later, fill bags to weight | Weight readout, yield %, bags filled, bag label preview | **Weight loss, yield, bag count** |
| 4 | **Cupping** | The cupping tray at the right end of the bench (six cups, two spoons) | Close and low across the tray, a spoon in frame; a different shot from the bench | Six cups, one per sample (the new batch plus reference samples); steam | Slurp (a short timed action), mark flavour notes, confirm a score | Cup card: score, flavour wheel chips, "what to change" line | **Cup score and tasting notes** |
| 5 | **Room view** | The whole brick corner | Near-isometric from high in the open corner (front-right of the room), walls cut away by the one-sided walls, the machine and bench in frame | The room alive: sacks on the pallets match stock, bags on the bench match packed coffee, lamps swinging | Review the day, read the ledger, choose the next day's orders, end the day | Ledger, order cards, reputation | **Ledger, new day's orders** |
| 6 | **Photo** | Anywhere | Free orbit (left-drag, scroll) | The scene with the HUD hidden | Take a picture | A shutter button and a hide-HUD toggle | none |

### 2.3 The fly-overs

The flow goes through the stations in order, with smooth fly-overs like today's `T` and `G` fly-ins. Rules:

- **About 1.5 seconds**, eased in and out, always the same path for the same pair so it feels like a place, not a cut. The HUD fades out for the move and fades in at the end.
- **Skippable**: any key or click lands at once. A "Reduce motion" setting makes every move a short fade.
- **The player can step back** to the previous station (for example, back to the console after seeing a bad weigh-in) only if nothing irreversible has happened. Drop is irreversible; after that, the roast station is closed for that batch.
- **A station is only reachable when its input exists**: the bench needs a cooled batch; cupping needs a bagged batch (a sample is pulled before bagging in later versions).
- Station shortcuts in the strip along the top (see section 5) let experienced players jump with `1` to `5`; the old `1` to `5` part toggles move to the console itself (see 5.1).

> **As built (slice task 5, roast HUD).** The graph panel is on the *right* of the Roast view, not the left as sketched in 5.2: in that framing the console, drum and trier are in the middle and left. The panel's gas and airflow are readouts only (steer with the console knobs or the keys); there is no charge-temperature or drum-speed readout and the graph cannot be dragged to read values (5.1). It is one texture painted on the CPU, not UI polylines. The graph's time is seconds since the beans enter the drum (as in the defect reasons); the strip's timer also counts the 1:12 charge. Live warnings are deliberately a cautious subset of the final report (no "underdeveloped", crash and flick about 10 s late), and a flick can still drop out of the report if the roast then runs much longer than 9:00, because "late" is measured against the drop time. In Photo mode `M` shows it. The station tabs moved down to uncover the strip's gas/air line; the placeholder game panel of task 7 sits below the strip, on the left while the graph shows. Until a coffee is chosen (and at the later game stages) the strip's idle line names the next step instead of offering Start.
>
> **As built (slice task 6).** Part toggles moved to `Z X C V N`. The HUD hides for a move and returns at the end instead of fading (Bevy 0.18 UI has no per-node opacity). The Room view is a long-lens perspective (22 degrees), not orthographic, and hides the ceiling beams while the camera is above them. The app still starts in Photo mode until the game flow (task 7) starts it at a station.

> **As built (slice task 7, game state and flow).** The app still starts as the demo; a **Play the game** button enters the loop (a first station jump does not, so looking around the demo never gates or resets anything) and **Quit to demo** leaves. The lot can be changed until the roast starts; the Roast station closes when the beans have cooled (task 12; it was the drop) and the Bench opens when the cycle reaches Done. A bagged batch cannot go back to the Bench, and after cupping only Cupping and Room are open until Roast again or Change lot. Abort while preheating keeps the beans; abort or emergency stop while charging or roasting throws the batch out and reloads the same lot (there is no money yet); after the drop the emergency stop only halts the motors and an abort sends the batch to the Bench as it is; a roast dropped by the 235 °C or 20 minute limit is kept and scored. Until tasks 8 to 11 land, one placeholder panel confirms each step.

> **Technical notes.** `CameraView` is already a message with a fly-in; a `Station` enum plus a table of (focus point, distance, yaw, pitch, height) per station extends it. The orbit camera stays on the same entity, so `Hdr`, bloom, AgX and the environment light carry over. A fixed station disables orbit input; photo mode re-enables it.

---

## 3. Systems

The research documents already carry most of the numbers. This section keeps each system small and says where each value comes from.

### 3.1 Roasting: the thermal model and controls

**Controls (what the player touches).**

| Control | What it does | When it appears |
|---------|--------------|-----------------|
| **Gas** (0 to 100%) | Burner heat. The main steering input; takes effect with a delay | From the first roast |
| **Airflow** (0 to 100%) | More air pulls more heat out, slows the rise, clears smoke; opened at first crack | After a few batches (so the first lesson is one lever) |
| **Charge temperature** | The drum temperature when the beans drop in | Set during preheat |
| **Drum speed** | Mostly fixed; changes scorch risk | Mid game |
| **Trier** | Pulls a sample for colour and smell | Always |
| **Drop** | Opens the discharge gate; irreversible | Always |
| **Pause and speed** | Real-time options, see below | Always |

**The model (kept to two equations).**

```
ET'  = a * gas  -  b * airflow * (ET - room)  -  c * (ET - BT)      (drum air temperature)
BT'  = k(load, moisture, airflow) * (ET - BT)                       (bean temperature, lags ET)
RoR  = BT' in degrees per minute
```

- Bean temperature (BT) chases the hot air temperature (ET), so a gas change shows up in the beans seconds to a minute later. That lag is the skill. (Gameplay research, "What the player controls".)
- **First crack** fires when BT crosses a lot-specific threshold (the code already has `FIRST_CRACK_TEMP`). It releases a small bump of heat, so RoR briefly rises, as in real roasts.
- **Moisture and density** change `k`. Wet, dense lots heat slowly at first; dry, small lots run away. (Gameplay research: kept to this rule because no source ties density to a specific charge temperature.)
- **Weight loss** accumulates from time above a threshold temperature, so a longer or darker roast loses more. The economy research uses about 15% for a medium roast (range 12 to 20%).
- **Roast progress** (0 to 1) drives the existing colour ramp instead of the clock.
- **Target numbers** that already exist in the code: charge 200 C, turning point about 90 C at about 70 s, drop 205 C, a 540-second roast at the scripted pace. The model will replace the scripted curve, but its default tuning should reproduce this shape for a "do nothing special" roast.
- **Time.** The roast can be run at a chosen speed. **Assumption:** the default is **3x** (a 9-minute roast is 3 real minutes), with 1x, 6x, 12x and pause available; 12x is the existing auto-demo ("auto-roast") mode. See open question 2.

**Defects (what can go wrong).** From the gameplay research, each one is a meter or a flag the result card names in plain words:

| Defect | Triggered by | Player-visible cue |
|--------|--------------|--------------------|
| **Scorching / tipping** | Charge too hot, gas high with airflow low, drum slow | Dark specks on beans in the trier sample; a warning chip |
| **Baked** | A sharp RoR crash, worse early | The graph dives; the result card says "RoR crashed at 6:10" |
| **Underdeveloped** | Dropped before enough development | Pale colour, a low development ratio, a "grassy" note at cupping |
| **Flick** | A late RoR spike | An unsmooth-RoR penalty and a bump on the graph |
| **Over-roasted** | Far past the target colour, or past 225 C (second crack) | "Far darker than the target at 10:26", bitter and charred in the cup |
| **Over-developed** | Far too long after first crack (10 points past the window, or 5 minutes) | "Held 5:56 after first crack (44%)", hollow and woody |
| **Stalled** | No first crack within 12 minutes | "No first crack by 12:00, it only came at 13:59", dull and stewed |

**Roast quality (0 to 1)** is the single number the economy needs. **Assumption** for the weights, tuned in play:

```
roast_quality = 0.30 * hit_target_colour
              + 0.30 * development_ratio_in_window     (target about 20-25% of roast time)
              + 0.25 * smooth_RoR (no crash, no flick)
              + 0.15 * no_scorch
```

with a hard cap of 0.6 if any "baked" or "underdeveloped" defect fires. The result card shows every part.

> **As built (long roasts).** A 20-minute timed-out roast used to lose 41% of its weight and still score 81.4 with no defects, for four reasons: weight loss was a sum over time without end; roast progress stopped counting at 1.0, only 0.15 past the target, so the colour score never fell below 0.43; nothing looked for a roast that was too dark, too long or too slow; and a perfectly even rate of rise and an unscorched drum are worth 40% whatever happened to the beans. Now:
> - Weight loss and roast colour each have a ceiling for the beans' temperature (what they can lose, how dark they can get, however long they are held there) and slow to a stop near it. The weight ceiling is the lot's water plus up to 12% dry matter, so 22.5% for the Colombia and 24.2% for the Brazil. Ordinary roasts, the auto recipe included, never come near it and are unchanged.
> - The colour score goes on falling past the dark end of the ramp, to 0 where "over-roasted" begins.
> - Over-roasted, Over-developed and Stalled (table above) cap the quality on a slope that starts at no cap, passes 0.6 half-way and ends at 0.2, so no single second costs much. Scorching has the same slope from where it is flagged, and an underdeveloped roast's 0.6 falls to 0.2 as the beans get paler: full gas and gas off no longer score almost like a careful roast.
> - One fault, one defect: too dark and too long are both "dropped too late" and go by whichever came first; a roast that stalled is not also underdeveloped; one that stalled because its rate of rise crashed is baked.
> - A flick stays late however long the roast is dragged out after it.

> **Technical notes.** `cycle/phase.rs` today is a fixed clock with a fixed `roast_curve`. The model replaces `bean_temp` with a stateful `ThermalModel` (plain data, unit-tested) stepped by the cycle; `RoastCycle` keeps the phase names, so the progress strip and UI still work. Gas and airflow go through the existing `RoasterCommand` route as new commands (`SetGas(f32)`, `SetAir(f32)`), so keys, mouse and the cycle share one interface. The console already has a selector knob and buttons; gas and airflow can be two new rotary knobs on the console face (new pivot nodes in `parts.rs`, added to the name table in `controls.rs::setup_controls`). Moisture, density, and the first-crack threshold become fields of a `Lot`.
>
> **As built (slice task 3).** The model is charged when the Roast phase begins; Preheat and Charge keep their timed ramp to the charge temperature (the charge-temperature control comes later). Pause and the 1x/3x/6x/12x speeds are `Settings`; an Auto roast setting (on until the player touches gas or airflow) follows `Recipe::default_auto` and drops at 9:00, so the 12x demo still runs hands-off. Gas and airflow keys are the arrow keys, because W/A/S/D clash with settings.
>
> **As built (less waiting, after the first playtest, `docs/playtest-notes.md`).** While playing, only the roast runs at the game speed; preheat (2.2 s), charge (5.3 s), drop (4.4 s) and cooling (2.0 s) have a pace of their own, the same at every speed, so nothing that can only be watched lasts over 8 s. Nothing is cut or faded: the bean physics keeps real time and those lengths let it finish (a 5,000-bean pour ends during the fly-over). `Enter` no longer drops: it starts, skips and restarts; `D` drops (5.1 planned `Space`, which stays the emergency stop, and no second confirming press: dropping is now a key of its own). Skip is a big button in a panel at the left that names what it skips to and counts down; the speed buttons sit above the graph, which is a little shorter for it. Fast steered roasts slow to 3x before first crack (a setting; auto roasts do not). The demo, bench, record, shots, smoke and tour runs keep their timings; in the demo the Skip panel shows too, and there `Enter` in the roast also no longer drops.

> **As built (slice task 4).** Two knobs with 0 to 100 marks sit on the console face; the marks themselves light up to the value (no separate lamps). Drag right or up to raise, or scroll (5% a notch); the keys stay the arrow keys, not W/S. To fit them the console was made about 5 cm taller with a smaller screen and the buttons moved down, and the Roast camera moved a little closer (3.2 m to 2.8 m) and to the left.

### 3.2 Buying green beans

**What a lot is.** One pallet position, five 60 kg sacks (economy research: the scene's sacks are about 0.75 x 0.5 x 0.3 m, a good fit, and one sack feeds five 12 kg batches). A lot has:

| Field | Meaning | Source |
|-------|---------|--------|
| Origin | Ethiopia, Colombia, Brazil, Guatemala (the printed sacks), later Kenya, Costa Rica | Scene prints; economy research |
| Grade / green score | 78 (commodity) to 90+ (micro-lot) | Economy research tiers |
| Price per kg | About 6 USD (commodity), 8 to 11 (everyday specialty, 82 to 85), 13 to 25 (high-end, 86 to 89), micro-lots 40+ | Economy research (tiers marked assumption there too) |
| Density and moisture | Drive the thermal model: dense and wet heats slowly | Gameplay research |
| Arrival and age | Fresh for about six months after arrival; then 0.5 point per month lost | Economy research (equation 1) |
| Season | Which months the origin is on sale | Economy research harvest table |

**Buying.** The player walks the camera along the pallets; each lot shows a floating card with the origin, a one-line description ("wet, dense and slow to heat; forgiving if you charge hot"), the green score, the price and how many sacks are left. Buying a sack puts it on a "to roast" spot by the hopper. The slice has two lots with a fixed price list (economy research: Colombia 84-point at 9 USD/kg and Brazil 82-point at 7 USD/kg).

**Seasons and ageing (later).** A calendar chip shows what is in season and what is arriving; lots in season are cheaper and fresh, old stock slowly loses score, and "airtight storage" halves the loss. Prices drift with a global market number (bi-directional events, so the economy nets to zero over time).

> **Technical notes.** `scenery/props.rs` already lays out the pallets and sacks with prints; `layout()` is plain data. Lots map to pallets by index, and sacks per pallet follow stock count, so the room view shows the stock. For the slice, keep the layout fixed and highlight sacks only. Sack colliders for picking need adding (they are static meshes today).

> **As built (slice task 8, Buy station).** The two cards are a fixed panel on the right rather than cards floating over the sacks (they stay legible at both sizes and work with the scenery off). A lot is the sacks stencilled with its origin, wherever they stand, not one pallet by index; there are no sacks-left counts. Both lots are one 12 kg batch and the price is a label. "Buy" shows a 1.2 s "Carrying … to the hopper" bar (any key or click skips) in place of a moving sack, then sends `ChooseLot`. The Buy camera moved higher and nearer the back wall so both lots' prints show. The cards also appear when you return to Buy with a loaded, unstarted batch, to swap it.

### 3.3 Weighing and bagging

**It is a quick confirm in the slice and a light skill mini-game later.** Reason: the roast is the skill; the bench should feel like a satisfying "close the loop" beat, not a second game. (Pillar 1.)

**The numbers (economy research).** A 12 kg green batch loses about 15% (medium) so 12 kg becomes about **10.2 kg**, which is **30 bags of 340 g**. The player sees weight in, weight out, the **yield %** (a darker roast means a lower yield, and "money you lost to roasting"), and the bag count.

| Version | What the player does |
|---------|----------------------|
| **Slice** | The roasted tub appears on the scale. The readout counts up to the weight. The player picks bag size (340 g only) and presses "Bag it"; the bags fill and stack on the bench. Result: bags filled, any odd remainder in grams. |
| **Later** | Fill each bag to weight by holding a key so the scoop pours; stop in the 340 to 345 g band. Overfilling is "giveaway" (money lost); underfilling is a short-weight complaint (reputation). Optional "auto-pack" for staff. Bag sizes: 250 g, 340 g, 1 kg. |

Labels in later versions show the origin, roast date and the cup score, because freshness drives price (economy research, equation 3).

> **As built (slice task 9, Bench station).** Three confirms (Weigh, Bag it, Done) by button, `Enter` or a click on the scale. "Bag it" only fills the bags on the bench; **Done** is what tells the game the batch is bagged, so the player sees the stack before the camera moves to the cupping tray. There is one bag size and no picker, and no separate roasted tub: the scale's bowl of beans stays as it was. The scale got an indicator on a post with a seven-segment readout (the old 9 cm display was too small to read). The bench shows at most 12 bags (3 across, 4 deep) and the panel gives the exact count and leftover grams. With the scenery off there is no bench, so only the panel and `Enter` remain. Away from the station the panel only offers to go there.

> **Technical notes.** Weight in and out are numbers on the `Batch`; weight loss comes from the thermal model. The retail bag mesh already exists (`bag::coffee_bag_mesh`, used on the bench at 0.075 scale), so the filled-bag stack can reuse the one shared mesh (one draw).

### 3.4 Cupping

The real thing cannot be simulated, so the game derives a **score** and **tasting notes** from numbers the earlier stations already produced. This is a design decision, not a fact (the gameplay research found no citable formula).

**The score** uses the economy research's equation, so cupping and the business agree:

```
cup_score = green_score - 8 * (1 - roast_quality) - age_penalty
```

(a perfect roast keeps the green score; a flubbed one loses up to about 8 points, enough to fall under the 80-point specialty line.)

**The notes.** A small table maps the data to words:

| Data | Note the player reads |
|------|-----------------------|
| Origin + roast level | A flavour family: "citrus and floral" (light Ethiopia), "caramel and nut" (medium Colombia), "cocoa" (medium Brazil), "dark chocolate, smoky" (dark) |
| Low development ratio | "grassy", "sour", "bready" |
| RoR crash | "flat", "papery" (baked) |
| Scorch | "burnt, ashy edges" |
| Over-roasted | "bitter", "charred" (with the dark family) |
| Over-developed | "hollow", "woody" |
| Stalled | "dull", "stewed" ("bready" without first crack) |
| High, smooth development | "sweet", "clean", "long finish" |

**The tray.** The tray holds six cups: the new batch plus reference samples (a "target" cup that matches the brief, and one earlier batch of the same lot). The player does a **short, optional action** per cup: slurp (hold a key, release on a timing band), mark one or two flavour chips, and then reveal. The marks do not change the score in the slice (the score is fixed from the roast); in later versions a correct tasting earns **cupper's insight** (see 4) that reveals the "what to change" line. This keeps cupping from being a quiz.

**What it does for the player.** It is the loop's *learning moment*: the card says "Baked: your RoR crashed at 6:10 (graph attached). Next time hold the gas until first crack." That line is the "one more batch" hook.

> **As built (slice task 10, Cupping station).** The tray keeps its place on the bench and the Cupping framing. Two of its six cups are filled: the new batch and, beside it, a reference at the brief's target colour; the other four stay empty (no earlier batch of the lot is kept yet). There is no slurp action, no flavour chips and no steam. The digits stay station keys, so cups are chosen with Left / Right and Enter (first Enter picks your cup, the next reveals) or by clicking a cup or its chip in the panel; at this station in the game the arrows therefore do not move gas or airflow, and the bar's Gas / Air buttons are greyed. Only the batch's own cup can be revealed. The panel shows the cup score, the four parts of the roast quality, notes, defects and the advice line, all taken from the roast's report; "Roast again" and "Change lot" stay on the result card (task 11), which moves to the left at the tray. With the scenery off the panel alone does the job.
>
> **Technical notes.** The tray exists in `scenery/extras.rs` (six cups, two spoons, at x 3.0, z -1.9 on the bench top, at the right end of the bench; the scale is at x 1.75 at the left end). Two distinct camera framings of one bench keep the stations separate without new geometry; open question 3 asks if the cupping tray should move or get its own table.

> **As built (slice task 11, result card and loop).** The card appears when the cup is revealed and replaces the cupping panel's own revealed view. At the tray it sits in the middle of the screen and covers most of the room (it does not move to the left), and the control bar is hidden while it shows; from any other station a small card on the right keeps the score, the advice and the buttons. "Next time" is the largest text. The graph is the roast HUD's, small, with the default recipe dotted behind it. "Roast again" is Enter, "Change lot" is O. The card takes input only after about a second of being on screen with no key pressed. Roasting again resets the whole machine, gas and airflow included; the Auto roast setting is left as the player had it. The last score of the same lot is shown beside the new one for the current playthrough only; nothing is saved.

> **As built (slice task 12, Room view and day summary).** While playing, the Room's panel lists the day's batches, newest first (lot, cup score, weight in and out, bags, main defect or "clean"; a thrown-out batch is listed as scrapped, once, with no bags), as many as the screen has room for, with an exact "and N earlier" line and totals over all of them. A batch is listed when it is cupped or thrown out; a cancelled preheat is not a batch, and quitting lists a batch whose beans were in the drum as scrapped. The list is for the session: it outlasts Quit and Play and only End day clears it. End day is the button or `E`, not `Enter` (5.1): Enter starts a roast, drops it and answers the result card from the Room too. It takes a second press between half a second and six seconds later, is refused while a roast runs or its beans cool, and leaves a batch not yet cupped to the next day. There is no money, stock, order or ledger yet. The sacks, machine, bench and tray light under the pointer and fly there on a click (grey outline and the tab's own reason when closed), and each has a sign that does the same; with the scenery off the machine and the four signs remain. Room is open at every stage and "Back" returns to the station the player came from (or the batch's own when that has closed); back to Photo restores Photo mode, not the old orbit. The framing moved back to 15.6 m and to the right, so the panel covers bare wall and floor, and the game's other panels move to the left there. Changes to task 7: the Roast station stays open while the beans cool, so Back can lead there, and an emergency stop while preheating keeps the beans, as an abort does. The framing change also shows in the demo's Room view; nothing else there changed.

### 3.5 Orders and briefs

C-style cards sit on top of the roast. A brief names a goal and tolerances; the result card scores against it.

```
 ┌──────────────────────────────────────────────┐
 │  BRIEF  Café Lumen: house espresso, 30 bags  │
 │  Medium roast (colour 55-65%)                │
 │  Development 18-22%   Weight loss 14-16%     │
 │  No scorch.  Due: end of day 3               │
 │  Pays 12.50 per bag  (min cup score 82)      │
 └──────────────────────────────────────────────┘
```

- **Early:** one-goal briefs with wide tolerances ("medium roast, any development").
- **Mid:** two to three constraints and the first twist (a wet lot, a cold drum).
- **Late:** tight multi-constraint briefs, stacked twists, a daily brief.

Briefs are plain data (`Brief { colour, dtr, weight_loss, min_score, bags, price }`) and the same data scores a free roast, so sandbox mode is "no brief".

### 3.6 Money and reputation

Straight from the economy research (equations and values unchanged):

- **Price per bag** = `14 USD * (1 + 0.05 * (cup_score - 82)) * rep_mult * freshness`; wholesale is 0.68 x retail.
- **Cost per bag** about 4.60 USD at 9 USD/kg green (3.60 green + 0.90 packaging + 0.10 energy); the player's own time is free until staff exist.
- **Demand per day** about 24 retail bags to start, falling with price (elasticity 1.5) and rising with reputation.
- **Reputation** 0 to 100, from 10 at the start; +0.2 a day for selling 84-point coffee; -2 per stale bag; -5 per broken contract.
- **Overhead** 70 USD a day, **starting cash** 1,000 USD, **first upgrade** at about day 6 to 7 (1,500 USD, the "wholesale-ready" bench).
- **No dead ends:** a cheap commodity lot and a "local regular" order of 10 bags a week are always available.

The slice shows only the price tag and the cup score. Money stays out until after the roast proves fun (the decision already made).

---

## 4. Progression

Two tracks run together: **skill** (what the player can do well) and **business** (what the player can afford). The first hour is entirely skill; the business arrives once the roast is fun.

| | Early game (first hour) | Mid game | Late game |
|---|------------------------|----------|-----------|
| **Roasting skill** | One forgiving lot, gas only, a wide medium-roast target, ghost line and hints on, no failure | Airflow dial unlocks; wet and dense lots; defects bite; hints fade; drum speed; tighter targets | Faulty-machine twists (burner flare, cold drum), noisy readouts, hero lots, your own profiles saved and replayed |
| **Stations** | Buy (2 lots), roast, bench (quick confirm), cupping (results only), room view | Cupping gets the slurp action; bagging fill mini-game; sample pulls | Sample roaster, a lab table, more pallet bays, a second roaster |
| **Briefs** | One-goal, wide | Multi-constraint, one twist | Stacked twists, daily brief, "recipes learned" map |
| **Business** | Cash float 1,000 USD, retail only | Wholesale contracts, online shop, a packer, seasons and ageing | Direct-trade micro-lots, competitions, a signature blend, delegation |
| **What unlocks** | The second lot after a passing roast; the airflow dial after three roasts | New origins and styles (reputation tier "Local"); the packing bench upgrade (cash, day 6 to 7) | Hard modes (no ghost, no hints), profile library, competition entries (reputation tier "Known") |
| **Pressure** | None | Deadlines, cash flow, stock going stale, the harvest calendar | Contracts with penalties that cannot all be met, rising overhead |

**What keeps late-game players coming back** (gameplay and economy research, combined):

1. **Personal bests per lot** and a **recipes-learned map** to complete (the Potion Craft lesson).
2. **A daily brief** with a leaderboard-free star rating.
3. **Hard lots and twists** that change the answer; new inputs, not bigger numbers.
4. **Delegation puzzles**: staff roast the common profiles while the player keeps the hero lots, so the skill stays the centre.
5. **Seasonal calendar and price swings** that rotate scarcity.
6. **Photo mode and the room itself**: decorate, collect props, share screenshots.
7. A **no-pressure sandbox** mode (free roasting, no money, no briefs) for the cosy audience.

---

## 5. Input and UI

### 5.1 Controls

The game is playable with the mouse alone; keyboard shortcuts match the existing ones.

| Station | Mouse | Keyboard |
|---------|-------|----------|
| All | Click a station tab in the top strip; click the hover-lit object (sack, console knob, scale, cup) | `1` to `5` jump to station, `Tab` next station, `Esc` back or close a panel, `H` help, `S` settings, `P` photo mode |
| Buy | Hover a sack to read its card; click to select; click Buy | Left/Right to cycle lots, `Enter` buy |
| Roast | Drag the gas and airflow knobs (or scroll over them); click the trier, drop lever and gates; drag on the graph to read values | `W/S` gas up and down, `A/D` (or `Q/E`) airflow, `T` trier, `Space` drop (asks twice for irreversible actions), `Backspace` reset, `-`/`+` speed, `Space` hold to pause |
| Bench | Click Weigh, Bag it, then Done | `Enter` to confirm each step |
| Cupping | Click a cup, hold to slurp, click flavour chips | `1` to `6` select cup, hold `Space` to slurp (as built: Left / Right and Enter, no slurp; see 3.4) |
| Room | Click ledger rows, order cards, End day | `E` end day (press again to confirm) |
| Photo | Left-drag orbit, scroll zoom | `F/B/L/R/T/G` snap views (as today), `H` hides the HUD |

Two things change from today: the digit keys `1` to `5` currently toggle the hopper gate, discharge gate, trier, drum and agitator. In the game they jump between stations, and the part toggles move to the console (clickable) and to letters. Open question 5 asks the person to confirm. **Assumption.**

### 5.2 HUD sketches

**Roast station** (the busiest screen):

```
┌──────────────────────────────────────────────────────────────────────────┐
│ H Help        ┌─ DRY ─ MAILLARD ─ FIRST CRACK ─ DEV ─ DROP ─┐   ⚙ Settings│
│               │   ●────────●───────○───────────────────────  │            │
│               └─ 04:20   BT 168°C   RoR 9.4/min ─────────────┘            │
│                                                                            │
│  ┌── curve ──────────────────────────────┐                                │
│  │ 220┤                  ··ghost···  ╱─  │                                │
│  │ 180┤            ╱‾‾‾‾╱──BT          │                                │
│  │ 140┤       ╱‾‾‾                       │      [ 3D: drum, trier,         │
│  │ 100┤──╲___╱   ET ------               │       console in frame ]        │
│  │  RoR ▁▂▃▄▃▃▂▂                         │                                │
│  └───────────────────────────────────────┘                                │
│   (GAS)    (AIR)                                                           │
│    62%      40%      Charge 200°  Drum 60%     Defects: none               │
│                                                                            │
│ [1 Buy] [2 Roast] [3 Bench] [4 Cup] [5 Room]   [Trier] [DROP] [Speed ▾]   │
└──────────────────────────────────────────────────────────────────────────┘
```

**Bench station:**

```
┌───────────────────────────────────────────┐
│                                           │
│        [ 3D: scale, tub, empty bags ]     │
│                                           │
│   ┌── weigh-in ───────────────────────┐   │
│   │ Green in   12.00 kg                │   │
│   │ Roasted    10.19 kg   (loss 15.1%)  │   │
│   │ Bags (340 g)  29  + 330 g left over │   │
│   └────────────────────────────────────┘   │
│                       [ Bag it ]  [ Next ] │
└───────────────────────────────────────────┘
```

**Cupping station and result card:**

```
┌── CUP ───────────────────────────────────┐
│  Cup 3 of 6: Colombia, batch 12          │
│  Notes: caramel, nut, a little grassy    │
│  Score  82.4      (green 84 − roast 1.6) │
│  Why: development 17% (target 20-25)     │
│  Next time: hold gas 20 s longer         │
│                         [ Roast again ]  │
└──────────────────────────────────────────┘
```

**Buy and room** reuse the same card and panel style; the room view carries the ledger as a right-hand panel.

### 5.3 How the existing UI fits

| Existing piece | In the game |
|----------------|-------------|
| **Progress strip** (top centre: phases, timer, temperature, FIRST CRACK badge) | Stays, and becomes the roast station's header; at other stations it shows the station tabs instead |
| **Control bar** (bottom centre: Start/Next, Abort, five toggles, E-STOP, Reset, six camera views) | At the roast station it shows the roast actions (Trier, Drop, speed); the toggles and camera views move into an "advanced / photo" fold-out; E-STOP and Reset stay |
| **Settings pop-up** (`S`) | Stays: beans, physics, speed, scenery, FPS, help hint. Adds a "Reduce motion" toggle and a difficulty (hints on or off, no-fail) |
| **Help panel** (`H`) | Becomes per-station: lists the keys of the current station |
| **FPS counter** (`F3`) | Unchanged |
| **Bench and record modes** (`COFFEEVISUAL_BENCH` etc.) | Unchanged; the game starts from a new mode so the headless tooling keeps working |

> **Technical notes.** `UiSlots` has top-left, top-centre, top-right, bottom-centre and bottom-right containers. A `StationUi` system swaps the contents of the centre slots on a `StationChanged` message. New panels follow the recipe in `ui/mod.rs`; the graph is a UI node drawing a polyline (or a small procedural image), redrawn at 10 Hz from a ring buffer, never every frame. UI text uses `style::text` with the embedded Fira Mono.

---

## 6. The first playable vertical slice

**Goal.** A stranger can play three roasts in 15 minutes and wants a fourth. Judged by watching 3 to 5 people play (gameplay research).

**In:**

- Stations 1 to 5 (buy, roast, bench, cupping, room view) and photo mode, linked by fly-overs.
- Two lots (Colombia easy, Brazil wet and slow) with a card and a fixed price.
- The thermal model, gas and airflow (airflow can be locked on in the first minutes), the live graph with a ghost line, one target ("medium, development about 20%"), the trier, drop and cool.
- Weight loss, yield and bag count with a quick-confirm bench.
- Cupping with a score, tasting notes and a "what to change" line.
- A result card that sums up the batch, and "Roast again" or "Change lot".
- A speed option (3x default, 12x auto-roast) and pause.

**Out (later):** money, selling, ledger, order cards (a single fixed brief is enough), saving, many lots, seasons and ageing, the bagging mini-game, the slurp mini-game, staff, second crack and dark roasts, equipment faults, audio (unless the person decides otherwise), achievements, online features.

### 6.1 Task breakdown, in build order

Each task is sized for one agent. "Needs" lists dependencies.

| # | Task | Needs | Notes |
|---|------|-------|-------|
| 1 | **Thermal model, pure.** `ThermalModel`, `Lot` (density, moisture, first-crack temperature), stepping, weight loss, roast progress, unit tests, a test that a "do nothing" roast looks like today's curve | none | Plain data, no ECS |
| 2 | **Roast quality and defects, pure.** `roast_quality`, defect flags, plain-word reasons, a `Brief`, tests | 1 | The cup score and result card read from this |
| 3 | **Wire the model into the cycle.** Replace the scripted `bean_temp` and `roast_curve` with the model; add gas and airflow to `RoasterControls` and `RoasterCommand`; default speed 3x plus pause | 1 | The 12x auto-roast keeps working with a built-in default recipe |
| 4 | **Console dials.** Two knobs on the console face (pivot nodes, mouse drag, keys), lit by the state | 3 | Names go in `controls.rs::setup_controls` |
| 5 | **Roast HUD.** Live graph with BT, ET, RoR and a ghost target, defect strip, gas and airflow readouts, in the existing style | 3 | Redraw at 10 Hz |
| 6 | **Station camera system.** `Station` enum, framing table, fly-over, input lock, station tabs, photo-mode switch | none | Starts as pure framing data with tests |
| 7 | **Game state and flow.** `GameState` resource: current lot, current batch, station gating (what is reachable), messages between stations | 2, 6 | One owner for the hand-over data |
| 8 | **Buy station.** Lot cards over the sacks, selection, price, "carry to hopper", pallet highlighting | 6, 7 | Sack picking colliders |
| 9 | **Bench station.** Scale readout, weigh-in, bag count, filled-bag stack on the bench | 6, 7 | Uses the existing bag mesh |
| 10 | **Cupping station.** Cup framing, score, notes table, "what to change" line | 2, 6, 7 | Notes are a lookup table |
| 11 | **Result card and loop.** Card after each batch, "Roast again" and "Change lot"; reset hopper and pile | 7, 9, 10 | Reuses the existing reset path |
| 12 | **Room view and ledger stub.** Near-isometric framing, the day summary panel (no money yet) | 6, 11 | Money later |
| 13 | **Tutorial pass and tuning.** One-lever first batch, hints, ghost-line tuning, defaults for the two lots | 4, 5, 11 | Needs a real roaster's review |
| 14 | **Playtest and report.** Run 3 to 5 sessions, record attempts and drop-offs, write findings | 13 | Decides whether to build the business loop |

Tasks 1, 2 and 6 can start in parallel; 4 and 5 can run in parallel once 3 lands; 8, 9, 10 can run in parallel once 7 lands.

### 6.2 Performance plan relevance

(From the performance research.)

- **Roast runs on a small budget.** The model is two equations, so the cost is the HUD, not the maths. Keep the graph redraw at 10 Hz.
- **Fixed stations help.** The camera never goes behind a one-sided wall; the room view shows everything, so budget the frame for that worst case: 3,000 beans (default), the shadow cascade budget, and the draw calls of the roaster (many small meshes, see performance item 3) and the room (about 35 prop draws).
- **Items to do first** (performance research, ranked): opt-level 3 for our crate in dev, trimming shadow cascades to 3, and moving physics off the render path. The last one matters most here: the roast now needs a **steady** frame, and the 1%-low (75 fps at 3,000 beans) is what players feel as stutter while steering.
- **Beans are hidden during the Roast phase**, so the drum is cheap while the player is busiest; the heaviest frames are drop and cool, when the player is watching, not steering.
- **Bench and cupping add few draws**: bags share one mesh; the cups and spoons are baked into the extras mesh. Do not add per-bag entities beyond the shared mesh.
- **Re-measure** with `scripts/bench.py` after each station lands; the baseline in `bench-results/baseline.json` is the reference.

### 6.3 Risks

| Risk | Why it matters | Mitigation |
|------|----------------|------------|
| **The model feels random or chore-like** | A laggy, opaque response ruins craft games | Ghost line and predicted curve; plain-word hints; play with a real roaster at task 13 |
| **The roast is too long** | 9 simulated minutes is 3 real minutes at 3x; a first-time player may drift | Speed selector, a short "tutorial recipe" (about 90 s), no mandatory wait |
| **No audio** | First crack by ear is the best cue (gameplay research) | A visible badge today; decide on synthesised audio (open question 4) |
| **Cupping feels like a quiz or a menu** | It is the least "game-like" station | Keep it short, derive the score, make the reveal the reward |
| **Station flow feels like a slideshow** | Fly-overs and gating can drag on repeat plays | Skippable moves, jump keys, "Roast again" bypasses buy and room |
| **Scenery is being changed by other tasks** | The bench and sacks live in `scenery/` | Keep the slice read-only on `scenery/` except for pick colliders |
| **Scope creep into the economy** | The economy is well-researched and tempting | The slice shows a price and a cup score only; money starts after task 14 |

### 6.4 How we will know it is fun

Run 3 to 5 people through the slice, unprompted. Count:

- **Do they restart a roast or try the lot again on their own?** (the "one more batch" test, success: at least 3 of 5 do)
- **Does their second roast score better than their first, and can they say why?** (the learning test)
- **Where do they stop?** (note the exact step)
- **Do they look at the graph, or only at the beans?** (the readability test)
- **Time to first complete roast** (target: under 8 minutes including tutorial)

Add one expert check: a real roaster rates the curves "believable or not". If the fun test passes, build the business loop; if the roast is not fun, fix the roast and do not add money.

---

## 7. Open questions for the person

These are the real decisions; the document assumes the recommended answer until told otherwise.

1. **Audience and realism.** Is this for coffee people who want authenticity, or general players who want a satisfying toy? *Recommended: general players first, with a real roaster checking the model, and a "realistic" difficulty later.*
2. **Real-time length.** Is a roast compressed to about 3 real minutes (3x) acceptable, or should it be 1x (9 minutes)? *Recommended: 3x default, 1x and 12x as options.*
3. **Cupping tray location.** The tray sits at the right end of the packing bench, so stations 3 and 4 share furniture. Keep it that way (two camera framings), or move the tray to its own table so the stations feel separate? *Recommended: keep it for the slice; move it later.*
4. **Audio.** Is sound (first crack, burner, drum, cupping slurp) in the slice? There are no assets; it would need to be synthesised or sourced. *Recommended: a synthesised first-crack cue only, as one small task.*
5. **Key remap.** The digits `1` to `5` currently toggle machine parts; the game wants them for stations. Move the part toggles to the console and to letters? *Recommended: yes.*
6. **Fail state and difficulty.** Should the first game have a no-fail mode with hints and a "realistic" mode without, and which is the default? *Recommended: hints on by default, switchable in Settings.*
7. **Save and platform.** The slice has no saving. Do we plan for desktop only (macOS, and CI on Linux), and when should saving start (with the business loop)? *Recommended: desktop only; saving arrives with money.*

---

## Sources

This document is built on the three research documents in `docs/`; their sources are listed there. Numbers taken from them: weight loss, yield, bag counts, prices, reputation and demand equations (economy research); the thermal model, defect list, development ratio and what to leave out (gameplay research); the 1%-low, shadow and draw-call figures (performance research). Assumptions introduced here: the roast-quality weights, the default 3x speed, the station framing table, the cupping note table and the key layout.
