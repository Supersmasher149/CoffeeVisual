# Roastery economy research

*Research for a possible "run a small roastery" game on top of CoffeeVisual. Written 30 November 2026. This is the business and economy layer only; the general gameplay survey (roasting as a skill, similar games, loop candidates) is the job of the parallel "Gameplay loop research" task ([`docs/gameplay-research.md`](gameplay-research.md): section 1 on roasting as a skill and loop candidate B, the small roastery business, which this document develops in depth). Nothing here changes code.*

**How to read the numbers.** Real-world figures are dated and linked in the Sources section. Where I could not find a reliable public figure (packaging cost per bag, gas per batch, Probat-specific throughput) I say so and mark the value as an **assumption**. Game numbers in sections 3 and 4 are deliberately simplified and tuned for fun, not accuracy.

---

## Summary

- A real small roastery is a **thin-margin, working-capital business**: green coffee is more than half of cost, a 12 kg roast loses about 15% of its weight, and the hard part is not making coffee but *selling all of it fresh* at a price that covers rent, wages and the next sack of green.
- The roast the player performs already maps onto the business: one 12 kg batch of green yields about 10 kg roasted, which is about 30 bags of 340 g. A full cycle is about 77 s of real time today, so **one batch is a natural unit of play and of money**.
- Proposed economy: cash, green stock (lots with origin, score and age), roasted stock (batches that go stale), reputation, and orders from three channels. Five equations drive everything (section 3).
- A new player should reach the first real upgrade after **about 6 to 7 in-game days, or 25 to 30 minutes of play**, and should never hit a dead end (a "rescue" order and a cheap commodity lot always exist).
- The smallest vertical slice is a one-origin-pair, retail-only loop with a buy screen, a stock screen and a day-end ledger, about a week of work, reusing the existing roast cycle and sacks on pallets.

---

## 1. How a real small specialty roastery makes money

### 1.1 Green coffee: where it comes from and what it costs

