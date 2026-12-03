//! `COFFEEVISUAL_CUP_SHOTS=<dir>` (with `COFFEEVISUAL_HEADLESS=1`): four batches roasted
//! through the real game and cycle at 48x (great, baked, underdeveloped, scorched),
//! each shot at the tray as poured, with the cup picked and revealed, then exit.
//! Add `COFFEEVISUAL_SCENERY=0` for the panel on its own and
//! `COFFEEVISUAL_SIZE=1920x1080` for the larger size.

use crate::game::thermal::Recipe;
use crate::game::{COLOMBIA, CupAction, GameCommand, GameState, Stage};
use crate::roaster::{
    BeanSettling, CameraMode, CameraRig, CycleAction, HeadlessTarget, RoastCycle, RoastPhase,
    SettingsRequest, Station, StationRequest, capture,
};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

/// When a scenario's beans are dropped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DropAt {
    /// Roast seconds.
    Time(f32),
    /// Seconds after first crack.
    AfterCrack(f32),
}

/// One way of roasting the batch.
#[derive(Clone, Debug)]
pub struct Scenario {
    pub name: &'static str,
    pub recipe: Recipe,
    pub drop: DropAt,
}

fn map_gas(f: impl Fn(f32, f32) -> f32) -> Recipe {
    let auto = Recipe::default_auto();
    Recipe {
        gas: auto.gas.iter().map(|&(t, g)| (t, f(t, g))).collect(),
        ..auto
    }
}

/// The four roasts the station has to read well for.
pub fn scenarios() -> Vec<Scenario> {
    vec![
        Scenario {
            name: "great",
            recipe: Recipe::default_auto(),
            drop: DropAt::Time(540.0),
        },
        // The gas is cut for a minute in the middle, then pushed to catch up.
        Scenario {
            name: "baked",
            recipe: map_gas(|t, g| match t {
                210.0 => 0.0,
                270.0.. => g + 15.0,
                _ => g,
            }),
            drop: DropAt::Time(520.0),
        },
        Scenario {
            name: "underdeveloped",
            recipe: Recipe::default_auto(),
            drop: DropAt::AfterCrack(5.0),
        },
        // A hot charge with the airflow shut and the gas held high, then cut. (The
        // charge stays under the 235 °C at which the beans are dropped for you.)
        Scenario {
            name: "scorched",
            recipe: Recipe {
                charge_temp: 232.0,
                air: vec![(0.0, 0.0)],
                gas: vec![(0.0, 80.0), (200.0, 80.0), (240.0, 30.0)],
                ..Recipe::default_auto()
            },
            drop: DropAt::Time(380.0),
        },
    ]
}

impl Scenario {
    /// Whether it is time to drop the beans of a running roast.
    fn ripe(&self, cycle: &RoastCycle) -> bool {
        let t = cycle.heat.elapsed();
        match self.drop {
            DropAt::Time(at) => t >= at,
            DropAt::AfterCrack(after) => cycle
                .heat
                .first_crack_time()
                .is_some_and(|c| t >= c + after),
        }
    }

    /// The game with this scenario's first batch bagged and poured, driven by hand.
    #[cfg(test)]
    pub fn poured(&self) -> GameState {
        let mut game = GameState::default();
        let mut cycle = RoastCycle::default();
        cycle.recipe = self.recipe.clone();
        game.apply(GameCommand::Play).unwrap();
        game.apply(GameCommand::ChooseLot(COLOMBIA)).unwrap();
        for _ in 0..3 {
            cycle.press_enter();
            game.observe(&cycle);
        }
        while cycle.phase == RoastPhase::Roast && !self.ripe(&cycle) {
            cycle.step(0.25);
        }
        if cycle.phase == RoastPhase::Roast {
            cycle.press_enter();
        }
        game.observe(&cycle);
        cycle.step(400.0);
        game.observe(&cycle);
        game.apply(GameCommand::Weighed).unwrap();
        game.apply(GameCommand::Bagged).unwrap();
        game
    }
}

