//! The Buy station in the real app (renderer off): the sacks, the keys and who gets
//! them, the single purchase, and the mouse on the sacks.

use super::*;
use crate::roaster::{
    BeanSettling, CycleAction, RoastCycle, RoastPhase, RoasterControls, smoke_app,
};
use crate::scenery::SceneryRequest;
use bevy::input::InputSystems;
use bevy::picking::backend::HitData;
use bevy::picking::pointer::PointerId;
use std::collections::HashSet;
use std::time::Duration;

#[derive(Resource, Default)]
struct Press(Vec<KeyCode>);

#[derive(Resource, Default)]
struct Click(bool);

/// The left button goes down for one frame.
fn click_mouse(mut next: ResMut<Click>, mut mouse: ResMut<ButtonInput<MouseButton>>) {
    mouse.release_all();
    mouse.clear();
    if std::mem::take(&mut next.0) {
        mouse.press(MouseButton::Left);
    }
}

#[derive(Resource, Default)]
struct Sent(Vec<GameCommand>);

/// Stands in for the keyboard: the key goes down for one frame.
fn press_keys(mut next: ResMut<Press>, mut keys: ResMut<ButtonInput<KeyCode>>) {
    keys.release_all();
    keys.clear();
    for k in next.0.drain(..) {
        keys.press(k);
    }
}

fn collect(mut r: MessageReader<GameCommand>, mut sent: ResMut<Sent>) {
    sent.0.extend(r.read().copied());
}

fn run(app: &mut App, frames: usize) {
    for _ in 0..frames {
        app.update();
    }
}

fn start() -> App {
    let mut app = smoke_app(false);
    app.init_resource::<Press>()
        .init_resource::<Sent>()
        .init_resource::<Click>()
        .add_systems(PreUpdate, (press_keys, click_mouse).after(InputSystems))
        .add_systems(Last, collect);
    run(&mut app, 40);
    for _ in 0..2000 {
        if !app.world().resource::<BeanSettling>().0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
        app.update();
    }
    app
}

fn send<M: Message>(app: &mut App, m: M) {
    app.world_mut().write_message(m);
    run(app, 3);
}

/// Long enough for any fly-over or cue (frames are 0.1 s).
const SETTLE: usize = 30;

fn key(app: &mut App, k: KeyCode) {
    app.world_mut().resource_mut::<Press>().0.push(k);
    run(app, 3);
}

fn purchases(app: &App) -> Vec<GameCommand> {
    app.world()
        .resource::<Sent>()
        .0
        .iter()
        .copied()
        .filter(|c| matches!(c, GameCommand::ChooseLot(_)))
        .collect()
}

fn air(app: &App) -> f32 {
    app.world().resource::<RoasterControls>().air
}

fn phase(app: &App) -> RoastPhase {
    app.world().resource::<RoastCycle>().phase
}

fn screen(app: &App) -> &BuyScreen {
    app.world().resource::<BuyScreen>()
}

fn count<C: Component>(app: &mut App) -> usize {
    app.world_mut().query::<&C>().iter(app.world()).count()
}

type Look = (
    Entity,
    &'static str,
    AssetId<Mesh>,
    AssetId<StandardMaterial>,
);

/// Every sack's print, mesh and material, in a stable order.
fn sacks(app: &mut App) -> Vec<Look> {
    let mut all: Vec<Look> = app
        .world_mut()
        .query::<(
            Entity,
            &SackPrint,
            &Mesh3d,
            &MeshMaterial3d<StandardMaterial>,
        )>()
        .iter(app.world())
        .map(|(e, p, m, mat)| (e, p.0, m.0.id(), mat.0.id()))
        .collect();
    all.sort_by_key(|s| s.0);
    all
}

fn draws(app: &mut App) -> usize {
    sacks(app)
        .iter()
        .map(|(_, _, mesh, mat)| (*mesh, *mat))
        .collect::<HashSet<_>>()
        .len()
}

