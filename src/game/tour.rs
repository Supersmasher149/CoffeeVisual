//! `COFFEEVISUAL_GAME_TOUR=<dir>`: a headless walk of the whole loop through the same
//! messages the buttons and keys send, with a screenshot at every stage, then exit.
//! Pair with `COFFEEVISUAL_SIZE=1920x1080`. Each step waits until the game reaches the
//! state named, lets the camera land and the picture settle, and prints a `GAME_TOUR`
//! line.

use super::bench::{BenchDesk, BenchStep, STACK_MAX};
use super::buy::BuyInput;
use super::cupping::CupAction;
use super::result::{CardGate, ResultAction};
use super::state::{GameCommand, GameState, RoastStep, Stage};
use crate::roaster::{
    BeanSettling, CameraMode, CameraRig, CycleAction, HeadlessTarget, RoastCycle, RoastPhase,
    RoasterCommand, Settings, SettingsRequest, Station, StationRequest, capture,
};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

#[derive(Clone, Copy)]
enum Step {
    Game(GameCommand),
    /// The Buy station, as its mouse and keys drive it.
    Buy(BuyInput),
    Cycle(CycleAction),
    Station(Station),
    Cup(CupAction),
    /// Wait until the result card takes input.
    CardUp,
    /// Wait for the same, then do what a button of the card does.
    Card(ResultAction),
    Machine(RoasterCommand),
    Speed(f32),
    /// What Enter or a click on the scale does at the Bench.
    Confirm,
    /// Wait until the Bench waits for this step and its bags have all appeared.
    Bench(BenchStep),
    /// Wait until the game and cycle match.
    Until(fn(&GameState, &RoastCycle) -> bool),
    /// The same, then hold the clock so the next shot shows that very moment.
    Moment(fn(&GameState, &RoastCycle) -> bool),
    Shot(&'static str),
}

fn script() -> Vec<Step> {
    use self::Step::Buy;
    use self::Step::{
        Bench, Card, CardUp, Confirm, Cup, Cycle, Game, Machine, Moment, Shot, Speed, Station,
        Until,
    };
    use BuyInput::{HoverCard, HoverSack, Select, Step};
    use GameCommand::{Play, Quit};
    use ResultAction::{ChangeLot, RoastAgain};
    vec![
        Shot("00_demo"),
        Game(Play),
        Shot("01_choose_lot"),
        Station(self::Station::Bench),
        Shot("02_closed_station_hint"),
        Buy(HoverSack(Some(1))),
        Shot("02a_colombia_picked_brazil_hovered"),
        Buy(HoverSack(None)),
        Buy(Select(1)),
        Shot("02b_brazil_picked"),
        Buy(HoverCard(Some(0))),
        Shot("02c_brazil_picked_colombia_hovered"),
        Buy(HoverCard(None)),
        Buy(Select(0)),
        Buy(BuyInput::Buy(None)),
        Shot("02d_carrying"),
        Until(|g, _| g.stage() == Stage::Roast),
        Shot("03_roast_loaded"),
        Speed(12.0),
        Cycle(CycleAction::Next),
        Moment(|_, c| c.phase == RoastPhase::Roast && c.first_crack()),
        Shot("04_roasting"),
        Moment(|_, c| c.phase == RoastPhase::Cool && c.elapsed > 60.0),
        Shot("05_cooling"),
        Until(|g, _| g.stage() == Stage::Bench),
        Shot("06_bench"),
        Confirm,
        Bench(BenchStep::BagIt),
        Shot("07_weighed"),
        Confirm,
        Bench(BenchStep::Done),
        Shot("07b_bagged"),
        Confirm,
        Shot("08_cupping"),
        Station(self::Station::Room),
        Shot("08b_room_after_done"),
        Station(self::Station::Cupping),
        Cup(CupAction::Confirm),
        Shot("09_cup_picked"),
        Cup(CupAction::Reveal),
        Until(|g, _| g.stage() == Stage::Result),
        CardUp,
        Shot("09_result"),
        Station(self::Station::Room),
        Shot("09b_result_from_the_room"),
        Station(self::Station::Cupping),
        Card(RoastAgain),
        Shot("10_roast_again"),
        // The same lot all the way round again.
        Cycle(CycleAction::Next),
        Until(|g, _| g.stage() == Stage::Bench),
        Confirm,
        Bench(BenchStep::BagIt),
        Confirm,
        Bench(BenchStep::Done),
        Confirm,
        Cup(CupAction::Confirm),
        Cup(CupAction::Reveal),
        Until(|g, _| g.stage() == Stage::Result),
        CardUp,
        Shot("10a_second_result"),
        Card(ChangeLot),
        Shot("10b_back_at_buy"),
        Buy(Step(1)),
        Buy(BuyInput::Buy(None)),
        Until(|g, _| g.stage() == Stage::Roast),
        Cycle(CycleAction::Next),
        Until(|_, c| c.phase == RoastPhase::Roast && c.elapsed > 120.0),
        Machine(RoasterCommand::EmergencyStop),
        Until(|g, _| g.step() == RoastStep::Loaded),
        Shot("11_emergency_stop"),
        Game(Quit),
        Shot("12_back_to_demo"),
    ]
}

/// Frames to wait after the screen is calm before a step runs.
const SETTLE: u32 = 20;
/// Frames before the first step, and after a screenshot so it reaches the disk.
const WARMUP: u32 = 120;
const AFTER_SHOT: u32 = 30;
/// Frames before exiting, so the last picture is written.
const LINGER: u32 = 600;
/// Give up on a condition after this many frames.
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
    buy: MessageWriter<'w, BuyInput>,
    cycle: MessageWriter<'w, CycleAction>,
    camera: MessageWriter<'w, StationRequest>,
    cup: MessageWriter<'w, CupAction>,
    result: MessageWriter<'w, ResultAction>,
    machine: MessageWriter<'w, RoasterCommand>,
    settings: MessageWriter<'w, SettingsRequest>,
    exit: MessageWriter<'w, AppExit>,
}

