//! The waits in the real app (renderer off): how long each one is, that skipping never
//! drops, and that the speed buttons and keys do the same.

use super::*;
use crate::roaster::pace::{MAX_WAIT, is_wait};
use crate::roaster::{DROP_KEY, GAME_SPEEDS, QuickWaits, RoastEnd, SPEED_KEYS};
use crate::ui::{SkipButton, SpeedButton};

/// Seconds a frame of the headless app takes.
const FRAME: f32 = 0.1;

fn settings(app: &App) -> Settings {
    app.world().resource::<Settings>().clone()
}

/// A settled app at the default speed, with the keyboard stand-in.
fn waits_app() -> App {
    let mut app = bench_app();
    send(&mut app, SettingsRequest::Speed(3.0));
    app
}

fn loaded() -> App {
    let mut app = waits_app();
    send(&mut app, GameCommand::Play);
    send(&mut app, GameCommand::ChooseLot(COLOMBIA));
    landed(&mut app);
    app
}

fn press_skip(app: &mut App) {
    let e = app
        .world_mut()
        .query_filtered::<Entity, With<SkipButton>>()
        .single(app.world())
        .unwrap();
    app.world_mut().resource_mut::<ToPress>().0 = Some(e);
    run(app, 2);
}

fn press_speed(app: &mut App, button: SpeedButton) {
    let e = app
        .world_mut()
        .query::<(Entity, &SpeedButton)>()
        .iter(app.world())
        .find(|(_, b)| **b == button)
        .unwrap()
        .0;
    app.world_mut().resource_mut::<ToPress>().0 = Some(e);
    run(app, 3);
}

/// Frame by frame until `done`; the longest unbroken stretch, in seconds, in which the
/// player could only watch: a wait, or the camera being flown.
fn longest_wait(app: &mut App, done: impl Fn(&App) -> bool) -> f32 {
    let (mut worst, mut now) = (0.0_f32, 0.0);
    for _ in 0..4000 {
        if done(app) {
            return worst;
        }
        app.update();
        // (Done is the frame or two between the end of cooling and the fly-over.)
        let watching = is_wait(phase(app))
            || phase(app) == RoastPhase::Done
            || app.world().resource::<CameraRig>().flying();
        now = if watching { now + FRAME } else { 0.0 };
        worst = worst.max(now);
    }
    panic!("never got there, in {:?}", phase(app));
}

/// Two whole batches at 3x and at 12x: one dropped by hand, one by the recipe, waiting out
/// everything that can be waited out.
#[test]
fn no_wait_of_a_loop_is_longer_than_the_limit_two_batches_running() {
    for speed in [3.0, 12.0] {
        let mut app = loaded();
        send(&mut app, SettingsRequest::Speed(speed));
        for batch in 0..2 {
            app.world_mut().write_message(CycleAction::Next);
            let a = longest_wait(&mut app, |a| phase(a) == RoastPhase::Roast);
            run(&mut app, 20);
            if batch == 0 {
                app.world_mut().write_message(CycleAction::Drop);
            }
            until(&mut app, "the drop", |a| phase(a) != RoastPhase::Roast);
            let want = [RoastEnd::Player, RoastEnd::Recipe][batch];
            let end = |a: &App| a.world().resource::<RoastCycle>().end;
            assert_eq!(end(&app), Some(want));
            // To the landing at the Bench (the flight starts a frame or two after the
            // Bench opens, so it must have been seen first).
            let flew = std::cell::Cell::new(false);
            let b = longest_wait(&mut app, |a| {
                let flying = a.world().resource::<CameraRig>().flying();
                flew.set(flew.get() || (flying && game(a).stage() == Stage::Bench));
                flew.get() && !flying
            });
            assert_eq!(camera(&app), at(Station::Bench));
            println!("WAIT {speed}x batch {batch}: before {a:.1} s, after {b:.1} s");
            // (A frame at either end of the stretch.)
            assert!(a > 5.0 && a <= MAX_WAIT + 2.0 * FRAME, "{a}");
            assert!(b > 7.0 && b <= MAX_WAIT + 2.0 * FRAME, "{b}");
            assert_eq!(settings(&app).speed, speed, "the player's own speed");
            let cooled = app
                .world_mut()
                .query::<(&Bean, &Visibility)>()
                .iter(app.world())
                .filter(|(_, v)| **v != Visibility::Hidden)
                .count();
            assert!(cooled > 0, "the beans lie in the pan");
            run(&mut app, 20);
            press(&mut app, GameCommand::Weighed);
            until(&mut app, "the weight", |a| {
                bench_step(a) == Some(BenchStep::BagIt)
            });
            send(&mut app, GameCommand::Bagged);
            landed(&mut app);
            press_cup(&mut app, CupAction::Pick(BATCH_CUP));
            press_cup(&mut app, CupAction::Reveal);
            until(&mut app, "the result", |a| game(a).stage() == Stage::Result);
            send(&mut app, GameCommand::RoastAgain);
            landed(&mut app);
        }
    }
}

