//! The Room station in the real app (renderer off): the loop walked through its panel,
//! signs and objects, the gates, End day and the pointer.

use super::*;
use crate::game::day::CONFIRM_AFTER;
use crate::game::room::{PLACES, home};
use crate::game::{DayLog, EndDay, Outcome, RoomInput};
use crate::roaster::{HeadlessTarget, framing};
use crate::scenery::places::{PlaceGlow, RoomPlace};
use crate::ui::{DayPanel, END_DAY_KEY, RoomButton, RoomHover, RoomPointer, RoomSign, RoomTrack};
use bevy::camera::{ImageRenderTarget, NormalizedRenderTarget};
use bevy::picking::pointer::{Location, PointerAction, PointerId, PointerInput};
use bevy::window::PrimaryWindow;

/// The pointer under a stand-in for the mouse: on this object.
#[derive(Resource, Default)]
struct OnPlace(Option<Station>);

fn hover_place(on: Res<OnPlace>, mut pointer: ResMut<RoomPointer>) {
    if on.0.is_some() {
        pointer.over = on.0;
    }
}

fn room_app() -> App {
    let mut app = bench_app();
    app.init_resource::<OnPlace>()
        .add_systems(PreUpdate, hover_place.after(RoomTrack));
    app
}

fn log(app: &App) -> &DayLog {
    app.world().resource::<DayLog>()
}

fn to_room(app: &mut App) {
    send(app, StationRequest(at(Station::Room)));
    landed(app);
    assert_eq!(camera(app), at(Station::Room));
}

fn click_place(app: &mut App, place: Station) {
    app.world_mut().resource_mut::<OnPlace>().0 = Some(place);
    run(app, 1);
    app.world_mut().resource_mut::<ToMouse>().0 = Some(true);
    run(app, 1);
    app.world_mut().resource_mut::<ToMouse>().0 = Some(false);
    run(app, 1);
    app.world_mut().resource_mut::<OnPlace>().0 = None;
    run(app, 3);
}

fn press_room(app: &mut App, input: RoomInput) {
    let found: Vec<Entity> = app
        .world_mut()
        .query::<(Entity, &RoomButton)>()
        .iter(app.world())
        .filter(|(_, b)| b.0 == input)
        .map(|(e, _)| e)
        .collect();
    assert_eq!(found.len(), 1, "one button for {input:?}");
    app.world_mut().resource_mut::<ToPress>().0 = Some(found[0]);
    run(app, 4);
}

fn press_sign(app: &mut App, place: Station) {
    let sign = app
        .world_mut()
        .query::<(Entity, &RoomSign)>()
        .iter(app.world())
        .find(|(_, s)| s.0 == place)
        .unwrap()
        .0;
    app.world_mut().resource_mut::<ToPress>().0 = Some(sign);
    run(app, 4);
}

/// Every text in the day summary, top to bottom; empty when it is not up.
fn panel_texts(app: &mut App) -> Vec<String> {
    let root = app
        .world_mut()
        .query_filtered::<Entity, With<DayPanel>>()
        .single(app.world())
        .unwrap();
    let mut stack = vec![root];
    let mut out = Vec::new();
    while let Some(e) = stack.pop() {
        if let Some(t) = app.world().get::<Text>(e) {
            out.push(t.0.clone());
        }
        if let Some(children) = app.world().get::<Children>(e) {
            stack.extend(children.iter().rev());
        }
    }
    out
}

fn places_up(app: &mut App) -> Vec<Station> {
    let mut up: Vec<Station> = app
        .world_mut()
        .query::<&RoomPlace>()
        .iter(app.world())
        .map(|p| p.0)
        .collect();
    up.sort_by_key(|s| s.index());
    up.dedup();
    up
}

/// What glows, by station (outlines and spotlights together).
fn glowing(app: &mut App) -> Vec<Station> {
    let mut lit: Vec<Station> = app
        .world_mut()
        .query::<(&PlaceGlow, &Visibility)>()
        .iter(app.world())
        .filter(|(_, v)| **v != Visibility::Hidden)
        .map(|(g, _)| g.0)
        .collect();
    lit.dedup();
    lit
}

