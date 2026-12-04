//! `COFFEEVISUAL_GAME_TOUR=<dir>`: a headless walk of the whole loop through the same
//! messages the buttons and keys send, with a screenshot at every stage, then exit.
//! Pair with `COFFEEVISUAL_SIZE=1920x1080`. Each step waits until the game reaches the
//! state named, lets the camera land and the picture settle, and prints a `GAME_TOUR`
//! line.
//!
//! `COFFEEVISUAL_ROOM_SHOTS=<dir>` (with `COFFEEVISUAL_HEADLESS=1`) plays the Room station
//! instead: the day summary with no, one and many batches, every object hovered, End day
//! refused, asked and done.
//!
//! `COFFEEVISUAL_WAIT_SHOTS=<dir>` (with `COFFEEVISUAL_HEADLESS=1`) plays the waits: one
//! batch at 3x with quick waits off and one with them on, printing a `WAIT_TIME` line of
//! wall-clock seconds per phase, pictures of the second one's drop and cooling every half
//! second, then a batch with the Skip button and speed controls shot in every phase.

use super::bench::{BenchDesk, BenchStep, STACK_MAX};
use super::buy::BuyInput;
use super::cupping::CupAction;
use super::day::{CONFIRM_AFTER, CONFIRM_WITHIN, DayLog};
use super::lot::{BRAZIL, COLOMBIA, Lot};
use super::result::{CardGate, ResultAction};
use super::room::RoomInput;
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
    /// The Room station, as its mouse, buttons and keys drive it.
    Room(RoomInput),
    /// Wait until the result card takes input.
    CardUp,
    /// Wait for the same, then do what a button of the card does.
    Card(ResultAction),
    Machine(RoasterCommand),
    Speed(f32),
    Auto(bool),
    /// The setting "Quick waits".
    Quick(bool),
    /// Let this many seconds go by.
    Rest(f32),
    /// Hold the clock, or let it go.
    Pause(bool),
    /// This many pictures, half a second apart, while the game goes on.
    Film(&'static str, u32),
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
        Bench, Card, CardUp, Confirm, Cup, Cycle, Game, Machine, Moment, Rest, Room, Shot, Speed,
        Station, Until,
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
        Station(self::Station::Room),
        Shot("02_room_empty"),
        Room(RoomInput::Hover(Some(self::Station::Buy))),
        Shot("02_room_sacks_hovered"),
        Room(RoomInput::Go(self::Station::Buy)),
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
        Room(RoomInput::Go(self::Station::Cupping)),
        Cup(CupAction::Confirm),
        Shot("09_cup_picked"),
        Cup(CupAction::Reveal),
        Until(|g, _| g.stage() == Stage::Result),
        CardUp,
        Shot("09_result"),
        Station(self::Station::Room),
        Shot("09b_result_from_the_room"),
        Room(RoomInput::Back),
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
        Station(self::Station::Room),
        Shot("11b_room_two_cupped_one_scrapped"),
        Room(RoomInput::EndDay),
        Shot("11c_end_day_asked"),
        // The shot may take longer than the question stands: ask again.
        Rest(CONFIRM_WITHIN + 0.5),
        Room(RoomInput::EndDay),
        Rest(CONFIRM_AFTER + 0.1),
        Room(RoomInput::EndDay),
        Shot("11d_day_ended"),
        Room(RoomInput::Back),
        Game(Quit),
        Shot("12_back_to_demo"),
    ]
}

/// One batch round the loop with Auto roast, from a loaded machine (`Next` starts it) or
/// from mid-roast (`Drop`) to the result.
fn batch(steps: &mut Vec<Step>, begin: CycleAction) {
    steps.extend([
        Step::Cycle(begin),
        Step::Until(|g, _| g.stage() == Stage::Bench),
        Step::Game(GameCommand::Weighed),
        Step::Game(GameCommand::Bagged),
        Step::Cup(CupAction::Confirm),
        Step::Cup(CupAction::Reveal),
        Step::Until(|g, _| g.stage() == Stage::Result),
    ]);
}

