//! Headless end-to-end walks of the loop in the real app (renderer off, as in the
//! smoke tests): the on-screen buttons and lot cards are pressed, the roast cycle runs
//! at 48x, and the gates, cameras and hand-over data are checked on the way.

use super::bench::{BenchDesk, BenchStep, STACK_MAX};
use super::buy::SHELF;
use super::cupping::BATCH_CUP;
use super::{
    BRAZIL, COLOMBIA, CardGate, CupAction, GameCommand, GameState, Lot, Notice, ResultAction,
    RoastStep, Stage, Tasting, result_card,
};
use crate::roaster::{
    Bean, BeanSettling, CameraMode, CameraRig, CurrentLot, CycleAction, DialKeys, RoastCycle,
    RoastPhase, RoasterCommand, RoasterControls, Settings, SettingsRequest, Station, StationAccess,
    StationRequest, smoke_app,
};
use crate::scenery::SceneryRequest;
use crate::scenery::bench_station::{BenchProps, ScalePad, StackBag};
use crate::ui::{
    BenchButton, BenchInput, BuyButton, CUP_KEYS, CupButton, GameButton, ResultButton,
};
use bevy::input::InputSystems;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::picking::PickingSystems;
use bevy::prelude::*;
use bevy::ui::UiSystems;
use std::time::Duration;

fn run(app: &mut App, frames: usize) {
    for _ in 0..frames {
        app.update();
    }
}

/// The button the next frame finds pressed.
#[derive(Resource, Default)]
struct ToPress(Option<Entity>);

/// Stands in for the mouse: headless there is no cursor, so this runs after the UI's
/// own focus system and presses the button.
fn click(mut next: ResMut<ToPress>, mut buttons: Query<&mut Interaction>) {
    if let Some(e) = next.0.take()
        && let Ok(mut i) = buttons.get_mut(e)
    {
        *i = Interaction::Pressed;
    }
}

/// The built app with a settled pile, at 48x.
fn start() -> App {
    let mut app = smoke_app(false);
    app.init_resource::<ToPress>()
        .init_resource::<Bought>()
        .add_systems(PreUpdate, click.after(UiSystems::Focus))
        .add_systems(Last, bought);
    run(&mut app, 40);
    for _ in 0..2000 {
        if !app.world().resource::<BeanSettling>().0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
        app.update();
    }
    assert!(!app.world().resource::<BeanSettling>().0);
    app.world_mut().write_message(SettingsRequest::Speed(48.0));
    run(&mut app, 2);
    app
}

fn send<M: Message>(app: &mut App, message: M) {
    app.world_mut().write_message(message);
    run(app, 3);
}

/// Presses the on-screen button that sends `cmd`.
fn press(app: &mut App, cmd: GameCommand) {
    let found: Vec<Entity> = app
        .world_mut()
        .query::<(Entity, &GameButton)>()
        .iter(app.world())
        .filter(|(_, b)| b.0 == cmd)
        .map(|(e, _)| e)
        .collect();
    assert_eq!(found.len(), 1, "one button for {cmd:?}");
    app.world_mut().resource_mut::<ToPress>().0 = Some(found[0]);
    run(app, 4);
}

/// Presses a button of the Bench panel.
fn press_bench(app: &mut App, button: BenchButton) {
    let found: Vec<Entity> = app
        .world_mut()
        .query::<(Entity, &BenchButton)>()
        .iter(app.world())
        .filter(|(_, b)| **b == button)
        .map(|(e, _)| e)
        .collect();
    assert_eq!(found.len(), 1, "one button for {button:?}");
    app.world_mut().resource_mut::<ToPress>().0 = Some(found[0]);
    run(app, 4);
}

/// Presses the cupping panel's button that sends `action`.
fn press_cup(app: &mut App, action: CupAction) {
    let found: Vec<Entity> = app
        .world_mut()
        .query::<(Entity, &CupButton)>()
        .iter(app.world())
        .filter(|(_, b)| b.0 == action)
        .map(|(e, _)| e)
        .collect();
    assert_eq!(found.len(), 1, "one button for {action:?}");
    app.world_mut().resource_mut::<ToPress>().0 = Some(found[0]);
    run(app, 4);
}

