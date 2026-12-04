//! The wait panel: while the cycle is in a phase the player can only watch (preheat,
//! charge, drop, cooling) it says what is happening and how long is left, on the left above
//! the control bar (clear of the machine and the cooling pan in the Roast view), with a big Skip button that says what it skips to.
//!
//! No rules here: what is a wait, its words and its time are [`pace::wait`], and the
//! button sends [`CycleAction::Skip`] for the phase it names, which can only ever leave
//! that phase. Dropping the roast is another button, elsewhere. When the last wait before
//! the roast ends the panel stays for [`LINGER`] seconds, dead, so that a second click
//! meant for Skip lands on it and not on the machine behind it.

use super::style::*;
use super::{UiPointer, UiSlots};
use crate::roaster::pace::{self, Wait};
use crate::roaster::{CameraRig, CycleAction, QuickWaits, RoastCycle, RoastPhase, Settings};
use bevy::prelude::*;

/// Seconds the dead panel outlasts the wait.
pub const LINGER: f32 = 1.2;
/// Above the control bar.
const BOTTOM: f32 = 165.0;
const WIDTH: f32 = 300.0;

#[derive(Component)]
pub struct WaitRow;
#[derive(Component)]
pub struct WaitPanel;
#[derive(Component)]
pub struct SkipButton;
#[derive(Component)]
struct What;
#[derive(Component)]
struct Left;
#[derive(Component)]
struct Fill;

/// What the panel shows, quantised so that equal means nothing to redraw.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    what: &'static str,
    left: String,
    /// The button's label; greyed (and dead) when `live` is false.
    skip: &'static str,
    live: bool,
    /// Half percents of the phase.
    fill: u16,
}

/// "3 s left", or why the clock stands.
pub fn left_text(secs: f32, paused: bool) -> String {
    if paused {
        "Paused. Press . to go on".to_owned()
    } else {
        format!("{} s left", secs.ceil().max(1.0) as u32)
    }
}

/// The panel of a wait.
pub fn shown(wait: Wait, paused: bool) -> Shown {
    Shown {
        what: wait.what,
        left: left_text(wait.left, paused),
        skip: wait.skip,
        live: true,
        fill: (wait.done * 200.0) as u16,
    }
}

/// The dead panel just after the wait before the roast (nothing else needs one: after
/// cooling the cycle is Done, where the same press does nothing it should not).
fn over(phase: RoastPhase) -> Option<Shown> {
    (phase == RoastPhase::Roast).then(|| Shown {
        what: "The roast has begun",
        left: "D drops the beans".to_owned(),
        skip: "Roasting",
        live: false,
        fill: 200,
    })
}

#[derive(Default)]
struct Memory {
    shown: Option<Shown>,
    /// Seconds the dead panel still stands.
    linger: f32,
}

/// What the Skip button sends, set with the label it shows.
#[derive(Component)]
struct Leaves(RoastPhase);

pub struct WaitingPlugin;

impl Plugin for WaitingPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn.after(super::spawn_root))
            .add_systems(Update, (update, click).chain());
    }
}

