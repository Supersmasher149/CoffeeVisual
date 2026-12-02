//! The gas and airflow knobs on the console face: mouse drag and scroll, and the
//! lit scale marks.
//!
//! `parts.rs` builds the dials and `controls.rs::setup_controls` binds them by name:
//! the knob pivot is an ordinary eased joint following [`RoasterControls`], so keys,
//! Auto roast and the mouse all move it. Nothing here moves a part or writes the
//! controls: dragging or scrolling sends [`RoasterCommand::GasBy`] / `AirBy`, the
//! commands the arrow keys send.

use super::controls::{DIAL_STEP, Joint, Kind, RoasterCommand, RoasterControls};
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::picking::PickingSystems;
use bevy::picking::hover::HoverMap;
use bevy::prelude::*;

/// Percent per pixel of mouse travel (right or up raises the value).
const DRAG_PERCENT: f32 = 0.5;
/// Pixels of a trackpad that count as one wheel notch (as the orbit zoom does).
const PIXELS_PER_LINE: f32 = 40.0;
/// Drags and scrolls are sent in steps of at least this many percent: Auto roast
/// rewrites the dials every frame and only a change above its threshold counts as
/// the player steering.
const SEND_STEP: f32 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dial {
    Gas,
    Air,
}

impl Dial {
    pub fn value(self, c: &RoasterControls) -> f32 {
        match self {
            Dial::Gas => c.gas,
            Dial::Air => c.air,
        }
    }

    fn by(self, percent: f32) -> RoasterCommand {
        match self {
            Dial::Gas => RoasterCommand::GasBy(percent),
            Dial::Air => RoasterCommand::AirBy(percent),
        }
    }

    fn index(self) -> usize {
        match self {
            Dial::Gas => 0,
            Dial::Air => 1,
        }
    }

    /// Colour of the dial's lit marks.
    fn glow(self) -> LinearRgba {
        match self {
            Dial::Gas => LinearRgba::rgb(3.2, 0.55, 0.0),
            Dial::Air => LinearRgba::rgb(0.0, 0.8, 3.2),
        }
    }
}

/// The static root of a dial: pointing at anything under it points at the knob.
#[derive(Component)]
pub struct KnobDial(pub Dial);

/// A scale mark that lights once its dial reaches `at` percent.
#[derive(Component)]
pub struct KnobTick {
    pub dial: Dial,
    pub at: f32,
}

/// The unlit and lit material of each dial's marks.
#[derive(Resource, Default)]
pub struct TickLamps([Option<[Handle<StandardMaterial>; 2]>; 2]);

impl TickLamps {
    /// Makes the dim and lit pair for `dial` from its printed material, once.
    pub fn add(
        &mut self,
        dial: Dial,
        print: &Handle<StandardMaterial>,
        assets: &mut Assets<StandardMaterial>,
    ) {
        let slot = &mut self.0[dial.index()];
        if slot.is_none() {
            let mut dim = assets.get(print).cloned().unwrap_or_default();
            dim.base_color = Color::srgb(0.3, 0.3, 0.29);
            let mut lit = dim.clone();
            lit.base_color = Color::BLACK;
            lit.emissive = dial.glow();
            *slot = Some([assets.add(dim), assets.add(lit)]);
        }
    }
}

/// Whether a mark at `at` percent is lit when the dial shows `value`. At zero
/// nothing is lit: the burner or the fan is off.
fn tick_lit(at: f32, value: f32) -> bool {
    value >= 0.5 && at <= value + 0.5
}

/// What the mouse is doing with the knobs. The orbit camera and the fly-over skip
/// read it, so turning a knob does neither.
#[derive(Resource, Default, Debug)]
pub struct KnobPointer {
    /// The dial under the pointer.
    pub over: Option<Dial>,
    /// The dial a left press took hold of, until the button is released.
    pub held: Option<Dial>,
}

impl KnobPointer {
    /// The pointer belongs to a knob: over one, or dragging one.
    pub fn busy(&self) -> bool {
        self.over.is_some() || self.held.is_some()
    }
}

pub struct KnobsPlugin;

impl Plugin for KnobsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<KnobPointer>()
            .init_resource::<TickLamps>()
            .add_systems(PreUpdate, track_knobs.after(PickingSystems::Hover));
    }
}