/// Waits for the result card to take input and presses its button.
fn press_result(app: &mut App, action: ResultAction) {
    until(app, "the card to arm", |a| {
        a.world().resource::<CardGate>().armed()
    });
    run(app, 2);
    let found: Vec<Entity> = app
        .world_mut()
        .query::<(Entity, &ResultButton)>()
        .iter(app.world())
        .filter(|(_, b)| b.0 == action)
        .map(|(e, _)| e)
        .collect();
    assert_eq!(found.len(), 1, "one button for {action:?}");
    app.world_mut().resource_mut::<ToPress>().0 = Some(found[0]);
    run(app, 4);
}

/// Buttons of the result card, full or small, in the world now.
fn card_buttons(app: &mut App) -> usize {
    app.world_mut()
        .query::<&ResultButton>()
        .iter(app.world())
        .count()
}

fn bench_step(app: &App) -> Option<BenchStep> {
    let w = app.world();
    w.resource::<BenchDesk>().step(w.resource::<GameState>())
}

/// How many `C` entities are not hidden.
fn count_shown<C: Component>(app: &mut App) -> usize {
    app.world_mut()
        .query_filtered::<&Visibility, With<C>>()
        .iter(app.world())
        .filter(|v| **v != Visibility::Hidden)
        .count()
}

#[derive(Resource, Default)]
struct Bought(Vec<GameCommand>);

fn bought(mut r: MessageReader<GameCommand>, mut b: ResMut<Bought>) {
    b.0.extend(r.read().filter(|c| matches!(c, GameCommand::ChooseLot(_))));
}

/// Presses a lot card's Buy button and sits through the carry cue.
fn buy(app: &mut App, lot: Lot) {
    let at = SHELF.iter().position(|l| *l == lot).expect("on sale");
    let button = app
        .world_mut()
        .query::<(Entity, &BuyButton)>()
        .iter(app.world())
        .find(|(_, b)| b.0 == at)
        .expect("a Buy button")
        .0;
    app.world_mut().resource_mut::<Bought>().0.clear();
    app.world_mut().resource_mut::<ToPress>().0 = Some(button);
    run(app, 4);
    assert_eq!(game(app).stage(), Stage::ChooseLot, "carried first");
    until(app, "the purchase", |a| game(a).stage() == Stage::Roast);
    run(app, 20);
    assert_eq!(
        app.world().resource::<Bought>().0,
        [GameCommand::ChooseLot(lot)]
    );
}

fn game(app: &App) -> &GameState {
    app.world().resource::<GameState>()
}

fn phase(app: &App) -> RoastPhase {
    app.world().resource::<RoastCycle>().phase
}

fn camera(app: &App) -> CameraMode {
    app.world().resource::<CameraRig>().shown()
}

fn at(s: Station) -> CameraMode {
    CameraMode::Station(s)
}

fn open(app: &App) -> Vec<Station> {
    let access = app.world().resource::<StationAccess>();
    Station::ALL
        .into_iter()
        .filter(|s| access.allows(at(*s)))
        .collect()
}

fn until(app: &mut App, what: &str, done: impl Fn(&App) -> bool) {
    for _ in 0..2000 {
        if done(app) {
            return;
        }
        app.update();
    }
    panic!("never reached {what}");
}

/// From a loaded batch to the Bench, checking the gates on the way.
fn roast_to_bench(app: &mut App) {
    use Station::*;
    assert_eq!(open(app), [Buy, Roast, Room]);
    send(app, CycleAction::Next);
    until(app, "the roast", |a| phase(a) == RoastPhase::Roast);
    assert_eq!(open(app), [Roast, Room]);
    until(app, "the drop", |a| game(a).step() == RoastStep::Cooling);
    assert_eq!(open(app), [Roast, Room]);
    send(app, StationRequest(at(Bench)));
    assert_ne!(camera(app), at(Bench), "Bench is closed while cooling");
    until(app, "the bench", |a| game(a).stage() == Stage::Bench);
    run(app, 3);
    assert_eq!(phase(app), RoastPhase::Done);
    assert_eq!(open(app), [Bench, Room]);
    assert_eq!(camera(app), at(Bench));
    // Enter after Done does not reset the machine behind the game's back.
    send(app, CycleAction::Next);
    assert_eq!(phase(app), RoastPhase::Done);
}

