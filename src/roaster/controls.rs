//! Working controls for the roaster: one state resource, a command message
//! that changes it, eased animation of every moving part, mouse picking,
//! keyboard shortcuts and lit console buttons.
//!
//! The roast-cycle simulation should *send* [`RoasterCommand`]s and *read*
//! [`RoasterControls`]; it should never move the parts itself.

use super::knobs::{self, Dial, KnobTick};
use super::parts::{KNOB_TICKS, knob_angle};
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::picking::mesh_picking::MeshPickingPlugin;
use bevy::prelude::*;
use std::collections::HashMap;

/// The single source of truth for what the roaster's moving parts are doing.
///
/// Every field is the *commanded* state; the parts ease toward it over a
/// fraction of a second, so the visuals lag the resource slightly.
/// - `hopper_gate_open`: the hopper's sliding gate is pulled out (beans may drop).
/// - `discharge_gate_open`: the discharge door below the drum is swung open.
/// - `trier_out`: the sampling trier is pulled out of the drum.
/// - `drum_running` / `agitator_running`: the drum / cooling-pan stirrer motors are on.
///
/// - `gas` / `air`: burner output and drum airflow, 0 to 100 percent. They steer the
///   heat model (`game::ThermalModel`) and turn the two console knobs (`knobs.rs`).
///
/// Default (and after [`RoasterCommand::Reset`]): motors on, gates closed,
/// trier in, burner off, airflow at half.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct RoasterControls {
    pub hopper_gate_open: bool,
    pub discharge_gate_open: bool,
    pub trier_out: bool,
    pub drum_running: bool,
    pub agitator_running: bool,
    pub gas: f32,
    pub air: f32,
}

/// Percent the gas and airflow keys move the dial by.
pub const DIAL_STEP: f32 = 5.0;
/// Where gas and airflow start (and return to on a reset).
pub const DEFAULT_GAS: f32 = 0.0;
pub const DEFAULT_AIR: f32 = 50.0;

impl Default for RoasterControls {
    fn default() -> Self {
        Self {
            hopper_gate_open: false,
            discharge_gate_open: false,
            trier_out: false,
            drum_running: true,
            agitator_running: true,
            gas: DEFAULT_GAS,
            air: DEFAULT_AIR,
        }
    }
}

/// A request to change [`RoasterControls`]. Send with `MessageWriter`.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub enum RoasterCommand {
    ToggleHopperGate,
    ToggleDischarge,
    ToggleTrier,
    ToggleDrum,
    ToggleAgitator,
    /// Stops the drum and agitator and closes both gates. The trier is left alone.
    EmergencyStop,
    /// Back to the startup state (see [`RoasterControls`]).
    Reset,
    /// Burner output in percent (clamped to 0..=100; NaN is ignored).
    SetGas(f32),
    /// Drum airflow in percent (clamped to 0..=100; NaN is ignored).
    SetAir(f32),
    /// Moves the burner dial by this many percent.
    GasBy(f32),
    /// Moves the airflow dial by this many percent.
    AirBy(f32),
}

fn dial(old: f32, new: f32) -> f32 {
    if new.is_nan() {
        old
    } else {
        new.clamp(0.0, 100.0)
    }
}

impl RoasterControls {
    /// Applies one command. Pure, so it is unit-tested.
    pub fn apply(&mut self, cmd: RoasterCommand) {
        match cmd {
            RoasterCommand::ToggleHopperGate => self.hopper_gate_open ^= true,
            RoasterCommand::ToggleDischarge => self.discharge_gate_open ^= true,
            RoasterCommand::ToggleTrier => self.trier_out ^= true,
            RoasterCommand::ToggleDrum => self.drum_running ^= true,
            RoasterCommand::ToggleAgitator => self.agitator_running ^= true,
            RoasterCommand::EmergencyStop => {
                self.drum_running = false;
                self.agitator_running = false;
                self.hopper_gate_open = false;
                self.discharge_gate_open = false;
            }
            RoasterCommand::Reset => *self = Self::default(),
            RoasterCommand::SetGas(v) => self.gas = dial(self.gas, v),
            RoasterCommand::SetAir(v) => self.air = dial(self.air, v),
            RoasterCommand::GasBy(d) => self.gas = dial(self.gas, self.gas + d),
            RoasterCommand::AirBy(d) => self.air = dial(self.air, self.air + d),
        }
    }
}

