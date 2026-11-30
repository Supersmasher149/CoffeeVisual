//! The roast progress strip along the top centre: the phases as segments (the
//! current one filling, finished ones marked), the roast timer, the bean
//! temperature and a FIRST CRACK badge. Idle shows a "Ready" prompt instead.
//!
//! Text and sizes are written only when what is shown changes (see [`Shown`]),
//! never every frame.

use super::UiSlots;
use super::style::*;
use crate::roaster::{RoastCycle, RoastPhase, bean_swatch, first_crack, format_clock};
use bevy::prelude::*;

/// The phases drawn as segments, in order.
pub const SEGMENTS: [RoastPhase; 6] = [
    RoastPhase::Preheat,
    RoastPhase::Charge,
    RoastPhase::Roast,
    RoastPhase::Drop,
    RoastPhase::Cool,
    RoastPhase::Done,
];

/// Marks a finished segment's label.
const DONE_MARK: &str = "√";
const IDLE_MESSAGE: &str = "Ready — press Enter or Start";
/// Seconds the badge pulses after first crack before it stays lit.
const PULSE_SECS: f32 = 2.0;

/// How filled the segment of `seg` is while the cycle is in `phase` at `elapsed`
/// simulated seconds: finished phases are full, the current one fills with its
/// progress, later ones are empty. Done is a full segment once reached.
pub fn segment_fill(seg: RoastPhase, phase: RoastPhase, elapsed: f32) -> f32 {
    let index = |p: RoastPhase| SEGMENTS.iter().position(|s| *s == p);
    let Some(current) = index(phase) else {
        return 0.0; // Idle: nothing started
    };
    let Some(mine) = index(seg) else {
        return 0.0;
    };
    match mine.cmp(&current) {
        std::cmp::Ordering::Less => 1.0,
        std::cmp::Ordering::Greater => 0.0,
        std::cmp::Ordering::Equal => match phase.duration() {
            Some(d) => (elapsed / d).clamp(0.0, 1.0),
            None => 1.0, // Done
        },
    }
}

/// Whether a segment counts as finished (marked) rather than current or upcoming.
pub fn segment_finished(seg: RoastPhase, phase: RoastPhase) -> bool {
    let index = |p: RoastPhase| SEGMENTS.iter().position(|s| *s == p);
    match (index(seg), index(phase)) {
        (Some(mine), Some(current)) => mine < current || phase == RoastPhase::Done,
        _ => false,
    }
}

/// First crack, latched: lit from the moment it happens until the cycle goes back
/// to a phase before the roast.
pub fn crack_latch(prev: bool, phase: RoastPhase, cracking: bool) -> bool {
    match phase {
        RoastPhase::Idle | RoastPhase::Preheat | RoastPhase::Charge => false,
        RoastPhase::Roast => cracking,
        _ => prev,
    }
}

/// Badge brightness 0..=1: dark before first crack, pulsing for [`PULSE_SECS`] after
/// it, then steadily lit.
pub fn badge_glow(lit: bool, secs_since: f32) -> f32 {
    if !lit {
        0.0
    } else if secs_since >= PULSE_SECS {
        1.0
    } else {
        // Four swells in two seconds, never dimmer than a third.
        0.66 + 0.34 * (secs_since * std::f32::consts::TAU * 2.0).cos()
    }
}

#[derive(Component)]
struct SegFill(usize);
#[derive(Component)]
struct SegLabel(usize);
#[derive(Component)]
struct TimerText;
#[derive(Component)]
struct TempText;
#[derive(Component)]
struct Swatch;
#[derive(Component)]
struct Badge;
#[derive(Component)]
struct BadgeText;
/// Timer and badge: hidden while idle.
#[derive(Component)]
struct RunningOnly;
#[derive(Component)]
struct IdleOnly;

/// Everything the strip displays, quantised so equal values mean "nothing to redraw".
#[derive(Clone, Copy, PartialEq, Debug)]
struct Shown {
    phase: RoastPhase,
    clock: u32,
    temp: i32,
    /// Progress of the current segment in half percents.
    fill: u16,
    swatch: [u8; 3],
    crack: bool,
}

#[derive(Resource, Default)]
struct CrackState {
    lit: bool,
    /// `Time<Real>` seconds when it lit.
    since: f32,
}

pub struct ProgressPlugin;

impl Plugin for ProgressPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CrackState>()
            .add_systems(Startup, spawn_strip.after(super::spawn_root))
            .add_systems(Update, (update_strip, animate_badge).chain());
    }
}