/// Weigh, bag, cup.
fn bench_to_result(app: &mut App) {
    use Station::*;
    press(app, GameCommand::Weighed);
    until(app, "the weight", |a| {
        bench_step(a) == Some(BenchStep::BagIt)
    });
    run(app, 2);
    press_bench(app, BenchButton::BagIt);
    assert_eq!(bench_step(app), Some(BenchStep::Done));
    assert_eq!(game(app).stage(), Stage::Bench, "the bags are seen first");
    run(app, 12);
    assert_eq!(count_shown::<StackBag>(app), STACK_MAX as usize);
    press(app, GameCommand::Bagged);
    assert_eq!(open(app), [Cupping, Room]);
    assert_eq!(camera(app), at(Cupping));
    assert_eq!(game(app).stage(), Stage::Cup);
    // The score is not revealed before the batch's cup is picked.
    press_cup(app, CupAction::Reveal);
    assert_eq!(game(app).stage(), Stage::Cup);
    press_cup(app, CupAction::Pick(BATCH_CUP));
    press_cup(app, CupAction::Reveal);
    assert_eq!(game(app).stage(), Stage::Result);
    let b = game(app).batch().unwrap();
    assert!(b.roast.as_ref().unwrap().curve.len() > 300);
    assert!(b.bags.unwrap().count > 20);
    assert!(b.cup.as_ref().unwrap().score > 70.0);
}

#[test]
fn the_whole_loop_headless() {
    use Station::*;
    let mut app = start();
    // The demo: nothing gated, nothing moved.
    assert!(!game(&app).playing());
    assert_eq!(open(&app), Station::ALL);
    assert_eq!(camera(&app), CameraMode::Photo);

    press(&mut app, GameCommand::Play);
    assert_eq!(open(&app), [Buy, Room]);
    assert_eq!(camera(&app), at(Buy));
    // Nothing starts before a lot is chosen, and closed stations stay closed.
    send(&mut app, CycleAction::Next);
    assert_eq!(phase(&app), RoastPhase::Idle);
    send(&mut app, StationRequest(at(Bench)));
    assert_eq!(camera(&app), at(Buy));

    buy(&mut app, COLOMBIA);
    assert_eq!(camera(&app), at(Roast));
    roast_to_bench(&mut app);
    bench_to_result(&mut app);
    let first = game(&app).batch().unwrap().clone();

    press_result(&mut app, ResultAction::RoastAgain);
    assert_eq!(phase(&app), RoastPhase::Idle, "reset through the cycle");
    assert_eq!(camera(&app), at(Roast));
    let b = game(&app).batch().unwrap();
    assert_eq!((b.number, b.lot), (2, COLOMBIA));
    assert!(b.roast.is_none() && b.bags.is_none() && b.cup.is_none());
    run(&mut app, 40);
    assert_eq!(game(&app).step(), RoastStep::Loaded);
    roast_to_bench(&mut app);
    bench_to_result(&mut app);
    let card = result_card(game(&app)).expect("a card");
    assert_eq!(card.title, "Result: batch 2, Colombia");
    assert!(
        card.previous.unwrap().starts_with("Batch 1 of this lot: "),
        "the batch before stands beside it"
    );

    press_result(&mut app, ResultAction::ChangeLot);
    assert_eq!(camera(&app), at(Buy));
    assert_eq!(game(&app).batch(), None);
    run(&mut app, 20);
    buy(&mut app, BRAZIL);
    assert_eq!(app.world().resource::<CurrentLot>().0, BRAZIL);
    roast_to_bench(&mut app);
    assert_eq!(app.world().resource::<RoastCycle>().lot, BRAZIL);
    let b = game(&app).batch().unwrap();
    assert_eq!(b.number, 3);
    assert_ne!(
        b.roast.as_ref().unwrap().curve,
        first.roast.unwrap().curve,
        "a new curve"
    );

    // Back to the demo: everything open, Enter works as it always did.
    press(&mut app, GameCommand::Quit);
    assert_eq!(*game(&app), GameState::default());
    assert_eq!(open(&app), Station::ALL);
    assert_eq!(camera(&app), CameraMode::Photo);
    assert_eq!(app.world().resource::<CurrentLot>().0, COLOMBIA);
    send(&mut app, CycleAction::Next);
    until(&mut app, "Done", |a| phase(a) == RoastPhase::Done);
    send(&mut app, CycleAction::Next);
    assert_eq!(phase(&app), RoastPhase::Idle);
}