const AGITATOR_SPEED: f32 = 0.9; // rad/s

/// Total angle the agitator has turned since startup (radians, only grows
/// while it runs; the arm positions are this plus the arms' rest yaw). The
/// beans read it so they move with the real arms, not a separate clock.
#[derive(Resource, Default, Clone, Copy, Debug)]
pub struct AgitatorAngle(pub f32);
const DRUM_SPEED: f32 = 1.4; // rad/s
/// Spring rate (1/s) for gates and trier: ~0.5 s to settle.
const JOINT_OMEGA: f32 = 10.0;
/// A joint this close to its target (progress, and per second) counts as settled.
const JOINT_SETTLED: f32 = 1e-4;
/// Spring rate for motor run-up and run-down: ~2 s.
const MOTOR_OMEGA: f32 = 2.5;
const PRESS_DEPTH: f32 = 0.004;
const PRESS_TIME: f32 = 0.15;
/// Mouse travel (px) above which a press-release is a drag, not a click.
const DRAG_LIMIT: f32 = 6.0;

/// Critically damped step of `x` (velocity `v`) toward `target`; no overshoot.
pub fn smooth_damp(x: f32, v: f32, target: f32, omega: f32, dt: f32) -> (f32, f32) {
    let e = (-omega * dt).exp();
    let change = x - target;
    let temp = (v + omega * change) * dt;
    ((target + (change + temp) * e), (v - omega * temp) * e)
}

/// What a joint does as its progress goes 0 (closed/in) to 1 (open/out).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// Gate slides out sideways along +X.
    HopperGate,
    /// Door swings outward and down about its top hinge.
    DischargeGate,
    /// Trier slides out along its own axis (+Z).
    Trier,
    /// Rotary selector turns when the hopper gate opens.
    Selector,
    /// A console knob: its progress is the gas or airflow as a fraction.
    Knob(Dial),
}

impl Kind {
    fn target(self, c: &RoasterControls) -> f32 {
        let on = match self {
            Kind::Knob(d) => return d.value(c) / 100.0,
            Kind::HopperGate | Kind::Selector => c.hopper_gate_open,
            Kind::DischargeGate => c.discharge_gate_open,
            Kind::Trier => c.trier_out,
        };
        if on { 1.0 } else { 0.0 }
    }

    fn pose(self, rest: &Transform, p: f32) -> Transform {
        let mut t = *rest;
        match self {
            Kind::HopperGate => t.translation.x += 0.05 * p,
            Kind::DischargeGate => t.rotation = rest.rotation * Quat::from_rotation_x(-1.3 * p),
            Kind::Trier => t.translation.z += 0.12 * p,
            Kind::Selector => t.rotation = rest.rotation * Quat::from_rotation_z(-0.9 * p),
            Kind::Knob(_) => {
                t.rotation = rest.rotation * Quat::from_rotation_z(knob_angle(p * 100.0))
            }
        }
        t
    }
}

/// Transform a part had when spawned.
#[derive(Component)]
struct Rest(Transform);

/// Eased progress of a joint.
#[derive(Component)]
pub(super) struct Joint {
    kind: Kind,
    pub(super) value: f32,
    vel: f32,
}

impl Joint {
    pub(super) fn kind(&self) -> Kind {
        self.kind
    }
}

/// Current angular speed of a spinning part.
#[derive(Component)]
pub(super) struct Rotor {
    speed: f32,
    vel: f32,
}

/// Brief push-in of a clicked button; `t` is seconds since the click.
#[derive(Component)]
struct Press(f32);

/// Per-button material so only this button's green cap lights up.
#[derive(Component)]
struct Lamp {
    material: Handle<StandardMaterial>,
    off: LinearRgba,
}

/// Remembers the original material while a part is highlighted.
#[derive(Component)]
struct Unhovered(Handle<StandardMaterial>);

#[derive(Resource, Default)]
struct HighlightCache(HashMap<AssetId<StandardMaterial>, Handle<StandardMaterial>>);

/// Mouse travel since the left button went down.
#[derive(Resource, Default)]
struct DragGuard(f32);