/// The Room station on its own. Batches differ as a player's would: dropped early, the
/// gas held wide open, or left to Auto roast; two are thrown out.
fn room_script() -> Vec<Step> {
    use self::Station as At;
    use Step::{Cycle, Game, Machine, Room, Shot, Speed, Station, Until};
    let mut s = vec![
        Speed(48.0),
        Game(GameCommand::Play),
        Station(At::Room),
        Shot("room_empty"),
        Room(RoomInput::Hover(Some(At::Buy))),
        Shot("room_hover_buy"),
        Room(RoomInput::Hover(Some(At::Roast))),
        Shot("room_hover_roast_closed"),
        Room(RoomInput::Hover(None)),
        Room(RoomInput::Go(At::Buy)),
        Game(GameCommand::ChooseLot(COLOMBIA)),
        Station(At::Room),
        Room(RoomInput::Hover(Some(At::Roast))),
        Shot("room_hover_roast"),
        Room(RoomInput::Hover(None)),
        Cycle(CycleAction::Next),
        Until(|_, c| c.phase == RoastPhase::Roast),
        Step::Moment(|_, c| c.phase == RoastPhase::Roast && c.elapsed > 60.0),
        Shot("room_mid_roast_first"),
        Until(|g, _| g.stage() == Stage::Bench),
        Station(At::Room),
        Room(RoomInput::Hover(Some(At::Bench))),
        Shot("room_hover_bench"),
        Room(RoomInput::Hover(None)),
        Game(GameCommand::Weighed),
        Game(GameCommand::Bagged),
        Station(At::Room),
        Room(RoomInput::Hover(Some(At::Cupping))),
        Shot("room_hover_cupping"),
        Room(RoomInput::Hover(None)),
        Room(RoomInput::Go(At::Cupping)),
        Step::Cup(CupAction::Confirm),
        Step::Cup(CupAction::Reveal),
        Until(|g, _| g.stage() == Stage::Result),
        Station(At::Room),
        Shot("room_one_batch_result"),
        Game(GameCommand::ChangeLot),
        Station(At::Room),
        Shot("room_one_batch"),
    ];
    let load = |s: &mut Vec<Step>, lot: Lot| {
        s.push(Game(GameCommand::ChooseLot(lot)));
        s.push(Until(|_, c| c.phase == RoastPhase::Idle));
    };
    for n in 2..=14 {
        load(&mut s, if n % 2 == 0 { BRAZIL } else { COLOMBIA });
        match n {
            // Thrown out: aborted, and by the emergency stop. The lot is loaded again.
            4 | 9 => {
                s.extend([
                    Cycle(CycleAction::Next),
                    Until(|_, c| c.phase == RoastPhase::Roast),
                    if n == 4 {
                        Cycle(CycleAction::Abort)
                    } else {
                        Machine(RoasterCommand::EmergencyStop)
                    },
                    Until(|g, _| g.step() == RoastStep::Loaded),
                    Game(GameCommand::ChangeLot),
                ]);
                continue;
            }
            // Dropped well before it is done.
            3 | 8 | 12 => s.extend([
                Cycle(CycleAction::Next),
                Until(|_, c| c.phase == RoastPhase::Roast && c.heat.elapsed() > 440.0),
            ]),
            // The gas wide open and no air, from the charge on.
            6 | 11 => s.extend([
                Step::Auto(false),
                Machine(RoasterCommand::SetGas(100.0)),
                Machine(RoasterCommand::SetAir(0.0)),
            ]),
            _ => {}
        }
        batch(
            &mut s,
            match n {
                3 | 8 | 12 => CycleAction::Drop,
                _ => CycleAction::Next,
            },
        );
        s.push(Step::Auto(true));
        if n == 12 {
            s.extend([Station(At::Room), Shot("room_result_many")]);
        }
        s.push(Game(GameCommand::ChangeLot));
    }
    s.extend([Station(At::Room), Shot("room_many_batches")]);
    load(&mut s, COLOMBIA);
    s.extend([
        Cycle(CycleAction::Next),
        Until(|_, c| c.phase == RoastPhase::Roast),
        Station(At::Room),
        Room(RoomInput::EndDay),
        Step::Moment(|_, c| c.phase == RoastPhase::Roast && c.elapsed > 100.0),
        Shot("room_end_day_refused"),
        Until(|g, _| g.stage() == Stage::Bench),
        Station(At::Room),
        Room(RoomInput::EndDay),
        Shot("room_end_day_asked"),
        // The shot may take longer than the question stands: ask again.
        Step::Rest(CONFIRM_WITHIN + 0.5),
        Room(RoomInput::EndDay),
        Step::Rest(CONFIRM_AFTER + 0.1),
        Room(RoomInput::EndDay),
        Shot("room_day_ended"),
        Game(GameCommand::Quit),
        Station(At::Room),
        Shot("room_in_the_demo"),
    ]);
    s
}