#[test]
fn aborts_and_emergency_stops_headless() {
    let mut app = start();
    // Play pulls a running demo roast back to Idle.
    send(&mut app, CycleAction::Next);
    assert_eq!(phase(&app), RoastPhase::Preheat);
    send(&mut app, GameCommand::Play);
    assert_eq!(phase(&app), RoastPhase::Idle);
    send(&mut app, GameCommand::ChooseLot(COLOMBIA));

    // Esc while preheating.
    send(&mut app, CycleAction::Next);
    send(&mut app, CycleAction::Abort);
    assert_eq!(game(&app).notice(), Some(Notice::PreheatCancelled));

    // Esc mid-roast: its own emergency stop is not reported as one.
    send(&mut app, CycleAction::Next);
    until(&mut app, "the roast", |a| phase(a) == RoastPhase::Roast);
    send(&mut app, CycleAction::Abort);
    assert_eq!(game(&app).notice(), Some(Notice::BatchScrapped));
    assert_eq!(game(&app).step(), RoastStep::Loaded);

    // The emergency stop mid-roast aborts the roast.
    send(&mut app, CycleAction::Next);
    until(&mut app, "the roast", |a| phase(a) == RoastPhase::Roast);
    send(&mut app, RoasterCommand::EmergencyStop);
    assert_eq!(phase(&app), RoastPhase::Idle);
    assert_eq!(game(&app).notice(), Some(Notice::EmergencyStopped));
    assert!(game(&app).batch().unwrap().roast.is_none());

    // While cooling it only stops the motors; Esc then keeps the batch.
    send(&mut app, CycleAction::Next);
    until(&mut app, "cooling", |a| phase(a) == RoastPhase::Cool);
    send(&mut app, RoasterCommand::EmergencyStop);
    assert_eq!(phase(&app), RoastPhase::Cool);
    assert_eq!(game(&app).step(), RoastStep::Cooling);
    send(&mut app, CycleAction::Abort);
    assert_eq!(game(&app).stage(), Stage::Bench);
    assert_eq!(game(&app).notice(), Some(Notice::CoolingCutShort));

    // At the bench Esc leaves the batch alone.
    let batch = game(&app).batch().cloned();
    send(&mut app, CycleAction::Abort);
    assert_eq!(game(&app).batch().cloned(), batch);
    assert_eq!(game(&app).stage(), Stage::Bench);
}

/// In Photo mode the flow does not pull the camera back when the beans are cool.
#[test]
fn photo_mode_is_left_alone() {
    let mut app = start();
    send(&mut app, GameCommand::Play);
    send(&mut app, GameCommand::ChooseLot(COLOMBIA));
    send(&mut app, StationRequest(CameraMode::Photo));
    send(&mut app, CycleAction::Next);
    until(&mut app, "the bench", |a| game(a).stage() == Stage::Bench);
    run(&mut app, 40);
    assert_eq!(camera(&app), CameraMode::Photo);
}

/// The scale under a stand-in for the mouse: `on` keeps the pointer on it.
#[derive(Resource, Default)]
struct OnScale(bool);

fn hover_scale(on: Res<OnScale>, mut input: ResMut<BenchInput>) {
    if on.0 {
        input.over_scale = true;
    }
}

#[derive(Resource, Default)]
struct ToKey(Option<KeyCode>);

#[derive(Resource, Default)]
struct ToMouse(Option<bool>);

fn inject(
    mut next_key: ResMut<ToKey>,
    mut next_mouse: ResMut<ToMouse>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
) {
    if let Some(code) = next_key.0.take() {
        keys.release(code);
        keys.clear();
        keys.press(code);
    }
    match next_mouse.0.take() {
        Some(true) => mouse.press(MouseButton::Left),
        Some(false) => mouse.release(MouseButton::Left),
        None => {}
    }
}

fn tap(app: &mut App, code: KeyCode) {
    app.world_mut().resource_mut::<ToKey>().0 = Some(code);
    run(app, 1);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .release(code);
    run(app, 3);
}