pub struct ControlsPlugin;

impl Plugin for ControlsPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<MeshPickingPlugin>() {
            app.add_plugins(MeshPickingPlugin);
        }
        app.init_resource::<RoasterControls>()
            .init_resource::<DialKeys>()
            .init_resource::<AgitatorAngle>()
            .init_resource::<HighlightCache>()
            .init_resource::<DragGuard>()
            .add_message::<RoasterCommand>()
            .add_systems(PostStartup, setup_controls)
            .add_plugins(knobs::KnobsPlugin)
            .add_systems(
                Update,
                (
                    track_drag,
                    keyboard.after(super::shared::ClaimKeys),
                    knobs::knob_input,
                    apply_commands,
                    (drive_joints, drive_rotors, light_lamps, animate_press),
                    knobs::light_ticks,
                )
                    .chain(),
            );
    }
}

fn track_drag(
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    mut guard: ResMut<DragGuard>,
) {
    if buttons.just_pressed(MouseButton::Left) {
        guard.0 = 0.0;
    }
    if buttons.pressed(MouseButton::Left) {
        guard.0 += motion.delta.length();
    }
}

/// The part toggles' keys, in the order hopper gate, discharge gate, trier, drum,
/// agitator. The digits `1`-`5` are the station keys (`station.rs`), so these are
/// letters that clash with no other key (`F B L R T G` views, `H`, `S`, `P`).
pub const PART_KEYS: [(KeyCode, RoasterCommand); 5] = [
    (KeyCode::KeyZ, RoasterCommand::ToggleHopperGate),
    (KeyCode::KeyX, RoasterCommand::ToggleDischarge),
    (KeyCode::KeyC, RoasterCommand::ToggleTrier),
    (KeyCode::KeyV, RoasterCommand::ToggleDrum),
    (KeyCode::KeyN, RoasterCommand::ToggleAgitator),
];

/// The gas and airflow keys (arrow keys): up and down move the burner, right and left
/// the airflow, by [`DIAL_STEP`] percent. Free of every other key in the table.
pub const DIAL_KEYS: [(KeyCode, RoasterCommand); 4] = [
    (KeyCode::ArrowUp, RoasterCommand::GasBy(DIAL_STEP)),
    (KeyCode::ArrowDown, RoasterCommand::GasBy(-DIAL_STEP)),
    (KeyCode::ArrowRight, RoasterCommand::AirBy(DIAL_STEP)),
    (KeyCode::ArrowLeft, RoasterCommand::AirBy(-DIAL_STEP)),
];

/// Whether the arrow keys turn the dials. A station that borrows the arrows (the
/// Cupping tray, while the game is played) switches it off.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DialKeys(pub bool);

impl Default for DialKeys {
    fn default() -> Self {
        Self(true)
    }
}

fn keyboard(
    keys: Res<ButtonInput<KeyCode>>,
    dials: Res<DialKeys>,
    mut out: MessageWriter<RoasterCommand>,
) {
    use RoasterCommand::*;
    for (key, cmd) in PART_KEYS
        .into_iter()
        .chain(DIAL_KEYS.into_iter().filter(|_| dials.0))
        .chain([(KeyCode::Space, EmergencyStop), (KeyCode::Backspace, Reset)])
    {
        if keys.just_pressed(key) {
            out.write(cmd);
        }
    }
}

pub(super) fn apply_commands(
    mut reader: MessageReader<RoasterCommand>,
    mut c: ResMut<RoasterControls>,
) {
    for cmd in reader.read() {
        c.apply(*cmd);
    }
}

fn drive_joints(
    time: Res<Time>,
    c: Res<RoasterControls>,
    mut q: Query<(&mut Joint, &Rest, &mut Transform)>,
) {
    let dt = time.delta_secs().min(0.1);
    for (mut j, rest, mut t) in &mut q {
        let target = j.kind.target(&c);
        if j.value == target && j.vel == 0.0 {
            continue; // at rest: the Transform already shows this pose
        }
        let (mut v, mut vel) = smooth_damp(j.value, j.vel, target, JOINT_OMEGA, dt);
        if (v - target).abs() < JOINT_SETTLED && vel.abs() < JOINT_SETTLED {
            (v, vel) = (target, 0.0); // snap the last hair of the exponential tail
        }
        (j.value, j.vel) = (v, vel);
        *t = j.kind.pose(&rest.0, v);
    }
}