/// To the Room and back by the panel's button, from wherever the camera is.
fn there_and_back(app: &mut App) {
    let from = camera(app);
    to_room(app);
    assert!(!panel_texts(app).is_empty(), "the summary is up");
    assert_eq!(places_up(app), PLACES);
    press_room(app, RoomInput::Back);
    assert_eq!(camera(app), from, "back where the player was");
    landed(app);
    assert!(panel_texts(app).is_empty() && places_up(app).is_empty());
}

/// Every place clicked by object and by sign: the open ones fly, the closed ones stay.
fn try_every_place(app: &mut App) {
    let open = open(app);
    for place in PLACES {
        for sign in [false, true] {
            to_room(app);
            if sign {
                press_sign(app, place);
            } else {
                click_place(app, place);
            }
            let want = if open.contains(&place) {
                place
            } else {
                Station::Room
            };
            assert_eq!(camera(app), at(want), "{place:?} (sign: {sign})");
            landed(app);
        }
    }
}

#[test]
fn the_whole_loop_through_the_room() {
    use Station::*;
    let mut app = room_app();
    // The demo's Room view has nothing of this, and its clicks fly nowhere.
    to_room(&mut app);
    assert!(panel_texts(&mut app).is_empty() && places_up(&mut app).is_empty());
    click_place(&mut app, Buy);
    press_sign(&mut app, Buy);
    send(&mut app, RoomInput::EndDay);
    assert_eq!(camera(&app), at(Room));

    // The cooling is long enough to look around in.
    send(&mut app, SettingsRequest::QuickWaits(false));
    press(&mut app, GameCommand::Play);
    landed(&mut app);
    there_and_back(&mut app);
    try_every_place(&mut app);
    to_room(&mut app);
    let empty = panel_texts(&mut app);
    assert_eq!(empty[0], "Day 1 summary");
    assert!(empty[1].starts_with("No batches yet."), "{empty:?}");
    click_place(&mut app, Buy);
    landed(&mut app);

    buy(&mut app, COLOMBIA);
    landed(&mut app);
    there_and_back(&mut app);
    try_every_place(&mut app);
    to_room(&mut app);
    press_sign(&mut app, Roast);
    landed(&mut app);

    // Mid-roast the Room is open, leads back, and the day cannot end.
    send(&mut app, SettingsRequest::Speed(1.0));
    send(&mut app, CycleAction::Next);
    send(&mut app, CycleAction::Next);
    send(&mut app, CycleAction::Next);
    assert_eq!(phase(&app), RoastPhase::Roast);
    there_and_back(&mut app);
    try_every_place(&mut app);
    // Dropped: the beans cool, and Roast is still where the player stands.
    send(&mut app, CycleAction::Drop);
    assert_eq!(game(&app).step(), RoastStep::Cooling);
    send(&mut app, StationRequest(at(Roast)));
    landed(&mut app);
    there_and_back(&mut app);
    try_every_place(&mut app);
    send(&mut app, SettingsRequest::Speed(48.0));
    until(&mut app, "the bench", |a| game(a).stage() == Stage::Bench);
    landed(&mut app);
    assert_eq!(camera(&app), at(Bench), "the flow carries on from the Room");
    there_and_back(&mut app);
    try_every_place(&mut app);
    to_room(&mut app);
    click_place(&mut app, Bench);
    landed(&mut app);
    send(&mut app, GameCommand::Weighed);
    send(&mut app, GameCommand::Bagged);
    landed(&mut app);
    there_and_back(&mut app);
    try_every_place(&mut app);
    assert!(log(&app).entries().is_empty(), "not cupped yet");
    to_room(&mut app);
    click_place(&mut app, Cupping);
    landed(&mut app);
    press_cup(&mut app, CupAction::Pick(BATCH_CUP));
    press_cup(&mut app, CupAction::Reveal);
    assert_eq!(game(&app).stage(), Stage::Result);
    there_and_back(&mut app);
    try_every_place(&mut app);

    // One batch on the list, as the result card says it.
    to_room(&mut app);
    let card = result_card(game(&app)).unwrap();
    let lines = panel_texts(&mut app);
    assert_eq!(lines[1], "1. Colombia");
    assert_eq!(lines[2], card.score);
    let bags = game(&app).batch().unwrap().bags.unwrap();
    let kg = game(&app)
        .batch()
        .unwrap()
        .roast
        .as_ref()
        .unwrap()
        .roasted_kg;
    assert_eq!(lines[3], format!("12.00 → {kg:.2} kg, {} bags", bags.count));
    assert!(lines.contains(&"1 batch: 1 cupped, 0 scrapped".to_owned()));

    // From the Room straight on to the next batch, and that one thrown out.
    press_result(&mut app, ResultAction::RoastAgain);
    landed(&mut app);
    send(&mut app, CycleAction::Next);
    until(&mut app, "the roast", |a| phase(a) == RoastPhase::Roast);
    send(&mut app, RoasterCommand::EmergencyStop);
    run(&mut app, 20);
    assert_eq!(log(&app).entries().len(), 2, "scrapped once");
    assert_eq!(log(&app).entries()[1].outcome, Outcome::Scrapped);
    to_room(&mut app);
    let lines = panel_texts(&mut app);
    assert_eq!(&lines[1..3], ["2. Colombia", "scrapped"], "newest first");
    assert!(lines.contains(&"2 batches: 1 cupped, 1 scrapped".to_owned()));

    // End day by the button, and then nothing is left to clear.
    press_room(&mut app, RoomInput::EndDay);
    assert!(app.world().resource::<EndDay>().asking());
    assert_eq!(log(&app).entries().len(), 2);
    rest(&mut app, CONFIRM_AFTER);
    press_room(&mut app, RoomInput::EndDay);
    assert!(log(&app).entries().is_empty());
    assert!(panel_texts(&mut app)[1].starts_with("Day 1 is closed."));
    press_room(&mut app, RoomInput::EndDay);
    assert!(!app.world().resource::<EndDay>().asking(), "greyed");

    // Quit: the panel goes, the demo is back.
    press(&mut app, GameCommand::Quit);
    run(&mut app, 30);
    assert!(panel_texts(&mut app).is_empty() && places_up(&mut app).is_empty());
    assert_eq!(camera(&app), CameraMode::Photo);
}