fn click_scale(app: &mut App) {
    app.world_mut().resource_mut::<ToMouse>().0 = Some(true);
    run(app, 1);
    app.world_mut().resource_mut::<ToMouse>().0 = Some(false);
    run(app, 4);
}

fn bench_app() -> App {
    let mut app = start();
    app.init_resource::<OnScale>()
        .init_resource::<ToKey>()
        .init_resource::<ToMouse>()
        .init_resource::<Dragging>()
        .add_systems(
            PreUpdate,
            (
                (inject, drag)
                    .after(InputSystems)
                    .before(PickingSystems::Hover),
                hover_scale.after(crate::ui::BenchTrack),
            ),
        );
    app
}

fn to_the_bench(app: &mut App) {
    send(app, GameCommand::Play);
    send(app, GameCommand::ChooseLot(COLOMBIA));
    send(app, CycleAction::Next);
    until(app, "the bench", |a| game(a).stage() == Stage::Bench);
}

fn landed(app: &mut App) {
    // A request made last frame starts its flight in this one.
    run(app, 2);
    until(app, "the camera", |a| {
        !a.world().resource::<CameraRig>().flying()
    });
    run(app, 2);
}

#[test]
fn enter_and_the_scale_confirm_only_at_the_bench() {
    let mut app = bench_app();
    // The demo has nothing of the Bench station in the room.
    run(&mut app, 5);
    assert_eq!(count_shown::<BenchProps>(&mut app), 0);
    to_the_bench(&mut app);
    run(&mut app, 2);
    assert!(app.world().resource::<CameraRig>().flying());
    // The Enter that lands the fly-over weighs nothing, nor does the click.
    tap(&mut app, KeyCode::Enter);
    assert!(!app.world().resource::<CameraRig>().flying());
    assert_eq!(bench_step(&app), Some(BenchStep::Weigh));
    send(&mut app, StationRequest(at(Station::Room)));
    app.world_mut().resource_mut::<OnScale>().0 = true;
    click_scale(&mut app);
    assert_eq!(
        bench_step(&app),
        Some(BenchStep::Weigh),
        "landed, not weighed"
    );
    // Not at another station.
    landed(&mut app);
    tap(&mut app, KeyCode::Enter);
    click_scale(&mut app);
    assert_eq!(bench_step(&app), Some(BenchStep::Weigh));
    send(&mut app, StationRequest(at(Station::Bench)));
    landed(&mut app);
    assert_eq!(count_shown::<ScalePad>(&mut app), 1);
    assert_eq!(count_shown::<StackBag>(&mut app), 0);
    // A drag across the scale is not a click.
    app.world_mut().resource_mut::<ToMouse>().0 = Some(true);
    run(&mut app, 1);
    app.world_mut().resource_mut::<Dragging>().0 = true;
    run(&mut app, 2);
    app.world_mut().resource_mut::<Dragging>().0 = false;
    app.world_mut().resource_mut::<ToMouse>().0 = Some(false);
    run(&mut app, 3);
    assert_eq!(bench_step(&app), Some(BenchStep::Weigh));
    // Click: weigh. Enter: skip the count. Enter: bag. Click: done.
    click_scale(&mut app);
    assert!(game(&app).batch().unwrap().weighed);
    tap(&mut app, KeyCode::Enter);
    assert_eq!(bench_step(&app), Some(BenchStep::BagIt));
    tap(&mut app, KeyCode::Enter);
    assert_eq!(bench_step(&app), Some(BenchStep::Done));
    run(&mut app, 12);
    assert_eq!(count_shown::<StackBag>(&mut app), STACK_MAX as usize);
    click_scale(&mut app);
    assert_eq!(game(&app).stage(), Stage::Cup);
    assert_eq!(phase(&app), RoastPhase::Done, "the machine is left alone");
    // The stack stays until the next batch.
    assert_eq!(count_shown::<StackBag>(&mut app), STACK_MAX as usize);
    landed(&mut app);
    press_cup(&mut app, CupAction::Pick(BATCH_CUP));
    press_cup(&mut app, CupAction::Reveal);
    press_result(&mut app, ResultAction::RoastAgain);
    run(&mut app, 3);
    assert_eq!(count_shown::<StackBag>(&mut app), 0);
    // Quit takes the props out of the room again.
    send(&mut app, GameCommand::Quit);
    assert_eq!(count_shown::<BenchProps>(&mut app), 0);
}