/// The waits: timed as they were, timed as they are, then shot.
fn wait_script() -> Vec<Step> {
    use self::Station as At;
    use Step::{Cycle, Film, Game, Machine, Pause, Quick, Rest, Shot, Speed, Station, Until};
    let loaded = [
        Game(GameCommand::ChooseLot(COLOMBIA)),
        Until(|_, c| c.phase == RoastPhase::Idle),
    ];
    let mut s = vec![Game(GameCommand::Play), Station(At::Roast)];
    // Timed: dropped a few seconds into the roast, which is not a wait.
    for quick in [false, true] {
        s.push(Quick(quick));
        s.extend(loaded);
        s.extend([
            Cycle(CycleAction::Next),
            Until(|_, c| c.phase == RoastPhase::Roast && c.elapsed > 6.0),
            Cycle(CycleAction::Drop),
        ]);
        if quick {
            s.push(Film("film", 15));
        }
        s.extend([
            Until(|g, _| g.stage() == Stage::Bench),
            Rest(2.0),
            Game(GameCommand::Weighed),
            Game(GameCommand::Bagged),
            Rest(2.0),
            Step::Cup(CupAction::Confirm),
            Step::Cup(CupAction::Reveal),
            Until(|g, _| g.stage() == Stage::Result),
            Game(GameCommand::ChangeLot),
        ]);
    }
    s.extend(loaded);
    s.extend([
        Shot("wait_0_loaded"),
        Cycle(CycleAction::Next),
        Until(|_, c| c.phase == RoastPhase::Preheat && c.elapsed > 5.0),
        Shot("wait_1_preheat"),
        Until(|_, c| c.phase == RoastPhase::Charge && c.elapsed > 15.0),
        Shot("wait_2_charge"),
        Until(|_, c| c.phase == RoastPhase::Roast),
        Shot("wait_3_roast_just_begun"),
        Machine(RoasterCommand::SetGas(62.0)),
        Rest(1.5),
        Shot("wait_4_roast_3x"),
        Pause(true),
        Shot("wait_5_roast_paused"),
        Speed(12.0),
        Until(|_, c| c.heat.elapsed() > 120.0),
        Shot("wait_6_roast_12x"),
        Until(|_, c| c.heat.turning_point().is_some() && c.heat.bt() > 192.0),
        Shot("wait_7_slowed_for_first_crack"),
        Speed(12.0),
        Until(|_, c| c.heat.first_crack_time().is_some() && c.heat.elapsed() > 520.0),
        Cycle(CycleAction::Drop),
        Until(|_, c| c.phase == RoastPhase::Drop && c.elapsed > 20.0),
        Shot("wait_8_drop"),
        Until(|_, c| c.phase == RoastPhase::Cool && c.elapsed > 20.0),
        Shot("wait_9_cool"),
        Until(|g, _| g.stage() == Stage::Bench),
        Shot("wait_10_bench"),
        Game(GameCommand::Quit),
        Cycle(CycleAction::Next),
        Until(|_, c| c.phase == RoastPhase::Preheat && c.elapsed > 5.0),
        Shot("wait_11_demo_preheat"),
    ]);
    s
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
    rested: f32,
    filmed: u32,
    /// The phase last seen and when it began (the waits tour times them).
    phase: Option<(RoastPhase, std::time::Instant)>,
    timed: bool,
}

