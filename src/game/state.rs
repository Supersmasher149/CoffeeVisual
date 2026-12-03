//! The loop of one playthrough as plain data (slice task 7 of `docs/game-design.md`
//! 6.1): which stage the player is in, the lot they bought, the batch they are working
//! on, what each station may be visited, and what happens when a roast is aborted.
//! No ECS: `plugin.rs` feeds it [`GameCommand`]s and what the roast cycle is doing, and
//! carries out the [`Effect`]s it returns.
//!
//! ```text
//!            Play                 ChooseLot                  cycle reaches Done
//!  (demo) ──────────► ChooseLot ────────────► Roast ──────────────────────────► Bench
//!    ▲                    ▲                   Loaded → Heating → Cooling         │ Weighed
//!    │ Quit (any stage)   │ ChangeLot           ▲        │ abort / E-stop        │ Bagged
//!    └────────────────    │                     │ ◄──────┘ before the drop       ▼
//!                         └──── Result ◄───────────────────────── Cup ◄──────────┘
//!                                  │ RoastAgain ──► Roast (Loaded)      Cupped
//! ```

use super::brief::SLICE_BRIEF;
use super::day::DayEntry;
use super::lot::{COLOMBIA, Lot};
use super::quality::{CupResult, QualityReport, cupping, roast_quality};
use super::thermal::{CurveSample, REF_BATCH_KG};
use crate::roaster::{CameraMode, RoastCycle, RoastEnd, RoastPhase, Station};
use bevy::prelude::{Message, Resource};

/// The slice packs one bag size.
pub const BAG_GRAMS: f32 = 340.0;
/// Green weight of one batch.
pub const BATCH_KG: f32 = REF_BATCH_KG;

/// Where the player is in the loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Buy: pick a lot of green coffee.
    ChooseLot,
    /// The batch is at the machine (see [`RoastStep`]).
    Roast,
    /// Weigh and bag the cooled beans.
    Bench,
    /// Cup the bagged batch.
    Cup,
    /// The result card: roast again or change lot.
    Result,
}

/// The machine's side of [`Stage::Roast`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoastStep {
    /// The green beans wait; nothing runs. The lot can still be changed.
    Loaded,
    /// Preheat, charge or roast. `phase` is the last one seen, so an abort knows how
    /// far it got.
    Heating { phase: RoastPhase },
    /// Dropped: the roast is recorded and the beans are cooling. Irreversible.
    Cooling,
}

/// What the player (through a station) asks of the game.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub enum GameCommand {
    /// Leave the demo and start playing.
    Play,
    /// Back to the demo; the batch in progress is thrown away.
    Quit,
    /// Buy station: take one batch of this lot to the roaster.
    ChooseLot(Lot),
    /// Bench: the weigh-in is confirmed.
    Weighed,
    /// Bench: the bags are filled.
    Bagged,
    /// Cupping: the batch has been tasted.
    Cupped,
    /// Result card: another batch of the same lot.
    RoastAgain,
    /// Back to the Buy station.
    ChangeLot,
}

/// Why a command did nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    NotPlaying,
    AlreadyPlaying,
    /// The command does not belong to this point of the loop.
    WrongStage,
}

/// What the app has to do after a command or an observation.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Effect {
    /// Put the roast cycle back to Idle (the existing reset path).
    pub reset_cycle: bool,
    /// The lot to put in the roaster.
    pub lot: Option<Lot>,
    /// Move the camera here.
    pub go: Option<CameraMode>,
    /// A batch left the loop: its line for the day's log.
    pub log: Option<DayEntry>,
}

impl Effect {
    fn go(station: Station) -> Self {
        Self {
            go: Some(CameraMode::Station(station)),
            ..Self::default()
        }
    }
}

/// Something the player should be told about the last roast.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    PreheatCancelled,
    /// Aborted with the beans in the drum: the batch is lost.
    BatchScrapped,
    /// The same, by the emergency stop.
    EmergencyStopped,
    /// Aborted while cooling: the roast was already finished, so the batch is kept.
    CoolingCutShort,
    TooHot,
    TooLong,
}