#[derive(Resource, Default)]
struct Dragging(bool);

fn drag(dragging: Res<Dragging>, mut motion: ResMut<AccumulatedMouseMotion>) {
    if dragging.0 {
        motion.delta = Vec2::new(40.0, 0.0);
    }
}

#[test]
fn the_bench_works_with_the_scenery_off() {
    let mut app = bench_app();
    send(&mut app, SceneryRequest(false));
    to_the_bench(&mut app);
    landed(&mut app);
    assert_eq!(count_shown::<BenchProps>(&mut app), 0);
    tap(&mut app, KeyCode::Enter);
    tap(&mut app, KeyCode::Enter);
    tap(&mut app, KeyCode::Enter);
    assert_eq!(bench_step(&app), Some(BenchStep::Done));
    // Switched on mid-way, the stack is there.
    send(&mut app, SceneryRequest(true));
    run(&mut app, 12);
    assert_eq!(count_shown::<StackBag>(&mut app), STACK_MAX as usize);
    // Quit between Bag it and Done leaves nothing behind.
    send(&mut app, GameCommand::Quit);
    send(&mut app, GameCommand::Play);
    run(&mut app, 5);
    assert_eq!(count_shown::<StackBag>(&mut app), 0);
}

/// The tray by keyboard: Left, Right and Enter work the cups only at the Cupping
/// station, where the arrows leave the gas and airflow alone.
#[test]
fn cupping_by_keyboard_headless() {
    use Station::*;
    let mut app = bench_app();
    send(&mut app, GameCommand::Play);
    send(&mut app, GameCommand::ChooseLot(COLOMBIA));
    roast_to_bench(&mut app);
    send(&mut app, GameCommand::Weighed);
    send(&mut app, GameCommand::Bagged);
    run(&mut app, 30);
    assert_eq!(camera(&app), at(Cupping));
    let dials = |app: &App| {
        let c = app.world().resource::<RoasterControls>();
        (c.gas, c.air)
    };
    let picked = |app: &App| app.world().resource::<Tasting>().picked();
    let before = dials(&app);
    let [(left, _), (right, _), (enter, _), _] = CUP_KEYS;
    tap(&mut app, right);
    assert_eq!(picked(&app), Some(BATCH_CUP));
    tap(&mut app, right);
    assert_eq!(picked(&app), Some(BATCH_CUP + 1));
    tap(&mut app, enter);
    assert_eq!(
        game(&app).stage(),
        Stage::Cup,
        "the target cannot be revealed"
    );
    tap(&mut app, left);
    tap(&mut app, KeyCode::ArrowUp);
    assert_eq!(dials(&app), before, "the arrows are the tray's here");
    assert!(!app.world().resource::<DialKeys>().0);

    // Away from the tray the keys do nothing to the cups.
    send(&mut app, StationRequest(at(Room)));
    run(&mut app, 30);
    tap(&mut app, enter);
    tap(&mut app, left);
    assert_eq!(picked(&app), Some(BATCH_CUP));
    assert_eq!(game(&app).stage(), Stage::Cup);
    assert_ne!(dials(&app).1, before.1, "the arrows are the dials' again");

    send(&mut app, StationRequest(at(Cupping)));
    run(&mut app, 30);
    tap(&mut app, enter);
    assert_eq!(game(&app).stage(), Stage::Result);
    assert!(game(&app).batch().unwrap().cup.is_some());
    // The next batch starts with no cup picked, and the dials work off the tray.
    press_result(&mut app, ResultAction::RoastAgain);
    run(&mut app, 30);
    assert_eq!(picked(&app), None);
    let at_roast = dials(&app).0;
    tap(&mut app, KeyCode::ArrowUp);
    assert!(dials(&app).0 > at_roast);
}

/// In the demo the arrows turn the dials at the Cupping station as everywhere.
#[test]
fn the_demo_keeps_its_arrows_headless() {
    let mut app = bench_app();
    send(&mut app, StationRequest(at(Station::Cupping)));
    run(&mut app, 30);
    let gas = app.world().resource::<RoasterControls>().gas;
    tap(&mut app, KeyCode::ArrowUp);
    assert!(app.world().resource::<RoasterControls>().gas > gas);
}

