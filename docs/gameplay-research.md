# CoffeeVisual gameplay loop research

Research only. No code was changed. Written 2026-11-30 against the code on `main` (commit `3560a93`).

## Summary

CoffeeVisual is a very good-looking machine with no decisions in it. The roast runs on a script, the temperature curve is fixed and the player's only real inputs are toggles. The cheapest way to turn it into a game is to add the thing a real roaster operator does: **steer the heat during the roast and decide when to drop.** That needs one small thermal model, two dials (gas and airflow), a live graph and a score. The scene, bean physics, trier, sacks and UI already carry the rest.

| # | Loop | Core fun | Engineering cost | Fit with today's scene | Main risk |
|---|------|----------|------------------|------------------------|-----------|
| A | **Roast-profile craft**: hit a target profile with gas, airflow and drop timing | Mastery, "one more batch" | Medium: thermal model, two dials, graph, scoring | Very high: uses the roaster, trier, colour ramp as they are | The model must feel right and be readable |
| B | **Small roastery business**: buy green lots, roast, cup, sell, upgrade | Growth, choices over weeks | High: A plus economy, saving, many screens | High: sacks, pallets and the bench become the shop | Scope. Two games stacked on one another |
| C | **Orders and challenges**: a client brief per batch, with twists such as a bad lot or a broken burner | Short puzzles, variety | Medium-low once A exists | High | Gets repetitive without A's depth underneath |
| D | **Sandbox / relaxing mode**: free roasting, no fail state, show the colours and sounds | Calm, atmosphere, a screensaver for the scene | Low-medium | Perfect: closest to today | No pull to come back |
| E | **Apprentice / training**: guided lessons teaching real roasting | Learning | Medium on top of A | High | Needs good writing; narrow audience alone |

### Early, mid and late game at a glance

| # | Early game | Mid game | Late game (what brings people back) |
|---|-----------|----------|--------------------------------------|
| A | Learn the dials on one easy lot with a forgiving target and visible hints | Different lots (wet, dense), tighter targets, defects bite, no hints | Hard lots and faults, personal-best chasing, self-set profiles, replaying a lot to perfect it |
| B | Roast a few batches for one or two small orders; cash is tight | More customers, more lots, quality sets reputation, a second machine or helper | Wholesale contracts, a signature blend, running several roasts a day, chasing a rating |
| C | A few simple briefs with generous tolerances | Briefs with several constraints and a twist (damp lot, cold drum) | A rotating daily brief and a "recipes learned" map to complete |
| D | Open the room, play with dials, no pressure | Unlock decorations, ambient sound, a photo mode | Little: mood and the daily roast; weakest on retention |
| E | Lessons on one concept each | Lessons that combine concepts, then exams | Finished; leads into A or C |

**Recommendation: build A first, as a vertical slice, with C-style single "brief" cards on top. Leave the business loop (B) for after the slice proves the roast is fun.** Details in section 5.

## 1. Roasting as a skill

### What the operator controls