/// Which dial is under the pointer, and which one a press took. Panels block the
/// meshes behind them in the hover map, and a hovered UI node wins anyway.
pub(super) fn track_knobs(
    hover: Option<Res<HoverMap>>,
    buttons: Res<ButtonInput<MouseButton>>,
    parents: Query<&ChildOf>,
    dials: Query<&KnobDial>,
    nodes: Query<(), With<Node>>,
    mut knob: ResMut<KnobPointer>,
) {
    let hits = || hover.iter().flat_map(|h| h.values()).flat_map(|m| m.keys());
    let over = if hits().any(|e| nodes.contains(*e)) {
        None
    } else {
        hits().find_map(|&e| {
            std::iter::once(e)
                .chain(parents.iter_ancestors(e))
                .find_map(|e| dials.get(e).ok().map(|d| d.0))
        })
    };
    knob.over = over;
    if buttons.just_pressed(MouseButton::Left) {
        knob.held = over;
    } else if !buttons.pressed(MouseButton::Left) {
        knob.held = None;
    }
}

/// Turns drags on a held knob and scrolling over one into dial commands.
pub(super) fn knob_input(
    knob: Option<Res<KnobPointer>>,
    motion: Option<Res<AccumulatedMouseMotion>>,
    scroll: Option<Res<AccumulatedMouseScroll>>,
    mut pending: Local<(Option<Dial>, f32)>,
    mut out: MessageWriter<RoasterCommand>,
) {
    let Some(knob) = knob else { return };
    // A held knob keeps the mouse even when the pointer slides off it.
    let Some(dial) = knob.held.or(knob.over) else {
        *pending = (None, 0.0);
        return;
    };
    if pending.0 != Some(dial) {
        *pending = (Some(dial), 0.0);
    }
    if knob.held.is_some()
        && let Some(m) = motion
    {
        pending.1 += (m.delta.x - m.delta.y) * DRAG_PERCENT;
    }
    if let Some(s) = scroll {
        let lines = match s.unit {
            MouseScrollUnit::Line => s.delta.y,
            MouseScrollUnit::Pixel => s.delta.y / PIXELS_PER_LINE,
        };
        pending.1 += lines * DIAL_STEP;
    }
    let send = (pending.1 / SEND_STEP).trunc() * SEND_STEP;
    if send != 0.0 {
        pending.1 -= send;
        out.write(dial.by(send));
    }
}