pub(super) type RotorItem = (&'static mut Rotor, &'static mut Transform);

pub(super) fn drive_rotors(
    time: Res<Time>,
    c: Res<RoasterControls>,
    mut angle: ResMut<AgitatorAngle>,
    mut drum: Query<RotorItem, (With<Drum>, Without<Agitator>)>,
    mut agitator: Query<RotorItem, (With<Agitator>, Without<Drum>)>,
) {
    let dt = time.delta_secs().min(0.1);
    let step = |r: &mut Rotor, on: bool, max: f32| {
        let target = if on { max } else { 0.0 };
        (r.speed, r.vel) = smooth_damp(r.speed, r.vel, target, MOTOR_OMEGA, dt);
        r.speed * dt
    };
    for (mut r, mut t) in &mut drum {
        let a = step(&mut r, c.drum_running, DRUM_SPEED);
        t.rotate_z(a);
        t.rotation = t.rotation.normalize();
    }
    for (mut r, mut t) in &mut agitator {
        let a = step(&mut r, c.agitator_running, AGITATOR_SPEED);
        t.rotate_y(a);
        t.rotation = t.rotation.normalize();
        angle.0 += a;
    }
}

fn light_lamps(
    c: Res<RoasterControls>,
    q: Query<(&ConsoleButton, &Lamp)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if !c.is_changed() {
        return;
    }
    for (button, lamp) in &q {
        let on = match button.0 {
            1 => c.drum_running,
            2 => c.agitator_running,
            _ => c.discharge_gate_open,
        };
        if let Some(m) = materials.get_mut(&lamp.material) {
            m.emissive = if on {
                LinearRgba::rgb(0.3, 3.0, 0.6)
            } else {
                lamp.off
            };
        }
    }
}

fn animate_press(
    time: Res<Time>,
    mut commands: Commands,
    mut q: Query<(Entity, &mut Press, &Rest, &mut Transform)>,
) {
    for (e, mut p, rest, mut t) in &mut q {
        p.0 += time.delta_secs();
        *t = rest.0;
        t.translation += Vec3::NEG_Z * PRESS_DEPTH * press_curve(p.0);
        if p.0 >= PRESS_TIME {
            *t = rest.0;
            commands.entity(e).remove::<Press>();
        }
    }
}

/// 0 → 1 → 0 over [`PRESS_TIME`].
fn press_curve(t: f32) -> f32 {
    (std::f32::consts::PI * (t / PRESS_TIME).clamp(0.0, 1.0)).sin()
}

#[allow(clippy::type_complexity)]
/// Click handler: sends `cmd` (and pushes `press` in) unless the mouse was dragged.
fn on_click(
    cmd: RoasterCommand,
    press: Option<Entity>,
) -> impl FnMut(
    On<Pointer<Click>>,
    Res<DragGuard>,
    Res<crate::ui::UiPointer>,
    MessageWriter<RoasterCommand>,
    Commands,
) {
    move |click, guard, ui, mut out, mut commands| {
        // A press that began on a panel or button is the UI's, not the machine's.
        if click.button != PointerButton::Primary || guard.0 > DRAG_LIMIT || ui.press_on_ui {
            return;
        }
        out.write(cmd);
        if let Some(e) = press {
            commands.entity(e).insert(Press(0.0));
        }
    }
}

/// Swaps every mesh under `root` to a brightened copy of its material.
fn highlight(
    root: Entity,
    on: bool,
    children: &Query<&Children>,
    mats: &mut Query<(&mut MeshMaterial3d<StandardMaterial>, Option<&Unhovered>)>,
    cache: &mut HighlightCache,
    assets: &mut Assets<StandardMaterial>,
    commands: &mut Commands,
) {
    for e in children.iter_descendants(root).chain([root]) {
        let Ok((mut m, orig)) = mats.get_mut(e) else {
            continue;
        };
        if on && orig.is_none() {
            let base = m.0.clone();
            let lit = cache
                .0
                .entry(base.id())
                .or_insert_with(|| {
                    let mut copy = assets.get(&base).cloned().unwrap_or_default();
                    copy.emissive += LinearRgba::rgb(0.35, 0.28, 0.08);
                    assets.add(copy)
                })
                .clone();
            commands.entity(e).insert(Unhovered(base));
            m.0 = lit;
        } else if !on && let Some(Unhovered(base)) = orig {
            m.0 = base.clone();
            commands.entity(e).remove::<Unhovered>();
        }
    }
}