/// Real time is the test clock too: run frames for this long.
fn rest(app: &mut App, secs: f32) {
    let start = app.world().resource::<Time<Real>>().elapsed_secs();
    for _ in 0..400 {
        run(app, 1);
        if app.world().resource::<Time<Real>>().elapsed_secs() > start + secs {
            return;
        }
    }
    panic!("time stands still");
}

#[test]
fn end_day_by_key_headless() {
    use Station::*;
    let mut app = room_app();
    send(&mut app, GameCommand::Play);
    send(&mut app, GameCommand::ChooseLot(COLOMBIA));
    send(&mut app, CycleAction::Next);
    until(&mut app, "the roast", |a| phase(a) == RoastPhase::Roast);
    send(&mut app, CycleAction::Abort);
    assert_eq!(log(&app).entries().len(), 1);

    // Only at the Room.
    landed(&mut app);
    tap(&mut app, END_DAY_KEY);
    assert!(!app.world().resource::<EndDay>().asking());
    // The key that lands the fly-over there does nothing else.
    send(&mut app, StationRequest(at(Room)));
    assert!(app.world().resource::<CameraRig>().flying());
    tap(&mut app, END_DAY_KEY);
    assert!(!app.world().resource::<CameraRig>().flying());
    assert!(!app.world().resource::<EndDay>().asking());
    // Not with the help open.
    tap(&mut app, KeyCode::KeyH);
    tap(&mut app, END_DAY_KEY);
    assert!(!app.world().resource::<EndDay>().asking());
    tap(&mut app, KeyCode::KeyH);

    // Mid-roast it is refused, in words.
    send(&mut app, SettingsRequest::Speed(1.0));
    send(&mut app, CycleAction::Next);
    send(&mut app, CycleAction::Next);
    tap(&mut app, END_DAY_KEY);
    rest(&mut app, CONFIRM_AFTER);
    tap(&mut app, END_DAY_KEY);
    assert_eq!(log(&app).entries().len(), 1);
    let why = "End day: a roast is running: finish or abort it first.";
    assert!(panel_texts(&mut app).contains(&why.to_owned()));
    send(&mut app, CycleAction::Abort);
    assert_eq!(log(&app).entries().len(), 2);

    // Asked, then taken back by leaving.
    tap(&mut app, END_DAY_KEY);
    assert!(app.world().resource::<EndDay>().asking());
    assert!(panel_texts(&mut app).contains(&"Sure? (E)".to_owned()));
    press_room(&mut app, RoomInput::Back);
    to_room(&mut app);
    assert!(!app.world().resource::<EndDay>().asking());
    // Asked and confirmed; tapping on does not end the next day.
    tap(&mut app, END_DAY_KEY);
    rest(&mut app, CONFIRM_AFTER);
    tap(&mut app, END_DAY_KEY);
    assert!(log(&app).entries().is_empty());
    assert_eq!(log(&app).day(), 2);
    tap(&mut app, END_DAY_KEY);
    tap(&mut app, END_DAY_KEY);
    assert_eq!(log(&app).day(), 2);
}