fn spawn_strip(mut commands: Commands, font: Res<UiFont>, slots: Res<UiSlots>) {
    let font = &*font;
    let strip = commands
        .spawn((
            panel(Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(18.0),
                ..default()
            }),
            ChildOf(slots.top_centre),
        ))
        .id();

    // Segments.
    let segments = commands
        .spawn((
            Node {
                column_gap: Val::Px(6.0),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(strip),
        ))
        .id();
    for (i, phase) in SEGMENTS.iter().enumerate() {
        commands.spawn((
            Node {
                width: Val::Px(78.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(4.0),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(segments),
            children![
                (SegLabel(i), text(font, FONT_SMALL, TEXT_DIM, phase.name())),
                (
                    Node {
                        height: Val::Px(7.0),
                        border_radius: BorderRadius::all(Val::Px(4.0)),
                        overflow: Overflow::clip(),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.10)),
                    Pickable::IGNORE,
                    children![(
                        SegFill(i),
                        Node {
                            width: Val::Percent(0.0),
                            height: Val::Percent(100.0),
                            ..default()
                        },
                        BackgroundColor(ACCENT),
                        Pickable::IGNORE,
                    )],
                ),
            ],
        ));
    }

    commands.spawn((separator(), ChildOf(strip)));

    // Idle prompt (shown instead of the timer and badge).
    commands.spawn((
        IdleOnly,
        Node {
            width: Val::Px(260.0),
            ..default()
        },
        Pickable::IGNORE,
        ChildOf(strip),
        children![text(font, FONT_BODY, TEXT, IDLE_MESSAGE)],
    ));

    // Timer.
    commands.spawn((
        RunningOnly,
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(1.0),
            display: Display::None,
            ..default()
        },
        Pickable::IGNORE,
        ChildOf(strip),
        children![
            text(font, FONT_SMALL, TEXT_DIM, "ROAST TIMER"),
            (TimerText, text(font, 24.0, TEXT, "00:00")),
        ],
    ));

    // Temperature and the colour of the beans.
    commands.spawn((
        Node {
            align_items: AlignItems::Center,
            column_gap: Val::Px(8.0),
            ..default()
        },
        Pickable::IGNORE,
        ChildOf(strip),
        children![
            (
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(0.0),
                    ..default()
                },
                Pickable::IGNORE,
                children![
                    text(font, FONT_SMALL, TEXT_DIM, "BEAN TEMP"),
                    (TempText, text(font, 34.0, ACCENT, "25°C")),
                ],
            ),
            (
                Swatch,
                Node {
                    width: Val::Px(16.0),
                    height: Val::Px(34.0),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(5.0)),
                    ..default()
                },
                BackgroundColor(Color::WHITE),
                BorderColor::all(Color::srgba(1.0, 1.0, 1.0, 0.25)),
                Pickable::IGNORE,
            ),
        ],
    ));

    // First-crack badge.
    commands.spawn((
        RunningOnly,
        Badge,
        Node {
            padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(RADIUS - 3.0)),
            display: Display::None,
            ..default()
        },
        BackgroundColor(Color::NONE),
        BorderColor::all(Color::NONE),
        Pickable::IGNORE,
        ChildOf(strip),
        children![(BadgeText, text(font, FONT_BODY, TEXT_OFF, "FIRST CRACK"))],
    ));
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn update_strip(
    cycle: Res<RoastCycle>,
    time: Res<Time<Real>>,
    mut crack: ResMut<CrackState>,
    mut last: Local<Option<Shown>>,
    mut fills: Query<(&SegFill, &mut Node), (Without<RunningOnly>, Without<IdleOnly>)>,
    mut labels: Query<(&SegLabel, &mut Text, &mut TextColor), Without<TimerText>>,
    mut fill_colors: Query<(&SegFill, &mut BackgroundColor)>,
    mut timer: Query<&mut Text, (With<TimerText>, Without<TempText>, Without<SegLabel>)>,
    mut temp: Query<&mut Text, (With<TempText>, Without<TimerText>, Without<SegLabel>)>,
    mut swatch: Query<&mut BackgroundColor, (With<Swatch>, Without<SegFill>)>,
    mut running: Query<&mut Node, (With<RunningOnly>, Without<IdleOnly>, Without<SegFill>)>,
    mut idle: Query<&mut Node, (With<IdleOnly>, Without<RunningOnly>, Without<SegFill>)>,
) {
    let cracking = first_crack(cycle.phase, cycle.elapsed);
    let lit = crack_latch(crack.lit, cycle.phase, cracking);
    if lit && !crack.lit {
        crack.since = time.elapsed_secs();
    }
    crack.lit = lit;

    let rgb = bean_swatch(cycle.phase, cycle.elapsed).map(|c| (c * 255.0).round() as u8);
    let shown = Shown {
        phase: cycle.phase,
        clock: cycle.roast_clock() as u32,
        temp: cycle.temperature().round() as i32,
        fill: (segment_fill(cycle.phase, cycle.phase, cycle.elapsed) * 200.0) as u16,
        swatch: rgb,
        crack: lit,
    };
    if *last == Some(shown) {
        return;
    }
    let phase_changed = last.is_none_or(|l| l.phase != shown.phase);
    *last = Some(shown);

    for (seg, mut node) in &mut fills {
        let f = segment_fill(SEGMENTS[seg.0], cycle.phase, cycle.elapsed);
        node.width = Val::Percent((f * 200.0).floor() / 2.0);
    }
    if phase_changed {
        for (seg, mut t, mut c) in &mut labels {
            let p = SEGMENTS[seg.0];
            let finished = segment_finished(p, cycle.phase);
            let current = p == cycle.phase && !finished;
            t.0 = if finished {
                format!("{DONE_MARK} {}", p.name())
            } else {
                p.name().to_owned()
            };
            c.0 = if current {
                ACCENT
            } else if finished {
                DONE
            } else {
                TEXT_DIM
            };
        }
        for (seg, mut bg) in &mut fill_colors {
            bg.0 = if segment_finished(SEGMENTS[seg.0], cycle.phase) {
                DONE
            } else {
                ACCENT
            };
        }
        let idle_now = cycle.phase == RoastPhase::Idle;
        for mut n in &mut running {
            n.display = if idle_now {
                Display::None
            } else {
                Display::Flex
            };
        }
        for mut n in &mut idle {
            n.display = if idle_now {
                Display::Flex
            } else {
                Display::None
            };
        }
    }
    for mut t in &mut timer {
        t.0 = format_clock(cycle.roast_clock());
    }
    for mut t in &mut temp {
        t.0 = format!("{}°C", shown.temp);
    }
    for mut bg in &mut swatch {
        let [r, g, b] = rgb;
        bg.0 = Color::srgb_u8(r, g, b);
    }
}