/// The state nothing of a finished batch may survive into.
fn assert_clean(app: &mut App) {
    assert_eq!(phase(app), RoastPhase::Idle);
    let controls = *app.world().resource::<RoasterControls>();
    assert_eq!(
        controls,
        RoasterControls::default(),
        "hopper, gates, gas, air"
    );
    let cycle = app.world().resource::<RoastCycle>();
    assert!(
        !cycle.heat.is_charged() && cycle.heat.curve().is_empty(),
        "curve"
    );
    assert_eq!(cycle.end, None);
    assert_eq!(*app.world().resource::<BenchDesk>(), BenchDesk::default());
    assert_eq!(*app.world().resource::<Tasting>(), Tasting::default());
    assert_eq!(*app.world().resource::<CardGate>(), CardGate::default());
    assert_eq!(count_shown::<StackBag>(app), 0);
    assert_eq!(card_buttons(app), 0, "no card left");
    assert_eq!(result_card(game(app)), None);
}

fn entities(app: &mut App) -> usize {
    app.world_mut().query::<Entity>().iter(app.world()).count()
}

fn images(app: &App) -> usize {
    app.world().resource::<Assets<Image>>().len()
}

fn pile(app: &mut App) -> Vec<Vec3> {
    app.world_mut()
        .query_filtered::<&Transform, With<Bean>>()
        .iter(app.world())
        .map(|t| t.translation)
        .collect()
}

#[test]
fn ten_batches_alternating_lots_leave_nothing_behind() {
    let mut app = start();
    send(&mut app, GameCommand::Play);
    run(&mut app, 40);
    let beans = pile(&mut app);
    // Entities and images at the card, and back at Buy, per batch.
    let (mut at_card, mut at_buy) = (Vec::new(), Vec::new());
    for n in 1..=10u32 {
        let lot = if n % 2 == 1 { COLOMBIA } else { BRAZIL };
        buy(&mut app, lot);
        run(&mut app, 10);
        let moved = pile(&mut app)
            .iter()
            .zip(&beans)
            .map(|(a, b)| a.distance(*b))
            .fold(0.0, f32::max);
        assert!(moved < 0.01, "batch {n}: the pile is back ({moved} m off)");
        roast_to_bench(&mut app);
        bench_to_result(&mut app);
        run(&mut app, 30);
        let batch = game(&app).batch().unwrap();
        assert_eq!((batch.number, batch.lot), (n, lot));
        // Each lot is compared with its own last batch.
        assert_eq!(
            batch.previous.map(|p| p.number),
            (n > 2).then(|| n - 2),
            "batch {n}"
        );
        at_card.push((entities(&mut app), images(&app)));
        press_result(&mut app, ResultAction::ChangeLot);
        run(&mut app, 40);
        assert_clean(&mut app);
        at_buy.push((entities(&mut app), images(&app)));
        println!(
            "BATCH {n} {}: at the card entities={} images={}; back at Buy entities={} images={}",
            lot.origin,
            at_card[n as usize - 1].0,
            at_card[n as usize - 1].1,
            at_buy[n as usize - 1].0,
            at_buy[n as usize - 1].1,
        );
    }
    assert!(at_buy.iter().all(|c| *c == at_buy[0]), "{at_buy:?}");
    // From the third batch on, the card has the same lines for the same lot.
    for n in 4..10 {
        assert_eq!(at_card[n], at_card[n - 2], "batch {}: {at_card:?}", n + 1);
    }
}