/// Hover lights the one object, brightly only when it is open; a click that lands a
/// fly-over, a drag and a press on a panel fly nowhere.
#[test]
fn hover_and_stray_clicks_headless() {
    use Station::*;
    let mut app = room_app();
    send(&mut app, GameCommand::Play);
    send(&mut app, StationRequest(at(Room)));
    run(&mut app, 1);
    // Landed by the click on an object.
    click_place(&mut app, Buy);
    assert!(!app.world().resource::<CameraRig>().flying());
    assert_eq!(camera(&app), at(Room));
    landed(&mut app);
    assert!(glowing(&mut app).is_empty());
    for place in PLACES {
        app.world_mut().resource_mut::<OnPlace>().0 = Some(place);
        run(&mut app, 2);
        assert_eq!(glowing(&mut app), [place]);
        let spots = app
            .world_mut()
            .query_filtered::<&Visibility, (With<SpotLight>, With<PlaceGlow>)>()
            .iter(app.world())
            .filter(|v| **v == Visibility::Inherited)
            .count();
        assert_eq!(spots > 0, place == Buy, "only Buy is open");
    }
    app.world_mut().resource_mut::<OnPlace>().0 = None;
    run(&mut app, 2);
    assert!(glowing(&mut app).is_empty());
    // A drag is not a click.
    app.world_mut().resource_mut::<OnPlace>().0 = Some(Buy);
    run(&mut app, 1);
    app.world_mut().resource_mut::<ToMouse>().0 = Some(true);
    run(&mut app, 1);
    app.world_mut().resource_mut::<Dragging>().0 = true;
    run(&mut app, 2);
    app.world_mut().resource_mut::<Dragging>().0 = false;
    app.world_mut().resource_mut::<ToMouse>().0 = Some(false);
    run(&mut app, 3);
    assert_eq!(camera(&app), at(Room));
    // Pressed on one object and released on another.
    app.world_mut().resource_mut::<OnPlace>().0 = Some(Roast);
    app.world_mut().resource_mut::<ToMouse>().0 = Some(true);
    run(&mut app, 1);
    app.world_mut().resource_mut::<OnPlace>().0 = Some(Buy);
    app.world_mut().resource_mut::<ToMouse>().0 = Some(false);
    run(&mut app, 3);
    assert_eq!(camera(&app), at(Room));
}