**Quality grades.** "Specialty" has a formal meaning: the Specialty Coffee Association (SCA) defines specialty grade as **zero category-one defects and at most five category-two defects in a 350 g green sample**, and a cupping score of **80 or more out of 100** ([SCA standards](https://sca.coffee/s/Coffee-Standards-1.pdf), [ICO summary](https://ico.org/documents/cy2024-25/fgsc-3e-definitions-specialty-coffee.pdf)). Most specialty roasters buy in the 82 to 90 range. Scores above 90 are rare and expensive.

**Sack sizes.** Standard export sacks are **60 kg**, with 69 kg common in Central America and Colombia; jute sacks generally hold 45 to 70 kg ([storage overview](https://library.sweetmarias.com/glossary/green-coffee-storage/), [TIS-GDV](https://tis-gdv.de/?p=4116)). In the scene the sacks are about 0.75 x 0.5 x 0.3 m, which fits a 60 kg unit nicely: **5 sacks = one 300 kg pallet**, and one sack feeds five 12 kg batches exactly.

**Price tiers (approximate, mid/late 2026).**

| Tier | Typical cup score | Green price per kg | Per lb | Notes and source |
|---|---|---|---|---|
| Commodity (C-market) | below 80, "commercial" | about 6 USD | about 2.70 to 3.50 | Arabica futures were around 2.70 to 3.50 USD/lb through 2026, trending down on expected Brazilian supply ([Trading Economics](https://tradingeconomics.com/commodity/coffee), ICO composite 273.7 US cents/lb in March 2026, [ICO](https://www.ico.org/documents/cy2025-26/cmr-0326-e.pdf)) |
| Everyday specialty | 82 to 85 | about 8 to 11 | about 3.6 to 5 | C price plus a negotiated **differential**; I found no free 2026 differential table (the Specialty Coffee Transaction Guide is the benchmark but only a 2021 edition surfaced). **Assumption.** |
| High-end specialty | 86 to 89 | about 13 to 25 | about 6 to 11 | Guatemala Cup of Excellence 2025 lots scoring about 87 to 88 sold for 15.70 to 19.70 USD/lb at auction ([Alliance for Coffee Excellence](https://allianceforcoffeeexcellence.org/guatemala-2025/)), which is the top of this band |
| Micro-lot / competition | 90+ | 40 to 440 | 20 to 200 | Costa Rica Cup of Excellence 2026 top lot 200.10 USD/lb, more than double 2025's top lot of about 91 ([Tico Times, July 2026](https://ticotimes.net/2026/07/11/costa-rica-coffee-200-pound-cup-of-excellence-2026)); these are trophies, not a business line |

**C-market and differentials.** The "C" is the ICE arabica futures contract. Specialty coffee is usually priced as **C price + a differential**, so the commodity swing moves everything, but the differential for quality is negotiated per lot ([Algrano explainer](https://algrano.com/learn/the-c-market-explained)). One report also says ICE is moving from cents per pound to dollars per metric ton, so check before quoting per-pound figures in future ([search summary of ICE announcements](https://www.ice.com/products/15/Coffee-C-Futures)).

**Importers vs direct trade.** Most small roasters buy **from importers** in single sacks or small pallets, which means small minimums, fast delivery and a spread of lots, at a premium. **Direct trade** (buying from a farm or cooperative) means better margin and a story, but bigger minimums (often a pallet or container share), prepayment, shipping lead time and currency or quality risk. For a game this is a natural unlock: importers early, direct relationships later.

**Seasonality.** Harvests are seasonal and the crop reaches buyers months later. Rough windows (they differ by source and region) ([Daily Coffee News](https://dailycoffeenews.com/2018/11/07/harvest-and-arrivals-a-roasters-guide-to-coffee-seasons/), [Royal Coffee](https://royalcoffee.com/harvest-arrival-a-roasters-guide-to-coffee-seasons/), [Coffee Hunter](https://coffeehunter.com/coffee-seasonality/)):

| Origin | Harvest | Typical arrival at a small roaster |
|---|---|---|
| Ethiopia | Oct to Jan | roughly Apr to Aug (arrivals often slip) |
| Kenya | main Oct to Mar (some sources Aug to Jan), fly crop Apr to Aug | mid-year |
| Colombia | main Sep to Jan, "mitaca" Mar to Jun | near year-round, two peaks |
| Guatemala | Nov/Sep to Apr | roughly May to Jul |
| Brazil | Apr/May to Sep | roughly Oct to Feb |

After harvest, coffee "rests" at origin for 30 to 60 days before shipping, so "new crop" is always a few months behind the harvest. For the game: a **calendar of origin availability** is both realistic and a great source of gentle pressure.

**Storage and ageing.** Green coffee is considered fresh and "in season" for about a year after harvest; after six months to a year in porous jute, oxidation and quality loss become noticeable, and moisture over 12% risks mould ([MT Pak](https://mtpak.coffee/2025/04/green-coffee-storage-best-practices/), [Nature Sci. Rep.](https://www.nature.com/articles/s41598-023-33609-x), [Royal Coffee](https://royalcoffee.com/?p=186050)). Cool, dry storage matters, and some exporters ship in a plastic or GrainPro liner inside the jute. This gives a clean mechanic: **green lots lose a little score per month** unless stored well.

### 1.2 Roasting costs

- **Weight loss.** A roast loses mostly moisture: about **12 to 20%** of weight, more for darker roasts ([Perfect Daily Grind](https://perfectdailygrind.com/2020/05/responding-to-coffee-bean-weight-loss-in-roasting/)). Using 15% for a medium roast, 12 kg green becomes about **10.2 kg** roasted.
- **Throughput.** The game's cycle is 924 simulated seconds (about 15 minutes: preheat, charge, 9 min roast, drop, cool). A real P12 does one batch every roughly 12 to 20 minutes depending on the profile, so **about 3 to 4 batches an hour, 36 to 48 kg of green**. I found no Probat-published figure; this is my estimate from the scene's own timings.
- **Cost mix.** One roaster survey (via a vendor blog, so treat it as indicative) puts a roastery's costs at **green coffee 54%, labour 19%, overhead 16%** ([Bellwether](https://bellwethercoffee.com/blog/coffee-roasting-profit-margins)).
- **Energy.** I found no reliable gas-per-batch figure. For a 12 kg gas roast an **assumption of about 3 USD per batch** is fine; energy is small next to green coffee and labour.
- **Packaging and labelling.** No public per-bag price found. **Assumption:** a 340 g stand-up bag with valve and label is about 0.90 USD, a shipping box a couple of dollars.
- **Equipment.** Roasters range from about 8,000 to 50,000+ USD, and ventless/electric units are cheaper to install than gas, which needs venting and construction ([Bellwether commercial roaster cost](https://bellwethercoffee.com/blog/commercial-coffee-roaster-cost), vendor, so marketing-flavoured). The Probat in this scene is a big-ticket, second-hand-plausible machine; in the game it is simply what the player starts with.

### 1.3 Channels, prices and margins

| Channel | Typical price (roasted) | Margin character | Pros / cons |
|---|---|---|---|
| Retail bags (shop, farmers' market) | about 14 to 20 USD per 340 g (about 41 to 59 USD/kg). **Assumption**, consistent with the SCA benchmark of roaster-retailers at about 65% gross margin | highest per kg | Needs a customer-facing presence and time; volume is small |
| Online / subscriptions | similar to retail, minus fees and shipping, plus predictable repeat revenue | good, recurring | Packing and shipping labour, deferred revenue, churn |
| Wholesale to cafés | median about **14.80 USD/lb** (about 32.6 USD/kg) in a Q3 2026 sample of 1,193 roaster-calculator entries, more than a third paying 18 USD/lb or more ([Bellwether, Q3 2026](https://bellwethercoffee.com/blog/wholesale-coffee-margins), self-selected sample) | about 44% gross per SCA benchmark | Big, steady volume; customers push on price, pay late, and green cost increases strain contracts ([FreshCup](https://freshcup.com/wholesale-relationships-are-strained-under-increasing-green-coffee-costs-13-roasters-told-us-how-theyre-adapting/)) |

**Margins.** The SCA benchmark as cited by a vendor: wholesale-only roasters about 44% gross; roaster-retailers about 65% gross and **8.8% net**; retail plus wholesale about **11.9% net** ([Bellwether](https://bellwethercoffee.com/blog/cafe-profit-margins-wholesale-vs-roasting)). A consultant in the trade press says that **below roughly 10% net, a roastery should worry** ([FreshCup, 2026](https://freshcup.com/how-to-roast-coffee-profitably-in-2026-with-luke-waite-of-pomelo-coffee-consulting/)). The lesson for design: gross margin looks huge (60%+), net margin is thin, and **overheads and wages are where the pressure lives**.

### 1.4 How roasteries grow

Typical path: roast on a small machine for a market stall, then a few café accounts, then a bigger drum or a **second roaster**, then staff for roasting and packing, then a café or taproom, certifications (organic, fair trade; Fair Trade USA raised minimum prices in November 2026, [Daily Coffee News](https://dailycoffeenews.com/2026/11/18/fair-trade-usa-raising-minimum-coffee-prices-to-new-fairtrade-levels/)), and competitions that bring reputation (Cup of Excellence buying, roasting championships). Growth is gated by **cash for green coffee**, **roaster hours**, and **sales effort**, in that order.

---

## 2. Economy design lessons from management, tycoon and crafting games

Mechanics and lessons only.

**Sources and sinks.** Every economy is currency entering ("faucets") and leaving ("sinks"). When faucets outrun sinks you get inflation and money stops mattering; the reverse is deflation and players feel stuck ([Game Developer](https://www.gamedeveloper.com/business/managing-virtual-economies-inflation-domination), [Unity guide](https://unity.com/resources/game-economy-design-guide)). In a roastery, sources are sales and contracts; sinks are green coffee, packaging, overhead, wages, loan interest and upgrades. The natural sinks are *recurring* ones, which is exactly what keeps late money meaningful.

**Passive income is a hidden faucet.** Idle or offline income can quietly dominate. Keep income tied to the player's *actions* (a roasted batch), and make automation reduce labour, not mint money.

**Over-production traps.** A known crafting-game failure: rewarding every item made led to overproduction and hyperinflation because shops printed money to buy worthless goods ([Game Developer postmortem](https://www.gamedeveloper.com/design/the-trials-and-tribulations-of-balancing-your-in-game-economy)). Fix: demand is **finite per day and falls with price**, and unsold roasted coffee goes stale, so extra output has no value.

**Soft vs hard sinks.** A sink that just moves money (buying from other players) does not fight inflation; hard sinks (consumed inputs, rent, decay) do ([Yu-kai Chou](https://yukaichou.com/gamification-analysis/economy-design-sources-sinks-confidence/)). Decay is the cleanest hard sink in a perishable-goods game.

**Events inflate too.** A limited-time cash injection with no matching sink causes a spike that outlasts the event. Random events should be **bi-directional** (a price spike and a bumper crop) and net to roughly zero over time.

**Upgrade trees.** Good ones trade one constraint for another: a bigger roaster removes the *roaster-hours* limit but exposes the *demand* limit. Avoid pure "+10% income" nodes; prefer ones that unlock a new decision (a new channel, a new origin tier) and put a new cost line on the ledger.

**Snowballing and dead ends.** I found no good public write-up on snowballing in tycoons specifically; the standard tools are:
- **Diminishing returns**: demand has price elasticity and a reputation ceiling per tier.
- **Rising fixed costs**: each stage adds rent, wages and loan payments, so cash flow, not cash, is the score.
- **Rubber-banding in the floor, not the ceiling**: a guaranteed small order and a cheap lot mean a broke player can always claw back, so there is **no unrecoverable state**.
- **Visible risk**: show cash runway ("14 days of overhead") so a player sees trouble coming.

**Demand and reputation.** Demand that depends on quality, price and a slow-moving reputation gives the player a *long game* (reputation) beside a *short game* (today's sales). Reputation should be slow to build and quick to dent, and should unlock tiers rather than scale income infinitely.

**Orders and contracts.** Contracts turn "sell what you made" into "make what was asked": a minimum quality, a bag count and a deadline for a guaranteed price. They give goals for a session, a reason to hold stock, and a penalty for overpromising. They also create the useful tension between **steady wholesale** and **high-margin retail**.

**Keeping a production economy interesting late.** Common levers: new *kinds* of decisions rather than larger numbers (portfolio of origins, seasonal planning), scarcity that rotates (harvest calendar, limited lots), service-level pressure (contracts with penalties), staff and delegation that move the player from doing to supervising, prestige goals (competitions, certifications), and optional challenge modes.

---

## 3. Proposed economy model for CoffeeVisual

### 3.1 Resources

| Resource | What it is | Notes |
|---|---|---|
| **Cash** | Money on hand | Can go negative only via a small overdraft with interest; never a hard game-over |
| **Green stock** | List of **lots**: origin, grade tier, base cup score, sacks (60 kg), arrival month, age in months, cost per kg | One lot is a pallet position; the room shows one sack mesh per sack, which already matches the scenery |
| **Roasted stock** | List of **batches**: lot it came from, final cup score, bags, roast date | Each batch ages in days |
| **Reputation** | 0 to 100, plus a tier (Unknown, Local, Respected, Known) | Slow to rise, quick to dent; gates unlocks |
| **Customers / orders** | A daily retail pool plus open wholesale **contracts** (bags per week, minimum cup score, fixed price) | Contracts can be broken for a reputation hit |
| **Time** | **Day counter** and month (for the harvest calendar) | See 5.3: the day advances when the player ends it, not on a real-time clock |

### 3.2 The core equations

Everything below is meant to be a few lines of code. Values are tuned for play, not for strict realism.

**1. Cup score of a batch** (links the roasting skill loop to the business):

```
cup_score = green_score  -  8 * (1 - roast_quality)  -  age_penalty
```

`roast_quality` is 0 to 1 from the roast cycle: how close the player got to the target profile (charge temperature, turning point, drop temperature and time-in-development window, all already exist as numbers in `cycle/phase.rs`). A perfect roast keeps the green score; a flubbed one drops a coffee about 8 points, enough to fall below the 80-point specialty line. `age_penalty` is 0 for the first six months after arrival and then 0.5 point per month, halved if the player owns the "airtight storage" upgrade.

**2. Cost per bag** (340 g bag, 12 kg batch, 15% roast loss, 30 bags per batch):

```
cost_per_bag = (12 kg * green_price_per_kg) / 30  +  packaging  +  energy_per_batch / 30  (+ labour once staff exist)
```

At 9 USD/kg green: 3.60 + 0.90 + 0.10 = **4.60 USD**. At 7 USD/kg: 3.80 USD. Labour is the *player's own time* until staff exist, which is what makes hiring a real trade.

**3. Price per bag:**

```
price = ref_price * (1 + 0.05 * (cup_score - 82)) * rep_mult * freshness
ref_price = 14 USD (retail); wholesale = 0.68 * ref_price
rep_mult  = 0.90 + 0.35 * rep / 100        (0.90 to 1.25)
freshness = 0.95 on roast days 0 to 1, 1.00 on days 2 to 14, then minus 3 points per day to a floor of 0.50
```

The player may also **set the shelf price** by choosing a markup (for example plus or minus 20%) before selling; that feeds demand below.

**4. Demand per day:**

```
demand = base_demand(channel) * (0.5 + rep / 100) * (reference_price / shelf_price) ^ 1.5
```

`base_demand` starts around 24 retail bags a day and grows with room unlocks (a stall, a shop window, an online shop). Price elasticity of 1.5 means a 10% mark-up loses about 13% of sales, so there is a real sweet spot but no single right answer. Sales = `min(demand, stock available)`, taking the **freshest suitable** bags first (or the oldest first if the player chooses "clear old stock").

**5. Reputation:**

```
daily_rep_change = 0.1 * (average_cup_score_sold - 82) * min(1, bags_sold / 20)
                   - 0.5 per stock-out day  - 2 per bag sold stale (freshness < 0.7)
                   - 5 per broken contract    + competition / certification bonus
```

Selling 84-point coffee gains about 0.2 a day at full volume; selling 80-point coffee slowly loses reputation. This is the intended gentle slope: quality compounds, laziness leaks.

**Overheads.** A flat **70 USD a day** at the start (rent, power, insurance), raised by each expansion. Wages and loan repayments are added as they are bought. These are the main late-game sink.

### 3.3 Starting state and tuning targets

| Item | Start |
|---|---|
| Cash | 1,000 USD |
| Green stock | 1 sack (60 kg) Colombia 84-point at 9 USD/kg; 1 sack Brazil 82-point at 7 USD/kg (both already paid for) |
| Reputation | 10 (Unknown) |
| Channels | Retail only (a few regulars and passing trade, about 24 bags/day) |
| Daily overhead | 70 USD |
| Unlocked origins | Brazil, Colombia (importer, single sacks) |

| Target | Value |
|---|---|
| First upgrade ("wholesale-ready": scale and label printer, 1,500 USD) | about **day 6 to 7**, about 25 to 30 minutes of play (a day is 3 to 5 minutes: 2 or 3 batches plus selling) |
| First rescue need | A careless first week (stale or low-scoring stock) should still leave the player above 300 USD thanks to the "local regular" order of 10 bags a week at a fixed price |
| Target net margin at midgame | 8 to 12% of revenue, deliberately close to the real-world benchmark |
| Time per real-time batch | About 77 s at the default 12x speed, so a 3-batch day is about 4 minutes with the roasting loop |

### 3.4 Worked example: the first four days

Assumes roast quality 0.8 on day 1 and 0.9 on day 2, shelf price at the reference, and demand of about 24 bags a day. Numbers are rounded.

| Day | What the player does | Costs | Sales | Cash at end of day | Rep |
|---|---|---|---|---|---|
| 0 | Start: 120 kg green, no bags, 1,000 USD | | | **1,000** | 10.0 |
| 1 | Roast 2 x 12 kg Colombia (cup 82.4, 60 bags). Sell 22 bags at about 14.00 | Packaging 54 + gas 6 + overhead 70 = 130 | 308 | **1,178** | 10.2 |
| 2 | Roast 1 x 12 kg Brazil (cup 81.2, 30 bags). Sell 24 Colombia bags at about 14.20 | 27 + 3 + 70 = 100 | 341 | **1,419** | 10.5 |
| 3 | No roast. Sell 14 Colombia (14.30) + 10 Brazil (13.50) | Overhead 70 | 335 | **1,684** | 10.8 |
| 4 | Reorder 1 sack Colombia (540). Roast 1 batch (30 bags). Sell 20 Brazil + 4 Colombia | 540 + 30 + 70 = 640 | 327 | **1,371** | 11.0 |

What the table shows: gross margin per bag is about 9 to 10 USD, net daily profit is about **150 USD** while stocked, restocking temporarily dips cash (working capital), and the 1,500 USD first upgrade arrives around day 6 to 7. A Brazil roast at quality 0.9 scores 81.2, one wobble away from losing the specialty label; that is the intended hook into the roasting loop.

### 3.5 Dead-end and runaway protection

- **Floor:** a "local regular" order and a cheap commodity lot (6 USD/kg, 78 points) are always available, so a broke player can keep roasting.
- **Ceiling:** each tier caps `base_demand` and requires reputation; competitions are the only way past the cap.
- **Perishability:** roasted stock goes stale; green ages; both prevent hoarding as a strategy.

---

## 4. Progression through the business

| | **Early: the garage roaster** | **Mid: the neighbourhood roastery** | **Late: the regional brand** |
|---|---|---|---|
| **Goal** | Pay the rent, learn the machine | Be the café's first choice | Run a business, not a roast |
| **Origins** | 2 to 3 from an importer: Brazil, Colombia, later Guatemala | Ethiopia, Kenya, Costa Rica; seasonal arrivals; decaf | Direct-trade relationships, micro-lots, a signature blend, Cup of Excellence bids |
| **Tiers of lot** | 80 to 85 points | 84 to 88 | 88 to 90+, auctions |
| **Channels** | Retail bags | Wholesale to cafés, online shop, subscriptions | Own café or tasting room, export, private label |
| **Machine and room** | The P12 alone, one pallet of sacks | Sample roaster (cupping and profile tests), more pallets, packing bench with a scale | Second roaster or larger drum, a lab and cupping table, storage room, new bay in the brick room |
| **People** | The player only | A part-time packer, then a roaster-apprentice | Roasting staff, sales manager, delegated packing; player supervises |
| **Pressure** | Cash flow, one bad roast loses the specialty label | Contracts with minimum quality and deadlines; harvest gaps; price swings; staff wages | Regional demand cycles, competitors, loan repayments, the C-market, certification audits |
| **Unlocks via** | Cash | Cash plus reputation tier | Reputation tier plus competition result |

**What gets bought, in order:** a scale and label printer, then shelving and a second pallet bay, then a sample roaster and cupping, then a part-time packer, then the online shop and subscriptions, then airtight storage, then a second roaster, then a café counter, and last the direct-trade and competition track.

**What keeps late game engaging.** (1) *Portfolio planning* against the harvest calendar: buy spot on arrival, or contract forward and bear the price swing. (2) *Service-level contracts* with penalties that can never all be met comfortably. (3) *Delegation puzzles*: staff roast the common profiles, the player keeps the hero lots. (4) *Prestige goals*: certifications, competitions, a signature blend. (5) *Seasonal and market events* that move prices both ways. (6) Optional challenge scenarios (a poor harvest year, a price crash). The player's late-game skill stays the **roast itself**: hero lots reward manual roasting beyond what staff can do.

---

## 5. Engineering notes

All of this is based on reading `CLAUDE.md`, `src/roaster/cycle/` and `src/scenery/`; no code was touched.

### 5.1 What exists that the economy can reuse

- **A complete roast cycle.** `RoastCycle` / `RoastPhase` already produce a temperature curve, first crack and drop temperature; a `roast_quality` score can be computed at the Drop phase from those numbers.
- **Everything is plain data.** The same split used for `parts.rs`, `room.rs` and `props.rs` (plain data, unit-tested, no ECS) suits an `economy` module: pure functions and structs, tests for every equation.
- **Sacks on pallets.** `scenery/props.rs` already lays out 4 pallets and about 22 sacks with prints for Ethiopia, Colombia, Brazil and Guatemala. Green stock can drive how many sacks appear on each pallet (and which print), so stock is visible in the room.
- **A UI framework.** `ui/` has the shared style, `UiSlots`, panels and the bottom control bar; new screens follow `ui/mod.rs`.
- **Message-driven control.** `RoasterCommand`, `CycleAction` and `SettingsRequest` show the pattern: everything goes through messages. Economy actions should do the same (`EconomyRequest`: Buy, SetPrice, Sell, EndDay).

### 5.2 New data and systems

| Piece | Description | Rough size |
|---|---|---|
| `economy/model.rs` (pure) | `Lot`, `Batch`, `Reputation`, `Contract`, price/demand/cost functions, day-end settlement | Small, about 400 lines with tests |
| `economy/market.rs` (pure) | Origin list, harvest calendar, lot generator (seeded with `hash01`-style determinism), random events | Small to medium |
| `Economy` resource + `EconomyPlugin` | Holds state, handles requests, sends results as messages | Small |
| Roast hook | At Drop, convert the cycle's result to `roast_quality` and create a `Batch` from the chosen lot; consume green stock | Small, but needs the *roasting skill loop* (the parallel task) to define "quality"; until then a placeholder score from temperature at drop |
| UI screens | Market (buy lots), Stock (green and roasted, with age), Orders (contracts), Ledger (end-of-day summary) | The biggest cost: about 4 panels |
| Scenery link | Sacks per pallet from stock; later, a packing bench with a scale as a clickable station | Medium, and touches `scenery/` (another task is in there now) |
| Save/load | Serialise `Economy` to a small JSON or RON file | Small; see below |

### 5.3 The time model

The roast has its own fast clock (924 simulated seconds at 12x, so 77 s real). The business should **not** run on a continuous real-time clock. Recommended: **a day is an action-based unit**. The player roasts and sells during the day, and presses "End day" (or the day ends after N batches, or on a timer that only runs while idle), which triggers settlement: overheads, ageing of stock, demand sales, events, reputation. This keeps the roast skill loop and the business loop decoupled: the economy reads the *result* of a roast and nothing else. Months advance every 30 days for the harvest calendar. Roasting at 48x is fine; the economy only cares that a batch finished.

### 5.4 Save and load

Settings are not currently saved. The economy needs a persistent file, because a game lasts hours. Add `serde` to the economy structs, write one JSON file in the platform's data directory (autosave at end of day, one manual slot), version it from day one, and keep **a seed for the random event generator inside the save** so reloading does not reroll events. Do not serialise Bevy entities; rebuild sacks and the room from the `Economy` resource at load.

### 5.5 Smallest vertical slice (does the economy have a game in it?)

Build only this:

1. Two lots on sale (Brazil, Colombia), 60 kg sacks, fixed price list.
2. Pick a lot, roast 12 kg with the *existing* cycle, get a batch with a placeholder quality (a function of drop temperature).
3. Retail channel only, one shelf price slider, equations 1 to 5 as above.
4. **End day** button: shows a ledger (sales, costs, cash, reputation).
5. One upgrade (the 1,500 USD wholesale-ready bench) that adds one contract. Stop there.
6. No save file in the slice, but keep the structs serialisable.

**Cost:** roughly 5 to 8 working days for one developer: 2 for the pure model with tests, 3 for the three screens, 1 for the roast hook and sack display, 1 for tuning. **Question it answers:** do players want to pick *which* lot to roast and *at what price* to sell, and do they feel the "one more batch" pull? If after 30 minutes they are only pressing End day, the economy is a spreadsheet and needs more player choices (events, contracts, a rival) before more content.

**Risks.** The biggest is that the economy is only as fun as the roast is: if `roast_quality` is not meaningful, nothing connects. The second is UI weight; start with text panels in the existing style. The third is scope in `scenery/`, which another task is changing; keep the first slice out of it by showing stock in a panel first, and wire the visible sacks in a second pass.

---

## Not covered and open questions

- No free, current **specialty differential table** found; 82 to 89 point green prices above are my estimates from the C price and auction results. Obtaining an importer price list would firm them up.
- Packaging cost per bag, gas per batch and Probat-specific throughput are assumptions.
- The margin benchmarks come from vendor blogs citing SCA data; I could not check the primary report.
- A few futures-price reports are undated; treat them as 2026 indicative figures.
- `roast_quality` should come from the roasting-skill model in [`docs/gameplay-research.md`](gameplay-research.md) (section 1, "How a roast is judged"); the equations here only need a 0 to 1 number from it.

---

## Sources (accessed 30 November 2026)

- [SCA Coffee Standards (green grading)](https://sca.coffee/s/Coffee-Standards-1.pdf); [ICO definitions of specialty coffee](https://ico.org/documents/cy2024-25/fgsc-3e-definitions-specialty-coffee.pdf)
- [ICO Coffee Market Report, March 2026](https://www.ico.org/documents/cy2025-26/cmr-0326-e.pdf); [Trading Economics, arabica](https://tradingeconomics.com/commodity/coffee); [ICE Coffee C futures](https://www.ice.com/products/15/Coffee-C-Futures); [Algrano, the C market explained](https://algrano.com/learn/the-c-market-explained)
- [Alliance for Coffee Excellence, Guatemala 2025](https://allianceforcoffeeexcellence.org/guatemala-2025/); [Tico Times, Costa Rica CoE 2026 (11 July 2026)](https://ticotimes.net/2026/07/11/costa-rica-coffee-200-pound-cup-of-excellence-2026)
- [Daily Coffee News, harvest and arrivals](https://dailycoffeenews.com/2018/11/07/harvest-and-arrivals-a-roasters-guide-to-coffee-seasons/); [Royal Coffee, harvest and arrival guide](https://royalcoffee.com/harvest-arrival-a-roasters-guide-to-coffee-seasons/); [Coffee Hunter, seasonality](https://coffeehunter.com/coffee-seasonality/)
- [Sweet Maria's, green coffee storage](https://library.sweetmarias.com/glossary/green-coffee-storage/); [MT Pak, green storage](https://mtpak.coffee/2025/04/green-coffee-storage-best-practices/); [Scientific Reports 2023, storage study](https://www.nature.com/articles/s41598-023-33609-x); [TIS-GDV, coffee transport](https://tis-gdv.de/?p=4116); [Perfect Daily Grind, roast weight loss](https://perfectdailygrind.com/2020/05/responding-to-coffee-bean-weight-loss-in-roasting/)
- [FreshCup, how to roast profitably in 2026](https://freshcup.com/how-to-roast-coffee-profitably-in-2026-with-luke-waite-of-pomelo-coffee-consulting/); [FreshCup, wholesale relationships under green costs](https://freshcup.com/wholesale-relationships-are-strained-under-increasing-green-coffee-costs-13-roasters-told-us-how-theyre-adapting/)
- Bellwether Coffee (roaster vendor, so marketing-flavoured): [roasting profit margins](https://bellwethercoffee.com/blog/coffee-roasting-profit-margins), [wholesale margins and Q3 2026 prices](https://bellwethercoffee.com/blog/wholesale-coffee-margins), [roaster vs café margins](https://bellwethercoffee.com/blog/cafe-profit-margins-wholesale-vs-roasting), [commercial roaster cost](https://bellwethercoffee.com/blog/commercial-coffee-roaster-cost)
- [Daily Coffee News, Fair Trade USA minimum prices (18 Nov 2026)](https://dailycoffeenews.com/2026/11/18/fair-trade-usa-raising-minimum-coffee-prices-to-new-fairtrade-levels/)
- Game economy design: [Game Developer, inflation](https://www.gamedeveloper.com/business/managing-virtual-economies-inflation-domination); [Game Developer, balancing an in-game economy](https://www.gamedeveloper.com/design/the-trials-and-tribulations-of-balancing-your-in-game-economy); [Unity, game economy design guide](https://unity.com/resources/game-economy-design-guide); [Yu-kai Chou, sources and sinks](https://yukaichou.com/gamification-analysis/economy-design-sources-sinks-confidence/)