#[test]
fn roast_again_resets_a_steered_machine() {
    let mut app = start();
    send(&mut app, GameCommand::Play);
    send(&mut app, GameCommand::ChooseLot(COLOMBIA));
    send(&mut app, CycleAction::Next);
    until(&mut app, "the roast", |a| phase(a) == RoastPhase::Roast);
    send(&mut app, RoasterCommand::GasBy(15.0));
    send(&mut app, RoasterCommand::AirBy(20.0));
    send(&mut app, RoasterCommand::ToggleTrier);
    send(&mut app, CycleAction::Drop);
    until(&mut app, "the bench", |a| game(a).stage() == Stage::Bench);
    send(&mut app, GameCommand::Weighed);
    send(&mut app, GameCommand::Bagged);
    run(&mut app, 30);
    send(&mut app, CupAction::Pick(BATCH_CUP));
    send(&mut app, CupAction::Reveal);
    assert_ne!(
        app.world().resource::<RoasterControls>().air,
        RoasterControls::default().air
    );
    press_result(&mut app, ResultAction::RoastAgain);
    run(&mut app, 40);
    assert_eq!(
        *app.world().resource::<RoasterControls>(),
        RoasterControls::default()
    );
    assert!(app.world().resource::<RoastCycle>().heat.curve().is_empty());
    assert_eq!(game(&app).step(), RoastStep::Loaded);
    // The reset is not taken for the player steering: Auto, switched on again, stays on.
    send(&mut app, SettingsRequest::Auto(true));
    run(&mut app, 10);
    send(&mut app, GameCommand::Quit);
    run(&mut app, 10);
    assert!(app.world().resource::<Settings>().auto_roast);
}

/// Enter from the cups does not skip the card, however it is pressed; after a rest it
/// roasts again without starting the roast, and O changes lot.
#[test]
fn the_card_keys_headless() {
    use Station::*;
    let mut app = bench_app();
    send(&mut app, GameCommand::Play);
    send(&mut app, GameCommand::ChooseLot(COLOMBIA));
    // O and Enter belong to the card only: with a batch loaded, O does nothing.
    tap(&mut app, KeyCode::KeyO);
    assert_eq!(game(&app).stage(), Stage::Roast);
    let to_the_cups = |app: &mut App| {
        send(app, CycleAction::Next);
        until(app, "the bench", |a| game(a).stage() == Stage::Bench);
        tap(app, KeyCode::KeyO);
        send(app, GameCommand::Weighed);
        send(app, GameCommand::Bagged);
        run(app, 30);
        tap(app, KeyCode::KeyO);
        assert_eq!(game(app).stage(), Stage::Cup);
    };
    to_the_cups(&mut app);

    // Held: the Enter that reveals stays down.
    tap(&mut app, KeyCode::Enter);
    app.world_mut().resource_mut::<ToKey>().0 = Some(KeyCode::Enter);
    run(&mut app, 40);
    assert_eq!(game(&app).stage(), Stage::Result);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .release(KeyCode::Enter);
    run(&mut app, 5);
    assert_eq!(game(&app).stage(), Stage::Result);
    assert_eq!(phase(&app), RoastPhase::Done);

    // The key that lands a fly-over does nothing.
    send(&mut app, StationRequest(at(Room)));
    run(&mut app, 30);
    send(&mut app, StationRequest(at(Cupping)));
    assert!(app.world().resource::<CameraRig>().flying());
    tap(&mut app, KeyCode::Enter);
    assert!(!app.world().resource::<CameraRig>().flying());
    assert_eq!(game(&app).stage(), Stage::Result);

    // After a rest: the same lot again, and the roast not started by the same key.
    run(&mut app, 12);
    tap(&mut app, KeyCode::Enter);
    assert_eq!(game(&app).stage(), Stage::Roast);
    run(&mut app, 30);
    assert_eq!(game(&app).step(), RoastStep::Loaded);
    assert_eq!(phase(&app), RoastPhase::Idle);
    assert_eq!(game(&app).batch().unwrap().number, 2);

    // Repeated: Enter tapped on and on from the reveal, never resting.
    to_the_cups(&mut app);
    tap(&mut app, KeyCode::Enter);
    tap(&mut app, KeyCode::Enter);
    for n in 0..15 {
        tap(&mut app, KeyCode::Enter);
        assert_eq!(game(&app).stage(), Stage::Result, "tap {n}");
    }
    assert_eq!(phase(&app), RoastPhase::Done);

    // O, from a station other than the tray too.
    send(&mut app, StationRequest(at(Room)));
    run(&mut app, 30);
    tap(&mut app, KeyCode::KeyO);
    assert_eq!(game(&app).stage(), Stage::ChooseLot);
    assert_eq!(camera(&app), at(Buy));
    run(&mut app, 30);
    tap(&mut app, KeyCode::KeyO);
    assert_eq!(game(&app).stage(), Stage::ChooseLot);
}

#[path = "walk_room.rs"]
mod room;

#[path = "walk_waits.rs"]
mod waits;