fn spawn(mut commands: Commands, font: Res<UiFont>, slots: Res<UiSlots>, rig: Res<CameraRig>) {
    // Bench, record and shots runs keep their pictures.
    if !rig.enabled {
        return;
    }
    let font = &*font;
    let row = commands
        .spawn((
            WaitRow,
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(BOTTOM - MARGIN),
                left: Val::Px(MARGIN),
                display: Display::None,
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(slots.bottom_centre),
        ))
        .id();
    let body = commands
        .spawn((
            WaitPanel,
            panel(Node {
                width: Val::Px(WIDTH),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(10.0),
                ..default()
            }),
            ChildOf(row),
        ))
        .insert(BorderColor::all(ACCENT))
        .id();
    commands.spawn((
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(5.0),
            ..default()
        },
        Pickable::IGNORE,
        ChildOf(body),
        children![
            (What, text(font, FONT_BODY + 1.0, TEXT, "")),
            (
                Node {
                    height: Val::Px(6.0),
                    border_radius: BorderRadius::all(Val::Px(3.0)),
                    overflow: Overflow::clip(),
                    ..default()
                },
                BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.12)),
                Pickable::IGNORE,
                children![(
                    Fill,
                    Node {
                        width: Val::Percent(0.0),
                        height: Val::Percent(100.0),
                        ..default()
                    },
                    BackgroundColor(ACCENT),
                    Pickable::IGNORE,
                )],
            ),
            (Left, text(font, FONT_BODY - 1.0, TEXT_DIM, "")),
        ],
    ));
    commands.spawn((
        SkipButton,
        Leaves(RoastPhase::Idle),
        big_button(font, "Skip", "Enter"),
        ChildOf(body),
    ));
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn update(
    time: Res<Time<Real>>,
    cycle: Res<RoastCycle>,
    settings: Res<Settings>,
    quick: Res<QuickWaits>,
    mut memory: Local<Memory>,
    mut row: Query<&mut Node, (With<WaitRow>, Without<Fill>)>,
    mut fill: Query<&mut Node, (With<Fill>, Without<WaitRow>)>,
    mut button: Query<(&mut ButtonState, &mut Leaves, &Children), With<SkipButton>>,
    mut texts: Query<(&mut Text, Has<What>, Has<Left>, Has<ButtonLabel>)>,
) {
    let want = match pace::wait(&cycle, &settings, *quick) {
        Some(w) => {
            memory.linger = LINGER;
            Some(shown(w, settings.paused))
        }
        None => {
            memory.linger -= time.delta_secs();
            over(cycle.phase).filter(|_| memory.linger > 0.0)
        }
    };
    if memory.shown == want {
        return;
    }
    let display = if want.is_some() {
        Display::Flex
    } else {
        Display::None
    };
    for mut n in &mut row {
        n.display = display;
    }
    if let Some(s) = &want {
        for mut n in &mut fill {
            n.width = Val::Percent(s.fill as f32 / 2.0);
        }
        for (mut state, mut leaves, children) in &mut button {
            leaves.0 = cycle.phase;
            let look = ButtonState {
                lit: false,
                enabled: s.live,
            };
            if *state != look {
                *state = look;
            }
            for child in children.iter() {
                if let Ok((mut t, _, _, true)) = texts.get_mut(child) {
                    set(&mut t, s.skip);
                }
            }
        }
        for (mut t, what, left, _) in &mut texts {
            if what {
                set(&mut t, s.what);
            } else if left {
                set(&mut t, &s.left);
            }
        }
    }
    memory.shown = want;
}

fn set(t: &mut Mut<Text>, s: &str) {
    if t.0 != s {
        s.clone_into(&mut t.0);
    }
}

#[allow(clippy::type_complexity)]
fn click(
    buttons: Query<(&Interaction, &ButtonState, &Leaves), (With<SkipButton>, Changed<Interaction>)>,
    mut ui: ResMut<UiPointer>,
    mut out: MessageWriter<CycleAction>,
) {
    for (interaction, state, leaves) in &buttons {
        if *interaction != Interaction::Pressed {
            continue;
        }
        ui.press_on_ui = true;
        if state.enabled {
            out.write(CycleAction::Skip(leaves.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(phase: RoastPhase, elapsed: f32) -> RoastCycle {
        let mut c = RoastCycle::default();
        c.phase = phase;
        c.elapsed = elapsed;
        c
    }

    #[test]
    fn every_wait_says_what_happens_how_long_is_left_and_what_skip_skips_to() {
        use RoastPhase::*;
        let settings = Settings::new(3_000, false);
        for (phase, skip) in [
            (Preheat, "Skip to charge"),
            (Charge, "Skip to roast"),
            (Drop, "Skip to cooling"),
            (Cool, "Skip to the bench"),
        ] {
            let w = pace::wait(&at(phase, 0.0), &settings, QuickWaits(true)).expect("a wait");
            assert_eq!(w.skip, skip);
            assert!(w.what.len() > 10 && w.left <= pace::MAX_WAIT);
            let s = shown(w, false);
            assert!(s.live && s.left.ends_with(" s left"), "{s:?}");
            assert!(shown(w, true).left.contains("Paused"));
        }
        // In the demo there is no Bench to skip to, and the wait is the game speed's.
        let w = pace::wait(&at(Cool, 0.0), &settings, QuickWaits(false)).unwrap();
        assert_eq!(w.skip, "Skip to the end");
        assert!((w.left - 56.0).abs() < 0.01, "168 s at 3x: {}", w.left);
        for phase in [Idle, Roast, Done] {
            assert_eq!(
                pace::wait(&at(phase, 0.0), &settings, QuickWaits(true)),
                None
            );
        }
    }

    #[test]
    fn the_last_second_is_never_zero() {
        assert_eq!(left_text(0.0, false), "1 s left");
        assert_eq!(left_text(2.01, false), "3 s left");
    }

    #[test]
    fn the_panel_outlasting_a_wait_is_dead() {
        assert!(!over(RoastPhase::Roast).unwrap().live);
        assert_eq!(over(RoastPhase::Done), None);
    }
}