fn hoverable(commands: &mut Commands, e: Entity) {
    hoverable_as(commands, e, e);
}

/// Hovering anything under `e` highlights the meshes under `lit`.
fn hoverable_as(commands: &mut Commands, e: Entity, lit: Entity) {
    commands
        .entity(e)
        .observe(
            move |_: On<Pointer<Over>>,
                  children: Query<&Children>,
                  mut mats: Query<(&mut MeshMaterial3d<StandardMaterial>, Option<&Unhovered>)>,
                  mut cache: ResMut<HighlightCache>,
                  mut assets: ResMut<Assets<StandardMaterial>>,
                  mut commands: Commands| {
                highlight(
                    lit,
                    true,
                    &children,
                    &mut mats,
                    &mut cache,
                    &mut assets,
                    &mut commands,
                )
            },
        )
        .observe(
            move |_: On<Pointer<Out>>,
                  children: Query<&Children>,
                  mut mats: Query<(&mut MeshMaterial3d<StandardMaterial>, Option<&Unhovered>)>,
                  mut cache: ResMut<HighlightCache>,
                  mut assets: ResMut<Assets<StandardMaterial>>,
                  mut commands: Commands| {
                highlight(
                    lit,
                    false,
                    &children,
                    &mut mats,
                    &mut cache,
                    &mut assets,
                    &mut commands,
                )
            },
        );
}

/// Cooling-pan stirrer; spins about Y.
#[derive(Component)]
pub struct Agitator;
/// Roasting drum (hidden inside the hood); spins about its Z axis.
#[derive(Component)]
pub struct Drum;
/// Hopper sliding-gate lever pivot (the physics reads where the gate plate is).
#[derive(Component)]
pub struct HopperGate;
/// Console push button (1..=3) pivot: 1 drum, 2 agitator, 3 discharge.
#[derive(Component)]
pub struct ConsoleButton(pub u8);