#[derive(SystemParam)]
struct Out<'w> {
    game: MessageWriter<'w, GameCommand>,
    buy: MessageWriter<'w, BuyInput>,
    cycle: MessageWriter<'w, CycleAction>,
    camera: MessageWriter<'w, StationRequest>,
    cup: MessageWriter<'w, CupAction>,
    result: MessageWriter<'w, ResultAction>,
    room: MessageWriter<'w, RoomInput>,
    machine: MessageWriter<'w, RoasterCommand>,
    settings: MessageWriter<'w, SettingsRequest>,
    exit: MessageWriter<'w, AppExit>,
}

const WAITS: &str = "COFFEEVISUAL_WAIT_SHOTS";

pub(super) fn add(app: &mut App) {
    let asked = |name| std::env::var(name).ok().filter(|d: &String| !d.is_empty());
    type Script = fn() -> Vec<Step>;
    let scripts: [(_, Script); 3] = [
        ("COFFEEVISUAL_GAME_TOUR", script),
        ("COFFEEVISUAL_ROOM_SHOTS", room_script),
        (WAITS, wait_script),
    ];
    let Some((name, dir, steps)) = scripts
        .into_iter()
        .find_map(|(name, steps)| Some((name, asked(name)?, steps())))
    else {
        return;
    };
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("the tour cannot create {dir}: {e}");
    }
    app.insert_resource(Tour {
        dir,
        steps,
        at: 0,
        wait: WARMUP,
        waited: 0,
        lingered: false,
        rested: 0.0,
        filmed: 0,
        phase: None,
        timed: name == WAITS,
    })
    .add_systems(Update, run);
}

#[allow(clippy::too_many_arguments)]
fn run(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut tour: ResMut<Tour>,
    mut out: Out,
    game: Res<GameState>,
    mut desk: ResMut<BenchDesk>,
    cycle: Res<RoastCycle>,
    rig: Res<CameraRig>,
    settling: Res<BeanSettling>,
    settings: Res<Settings>,
    card: Res<CardGate>,
    day: Res<DayLog>,
    target: Option<Res<HeadlessTarget>>,
) {
    if settling.0 {
        return;
    }
    if tour.timed && tour.phase.is_none_or(|(p, _)| p != cycle.phase) {
        if let Some((p, since)) = tour.phase {
            println!(
                "WAIT_TIME quick={} speed={} phase={} secs={:.2}",
                settings.quick_waits,
                settings.speed,
                p.name(),
                since.elapsed().as_secs_f32()
            );
        }
        tour.phase = Some((cycle.phase, std::time::Instant::now()));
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
        Step::Room(i) => drop(out.room.write(i)),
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
        Step::Rest(secs) => {
            // As the game counts it, so a slow frame is not taken for a pause.
            tour.rested += time.delta_secs().min(0.1);
            if tour.rested < secs {
                return;
            }
            tour.rested = 0.0;
        }
        Step::Film(name, count) => {
            tour.rested += time.delta_secs();
            if tour.filmed > 0 && tour.rested < 0.5 {
                return;
            }
            tour.rested = 0.0;
            let path = format!("{}/{name}_{:02}.png", tour.dir, tour.filmed);
            println!(
                "WAIT_FILM {:02} phase={} elapsed={:.0}",
                tour.filmed,
                cycle.phase.name(),
                cycle.elapsed
            );
            capture(&mut commands, target.as_deref(), path);
            tour.filmed += 1;
            if tour.filmed < count {
                return;
            }
            tour.filmed = 0;
        }
        Step::Quick(on) => drop(out.settings.write(SettingsRequest::QuickWaits(on))),
        Step::Pause(on) => drop(out.settings.write(SettingsRequest::Pause(on))),
        Step::Auto(on) => drop(out.settings.write(SettingsRequest::Auto(on))),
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
                "GAME_TOUR {name} playing={} stage={:?} step={:?} phase={} camera={:?} notice={:?} day={} logged={}",
                game.playing(),
                game.stage(),
                game.step(),
                cycle.phase.name(),
                rig.shown(),
                game.notice(),
                day.day(),
                day.entries().len(),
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