pub(super) fn add(app: &mut App) {
    let Some(dir) = std::env::var("COFFEEVISUAL_GAME_TOUR")
        .ok()
        .filter(|d| !d.is_empty())
    else {
        return;
    };
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("COFFEEVISUAL_GAME_TOUR: cannot create {dir}: {e}");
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
    mut desk: ResMut<BenchDesk>,
    cycle: Res<RoastCycle>,
    rig: Res<CameraRig>,
    settling: Res<BeanSettling>,
    settings: Res<Settings>,
    card: Res<CardGate>,
    target: Option<Res<HeadlessTarget>>,
) {
    if settling.0 {
        return;
    }
    if tour.wait > 0 {
        // The countdown only runs while the camera is still.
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
    match step {
        Step::Game(c) => drop(out.game.write(c)),
        Step::Buy(i) => drop(out.buy.write(i)),
        Step::Cycle(a) => drop(out.cycle.write(a)),
        Step::Station(s) => drop(out.camera.write(StationRequest(CameraMode::Station(s)))),
        Step::Cup(a) => drop(out.cup.write(a)),
        Step::CardUp | Step::Card(_) => {
            if !card.armed() {
                tour.waited += 1;
                if tour.waited > PATIENCE {
                    eprintln!("GAME_TOUR gave up at step {}", tour.at);
                    out.exit.write(AppExit::error());
                }
                return;
            }
            if let Step::Card(a) = step {
                out.result.write(a);
            }
        }
        Step::Machine(c) => drop(out.machine.write(c)),
        Step::Speed(v) => drop(out.settings.write(SettingsRequest::Speed(v))),
        Step::Confirm => {
            if let Some(cmd) = desk.confirm(&game) {
                out.game.write(cmd);
            }
        }
        Step::Bench(wanted) => {
            let full = desk.bags(&game).map_or(0, |b| b.count.min(STACK_MAX));
            if desk.step(&game) != Some(wanted) || desk.stacked(&game) < full {
                tour.waited += 1;
                if tour.waited > PATIENCE {
                    eprintln!("GAME_TOUR gave up at step {}", tour.at);
                    out.exit.write(AppExit::error());
                }
                return;
            }
        }
        Step::Until(done) | Step::Moment(done) => {
            if !done(&game, &cycle) {
                tour.waited += 1;
                if tour.waited > PATIENCE {
                    eprintln!("GAME_TOUR gave up at step {}", tour.at);
                    out.exit.write(AppExit::error());
                }
                return;
            }
            if matches!(step, Step::Moment(_)) {
                out.settings.write(SettingsRequest::Pause(true));
                wait = 2;
            }
        }
        Step::Shot(name) => {
            println!(
                "GAME_TOUR {name} playing={} stage={:?} step={:?} phase={} camera={:?} notice={:?}",
                game.playing(),
                game.stage(),
                game.step(),
                cycle.phase.name(),
                rig.shown(),
                game.notice(),
            );
            capture(
                &mut commands,
                target.as_deref(),
                format!("{}/{name}.png", tour.dir),
            );
            if settings.paused {
                out.settings.write(SettingsRequest::Pause(false));
            }
            wait = AFTER_SHOT;
        }
    }
    tour.at += 1;
    tour.wait = wait;
    tour.waited = 0;
}