/// Lights each dial's marks up to where its knob is, as it turns.
pub(super) fn light_ticks(
    lamps: Option<Res<TickLamps>>,
    knobs: Query<&Joint, Changed<Joint>>,
    mut ticks: Query<(&KnobTick, &mut MeshMaterial3d<StandardMaterial>)>,
) {
    let Some(lamps) = lamps else { return };
    for joint in &knobs {
        let Kind::Knob(dial) = joint.kind() else {
            continue;
        };
        let Some(pair) = &lamps.0[dial.index()] else {
            continue;
        };
        for (tick, mut material) in &mut ticks {
            if tick.dial != dial {
                continue;
            }
            let want = &pair[usize::from(tick_lit(tick.at, joint.value * 100.0))];
            if material.0 != *want {
                material.0 = want.clone();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::picking::backend::HitData;
    use bevy::picking::pointer::PointerId;

    #[derive(Resource, Default)]
    struct Sent(Vec<RoasterCommand>);

    fn collect(mut r: MessageReader<RoasterCommand>, mut s: ResMut<Sent>) {
        s.0.extend(r.read().copied());
    }

    fn input_app() -> App {
        let mut app = App::new();
        app.init_resource::<KnobPointer>()
            .init_resource::<AccumulatedMouseMotion>()
            .init_resource::<AccumulatedMouseScroll>()
            .init_resource::<Sent>()
            .add_message::<RoasterCommand>()
            .add_systems(Update, (knob_input, collect).chain());
        app
    }

    /// One frame with the pointer state, mouse travel and wheel; what was sent.
    fn frame(
        app: &mut App,
        over: Option<Dial>,
        held: Option<Dial>,
        drag: Vec2,
        wheel: (MouseScrollUnit, f32),
    ) -> Vec<RoasterCommand> {
        *app.world_mut().resource_mut::<KnobPointer>() = KnobPointer { over, held };
        app.world_mut()
            .resource_mut::<AccumulatedMouseMotion>()
            .delta = drag;
        let mut s = app.world_mut().resource_mut::<AccumulatedMouseScroll>();
        s.unit = wheel.0;
        s.delta = Vec2::new(0.0, wheel.1);
        app.world_mut().resource_mut::<Sent>().0.clear();
        app.update();
        app.world().resource::<Sent>().0.clone()
    }

    const NONE: (MouseScrollUnit, f32) = (MouseScrollUnit::Line, 0.0);

    #[test]
    fn dragging_a_held_knob_sends_its_command() {
        use RoasterCommand::*;
        let mut app = input_app();
        let gas = Some(Dial::Gas);
        // Up (negative y) and right raise; the pointer may have left the knob.
        let sent = frame(&mut app, None, gas, Vec2::new(0.0, -20.0), NONE);
        assert_eq!(sent, [GasBy(10.0)]);
        let sent = frame(&mut app, None, gas, Vec2::new(-8.0, 0.0), NONE);
        assert_eq!(sent, [GasBy(-4.0)]);
        let air = Some(Dial::Air);
        let sent = frame(&mut app, air, air, Vec2::new(6.0, 0.0), NONE);
        assert_eq!(sent, [AirBy(3.0)]);
    }

    #[test]
    fn a_slow_drag_adds_up_to_whole_percent_steps() {
        let mut app = input_app();
        let gas = Some(Dial::Gas);
        let mut sent = Vec::new();
        for _ in 0..8 {
            sent.extend(frame(&mut app, gas, gas, Vec2::new(0.5, 0.0), NONE));
        }
        // 4 px = 2%, never in a step too small for Auto roast to notice.
        assert_eq!(sent, [RoasterCommand::GasBy(1.0); 2]);
    }

    #[test]
    fn hovering_without_a_press_does_not_turn_it() {
        let mut app = input_app();
        let sent = frame(&mut app, Some(Dial::Gas), None, Vec2::new(40.0, 0.0), NONE);
        assert!(sent.is_empty());
        let sent = frame(&mut app, None, None, Vec2::new(40.0, 0.0), (NONE.0, 3.0));
        assert!(sent.is_empty(), "and the wheel elsewhere does nothing");
    }

    #[test]
    fn scrolling_over_a_knob_steps_it() {
        use MouseScrollUnit::{Line, Pixel};
        use RoasterCommand::*;
        let mut app = input_app();
        let air = Some(Dial::Air);
        let sent = frame(&mut app, air, None, Vec2::ZERO, (Line, 1.0));
        assert_eq!(sent, [AirBy(DIAL_STEP)]);
        let sent = frame(&mut app, air, None, Vec2::ZERO, (Line, -2.0));
        assert_eq!(sent, [AirBy(-2.0 * DIAL_STEP)]);
        let sent = frame(&mut app, air, None, Vec2::ZERO, (Pixel, 40.0));
        assert_eq!(sent, [AirBy(DIAL_STEP)]);
    }

    #[test]
    fn commands_clamp_at_the_ends() {
        let mut c = RoasterControls::default();
        c.apply(Dial::Gas.by(-30.0));
        assert_eq!(c.gas, 0.0);
        c.apply(Dial::Air.by(900.0));
        assert_eq!(Dial::Air.value(&c), 100.0);
    }

    #[test]
    fn marks_light_up_to_the_value() {
        assert!(!tick_lit(0.0, 0.0), "nothing lit when off");
        assert!(tick_lit(0.0, 10.0) && tick_lit(10.0, 10.0) && !tick_lit(20.0, 10.0));
        assert!(tick_lit(100.0, 100.0) && !tick_lit(100.0, 95.0));
    }

    #[test]
    fn the_pointer_finds_a_dial_through_its_meshes_and_keeps_a_press() {
        let mut app = App::new();
        app.init_resource::<KnobPointer>()
            .init_resource::<HoverMap>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_systems(Update, track_knobs);
        let dial = app.world_mut().spawn(KnobDial(Dial::Air)).id();
        let knob = app.world_mut().spawn(ChildOf(dial)).id();
        let cap = app.world_mut().spawn(ChildOf(knob)).id();
        let panel = app.world_mut().spawn(Node::default()).id();
        let hover = |app: &mut App, hits: &[Entity]| {
            let mut map = app.world_mut().resource_mut::<HoverMap>();
            map.0.clear();
            let entry = map.0.entry(PointerId::Mouse).or_default();
            for &e in hits {
                entry.insert(e, HitData::new(e, 0.0, None, None));
            }
        };
        let state = |app: &App| {
            let k = app.world().resource::<KnobPointer>();
            (k.over, k.held)
        };
        let air = Some(Dial::Air);
        hover(&mut app, &[cap]);
        app.update();
        assert_eq!(state(&app), (air, None));
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        app.update();
        assert_eq!(state(&app), (air, air));
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .clear_just_pressed(MouseButton::Left);
        hover(&mut app, &[]);
        app.update();
        assert_eq!(state(&app), (None, air), "held after sliding off");
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .release(MouseButton::Left);
        app.update();
        assert_eq!(state(&app), (None, None));
        hover(&mut app, &[panel, cap]);
        app.update();
        assert_eq!(state(&app), (None, None), "a panel blocks");
    }
}