impl Notice {
    pub fn message(self) -> &'static str {
        match self {
            Self::PreheatCancelled => "Preheat cancelled. Your beans are still waiting.",
            Self::BatchScrapped => "Roast aborted: that batch was thrown out. Same lot reloaded.",
            Self::EmergencyStopped => {
                "Emergency stop: that batch was thrown out. Same lot reloaded."
            }
            Self::CoolingCutShort => "Cooling cut short. The roast was done, so you keep it.",
            Self::TooHot => "Beans hit 235 °C and were dropped for you. Taste what that does.",
            Self::TooLong => "20 minutes: the roast was dropped for you.",
        }
    }
}

/// What the roast left behind, captured at the drop.
#[derive(Clone, Debug, PartialEq)]
pub struct RoastRecord {
    pub end: RoastEnd,
    /// BT, ET and RoR every roast second.
    pub curve: Vec<CurveSample>,
    /// When and how low the probe turned after the charge.
    pub turning_point: Option<(f32, f32)>,
    pub quality: QualityReport,
    /// Share of the green weight lost, 0..1.
    pub weight_loss: f32,
    pub roasted_kg: f32,
}

/// The filled bags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bags {
    pub count: u32,
    pub left_over_g: u32,
}

impl Bags {
    /// Full [`BAG_GRAMS`] bags from `kg` of roasted coffee, and the grams left.
    pub fn from_kg(kg: f32) -> Self {
        // Whole grams first, so the remainder never rounds up to a full bag.
        let grams = (if kg.is_finite() { kg.max(0.0) } else { 0.0 } * 1000.0).round() as u32;
        Self {
            count: grams / BAG_GRAMS as u32,
            left_over_g: grams % BAG_GRAMS as u32,
        }
    }
}

/// One batch on its way round the loop. Each station adds its part.
#[derive(Clone, Debug, PartialEq)]
pub struct Batch {
    /// 1 for the first batch of a playthrough. An aborted batch keeps its number.
    pub number: u32,
    pub lot: Lot,
    pub green_kg: f32,
    /// Set at the drop.
    pub roast: Option<RoastRecord>,
    /// Set by the weigh-in.
    pub weighed: bool,
    pub bags: Option<Bags>,
    pub cup: Option<CupResult>,
    /// The last batch of the same lot tasted before this one, set at the cupping.
    pub previous: Option<PastCup>,
}

/// An earlier cupped batch, remembered for this playthrough only.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PastCup {
    pub number: u32,
    pub score: f32,
}

impl Batch {
    fn new(number: u32, lot: Lot) -> Self {
        Self {
            number,
            lot,
            green_kg: BATCH_KG,
            roast: None,
            weighed: false,
            bags: None,
            cup: None,
            previous: None,
        }
    }
}