#[test]
fn the_lots_sacks_light_up_and_batch_as_before() {
    let mut app = start();
    let plain = sacks(&mut app);
    for (i, lot) in SHELF.iter().enumerate() {
        let n = plain.iter().filter(|s| lot_of_sack(s.1) == Some(i)).count();
        assert!(n >= 3, "{} has only {n} sacks", lot.origin);
    }
    let before = draws(&mut app);
    send(&mut app, GameCommand::Play);
    run(&mut app, SETTLE);
    send(&mut app, BuyInput::HoverSack(Some(1)));
    let lit = sacks(&mut app);
    for (a, b) in plain.iter().zip(&lit) {
        assert_eq!(a.3 != b.3, lot_of_sack(a.1).is_some(), "{}", a.1);
    }
    assert_eq!(draws(&mut app), before, "no new mesh and material pairs");
    println!("sack mesh/material pairs: {before} plain and lit");
    // Away from Buy they are plain again.
    send(&mut app, StationRequest(CameraMode::Station(Station::Room)));
    run(&mut app, SETTLE);
    assert_eq!(sacks(&mut app), plain);
    // And after quitting from Buy.
    send(&mut app, StationRequest(AT_BUY));
    run(&mut app, SETTLE);
    assert_ne!(sacks(&mut app), plain);
    send(&mut app, GameCommand::Quit);
    assert_eq!(sacks(&mut app), plain);
    assert_eq!(count::<BuyRoot>(&mut app), 0);
}

#[test]
fn arrows_and_enter_belong_to_buy_only_while_buying() {
    use KeyCode::*;
    let mut app = start();
    // The demo, even at the Buy station: the keys do what they always did.
    send(&mut app, StationRequest(AT_BUY));
    run(&mut app, SETTLE);
    let a = air(&app);
    key(&mut app, ArrowRight);
    assert_eq!(air(&app), a + 5.0);
    assert_eq!(count::<BuyRoot>(&mut app), 0);
    key(&mut app, Enter);
    assert_eq!(phase(&app), RoastPhase::Preheat);

    send(&mut app, GameCommand::Play);
    run(&mut app, SETTLE);
    let a = air(&app);
    key(&mut app, ArrowRight);
    assert_eq!((screen(&app).picked(), air(&app)), (1, a));
    key(&mut app, ArrowLeft);
    assert_eq!((screen(&app).picked(), air(&app)), (0, a));
    key(&mut app, Enter);
    assert!(screen(&app).carrying().is_some());
    assert!(purchases(&app).is_empty(), "the cue first");
    run(&mut app, SETTLE);
    assert_eq!(purchases(&app), [GameCommand::ChooseLot(SHELF[0])]);
    assert_eq!(phase(&app), RoastPhase::Idle, "Enter did not start it");

    // At the roaster the keys are the machine's again.
    run(&mut app, SETTLE);
    let a = air(&app);
    key(&mut app, ArrowRight);
    assert_eq!(air(&app), a + 5.0);

    // Back to Buy with the batch loaded: swap it, still without starting. Enter on
    // the way there only lands the camera.
    app.world_mut().resource_mut::<Sent>().0.clear();
    send(&mut app, StationRequest(AT_BUY));
    key(&mut app, Enter);
    assert_eq!(screen(&app).carrying(), None);
    assert_eq!(phase(&app), RoastPhase::Idle);
    let a = air(&app);
    key(&mut app, ArrowRight);
    key(&mut app, NumpadEnter);
    assert_eq!(air(&app), a);
    // Any key skips the cue, and Enter doing so starts nothing.
    key(&mut app, Enter);
    assert_eq!(purchases(&app), [GameCommand::ChooseLot(SHELF[1])]);
    assert_eq!(phase(&app), RoastPhase::Idle);
    run(&mut app, SETTLE);
    assert_eq!(purchases(&app).len(), 1);
    key(&mut app, Enter);
    assert_eq!(phase(&app), RoastPhase::Preheat);
}

#[test]
fn a_click_skips_the_cue_and_an_open_panel_blocks_the_keys() {
    let mut app = start();
    send(&mut app, GameCommand::Play);
    run(&mut app, SETTLE);
    app.world_mut().resource_mut::<HelpOpen>().0 = true;
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::ArrowRight);
    assert_eq!((screen(&app).picked(), screen(&app).carrying()), (0, None));
    app.world_mut().resource_mut::<HelpOpen>().0 = false;
    send(&mut app, BuyInput::Buy(Some(1)));
    assert!(purchases(&app).is_empty());
    app.world_mut().resource_mut::<Click>().0 = true;
    run(&mut app, 3);
    assert_eq!(purchases(&app), [GameCommand::ChooseLot(SHELF[1])]);
}