/// Binds the spawned part tree to behaviour. **This `match` is the one place that
/// maps a part's node name to what it does** (rest pose, joint, rotor, marker
/// component, click and hover): to make a part movable, give its spec a named pivot
/// node in `parts.rs` and add its name here (and a `Kind` if it is a new joint).
fn setup_controls(
    mut commands: Commands,
    parts: Query<(Entity, &Name, &Transform)>,
    children: Query<&Children>,
    cap_materials: Query<&MeshMaterial3d<StandardMaterial>>,
    controls: Res<RoasterControls>,
    mut assets: ResMut<Assets<StandardMaterial>>,
) {
    use RoasterCommand::*;
    let by_name: HashMap<&str, Entity> = parts.iter().map(|(e, n, _)| (n.as_str(), e)).collect();
    let estop = by_name.get("EStopButton").copied();
    let mut lamps = knobs::TickLamps::default();
    for (e, name, tf) in &parts {
        let joint = |kind| Joint {
            kind,
            value: 0.0,
            vel: 0.0,
        };
        match name.as_str() {
            "HopperGate" => {
                commands
                    .entity(e)
                    .insert((Rest(*tf), joint(Kind::HopperGate), HopperGate))
                    .observe(on_click(ToggleHopperGate, None));
                hoverable(&mut commands, e);
            }
            "DischargeGate" => {
                commands
                    .entity(e)
                    .insert((Rest(*tf), joint(Kind::DischargeGate)))
                    .observe(on_click(ToggleDischarge, None));
                hoverable(&mut commands, e);
            }
            "Trier" => {
                commands
                    .entity(e)
                    .insert((Rest(*tf), joint(Kind::Trier)))
                    .observe(on_click(ToggleTrier, None));
                hoverable(&mut commands, e);
            }
            "Selector" => {
                commands
                    .entity(e)
                    .insert((Rest(*tf), joint(Kind::Selector)))
                    .observe(on_click(ToggleHopperGate, Some(e)));
                hoverable(&mut commands, e);
            }
            "EStopButton" | "EStopCollar" => {
                commands.entity(e).observe(on_click(EmergencyStop, estop));
                hoverable(&mut commands, e);
                if name.as_str() == "EStopButton" {
                    commands.entity(e).insert(Rest(*tf));
                }
            }
            "GasKnob" | "AirKnob" => {
                let d = if name.as_str() == "GasKnob" {
                    Dial::Gas
                } else {
                    Dial::Air
                };
                let kind = Kind::Knob(d);
                let value = kind.target(&controls);
                // Start on the commanded value: a joint at rest is not written.
                commands.entity(e).insert((
                    Rest(*tf),
                    Joint {
                        kind,
                        value,
                        vel: 0.0,
                    },
                    kind.pose(tf, value),
                ));
            }
            "GasDial" | "AirDial" => {
                let (d, knob) = if name.as_str() == "GasDial" {
                    (Dial::Gas, "GasKnob")
                } else {
                    (Dial::Air, "AirKnob")
                };
                commands.entity(e).insert(knobs::KnobDial(d));
                if let Some(&knob) = by_name.get(knob) {
                    hoverable_as(&mut commands, e, knob);
                }
            }
            n if n.starts_with("GasTick") || n.starts_with("AirTick") => {
                let d = if n.starts_with("Gas") {
                    Dial::Gas
                } else {
                    Dial::Air
                };
                let step = 100.0 / (KNOB_TICKS - 1) as f32;
                let Some((i, material)) =
                    n[7..].parse::<usize>().ok().zip(cap_materials.get(e).ok())
                else {
                    continue;
                };
                commands.entity(e).insert(KnobTick {
                    dial: d,
                    at: i as f32 * step,
                });
                lamps.add(d, &material.0, &mut assets);
            }
            "Drum" => {
                commands.entity(e).insert((
                    Drum,
                    Rotor {
                        speed: DRUM_SPEED,
                        vel: 0.0,
                    },
                ));
            }
            "Agitator" => {
                commands.entity(e).insert((
                    Agitator,
                    Rotor {
                        speed: AGITATOR_SPEED,
                        vel: 0.0,
                    },
                ));
            }
            "Button1" | "Button2" | "Button3" => {
                let (n, cmd) = match name.as_str() {
                    "Button1" => (1, ToggleDrum),
                    "Button2" => (2, ToggleAgitator),
                    _ => (3, ToggleDischarge),
                };
                commands
                    .entity(e)
                    .insert((Rest(*tf), ConsoleButton(n)))
                    .observe(on_click(cmd, Some(e)));
                // Give the green cap its own material so it can light up alone.
                for d in children.iter_descendants(e) {
                    let is_cap = parts
                        .get(d)
                        .is_ok_and(|(_, n, _)| n.as_str() == "ButtonGreen");
                    let Some(base) = cap_materials.get(d).ok().filter(|_| is_cap) else {
                        continue;
                    };
                    let mat = assets.get(&base.0).cloned().unwrap_or_default();
                    let off = mat.emissive;
                    let handle = assets.add(mat);
                    commands.entity(d).insert(MeshMaterial3d(handle.clone()));
                    commands.entity(e).insert(Lamp {
                        material: handle,
                        off,
                    });
                }
            }
            _ => {}
        }
    }
    commands.insert_resource(lamps);
}

#[cfg(test)]
mod tests {
    use super::*;
    use RoasterCommand::*;

    fn run(cmds: &[RoasterCommand]) -> RoasterControls {
        let mut c = RoasterControls::default();
        for &cmd in cmds {
            c.apply(cmd);
        }
        c
    }

    #[derive(Resource, Default)]
    struct Writes(bool);

    fn note_writes(q: Query<(), Changed<Transform>>, mut w: ResMut<Writes>) {
        w.0 = !q.is_empty();
    }