/// The one owner of what the stations hand to each other.
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct GameState {
    playing: bool,
    stage: Stage,
    step: RoastStep,
    batch: Option<Batch>,
    batches: u32,
    /// The latest tasted batch of each lot, by origin.
    tasted: Vec<(&'static str, PastCup)>,
    notice: Option<Notice>,
    /// The emergency stop was hit; the abort it causes is reported as such.
    estop: bool,
}

impl Default for GameState {
    /// The demo: not playing, nothing in hand.
    fn default() -> Self {
        Self {
            playing: false,
            stage: Stage::ChooseLot,
            step: RoastStep::Loaded,
            batch: None,
            batches: 0,
            tasted: Vec::new(),
            notice: None,
            estop: false,
        }
    }
}

impl GameState {
    pub fn playing(&self) -> bool {
        self.playing
    }

    pub fn stage(&self) -> Stage {
        self.stage
    }

    pub fn step(&self) -> RoastStep {
        self.step
    }

    pub fn batch(&self) -> Option<&Batch> {
        self.batch.as_ref()
    }

    /// The bought lot.
    pub fn lot(&self) -> Option<Lot> {
        self.batch.as_ref().map(|b| b.lot)
    }

    pub fn notice(&self) -> Option<Notice> {
        self.notice
    }

    /// Rewrites the batch in hand, for tests that need a record no roast would make.
    #[cfg(test)]
    pub fn tamper(&mut self, f: impl FnOnce(&mut Batch)) {
        if let Some(b) = &mut self.batch {
            f(b);
        }
    }

    fn loaded(&self) -> bool {
        self.stage == Stage::Roast && self.step == RoastStep::Loaded
    }

    /// Whether `cmd` would be accepted now.
    pub fn check(&self, cmd: GameCommand) -> Result<(), Refusal> {
        use GameCommand::*;
        if !self.playing {
            return if cmd == Play {
                Ok(())
            } else {
                Err(Refusal::NotPlaying)
            };
        }
        let weighed = self.batch.as_ref().is_some_and(|b| b.weighed);
        let ok = match cmd {
            Play => return Err(Refusal::AlreadyPlaying),
            Quit => true,
            ChooseLot(_) => self.stage == Stage::ChooseLot || self.loaded(),
            Weighed => self.stage == Stage::Bench && !weighed,
            Bagged => self.stage == Stage::Bench && weighed,
            Cupped => self.stage == Stage::Cup,
            RoastAgain => self.stage == Stage::Result,
            ChangeLot => self.stage == Stage::Result || self.loaded(),
        };
        if ok { Ok(()) } else { Err(Refusal::WrongStage) }
    }

    /// Carries out a command, or refuses it and changes nothing.
    pub fn apply(&mut self, cmd: GameCommand) -> Result<Effect, Refusal> {
        use GameCommand::*;
        self.check(cmd)?;
        self.notice = None;
        Ok(match cmd {
            Play => {
                *self = Self {
                    playing: true,
                    ..Self::default()
                };
                Effect {
                    reset_cycle: true,
                    ..Effect::go(Station::Buy)
                }
            }
            Quit => {
                let log = self.thrown_out();
                *self = Self::default();
                Effect {
                    reset_cycle: true,
                    lot: Some(COLOMBIA), // the demo's lot
                    go: Some(CameraMode::Photo),
                    log,
                }
            }
            ChooseLot(lot) => {
                // Swapping the lot of a batch that never ran keeps its number.
                if self.batch.is_none() {
                    self.batches += 1;
                }
                self.load(lot);
                Effect {
                    lot: Some(lot),
                    ..Effect::go(Station::Roast)
                }
            }
            Weighed => {
                if let Some(b) = &mut self.batch {
                    b.weighed = true;
                }
                Effect::default()
            }
            Bagged => {
                if let Some(b) = &mut self.batch {
                    b.bags = b.roast.as_ref().map(|r| Bags::from_kg(r.roasted_kg));
                }
                self.stage = Stage::Cup;
                Effect::go(Station::Cupping)
            }
            Cupped => {
                if let Some(b) = &mut self.batch {
                    b.cup = b.roast.as_ref().map(|r| cupping(&b.lot, &r.quality));
                    if let Some(cup) = &b.cup {
                        let now = PastCup {
                            number: b.number,
                            score: cup.score,
                        };
                        let origin = b.lot.origin;
                        match self.tasted.iter_mut().find(|(o, _)| *o == origin) {
                            Some((_, last)) => b.previous = Some(std::mem::replace(last, now)),
                            None => self.tasted.push((origin, now)),
                        }
                    }
                }
                self.stage = Stage::Result;
                Effect {
                    log: self.batch.as_ref().and_then(DayEntry::cupped),
                    ..Effect::default()
                }
            }
            RoastAgain => {
                let lot = self.lot().unwrap_or(COLOMBIA);
                self.batches += 1;
                self.load(lot);
                Effect {
                    reset_cycle: true,
                    lot: Some(lot),
                    ..Effect::go(Station::Roast)
                }
            }
            ChangeLot => {
                // A batch that never ran gives its number back.
                if self.loaded() {
                    self.batches -= 1;
                }
                self.batch = None;
                self.stage = Stage::ChooseLot;
                self.step = RoastStep::Loaded;
                Effect {
                    reset_cycle: true,
                    ..Effect::go(Station::Buy)
                }
            }
        })
    }

    /// The log line of the batch in hand if it were thrown away now: its beans have been
    /// in the drum and it has not been logged by the cupping.
    fn thrown_out(&self) -> Option<DayEntry> {
        let spent = match self.stage {
            Stage::Roast => match self.step {
                RoastStep::Loaded => false,
                RoastStep::Heating { phase } => phase != RoastPhase::Preheat,
                RoastStep::Cooling => true,
            },
            Stage::Bench | Stage::Cup => true,
            Stage::ChooseLot | Stage::Result => false,
        };
        self.batch
            .as_ref()
            .filter(|_| spent)
            .map(DayEntry::scrapped)
    }

    /// A fresh batch of `lot` at the machine: nothing of the one before survives.
    fn load(&mut self, lot: Lot) {
        self.batch = Some(Batch::new(self.batches, lot));
        self.stage = Stage::Roast;
        self.step = RoastStep::Loaded;
        self.estop = false;
    }

    /// The emergency stop was pressed. Returns true when the roast cycle must be
    /// aborted too: while heating, a stopped drum ruins the batch. After the drop the
    /// roast is done and the stop only halts the motors.
    pub fn emergency_stop(&mut self) -> bool {
        let heating = self.playing
            && self.stage == Stage::Roast
            && matches!(self.step, RoastStep::Heating { .. });
        self.estop |= heating;
        heating
    }

    /// Follows the roast cycle. Returns `None` when nothing changed.
    pub fn observe(&mut self, cycle: &RoastCycle) -> Option<Effect> {
        if !self.playing || self.stage != Stage::Roast {
            return None;
        }
        use RoastPhase::*;
        match (self.step, cycle.phase) {
            (RoastStep::Loaded, Preheat | Charge | Roast) => {
                self.step = RoastStep::Heating { phase: cycle.phase };
                self.notice = None;
                self.estop = false;
                Some(Effect::default())
            }
            (RoastStep::Heating { phase }, now @ (Preheat | Charge | Roast)) => {
                if phase == now {
                    return None;
                }
                self.step = RoastStep::Heating { phase: now };
                Some(Effect::default())
            }
            (RoastStep::Heating { .. }, Drop | Cool | Done) => {
                self.record(cycle)?;
                // A very fast cycle may already be past cooling.
                Some(if cycle.phase == Done {
                    self.cooled()
                } else {
                    Effect::default()
                })
            }
            (RoastStep::Heating { phase }, Idle) => {
                let estop = std::mem::take(&mut self.estop);
                self.notice = Some(if phase == Preheat {
                    // However it was stopped, the beans never left the hopper.
                    Notice::PreheatCancelled
                } else if estop {
                    Notice::EmergencyStopped
                } else {
                    Notice::BatchScrapped
                });
                let log = self.thrown_out();
                self.step = RoastStep::Loaded;
                Some(Effect {
                    log,
                    ..Effect::default()
                })
            }
            (RoastStep::Cooling, Done) => Some(self.cooled()),
            (RoastStep::Cooling, Idle) => {
                let effect = self.cooled();
                self.notice = Some(Notice::CoolingCutShort);
                Some(effect)
            }
            _ => None,
        }
    }

    /// The drop: captures the curve, the quality report and the weight loss.
    fn record(&mut self, cycle: &RoastCycle) -> Option<()> {
        let end = cycle.end?;
        let batch = self.batch.as_mut()?;
        let weight_loss = cycle.heat.weight_loss();
        batch.roast = Some(RoastRecord {
            end,
            curve: cycle.heat.curve().to_vec(),
            turning_point: cycle.heat.turning_point(),
            quality: roast_quality(&cycle.heat, &batch.lot, &SLICE_BRIEF),
            weight_loss,
            roasted_kg: batch.green_kg * (1.0 - weight_loss),
        });
        self.step = RoastStep::Cooling;
        self.notice = match end {
            RoastEnd::TooHot => Some(Notice::TooHot),
            RoastEnd::TooLong => Some(Notice::TooLong),
            RoastEnd::Recipe | RoastEnd::Player => None,
        };
        Some(())
    }

    /// The cooled batch goes to the bench.
    fn cooled(&mut self) -> Effect {
        self.stage = Stage::Bench;
        self.step = RoastStep::Loaded;
        Effect::go(Station::Bench)
    }

    /// Why `station` is closed, or `None` when it is open. Everything is open in the
    /// demo; Room (and Photo mode) are always open.
    pub fn closed(&self, station: Station) -> Option<&'static str> {
        if !self.playing || station == Station::Room {
            return None;
        }
        use Station::*;
        let heating = matches!(self.step, RoastStep::Heating { .. });
        let cooling = self.step == RoastStep::Cooling;
        match (self.stage, station) {
            (Stage::ChooseLot, Buy) => None,
            (Stage::ChooseLot, _) => Some("Choose a lot at Buy first."),
            (Stage::Roast, Buy) if heating => Some("A roast is running. Finish or abort it first."),
            (Stage::Roast, Buy) if cooling => Some("Finish this batch first."),
            // Roast stays open while the beans cool: that is where the player stands.
            (Stage::Roast, Buy | Roast) => None,
            (Stage::Roast, Bench) if cooling => Some("The Bench opens when the beans are cool."),
            (Stage::Roast, Bench) => Some("Roast and cool a batch first."),
            (Stage::Roast | Stage::Bench, Cupping) => Some("Bag a batch first."),
            (Stage::Bench, Bench) => None,
            (Stage::Bench, Roast) | (Stage::Cup, Roast) => {
                Some("The beans are dropped: this roast is over.")
            }
            (Stage::Bench, _) | (Stage::Cup, Buy) => Some("Finish this batch first."),
            (Stage::Cup, Bench) => Some("This batch is already bagged."),
            (Stage::Cup | Stage::Result, Cupping) => None,
            (Stage::Result, _) => Some("Pick Roast again or Change lot."),
            (_, Room) => None,
        }
    }

    /// Whether Enter / Start may start a roast from Idle.
    pub fn may_start(&self) -> bool {
        !self.playing || self.loaded()
    }

    /// Whether Enter / Next may reset a finished cycle. In the game the loop does that.
    pub fn may_reset(&self) -> bool {
        !self.playing
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::game::day::DayLog;
    use crate::game::lot::BRAZIL;
    use GameCommand::*;

    const ALL: [GameCommand; 8] = [
        Play,
        Quit,
        ChooseLot(COLOMBIA),
        Weighed,
        Bagged,
        Cupped,
        RoastAgain,
        ChangeLot,
    ];

    /// A cycle driven by hand, observed after every change like the plugin does.
    pub(crate) struct Rig {
        pub game: GameState,
        pub cycle: RoastCycle,
        /// Every line the effects asked to be logged.
        pub log: DayLog,
    }

    impl Rig {
        pub fn new() -> Self {
            Self {
                game: GameState::default(),
                cycle: RoastCycle::default(),
                log: DayLog::default(),
            }
        }

        pub fn send(&mut self, cmd: GameCommand) -> Effect {
            let e = self
                .game
                .apply(cmd)
                .unwrap_or_else(|r| panic!("{cmd:?} refused: {r:?}"));
            if let Some(lot) = e.lot {
                self.cycle.lot = lot;
            }
            if e.reset_cycle {
                self.cycle.abort();
            }
            self.note(Some(e));
            e
        }

        /// What the plugin does with the log line of an effect.
        fn note(&mut self, effect: Option<Effect>) {
            if let Some(entry) = effect.and_then(|e| e.log) {
                self.log.add(entry);
            }
        }

        pub fn watch(&mut self) -> Option<Effect> {
            let effect = self.game.observe(&self.cycle);
            self.note(effect);
            effect
        }

        pub fn next(&mut self) -> Option<Effect> {
            self.cycle.press_enter();
            self.watch()
        }

        pub fn run(&mut self, secs: f32) -> Option<Effect> {
            self.cycle.step(secs);
            self.watch()
        }

        /// From a loaded batch to the drop at the recipe time.
        pub fn roast(&mut self) {
            self.next(); // preheat
            self.next(); // charge
            self.next(); // roast
            self.run(540.0);
            assert_eq!(self.game.step(), RoastStep::Cooling);
        }

        pub fn cool(&mut self) -> Effect {
            self.run(400.0).expect("cooled")
        }
    }

    /// The game in each distinct point of the loop.
    pub(crate) fn points() -> Vec<(&'static str, GameState)> {
        rigs().into_iter().map(|(n, r)| (n, r.game)).collect()
    }

    /// A rig in each distinct point of the loop.
    pub(crate) fn rigs() -> Vec<(&'static str, Rig)> {
        let at = |n: usize| {
            let mut r = Rig::new();
            let steps: [fn(&mut Rig); 8] = [
                |r| {
                    let _ = r.send(Play);
                },
                |r| {
                    let _ = r.send(ChooseLot(COLOMBIA));
                },
                |r| {
                    let _ = r.next();
                },
                |r| {
                    r.next();
                    r.next();
                    r.run(540.0);
                },
                |r| {
                    let _ = r.cool();
                },
                |r| {
                    let _ = r.send(Weighed);
                },
                |r| {
                    let _ = r.send(Bagged);
                },
                |r| {
                    let _ = r.send(Cupped);
                },
            ];
            for s in &steps[..n] {
                s(&mut r);
            }
            r
        };
        [
            "demo", "choose", "loaded", "heating", "cooling", "bench", "weighed", "cup", "result",
        ]
        .into_iter()
        .enumerate()
        .map(|(n, name)| (name, at(n)))
        .collect()
    }

    /// Every command in every point of the loop: exactly these are accepted, and a
    /// refused one changes nothing.
    #[test]
    fn the_whole_transition_table() {
        let legal: [(&str, &[GameCommand]); 9] = [
            ("demo", &[Play]),
            ("choose", &[Quit, ChooseLot(COLOMBIA)]),
            ("loaded", &[Quit, ChooseLot(COLOMBIA), ChangeLot]),
            ("heating", &[Quit]),
            ("cooling", &[Quit]),
            ("bench", &[Quit, Weighed]),
            ("weighed", &[Quit, Bagged]),
            ("cup", &[Quit, Cupped]),
            ("result", &[Quit, RoastAgain, ChangeLot]),
        ];
        for ((name, rig), (want_name, accepted)) in rigs().into_iter().zip(legal) {
            assert_eq!(name, want_name);
            for cmd in ALL {
                let mut game = rig.game.clone();
                let got = game.apply(cmd);
                assert_eq!(got.is_ok(), accepted.contains(&cmd), "{name}: {cmd:?}");
                if got.is_err() {
                    assert_eq!(game, rig.game, "{name}: refused {cmd:?} changed state");
                }
            }
        }
    }

    #[test]
    fn refusals_say_why() {
        let mut g = GameState::default();
        assert_eq!(g.apply(Weighed), Err(Refusal::NotPlaying));
        g.apply(Play).unwrap();
        assert_eq!(g.apply(Play), Err(Refusal::AlreadyPlaying));
        assert_eq!(g.apply(Bagged), Err(Refusal::WrongStage));
    }

    #[test]
    fn gating_per_stage() {
        use Station::*;
        let open: [(&str, &[Station]); 9] = [
            ("demo", &[Buy, Roast, Bench, Cupping, Room]),
            ("choose", &[Buy, Room]),
            ("loaded", &[Buy, Roast, Room]),
            ("heating", &[Roast, Room]),
            ("cooling", &[Roast, Room]),
            ("bench", &[Bench, Room]),
            ("weighed", &[Bench, Room]),
            ("cup", &[Cupping, Room]),
            ("result", &[Cupping, Room]),
        ];
        for ((name, rig), (_, want)) in rigs().into_iter().zip(open) {
            for s in Station::ALL {
                let why = rig.game.closed(s);
                assert_eq!(why.is_none(), want.contains(&s), "{name}: {s:?} {why:?}");
                if let Some(why) = why {
                    assert!(why.ends_with('.') && why.len() < 60, "{why}");
                }
            }
        }
    }

    #[test]
    fn start_and_reset_gates() {
        for (name, rig) in rigs() {
            let demo = name == "demo";
            assert_eq!(rig.game.may_start(), demo || name == "loaded", "{name}");
            assert_eq!(rig.game.may_reset(), demo, "{name}");
        }
    }

    #[test]
    fn the_drop_captures_curve_quality_and_weight() {
        let mut r = Rig::new();
        r.send(Play);
        r.send(ChooseLot(COLOMBIA));
        r.roast();
        let rec = r.game.batch().unwrap().roast.clone().expect("recorded");
        assert_eq!(rec.end, RoastEnd::Recipe);
        assert_eq!(rec.curve, r.cycle.heat.curve());
        assert!(rec.curve.len() >= 540);
        assert_eq!(
            rec.quality,
            roast_quality(&r.cycle.heat, &COLOMBIA, &SLICE_BRIEF)
        );
        assert!(
            (0.10..0.20).contains(&rec.weight_loss),
            "{}",
            rec.weight_loss
        );
        assert!((rec.roasted_kg - 12.0 * (1.0 - rec.weight_loss)).abs() < 1e-4);
        let e = r.cool();
        assert_eq!(e.go, Some(CameraMode::Station(Station::Bench)));
        assert_eq!(r.game.stage(), Stage::Bench);
        r.send(Weighed);
        r.send(Bagged);
        let bags = r.game.batch().unwrap().bags.unwrap();
        assert_eq!(bags, Bags::from_kg(rec.roasted_kg));
        r.send(Cupped);
        let cup = r.game.batch().unwrap().cup.clone().unwrap();
        assert_eq!(cup, cupping(&COLOMBIA, &rec.quality));
    }

    #[test]
    fn bag_arithmetic() {
        let b = Bags::from_kg(10.19);
        assert_eq!((b.count, b.left_over_g), (29, 330));
        assert_eq!(Bags::from_kg(f32::NAN).count, 0);
        assert_eq!(Bags::from_kg(-1.0).count, 0);
    }

    #[test]
    fn abort_while_preheating_keeps_the_beans() {
        let mut r = Rig::new();
        r.send(Play);
        r.send(ChooseLot(BRAZIL));
        r.next();
        r.cycle.abort();
        r.watch();
        assert_eq!(r.game.notice(), Some(Notice::PreheatCancelled));
        assert_eq!(r.game.step(), RoastStep::Loaded);
        assert_eq!(r.game.lot(), Some(BRAZIL));
    }

    #[test]
    fn abort_with_beans_in_the_drum_scraps_the_batch() {
        for nexts in [2, 3] {
            let mut r = Rig::new();
            r.send(Play);
            r.send(ChooseLot(COLOMBIA));
            for _ in 0..nexts {
                r.next();
            }
            r.run(30.0);
            r.cycle.abort();
            r.watch();
            assert_eq!(r.game.notice(), Some(Notice::BatchScrapped));
            assert_eq!(r.game.step(), RoastStep::Loaded);
            let b = r.game.batch().unwrap();
            assert_eq!((b.number, b.roast.is_none()), (1, true));
            // The scrapped attempt can be roasted again.
            r.roast();
        }
    }

    #[test]
    fn emergency_stop_before_the_drop_scraps_the_batch() {
        let mut r = Rig::new();
        r.send(Play);
        r.send(ChooseLot(COLOMBIA));
        assert!(!r.game.emergency_stop(), "nothing is running");
        // While preheating the beans are still in the hopper: they are kept.
        r.next();
        assert!(r.game.emergency_stop());
        r.cycle.abort();
        r.watch();
        assert_eq!(r.game.notice(), Some(Notice::PreheatCancelled));
        r.next();
        r.next();
        r.next();
        assert!(r.game.emergency_stop());
        r.cycle.abort(); // what the plugin asks the cycle to do
        r.watch();
        assert_eq!(r.game.notice(), Some(Notice::EmergencyStopped));
        assert_eq!(r.game.step(), RoastStep::Loaded);
        // After the drop it only stops the motors.
        r.roast();
        assert!(!r.game.emergency_stop());
        r.cool();
        assert!(!r.game.emergency_stop());
        assert!(!GameState::default().emergency_stop(), "never in the demo");
    }

    #[test]
    fn abort_while_cooling_keeps_the_roast() {
        for nexts in [0, 1] {
            let mut r = Rig::new();
            r.send(Play);
            r.send(ChooseLot(COLOMBIA));
            r.roast();
            for _ in 0..nexts {
                r.next(); // Drop → Cool
            }
            r.cycle.abort();
            let e = r.watch().unwrap();
            assert_eq!(e.go, Some(CameraMode::Station(Station::Bench)));
            assert_eq!(r.game.stage(), Stage::Bench);
            assert_eq!(r.game.notice(), Some(Notice::CoolingCutShort));
            assert!(r.game.batch().unwrap().roast.is_some());
        }
    }

    /// After the roast, nothing the machine does can touch the batch.
    #[test]
    fn abort_at_bench_cup_and_result_changes_nothing() {
        for (name, mut r) in rigs() {
            if !["choose", "bench", "weighed", "cup", "result"].contains(&name) {
                continue;
            }
            let before = r.game.clone();
            r.cycle.abort();
            assert_eq!(r.watch(), None, "{name}");
            assert!(!r.game.emergency_stop(), "{name}");
            assert_eq!(r.game, before, "{name}");
        }
    }

    #[test]
    fn a_too_hot_roast_is_dropped_and_kept() {
        let mut r = Rig::new();
        r.send(Play);
        r.send(ChooseLot(COLOMBIA));
        r.cycle.auto = false;
        (r.cycle.gas, r.cycle.air) = (100.0, 0.0);
        r.next();
        r.next();
        r.next();
        r.run(1_000.0);
        let rec = r.game.batch().unwrap().roast.clone().expect("recorded");
        assert_eq!(rec.end, RoastEnd::TooHot);
        assert_eq!(r.game.notice(), Some(Notice::TooHot));
        assert!(rec.quality.total < 0.7, "{}", rec.quality.total);
    }

    #[test]
    fn two_batches_in_a_row_leak_nothing() {
        let mut r = Rig::new();
        r.send(Play);
        r.send(ChooseLot(COLOMBIA));
        r.roast();
        r.cool();
        r.send(Weighed);
        r.send(Bagged);
        r.send(Cupped);
        let first = r.game.batch().unwrap().clone();

        // Roast again: the same lot, nothing else carried over, and the finished
        // cycle still holding the old curve is not mistaken for a new roast.
        let e = r.game.apply(RoastAgain).unwrap();
        assert!(e.reset_cycle);
        assert_eq!(r.watch(), None, "the old Done cycle must not count");
        r.cycle.abort();
        let b = r.game.batch().unwrap();
        assert_eq!((b.number, b.lot), (2, COLOMBIA));
        assert!(b.roast.is_none() && !b.weighed && b.bags.is_none() && b.cup.is_none());
        assert_eq!(r.watch(), None);
        r.roast();
        r.cool();
        r.send(Weighed);
        r.send(Bagged);
        r.send(Cupped);
        r.send(ChangeLot);
        assert_eq!(r.game.batch(), None);
        r.send(ChooseLot(BRAZIL));
        let b = r.game.batch().unwrap();
        assert_eq!((b.number, b.lot), (3, BRAZIL));
        assert!(b.roast.is_none() && b.cup.is_none());
        r.roast();
        let rec = r.game.batch().unwrap().roast.clone().unwrap();
        assert_ne!(rec.curve, first.roast.unwrap().curve, "Brazil heats slower");
    }

    #[test]
    fn changing_the_lot_before_the_roast_keeps_the_batch_number() {
        let mut r = Rig::new();
        r.send(Play);
        r.send(ChooseLot(COLOMBIA));
        r.send(ChooseLot(BRAZIL));
        assert_eq!(r.game.batch().unwrap().number, 1);
        r.send(ChangeLot);
        r.send(ChooseLot(COLOMBIA));
        assert_eq!(r.game.batch().unwrap().number, 1);
    }

    #[test]
    fn quit_forgets_everything_and_play_starts_fresh() {
        for (name, mut r) in rigs().into_iter().skip(1) {
            let e = r.send(Quit);
            assert_eq!(r.game, GameState::default(), "{name}");
            assert_eq!(e.go, Some(CameraMode::Photo));
            assert_eq!(e.lot, Some(COLOMBIA));
            r.send(Play);
            assert_eq!(r.game.stage(), Stage::ChooseLot);
            assert_eq!(r.game.batch(), None);
        }
    }

    #[test]
    fn the_demo_cycle_is_ignored() {
        let mut r = Rig::new();
        for _ in 0..8 {
            assert_eq!(r.next(), None);
            assert_eq!(r.run(600.0), None);
        }
        assert_eq!(r.game, GameState::default());
    }
}