/// Without Play, and after Quit, the demo's phases take what they always took.
#[test]
fn the_demo_keeps_its_timings() {
    let mut app = waits_app();
    let preheat = |app: &mut App| {
        app.world_mut().write_message(CycleAction::Next);
        until(app, "preheat", |a| phase(a) == RoastPhase::Preheat);
        longest_wait(app, |a| phase(a) == RoastPhase::Charge)
    };
    let secs = preheat(&mut app);
    assert!((secs - 24.0).abs() < 0.5, "{secs}");
    send(&mut app, CycleAction::Abort);
    send(&mut app, GameCommand::Play);
    assert_eq!(*app.world().resource::<QuickWaits>(), QuickWaits(true));
    send(&mut app, GameCommand::Quit);
    assert_eq!(*app.world().resource::<QuickWaits>(), QuickWaits(false));
    landed(&mut app);
    let secs = preheat(&mut app);
    assert!((secs - 24.0).abs() < 0.5, "{secs}");
}

/// The Skip button and Enter, pressed on and on, held, and carried over: the roast goes on.
#[test]
fn skipping_never_drops_the_roast() {
    let mut app = loaded();
    send(&mut app, CycleAction::Next);
    assert_eq!(phase(&app), RoastPhase::Preheat);
    press_skip(&mut app);
    assert_eq!(phase(&app), RoastPhase::Charge, "one press, one phase");
    for _ in 0..10 {
        press_skip(&mut app);
    }
    assert_eq!(phase(&app), RoastPhase::Roast);
    for _ in 0..10 {
        tap(&mut app, KeyCode::Enter);
        tap(&mut app, KeyCode::NumpadEnter);
    }
    for from in [
        RoastPhase::Charge,
        RoastPhase::Roast,
        RoastPhase::Drop,
        RoastPhase::Idle,
    ] {
        send(&mut app, CycleAction::Skip(from));
    }
    assert_eq!(phase(&app), RoastPhase::Roast);
    assert_eq!(app.world().resource::<RoastCycle>().end, None);
    // Dropping is D, and D is nothing but the drop.
    tap(&mut app, DROP_KEY);
    assert_eq!(phase(&app), RoastPhase::Drop);
    tap(&mut app, DROP_KEY);
    assert_eq!(phase(&app), RoastPhase::Drop);
    press_skip(&mut app);
    assert_eq!(phase(&app), RoastPhase::Cool);

    // Enter held from the charge into the roast.
    send(&mut app, GameCommand::Quit);
    send(&mut app, GameCommand::Play);
    send(&mut app, GameCommand::ChooseLot(COLOMBIA));
    landed(&mut app);
    send(&mut app, CycleAction::Next);
    press_skip(&mut app);
    app.world_mut().resource_mut::<ToKey>().0 = Some(KeyCode::Enter);
    run(&mut app, 60);
    assert_eq!(phase(&app), RoastPhase::Roast);
    assert_eq!(app.world().resource::<RoastCycle>().end, None);
}

#[test]
fn the_speed_buttons_and_keys_agree_headless() {
    let mut app = loaded();
    for speed in GAME_SPEEDS {
        press_speed(&mut app, SpeedButton::Speed(speed));
        assert_eq!(settings(&app).speed, speed);
    }
    for speed in [6.0, 3.0, 1.0, 1.0] {
        tap(&mut app, SPEED_KEYS.0);
        assert_eq!(settings(&app).speed, speed);
    }
    for speed in [3.0, 6.0, 12.0, 12.0] {
        tap(&mut app, SPEED_KEYS.1);
        assert_eq!(settings(&app).speed, speed);
    }
    press_speed(&mut app, SpeedButton::Pause);
    assert!(settings(&app).paused);
    tap(&mut app, KeyCode::Period);
    assert!(!settings(&app).paused);
    tap(&mut app, KeyCode::Period);
    press_speed(&mut app, SpeedButton::Speed(12.0));
    let s = settings(&app);
    assert!(!s.paused && s.speed == 12.0, "a speed button resumes");
}