    #[test]
    fn joints_write_their_transform_only_while_moving() {
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                16,
            )))
            .init_resource::<RoasterControls>()
            .init_resource::<Writes>()
            .add_systems(Update, (drive_joints, note_writes).chain());
        let e = app
            .world_mut()
            .spawn((
                Joint {
                    kind: Kind::Trier,
                    value: 0.0,
                    vel: 0.0,
                },
                Rest(Transform::default()),
                Transform::default(),
            ))
            .id();
        let changed = |app: &mut App| {
            app.world_mut().resource_mut::<Writes>().0 = false;
            app.update();
            app.world().resource::<Writes>().0
        };
        app.update();
        assert!(!changed(&mut app), "a joint at rest is left alone");
        app.world_mut().resource_mut::<RoasterControls>().trier_out = true;
        assert!(changed(&mut app), "a commanded joint moves");
        for _ in 0..600 {
            app.update();
        }
        let j = app.world().entity(e).get::<Joint>().unwrap();
        assert_eq!((j.value, j.vel), (1.0, 0.0), "it settles exactly");
        assert!(!changed(&mut app), "and then stops writing");
        app.world_mut().resource_mut::<RoasterControls>().trier_out = false;
        assert!(changed(&mut app), "e-stop or reset moves it again");
    }

    #[test]
    fn rotor_rotation_stays_unit_length_over_many_steps() {
        let mut t = Transform::default();
        for i in 0..200_000 {
            t.rotate_z(0.0137 + (i % 7) as f32 * 1e-4);
            t.rotation = t.rotation.normalize();
        }
        assert!((t.rotation.length() - 1.0).abs() < 1e-5);
        assert!(t.rotation.is_normalized());
    }

    #[test]
    fn startup_state_is_motors_on_gates_closed() {
        let c = RoasterControls::default();
        assert!(c.drum_running && c.agitator_running);
        assert!(!c.hopper_gate_open && !c.discharge_gate_open && !c.trier_out);
    }

    #[test]
    fn toggles_flip_only_their_own_field() {
        let c = run(&[ToggleHopperGate, ToggleTrier]);
        assert!(c.hopper_gate_open && c.trier_out);
        assert!(!c.discharge_gate_open && c.drum_running && c.agitator_running);
        let c = run(&[ToggleDrum, ToggleAgitator, ToggleDischarge]);
        assert!(!c.drum_running && !c.agitator_running && c.discharge_gate_open);
        assert_eq!(run(&[ToggleDrum, ToggleDrum]), RoasterControls::default());
    }

    #[test]
    fn emergency_stop_stops_motors_and_closes_gates() {
        let c = run(&[
            ToggleHopperGate,
            ToggleDischarge,
            ToggleTrier,
            EmergencyStop,
        ]);
        assert!(!c.drum_running && !c.agitator_running);
        assert!(!c.hopper_gate_open && !c.discharge_gate_open);
        assert!(c.trier_out, "trier is left alone");
    }

    #[test]
    fn reset_restores_defaults() {
        let c = run(&[ToggleHopperGate, ToggleTrier, EmergencyStop, Reset]);
        assert_eq!(c, RoasterControls::default());
    }

    #[test]
    fn smooth_damp_reaches_target_without_overshoot() {
        for (from, to) in [(0.0, 1.0), (1.0, 0.0)] {
            let (mut x, mut v) = (from, 0.0);
            for step in 0..60 {
                (x, v) = smooth_damp(x, v, to, JOINT_OMEGA, 1.0 / 60.0);
                assert!((0.0..=1.0).contains(&x), "overshoot {x} at step {step}");
            }
            assert!((x - to).abs() < 0.01, "x = {x} after 1 s");
        }
    }

    #[test]
    fn smooth_damp_is_gradual() {
        let (x, _) = smooth_damp(0.0, 0.0, 1.0, JOINT_OMEGA, 1.0 / 60.0);
        assert!(x > 0.0 && x < 0.1, "first frame moved {x}");
    }

    #[test]
    fn closed_pose_is_the_rest_pose() {
        let rest = Transform::from_xyz(0.1, 0.2, 0.3);
        for k in [
            Kind::HopperGate,
            Kind::DischargeGate,
            Kind::Trier,
            Kind::Selector,
        ] {
            assert_eq!(k.pose(&rest, 0.0), rest);
            assert_ne!(k.pose(&rest, 1.0), rest);
        }
    }
}
