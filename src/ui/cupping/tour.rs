//! `COFFEEVISUAL_CUP_SHOTS=<dir>` (with `COFFEEVISUAL_HEADLESS=1`): the scripted
//! roasts of `game/scenarios.rs` (great, baked, underdeveloped, scorched, too hot, timed
//! out) through the real game and cycle at 48x, each shot at the tray as poured, with
//! the cup picked and on the result card, then exit.
//! Add `COFFEEVISUAL_SCENERY=0` for the panel on its own and
//! `COFFEEVISUAL_SIZE=1920x1080` for the larger size.

use crate::game::scenarios::scenarios;
use crate::game::{COLOMBIA, CardGate, CupAction, GameCommand, GameState, Stage};
use crate::roaster::{
    BeanSettling, CameraMode, CameraRig, CycleAction, HeadlessTarget, RoastCycle, RoastPhase,
    RoasterCommand, SettingsRequest, Station, StationRequest, capture,
};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

#[derive(Clone, Copy)]
enum Step {
    Game(GameCommand),
    Cycle(CycleAction),
    Station(Station),
    Cup(CupAction),
    /// Give the roaster this scenario's recipe, and say who steers.
    Recipe(usize),
    /// The gas and airflow of a scenario roasted by hand.
    Dials(usize),
    /// Drop the beans when the scenario says so (or let the recipe's drop happen).
    Drop(usize),
    Until(Stage),
    /// Wait until the result card takes input (its buttons are no longer grey).
    CardUp,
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
            Dials(i),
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
            CardUp,
            Shot(i, "result"),
        ]);
        if i == 0 || i == 5 {
            steps.extend([
                Station(self::Station::Room),
                Shot(i, "result_from_the_room"),
                Station(self::Station::Cupping),
            ]);
        }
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
    machine: MessageWriter<'w, RoasterCommand>,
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
    card: Res<CardGate>,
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
        Step::CardUp => card.armed(),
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
            let scenario = &scenarios()[i];
            cycle.recipe = scenario.recipe.clone();
            out.settings.write(SettingsRequest::Speed(48.0));
            out.settings
                .write(SettingsRequest::Auto(scenario.manual.is_none()));
        }
        Step::Dials(i) => {
            if let Some((gas, air)) = scenarios()[i].manual {
                out.machine.write(RoasterCommand::SetGas(gas));
                out.machine.write(RoasterCommand::SetAir(air));
            }
        }
        Step::Drop(_) => wait = 1,
        Step::Until(_) | Step::CardUp => {}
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