/// The pointer moved over the picture, as a mouse would: Bevy's own picking finds the
/// objects, the panels cover them, and clicks on either move no camera by orbiting, start
/// no roast and toggle no part.
#[test]
fn a_virtual_pointer_finds_objects_and_panels() {
    use Station::*;
    let mut app = bench_app();
    // Picking rays need a primary window to exist; nothing opens it here.
    app.world_mut().spawn((Window::default(), PrimaryWindow));
    let target = app.world().resource::<HeadlessTarget>().0.clone();
    let at_point = |app: &mut App, p: Vec2| {
        let location = Location {
            target: NormalizedRenderTarget::Image(ImageRenderTarget {
                handle: target.clone(),
                scale_factor: 1.0,
            }),
            position: p,
        };
        app.world_mut().write_message(PointerInput::new(
            PointerId::Mouse,
            location,
            PointerAction::Move { delta: Vec2::ZERO },
        ));
        run(app, 3);
    };
    let view = Vec2::new(1280.0, 720.0);
    let on = |p: Vec3| framing(Room).on_screen(p, view);
    send(&mut app, GameCommand::Play);
    send(&mut app, GameCommand::ChooseLot(COLOMBIA));
    to_room(&mut app);
    for (p, want) in [
        (Vec3::new(-2.2, 0.4, 1.1), Buy),
        (Vec3::new(0.0, 0.8, 0.8), Roast),
        (Vec3::new(0.8, 1.2, -0.3), Roast),
        (Vec3::new(2.2, 0.4, -1.8), Bench),
        (Vec3::new(3.0, 0.93, -1.9), Cupping),
    ] {
        at_point(&mut app, on(p));
        assert_eq!(
            app.world().resource::<RoomPointer>().over,
            Some(want),
            "{p}"
        );
        assert_eq!(app.world().resource::<RoomHover>().0, Some(want));
        assert_eq!(glowing(&mut app), [want]);
    }
    let controls = *app.world().resource::<RoasterControls>();
    let pressed = |app: &mut App| {
        app.world_mut().resource_mut::<ToMouse>().0 = Some(true);
        run(app, 1);
        app.world_mut().resource_mut::<ToMouse>().0 = Some(false);
        run(app, 2);
    };
    // The day summary and the control bar take the pointer.
    for p in [Vec2::new(1100.0, 150.0), Vec2::new(640.0, 640.0)] {
        at_point(&mut app, p);
        assert_eq!(app.world().resource::<RoomPointer>().over, None, "{p}");
        pressed(&mut app);
        assert_eq!(camera(&app), at(Room));
        assert!(!app.world().resource::<CameraRig>().flying());
    }
    // A closed object stays put; an open one flies. No part behind them is toggled.
    at_point(&mut app, on(Vec3::new(2.2, 0.4, -1.8)));
    pressed(&mut app);
    assert_eq!(camera(&app), at(Room));
    at_point(&mut app, on(Vec3::new(0.0, 0.8, 0.8)));
    pressed(&mut app);
    assert_eq!(camera(&app), at(Roast));
    assert_eq!(*app.world().resource::<RoasterControls>(), controls);
    assert_eq!(phase(&app), RoastPhase::Idle);
}

/// With the scenery off the machine, the signs and the panel still work.
#[test]
fn the_room_works_with_the_scenery_off() {
    use Station::*;
    let mut app = room_app();
    send(&mut app, SceneryRequest(false));
    send(&mut app, GameCommand::Play);
    to_room(&mut app);
    assert_eq!(places_up(&mut app), [Roast]);
    try_signs(&mut app);
    send(&mut app, GameCommand::ChooseLot(COLOMBIA));
    to_room(&mut app);
    click_place(&mut app, Roast);
    assert_eq!(camera(&app), at(Roast));
    landed(&mut app);
    to_room(&mut app);
    // Switched on while looking.
    send(&mut app, SceneryRequest(true));
    run(&mut app, 5);
    assert_eq!(places_up(&mut app), PLACES);
    assert_eq!(home(game(&app)), Roast);
}

fn try_signs(app: &mut App) {
    let open = open(app);
    for place in PLACES {
        to_room(app);
        press_sign(app, place);
        let flew = open.contains(&place);
        assert_eq!(camera(app) == at(place), flew, "{place:?}");
        landed(app);
    }
}