On a drum roaster such as the P12 the operator has a short list of levers. Beans are tumbled in a heated rotating drum; the heat comes from a gas burner (the P12 can run on propane, natural gas or electricity, and takes batches of roughly 1-15 kg, per [Probat's P12 brochure](https://www.Probat.com/fileadmin/content/presse/downloads/Brochures/Shop%20Roaster/English/Product_Brochure_P12_en.pdf)).

| Lever | What it does | Used for |
|-------|--------------|----------|
| **Charge temperature** | Drum temperature just before the beans drop in. Too hot and the outside develops before the core catches up; too cool and time is lost reaching first crack ([Perfect Daily Grind](https://perfectdailygrind.com/2022/09/understanding-roast-curves-on-modern-coffee-roasters/)) | Setting the shape of the early roast |
| **Gas / burner** | Heat input. Changes act on the bean temperature with a delay | The main steering input |
| **Airflow (damper)** | Pulls hot air through the bean mass. More airflow means more cold air, so temperature rises more slowly; roasters often open it up at first crack | Slowing or speeding the roast, clearing smoke |
| **Drum speed** | How the beans tumble and touch the wall | Mostly set once per recipe |
| **Drop timing** | Opening the discharge gate | The final, irreversible decision |
| **Cooling** | The cooling tray stirrer, cold air | Stopping the roast quickly |

Important details a game can use:

- **Bean temperature vs. environment temperature.** The probe in the beans (BT) lags the hot air around them (ET). A practitioner describes the roast rate as the gap between environment and bean temperature times a heat-flow factor ([Home-Barista](https://www.home-barista.com/roasting/managing-environmental-temperature-in-roaster-t7517-20.html)); a 2025 paper uses the same lumped idea, heat gained is proportional to a transfer coefficient, area and the temperature difference ([Frontiers in Food Science and Technology](https://www.frontiersin.org/journals/food-science-and-technology/articles/10.3389/frfst.2025.1603783/pdf)). This one line is enough to make a roast steerable.
- **Turning point.** After the charge the drum temperature falls to a low point, then climbs ([Perfect Daily Grind](https://perfectdailygrind.com/2022/09/understanding-roast-curves-on-modern-coffee-roasters/)). It is a free feedback signal for how the charge went.
- **Rate of rise (RoR).** The speed of the temperature climb, in degrees per minute. One roaster suggests roughly 10 °C per minute as the roast progresses. The skill is a smooth, gently falling RoR.
- **Phases.** Drying (beans lose water, yellow), Maillard browning, then first crack, after which the "development" phase begins. Second crack comes later, for darker roasts.
- **Development time ratio (DTR).** Time after first crack as a share of total roast time. A common heuristic from *The Coffee Roaster's Companion* puts first crack at 75-80% of the roast, and warns a roast that cracks earlier will probably taste flat ([sample pages](https://cdn.shopify.com/s/files/1/0958/8450/files/CRC_Sample_Pages.pdf)). A 20-25% DTR is a typical target quoted by practitioners ([Home-Barista thread](https://www.home-barista.com/roasting/development-time-as-ratio-roast-time-by-scott-rao-t30830-100.html)). These are individual practitioners' rules of thumb, not laws, and profiles do not transfer between machines.

### What goes wrong

| Defect | Cause (as commonly described) | Could the game show it? |
|--------|-------------------------------|-------------------------|
| **Scorching** | Beans touching metal that is too hot, shown as dark specks on flat faces before first crack ([Burman Coffee](https://burmancoffee.com/coffee-roasting-defects/)) | Yes: high charge or burner with low airflow or a slow drum raises a "scorch" meter and darkens specks on the beans |
| **Tipping** | Roasting too fast; burn marks at the bean's tips and edges (sources differ on exact cause) | Yes: same meter, different cue |
| **Baked** | Chiefly a sharp RoR crash, more harmful earlier in the roast than very late ([Scott Rao](https://scottrao.com/blog/2018/2/24/what-is-baked-coffee-most-pros-dont-know)) | Yes: easy to detect from the RoR graph |
| **Underdeveloped** | Stopped too early; grassy, sour; can look developed outside while raw inside ([Perfect Daily Grind](https://perfectdailygrind.com/2020/04/roast-defects-in-coffee-how-to-identify-them-in-the-cup/)) | Yes: low DTR or dropped too light for the target |
| **Flick** | A sharp upward spike in RoR late in the roast; its cause and harm are disputed | Maybe: an easy "unsmooth RoR" penalty |

Baked and underdeveloped are mostly found by taste, not by eye, which is a good game fact: it means the player must read the graph, not just the beans.

### Origin, density and moisture

Higher-moisture beans heat more slowly at the start because evaporating water absorbs energy, and under identical conditions can end up less developed ([Barista Hustle, Roasting Science](https://baristahustle.com/?p=407663)). Density falls as moisture leaves, and different origins differ measurably in both ([IPB study](https://journal.ipb.ac.id/jtep/article/download/72345/33050/400620)). I found no good source tying green density to a specific charge temperature, so any such rule in a game would be invented; keep it to "dense, wet lots heat slowly; fast, dry lots run away".

### How a roast is judged

- **Colour.** Measured by Agtron number on an SCA-based instrument, grouped into light, medium, dark bands; there is no universally agreed exact standard ([PMC study](https://pmc.ncbi.nlm.nih.gov/articles/PMC7914306)).
- **Weight loss.** Related directly to roast degree and objectively measurable ([J. Agric. Food Chem. 2010](https://pubmed.ncbi.nlm.nih.gov/21049932/)); it also depends on profile and bean, so it is best for comparing repeat roasts of the same lot ([Home-Barista](https://www.home-barista.com/roasting/weight-loss-during-roasting-t78625.html)). Moisture feeds into it, and since coffee is sold by weight the yield is money ([Royal Coffee](https://royalcoffee.com/understanding-roast-yield-and-loss/)). It does not grow without end: what is lost is the bean's water (about 10 to 12%) plus dry matter, typically 4 to 6% and up to about 12% for a very dark roast ([Barista Hustle](https://www.baristahustle.com/?p=410784)), so whole-roast losses run from about 11 to 24% ([Britannica](https://www.britannica.com/topic/coffee-roasting) gives 14 to 23%; a study measured 14.7% for a fast light roast and 19.2% for a dark one, [PMC5324622](https://pmc.ncbi.nlm.nih.gov/articles/PMC5324622/table/pca2661-tbl-0001)). The limits are read from search summaries of these pages, not from the full texts.
- **Cupping.** Tasting. The real thing cannot be modelled; a game derives a flavour score from the measurable numbers instead. I did not find a citable cupping-score source in this pass, so the scoring formula in the slice would be a design decision, not a fact.

### What could be modelled cheaply and still feel right

| Modelled | How | Feels right because |
|----------|-----|---------------------|
| Bean temp chasing environment temp | One equation: `dBT/dt = k * (ET - BT)` with `k` shrinking with load and rising with airflow trade-off | It lags, which is the whole skill |
| Environment temp following gas and airflow | A second lagged equation (burner heat in, airflow heat out) | Gas changes show up late, so you must anticipate |
| Drying / Maillard / crack | Thresholds on BT (the cycle already has `FIRST_CRACK_TEMP`); first crack adds a small heat release | Matches the three-act shape players learn |
| Moisture and weight loss | One number per lot; weight loss from time-above-threshold | Gives yield and a number to compare |
| Colour | Existing colour ramp driven by a "roast progress" value rather than a clock | Already looks right |
| Defects | Meters from charge heat, airflow and RoR rules above | Plays as "don't do that" |

Not worth modelling at first: real bean-to-bean heat transfer, per-bean differences (the physics beans could do it, but it adds nothing to the decisions), exothermic reaction chemistry, smoke and chaff fires, afterburner and cyclone physics.

## 2. Games in the space

Only mechanics and lessons; nothing here is a plan to copy a game. Coverage of some titles was thin in my searches, and I say so below.

| Game / genre | Core loop | What works | What drags | Lesson |
|--------------|-----------|------------|------------|--------|
| **Coffee Shop Tycoon** (management with a roasting feature: saved roast profiles, bean unlocks, roasting challenges) | Run shop, set profiles, hire, grow | Depth once past the start ([Steam](https://store.steampowered.com/app/3561900), [GameGrin review](https://gamegrin.com/reviews/coffee-shop-tycoon-review)) | A review calls the first hours off-putting: micromanagement and a weak UI | Teach the core fast; the first 10 minutes decide it |
| **Espresso Tycoon** (recipe editor, ordering, rating points) | Design recipe, supply, serve | A creative editor in the loop ([Steam](https://store.steampowered.com/app/1543280)) | n/a in my sources | Let players *author* something, not just click Craft |
| **Coffee Talk** (conversation game with a drink-making step) | Listen, make a drink, talk | Design built on "simplicity and comfort" ([Game Developer](https://gamedeveloper.com/design/deep-dive-making-a-cozy-therapeutic-experience-in-i-coffee-talk-i-)) | Little challenge by design | A relaxing mode is a legitimate product, but it is a different product |
| **Potion Craft** (alchemy) | Combine ingredients by hand, sell to customers, reputation | Tactile mashing and stirring "never hard work"; no timer; a map of learned recipes gives a puzzle feel; customer choices have consequences ([PC Gamer](https://pcgamer.com/potion-craft-has-finally-given-me-a-crafting-system-i-dont-hate), [CGM](https://www.cgmagonline.com/review/potion-craft-alchemist-simulator-pc-mini-review/)) | Repetitive music and limited late content at launch | Craft by hand + a discovery map + a shop with reputation is a strong three-part loop |
| **PowerWash Simulator** (job sim) | Clean a scene; progress is visible | Instant, impactful feedback; pressure, range and coverage give just enough depth ([Kotaku](https://kotaku.com/powerwash-sim-devs-on-making-cleaning-fun-advanced-cro-1847319502), [80.lv](https://80.lv/articles/level-design-of-powerwash-simulator)) | Low stakes; some call it a satisfying activity more than a challenge ([GameSpot](https://gamespot.com/reviews/powerwash-simulator-review-filthy-rich/1900-6417923/)) | Feedback in the first second matters more than depth; a few levers can carry a whole game |
| **Cook, Serve, Delicious!** (rhythm cooking) | Hit keys in time as orders arrive | Tight, responsive input and a flow state ([Stanford course note](https://ccrma.stanford.edu/~mirandan/256a/rr5.pdf)) | Difficulty: 16% of refunds on the second game cited it; the developer added a "Chill Mode" ([Game Developer](https://gamedeveloper.com/design/deep-dive-cook-serve-forever-and-difficulty-levels)) | Offer a no-fail mode early |
| **Papers, Please** (bureaucratic puzzle) | Check documents against rules, under time and money pressure | Repetition weighted with moral choices ([Game Developer](https://www.gamedeveloper.com/design/designing-the-bleak-genius-of-i-papers-please-i-)) | Heavy by design | A repeated task becomes a story when each round adds a new rule or a consequence |
| **Overcooked** (co-op kitchen) | Chaotic shared kitchen under a clock | Friction as the fun ([UX Collective](https://uxdesign.cc/the-ux-of-overcooked-from-umami-to-unexpected-design-principles-56e9ea146f7e)) | Needs several players | Pressure comes from the *level*, not from hidden maths |

Lessons across the group:

1. **Pick the three or four levers that matter and make them physical.** PowerWash and Potion Craft both avoid long menus.
2. **Feedback must be immediate and visible.** A roaster has a built-in delay (the heat lags), so the game must show the future: a predicted curve, a ghost line, bean colour and sound.
3. **Realism serves the decisions.** Model what changes a decision (lag, RoR, drop time) and hide what does not.
4. **Offer a soft landing.** A no-fail or low-pressure mode keeps people who bounce off difficulty.
5. **Do not let the business layer swallow the craft layer.** The tycoon reviews above complain about early micromanagement, not about the craft.
6. **Variety should come from inputs** (lots, briefs, faults), not just bigger numbers.

## 3. What exists in the code today

| Area | What is there | Why it matters for a game |
|------|---------------|---------------------------|
| `roaster/cycle/phase.rs` | `RoastPhase` clock (Idle, Preheat, Charge, Roast, Drop, Cool, Done). Fixed times, a fixed `roast_curve`, a fixed colour ramp. Temperatures are "for looks only" | This is the part to replace with a model; the phase names and UI can stay |
| `roaster/controls.rs` | One command interface: `RoasterControls` (five booleans) and `RoasterCommand`. Mouse, keys and the cycle all go through it | New controls (gas, airflow) fit the same pattern |
| Trier | Already a part and a command; the script pulls it out twice during a roast | A natural "sample the beans" action to read colour/smell mid-roast |
| `roaster/physics/` | Simulated beans in the hopper and cooling pan; the Roast phase hides the beans because they are in the drum | Good for charge and drop satisfaction; no need to simulate the drum |
| `roaster/settings.rs`, `ui/` | Settings pop-up with demo speed 6-48x, bean count, scenery; progress strip, control bar, help panel, one shared style | A graph and dials fit as new panels (`ui/mod.rs` documents how) |
| Speed | Default 12x: a 540 s roast takes about 45 s of real time | A skill game needs a slower speed (real time or 2-4x) plus pause |
| `scenery/` | Brick room, window, beams, pendant lamps, pallets with 3-6 jute sacks each, each with a printed origin (Ethiopia, Colombia, Brazil, Guatemala) | The sacks are already the "lots"; they can carry density, moisture and price |
| Packing bench | Mentioned in the task brief but not found in `src/scenery/` on this branch | Treat as planned by another task; it would be the sale/packing point |
| Missing | Any scoring, saving, economy, persistent state, input other than toggles | All new |

## 4. Loop candidates

### A. Roast-profile craft (skill game)

**Moment to moment.** The player drives one batch. They set the charge temperature, load the hopper (the existing pour), then steer with a gas dial and an airflow dial while watching bean temperature, rate of rise and a ghost target line. They pull the trier to look at colour, hear first crack, then choose the drop moment and cool.

**Session.** One batch takes about 8-10 simulated minutes. Pick a lot from a sack, roast, get a result card (colour, DTR, weight loss, defects, a derived flavour note and score) and replay the same lot to beat it. A session is 3-5 batches.

**Progression.** Light: unlocked lots and target styles (light filter, medium espresso, dark), then harder lots (wet, dense, uneven), then faults. No money needed.

**Inputs.** Gas dial, airflow dial, drum speed (optional), hopper gate, discharge gate, trier, cooling, pause and speed.

**Feedback / UI.** A live curve panel (bean temp, environment temp, RoR), the target ghost curve, phase strip (exists), a first-crack sound and badge (badge exists), a defect warning strip, a result card. Camera snaps to the console, the trier and the cooling pan already exist.

**Scene fit.** Very high. Nothing in the scene changes; the sacks pick the lot.

**Early / mid / late.** *Early:* one forgiving lot, a wide target, a ghost line and plain-word hints; the player learns that heat lags and that drop time matters. *Mid:* hints fade; wet and dense lots, defect meters and narrower targets; the player learns to anticipate and to read RoR. *Late:* faults and odd lots, a hard style target, and free profile design; the player chases personal bests and a score ladder. Full outline in section 5.

**Engineering cost: medium.**

| Reuse | New |
|-------|-----|
| Machine, controls pattern, phase names, colour ramp, beans, UI style, progress strip, trier | Thermal model (two equations plus thresholds), gas and airflow dials as pickable parts and keys, curve/RoR panel, target profiles as data, scoring, result card, first-crack audio, slower time and pause |

**Risks and open questions.**
- The model has to be readable. If the response feels random the game is a chore. Needs play-testing with at least one real roaster.
- Is real time (10 minutes) too long? Possibly run at 2-4x, with short "recipes" of about 3 real minutes.
- Audio is the player's best cue for first crack, but there are no audio assets; they would have to be synthesised or sourced.

### B. Small roastery business

**Moment to moment.** The same roasting as A, but each batch costs money and earns it.

**Session.** A "day": check orders, buy green lots (cost depends on grade and moisture), roast against orders, cup, pack at the bench, ship; end-of-day books.

**Progression.** Reputation, a bigger machine or second roaster, better lots, staff, wholesale contracts, a shop front.

**Inputs.** Everything in A, plus buying, pricing, scheduling and upgrades.

**Feedback / UI.** Ledger, order board, market prices, inventory view (the pallets and sacks could be the inventory), packing screen.

**Scene fit.** High and nice: the pallets are literally the stock; the bench is the dispatch point.

**Early / mid / late.** *Early:* a small cash float and a few friendly orders; the player roasts, packs and learns that a bad batch costs money. *Mid:* more customers with different tastes, better lots to buy, reputation gates the good orders, a second roaster or helper appears; pressures are cash flow, stock and deadlines. *Late:* wholesale contracts, a signature blend, a bigger machine and several roasts per day; the loop becomes scheduling and optimisation, kept alive by ratings, rivals' prices and seasonal lots. The risk is a late game that is spreadsheet work if the roast itself is no longer a challenge.

**Engineering cost: high.** All of A, plus an economy model, inventory, order generator, save and load, many menus, balance tuning.

**Risks.** Two games in one, and the tycoon reviews above show the management layer can sour the first hours. The business loop only works if A is already fun.

### C. Orders and challenge mode

**Moment to moment.** A, but with a brief: "light roast, development 18-22%, no scorching, 12.5% weight loss, ready in 9 minutes." Sometimes a twist: a damp lot, a burner that flares, a cold morning drum.

**Session.** 3-5 briefs; a star rating each; leaderboard-free.

**Progression.** Unlock harder briefs and lots; a map of "recipes learned", echoing the discovery map in Potion Craft.

**Early / mid / late.** *Early:* single-goal briefs ("medium roast, any development") with wide tolerances. *Mid:* two or three constraints at once (colour, DTR, weight loss, time limit) and the first twists. *Late:* tight multi-constraint briefs, stacked twists, a daily brief and star-completion of the recipe map. Retention comes from the daily brief and completionism.

**Engineering cost: medium-low on top of A** (briefs as data, a scoring comparison, a handful of modifiers).

**Risk.** Without A's depth, briefs are repetitive. Best treated as a layer on A.

### D. Sandbox / relaxing

**Moment to moment.** Free roasting with the dials but no scoring and no failure; the scene is the reward (light, sound, beans, steam).

**Session.** Open ended; maybe a "roast of the day" for variety.

**Progression.** None, or cosmetic (room decoration unlocks).

**Early / mid / late.** *Early:* try the dials with nothing at stake. *Mid:* cosmetic unlocks (lamps, props, sack prints), ambient sound, photo mode. *Late:* there is no real late game; the pull is a daily roast, mood and sharing screenshots. New pressures: none, which is the point and the weakness.

**Engineering cost: low-medium.** Mostly A's model with the scoring switched off, plus ambient audio and a photo mode (headless screenshot code exists).

**Risk.** Pretty but shallow; players leave after one session. Fine as a mode, weak as the main loop.

### E. Apprentice / training

**Moment to moment.** A, with a mentor voice that explains why the RoR crashed or the colour is uneven.

**Session.** A lesson of 1-2 batches with a single concept (charge, airflow, drop timing).

**Progression.** The lessons themselves.

**Early / mid / late.** *Early:* one-concept lessons (charge, airflow, drop). *Mid:* lessons combine concepts and the mentor explains defects after each batch. *Late:* a practical exam, then hand-off to A or C; no long-term loop of its own.

**Engineering cost: medium on top of A**: scripted hints, text writing, a tutorial state machine.

**Risk.** Good for onboarding (the Coffee Shop Tycoon reviews suggest onboarding matters), but a poor standalone product.

## 5. Recommendation

**Prototype A first, with the C-style brief card as its goal-setting layer, and D for free (turn off scoring). Defer B and E.**

Reasons: the craft is what the scene is already built around (the machine, the trier, the pan); everything else (business, briefs, lessons) depends on the roast being fun; and A is the cheapest of the loops that adds real decisions.

### Progression outline for loop A

| | Early game (first hour) | Mid game | Late game |
|---|---|---|---|
| **Player does** | Roasts one easy lot, repeatedly, to a wide medium-roast target. Learns: load, watch bean temp, pull the trier, drop, cool | Roasts a rotation of lots with different moisture and density; chooses charge temperature per lot; works to a style (light filter, medium, espresso) | Handles hard lots and faults; designs their own profile and tries to repeat it; hunts the top score on each lot |
| **Unlocks** | The second sack/lot, the airflow dial (gas first, airflow a few batches later so the first lesson is one lever) | New lots from the pallets, new target styles, the RoR panel's full detail, second crack and darker roasts, drum speed | Faulty-machine scenarios, a "profile library" to save and replay your own curves, hard-mode toggles (no ghost line, no hints) |
| **Masters** | Heat lags: change gas early. A crash is bad. First crack is a signal, drop is a choice | Reading RoR, balancing gas against airflow, tuning charge to the lot, hitting DTR | Anticipating, recovering from a mistake mid-roast, repeating a profile across lots |
| **New mechanics and pressures** | None beyond the two dials; no fail state, hints on | Defects (scorch, tip, bake), moisture and density, tighter tolerances, a time limit on briefs | Equipment faults (burner flare, cold drum), noisy readouts, weight-loss/yield targets, back-to-back batches where the drum starts hot |
| **Difficulty and goals** | Pass/fail on a wide band; goal is "finish a roast you're happy with" | Score out of 100 with several parts; goal is "hit this brief" | Score ceiling is tight; goal is "beat my own best", "roast every lot well", complete the recipe map |
| **Why come back** | A result card that names exactly what to fix | New lots and styles keep changing the answer | Personal bests, a daily brief, hard modes, sharing a profile as a text file, and (if built) the roastery business loop B on top |

If B is added later it would slot in between mid and late game: from mid game on, lots cost money and results sell, so a good roast is also a good living. That keeps the craft the centre of the game.

### The smallest vertical slice that proves it is fun

Goal: a stranger can play three roasts in 15 minutes and want a fourth.

1. **Thermal model.** Bean temp chases environment temp; environment follows gas minus airflow. First crack and a development clock from bean temp. About a day of work if kept to these equations.
2. **Two dials.** Gas and airflow, both pickable on the machine and on keys, going through the existing `RoasterCommand` route. Drum speed stays fixed.
3. **One live panel.** Bean temp, environment temp, RoR and a ghost line for the target, drawn in the existing UI style.
4. **One target.** "Medium roast, DTR about 20%." A pass/fail plus a score from colour, DTR, weight loss and a smooth RoR.
5. **A result card.** Lists what happened in plain words ("RoR crashed at 6:10, tastes baked").
6. **Two lots from two sacks.** One easy, one wet and slow, to prove that lots change decisions.
7. **Time.** A 3-4x speed option and pause; the 12x demo keeps working as an "auto-roast" showcase.
8. **A way to test it.** Judge it with 3-5 people watching them play; success is that they try to beat their own score without being told to. A real roaster should check that the curves feel believable.

**Leave out at first:** money and buying, saving, many lots, staff, bean-by-bean heat, the cyclone and afterburner, cupping as a minigame, second crack and dark roasts, achievements, multiplayer and leaderboards.

### Open questions for the person

- Who is the audience: coffee people who want authenticity, or general players who want a satisfying toy? That sets how hard the model is.
- Is audio (first crack, burner, drum) in scope? It is the strongest cue and it is currently absent.
- Should the roaster's real-time length be preserved, or is a compressed roast acceptable?

## Sources

Roasting
- [Perfect Daily Grind: understanding roast curves](https://perfectdailygrind.com/2022/09/understanding-roast-curves-on-modern-coffee-roasters/)
- [The Coffee Roaster's Companion, sample pages](https://cdn.shopify.com/s/files/1/0958/8450/files/CRC_Sample_Pages.pdf)
- [Home-Barista: development time ratio thread](https://www.home-barista.com/roasting/development-time-as-ratio-roast-time-by-scott-rao-t30830-100.html)
- [Home-Barista: managing environmental temperature](https://www.home-barista.com/roasting/managing-environmental-temperature-in-roaster-t7517-20.html)
- [Frontiers in Food Science and Technology (2025): bean heating model](https://www.frontiersin.org/journals/food-science-and-technology/articles/10.3389/frfst.2025.1603783/pdf)
- [Perfect Daily Grind: roast defects in the cup](https://perfectdailygrind.com/2020/04/roast-defects-in-coffee-how-to-identify-them-in-the-cup/)
- [Burman Coffee: roasting defects](https://burmancoffee.com/coffee-roasting-defects/)
- [Scott Rao: what is baked coffee](https://scottrao.com/blog/2018/2/24/what-is-baked-coffee-most-pros-dont-know)
- [Barista Hustle: roasting science](https://baristahustle.com/?p=407663)
- [IPB study: physical properties during roasting](https://journal.ipb.ac.id/jtep/article/download/72345/33050/400620)
- [PMC study: Agtron-based roast grouping](https://pmc.ncbi.nlm.nih.gov/articles/PMC7914306)
- [J. Agric. Food Chem. 2010: weight loss modelling](https://pubmed.ncbi.nlm.nih.gov/21049932/)
- [Home-Barista: weight loss during roasting](https://www.home-barista.com/roasting/weight-loss-during-roasting-t78625.html)
- [Royal Coffee: roast yield and loss](https://royalcoffee.com/understanding-roast-yield-and-loss/)
- [Probat P12 brochure](https://www.Probat.com/fileadmin/content/presse/downloads/Brochures/Shop%20Roaster/English/Product_Brochure_P12_en.pdf)

Games
- [Coffee Shop Tycoon on Steam](https://store.steampowered.com/app/3561900) and [GameGrin review](https://gamegrin.com/reviews/coffee-shop-tycoon-review)
- [Espresso Tycoon on Steam](https://store.steampowered.com/app/1543280)
- [Game Developer: making Coffee Talk cozy](https://gamedeveloper.com/design/deep-dive-making-a-cozy-therapeutic-experience-in-i-coffee-talk-i-)
- [PC Gamer on Potion Craft](https://pcgamer.com/potion-craft-has-finally-given-me-a-crafting-system-i-dont-hate) and [CGM review](https://www.cgmagonline.com/review/potion-craft-alchemist-simulator-pc-mini-review/)
- [Kotaku: PowerWash Simulator devs](https://kotaku.com/powerwash-sim-devs-on-making-cleaning-fun-advanced-cro-1847319502), [80.lv: level design](https://80.lv/articles/level-design-of-powerwash-simulator), [GameSpot review](https://gamespot.com/reviews/powerwash-simulator-review-filthy-rich/1900-6417923/)
- [Stanford course note on Cook, Serve, Delicious!](https://ccrma.stanford.edu/~mirandan/256a/rr5.pdf) and [Game Developer on its difficulty modes](https://gamedeveloper.com/design/deep-dive-cook-serve-forever-and-difficulty-levels)
- [Game Developer: Papers, Please](https://www.gamedeveloper.com/design/designing-the-bleak-genius-of-i-papers-please-i-)
- [UX Collective: the UX of Overcooked](https://uxdesign.cc/the-ux-of-overcooked-from-umami-to-unexpected-design-principles-56e9ea146f7e)

Limits of this research: web searches returned summaries, so figures such as the 75-80% first-crack rule and the 20-25% DTR come from individual practitioners and were not checked against the books. No sourced material was found on cupping-score formulas or on green density versus charge temperature. Overcooked and Cooking Simulator coverage was thin.