#[test]
fn with_the_scenery_off_the_cards_do_everything() {
    let mut app = start();
    send(&mut app, SceneryRequest(false));
    send(&mut app, GameCommand::Play);
    run(&mut app, SETTLE);
    assert!(sacks(&mut app).is_empty());
    assert_eq!(count::<Card>(&mut app), 2);
    send(&mut app, BuyInput::Buy(Some(1)));
    run(&mut app, SETTLE);
    assert_eq!(purchases(&app), [GameCommand::ChooseLot(SHELF[1])]);
    // Switched back on while buying, the sacks come lit.
    send(&mut app, GameCommand::ChangeLot);
    run(&mut app, SETTLE);
    send(&mut app, SceneryRequest(true));
    assert_eq!(count::<Unlit>(&mut app), 6, "the picked lot's sacks");
}

#[test]
fn elsewhere_a_button_leads_to_buy() {
    let game = GameState::default();
    assert_eq!(view(&game, AT_BUY), View::Hidden);
    let mut app = start();
    send(&mut app, GameCommand::Play);
    run(&mut app, SETTLE);
    send(&mut app, StationRequest(CameraMode::Photo));
    run(&mut app, SETTLE);
    assert_eq!(count::<GoToBuy>(&mut app), 1);
    assert_eq!(count::<Card>(&mut app), 0);
}

#[test]
fn the_mouse_picks_sacks_but_not_through_panels_or_mid_flight() {
    let mut app = App::new();
    app.init_resource::<HoverMap>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<BuyScreen>()
        .init_resource::<Flying>()
        .init_resource::<Got>()
        .add_message::<BuyInput>()
        .add_systems(Update, (sack_pointer, got).chain());
    #[derive(Resource, Default)]
    struct Got(Vec<BuyInput>);
    fn got(mut r: MessageReader<BuyInput>, mut g: ResMut<Got>) {
        g.0 = r.read().copied().collect();
    }
    let mut game = GameState::default();
    game.apply(GameCommand::Play).unwrap();
    app.world_mut()
        .resource_mut::<BuyScreen>()
        .sync(&game, true);
    let sack = app.world_mut().spawn(SackPrint("BRAZIL")).id();
    let other = app.world_mut().spawn(SackPrint("ETHIOPIA")).id();
    let panel = app.world_mut().spawn(Node::default()).id();
    let mut frame = |hits: &[Entity], click: bool| {
        let mut map = app.world_mut().resource_mut::<HoverMap>();
        map.0.clear();
        let entry = map.0.entry(PointerId::Mouse).or_default();
        for &e in hits {
            entry.insert(e, HitData::new(e, 0.0, None, None));
        }
        let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        mouse.release_all();
        mouse.clear();
        if click {
            mouse.press(MouseButton::Left);
        }
        app.update();
        app.world().resource::<Got>().0.clone()
    };
    use BuyInput::*;
    assert_eq!(frame(&[sack], false), [HoverSack(Some(1))]);
    assert_eq!(frame(&[sack], true), [Select(1)]);
    assert_eq!(frame(&[sack, panel], true), [HoverSack(None)]);
    assert!(frame(&[other], true).is_empty(), "not on sale");
}

#[test]
fn a_press_that_lands_a_flight_does_not_pick() {
    let mut app = start();
    send(&mut app, GameCommand::Play);
    run(&mut app, SETTLE);
    send(&mut app, StationRequest(CameraMode::Station(Station::Room)));
    run(&mut app, SETTLE);
    let sack = app
        .world_mut()
        .query::<(Entity, &SackPrint)>()
        .iter(app.world())
        .find(|(_, p)| p.0 == "BRAZIL")
        .unwrap()
        .0;
    // Hover and press on a Brazil sack while the camera is on its way back.
    send(&mut app, StationRequest(AT_BUY));
    assert!(app.world().resource::<CameraRig>().flying());
    let mut map = app.world_mut().resource_mut::<HoverMap>();
    map.0
        .entry(PointerId::Mouse)
        .or_default()
        .insert(sack, HitData::new(sack, 0.0, None, None));
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    app.world_mut()
        .run_system_cached(sack_pointer)
        .expect("runs");
    run(&mut app, 2);
    assert_eq!(screen(&app).picked(), 0);
    // CycleAction stays untouched by any of it.
    send(&mut app, CycleAction::Next);
    assert_eq!(phase(&app), RoastPhase::Idle);
}