fn animate_badge(
    time: Res<Time<Real>>,
    crack: Res<CrackState>,
    mut last: Local<Option<u8>>,
    mut badge: Query<(&mut BackgroundColor, &mut BorderColor, &Children), With<Badge>>,
    mut text: Query<&mut TextColor, With<BadgeText>>,
) {
    let glow = badge_glow(crack.lit, time.elapsed_secs() - crack.since);
    let q = (glow * 255.0) as u8;
    if *last == Some(q) {
        return;
    }
    *last = Some(q);
    for (mut bg, mut border, children) in &mut badge {
        bg.0 = if crack.lit {
            ACCENT.with_alpha(0.15 + 0.55 * glow)
        } else {
            Color::srgba(1.0, 1.0, 1.0, 0.05)
        };
        *border = BorderColor::all(if crack.lit {
            ACCENT.with_alpha(0.4 + 0.6 * glow)
        } else {
            Color::srgba(1.0, 1.0, 1.0, 0.10)
        });
        for child in children.iter() {
            if let Ok(mut c) = text.get_mut(child) {
                c.0 = if crack.lit {
                    Color::srgb(1.0, 0.88 + 0.12 * glow, 0.6 + 0.4 * glow)
                } else {
                    TEXT_DIM
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use RoastPhase::*;

    #[test]
    fn idle_strip_is_empty() {
        for s in SEGMENTS {
            assert_eq!(segment_fill(s, Idle, 0.0), 0.0);
            assert!(!segment_finished(s, Idle));
        }
    }

    #[test]
    fn current_fills_finished_are_full_later_are_empty() {
        let half = Roast.duration().unwrap() / 2.0;
        assert_eq!(segment_fill(Preheat, Roast, half), 1.0);
        assert_eq!(segment_fill(Charge, Roast, half), 1.0);
        assert!((segment_fill(Roast, Roast, half) - 0.5).abs() < 1e-6);
        assert_eq!(segment_fill(Drop, Roast, half), 0.0);
        assert_eq!(segment_fill(Done, Roast, half), 0.0);
        assert!(segment_finished(Charge, Roast));
        assert!(!segment_finished(Roast, Roast));
        assert!(!segment_finished(Drop, Roast));
    }

    #[test]
    fn fill_stays_in_range_and_grows() {
        let d = Cool.duration().unwrap();
        let mut prev = 0.0;
        for i in 0..=20 {
            let f = segment_fill(Cool, Cool, d * i as f32 / 10.0); // runs past the end
            assert!((0.0..=1.0).contains(&f) && f >= prev);
            prev = f;
        }
    }

    #[test]
    fn done_marks_every_segment_finished() {
        for s in SEGMENTS {
            assert_eq!(segment_fill(s, Done, 0.0), 1.0);
            assert!(segment_finished(s, Done));
        }
    }

    #[test]
    fn crack_latches_until_the_next_roast() {
        assert!(!crack_latch(false, Roast, false));
        assert!(crack_latch(false, Roast, true));
        for p in [Drop, Cool, Done] {
            assert!(crack_latch(true, p, false), "stays lit in {p:?}");
            assert!(!crack_latch(false, p, false));
        }
        for p in [Idle, Preheat, Charge] {
            assert!(!crack_latch(true, p, false), "clears in {p:?}");
        }
    }

    #[test]
    fn badge_pulses_then_stays_lit() {
        assert_eq!(badge_glow(false, 0.5), 0.0);
        assert_eq!(badge_glow(true, 5.0), 1.0);
        let samples: Vec<f32> = (0..40).map(|i| badge_glow(true, i as f32 * 0.05)).collect();
        assert!(samples.iter().all(|g| (0.3..=1.0).contains(g)));
        let (lo, hi) = samples
            .iter()
            .fold((1.0f32, 0.0f32), |(l, h), g| (l.min(*g), h.max(*g)));
        assert!(hi - lo > 0.5, "visibly pulses");
    }
}