#[derive(Clone, Copy)]
enum Step {
    Game(GameCommand),
    Cycle(CycleAction),
    Station(Station),
    Cup(CupAction),
    /// Give the roaster this scenario's recipe.
    Recipe(usize),
    /// Drop the beans when the scenario says so (or let the recipe's drop happen).
    Drop(usize),
    Until(Stage),
    Shot(usize, &'static str),
}

fn script() -> Vec<Step> {
    use Step::*;
    let mut steps = vec![Game(GameCommand::Play)];
    for i in 0..scenarios().len() {
        steps.push(Game(if i == 0 {
            GameCommand::ChooseLot(COLOMBIA)
        } else {
            GameCommand::RoastAgain
        }));
        steps.extend([
            Recipe(i),
            Cycle(CycleAction::Next),
            Drop(i),
            Until(Stage::Bench),
            Game(GameCommand::Weighed),
            Game(GameCommand::Bagged),
        ]);
        if i == 0 {
            steps.extend([
                Station(self::Station::Room),
                Shot(i, "away"),
                Station(self::Station::Cupping),
            ]);
        }
        steps.extend([
            Shot(i, "poured"),
            Cup(CupAction::Step(1)),
            Cup(CupAction::Step(1)),
            Shot(i, "target_picked"),
            Cup(CupAction::Step(-1)),
            Shot(i, "picked"),
            Cup(CupAction::Reveal),
            Until(Stage::Result),
            Shot(i, "result"),
        ]);
    }
    steps
}

const SETTLE: u32 = 20;
const WARMUP: u32 = 120;
const AFTER_SHOT: u32 = 30;
const LINGER: u32 = 600;
const PATIENCE: u32 = 200_000;

#[derive(Resource)]
struct Tour {
    dir: String,
    steps: Vec<Step>,
    at: usize,
    wait: u32,
    waited: u32,
    lingered: bool,
}

#[derive(SystemParam)]
struct Out<'w> {
    game: MessageWriter<'w, GameCommand>,
    cycle: MessageWriter<'w, CycleAction>,
    camera: MessageWriter<'w, StationRequest>,
    cup: MessageWriter<'w, CupAction>,
    settings: MessageWriter<'w, SettingsRequest>,
    exit: MessageWriter<'w, AppExit>,
}

pub(super) fn add(app: &mut App) {
    let Some(dir) = std::env::var("COFFEEVISUAL_CUP_SHOTS")
        .ok()
        .filter(|d| !d.is_empty())
    else {
        return;
    };
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("COFFEEVISUAL_CUP_SHOTS: cannot create {dir}: {e}");
    }
    app.insert_resource(Tour {
        dir,
        steps: script(),
        at: 0,
        wait: WARMUP,
        waited: 0,
        lingered: false,
    })
    .add_systems(Update, run);
}

#[allow(clippy::too_many_arguments)]
fn run(
    mut commands: Commands,
    mut tour: ResMut<Tour>,
    mut out: Out,
    game: Res<GameState>,
    mut cycle: ResMut<RoastCycle>,
    rig: Res<CameraRig>,
    settling: Res<BeanSettling>,
    target: Option<Res<HeadlessTarget>>,
) {
    if settling.0 {
        return;
    }
    if tour.wait > 0 {
        if !rig.flying() {
            tour.wait -= 1;
        }
        return;
    }
    let Some(&step) = tour.steps.get(tour.at) else {
        if std::mem::replace(&mut tour.lingered, true) {
            out.exit.write(AppExit::Success);
        }
        tour.wait = LINGER;
        return;
    };
    let mut wait = SETTLE;
    let done = match step {
        Step::Drop(i) => {
            let scenario = &scenarios()[i];
            if cycle.phase == RoastPhase::Roast && scenario.ripe(&cycle) {
                out.cycle.write(CycleAction::Next);
                true
            } else {
                // The recipe's own drop got there first.
                matches!(
                    cycle.phase,
                    RoastPhase::Drop | RoastPhase::Cool | RoastPhase::Done
                )
            }
        }
        Step::Until(stage) => game.stage() == stage,
        _ => true,
    };
    if !done {
        tour.waited += 1;
        if tour.waited > PATIENCE {
            eprintln!("CUP_SHOTS gave up at step {}", tour.at);
            out.exit.write(AppExit::error());
        }
        return;
    }
    match step {
        Step::Game(c) => drop(out.game.write(c)),
        Step::Cycle(a) => drop(out.cycle.write(a)),
        Step::Station(s) => drop(out.camera.write(StationRequest(CameraMode::Station(s)))),
        Step::Cup(a) => drop(out.cup.write(a)),
        Step::Recipe(i) => {
            cycle.recipe = scenarios()[i].recipe.clone();
            out.settings.write(SettingsRequest::Speed(48.0));
        }
        Step::Drop(_) => wait = 1,
        Step::Until(_) => {}
        Step::Shot(i, what) => {
            let name = scenarios()[i].name;
            let summary = game.batch().and_then(|b| {
                let q = &b.roast.as_ref()?.quality;
                let defects: Vec<_> = q.defects.iter().map(|d| d.kind.label()).collect();
                Some(format!(
                    "quality={:.2} colour={:.2} dtr={:.2} defects={defects:?} score={:?}",
                    q.total,
                    q.progress,
                    q.development_ratio,
                    b.cup.as_ref().map(|c| c.score)
                ))
            });
            println!(
                "CUP_SHOT {name}_{what} stage={:?} camera={:?} {}",
                game.stage(),
                rig.shown(),
                summary.unwrap_or_default()
            );
            capture(
                &mut commands,
                target.as_deref(),
                format!("{}/{name}_{what}.png", tour.dir),
            );
            wait = AFTER_SHOT;
        }
    }
    tour.at += 1;
    tour.wait = wait;
    tour.waited = 0;
}
