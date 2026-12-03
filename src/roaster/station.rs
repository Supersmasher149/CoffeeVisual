//! Station cameras: five fixed viewpoints (Buy, Roast, Bench, Cupping, Room), fly-overs
//! between them and a Photo mode that keeps the free orbit camera.
//!
//! Plain data first: [`framing`] is the table (focus, distance, yaw, pitch, lens of
//! each station) and [`route_control`] the path of a fly-over; both are unit-tested
//! without an app. The systems at the bottom drive the one `OrbitCamera` entity, so
//! HDR, bloom, tonemapping and the environment light carry over untouched.
//!
//! - In a station orbit and zoom are locked ([`CameraRig::locked`]); in Photo mode
//!   they work as before, along with the `F`/`B`/`L`/`R`/`T`/`G` views.
//! - Keys `1`-`5` jump to a station, `Tab` goes to the next, `P` toggles Photo mode. A
//!   [`StationRequest`] message does the same (the tabs send it); the
//!   [`StationAccess`] resource lets the later game state close stations.
//! - A move takes [`FLIGHT_SECS`], eased, on a path that depends only on the pair of
//!   viewpoints and goes round the machine. Any key or click lands it at once. With
//!   [`ReduceMotion`] it is a short dip to black instead. The HUD hides during a move.
//! - Bench, record and shots runs (`COFFEEVISUAL_BENCH` / `_RECORD` / `_SHOTS`) never
//!   fly or lock: the rig is disabled and stays in Photo mode.
//! - `COFFEEVISUAL_STATION=buy|roast|bench|cupping|room|photo` starts there (no
//!   flight); `COFFEEVISUAL_STATIONS=<dir>` saves a screenshot of every station, Photo
//!   mode and a strip of one fly-over (`flight_0.png` ..) and exits.
//!
//! The default start is Photo mode: the demo (free orbit, the 12x auto roast) stays
//! exactly as it was until the game flow exists and starts the game at a station.

use super::demo::{HeadlessTarget, OrbitCamera, capture};
use super::knobs::KnobPointer;
use crate::ui::UiSlots;
use bevy::prelude::*;
use std::f32::consts::PI;

/// Seconds of a fly-over, and of the dip to black with reduced motion.
pub const FLIGHT_SECS: f32 = 1.5;
pub const REDUCED_SECS: f32 = 0.4;
/// Field of view of the free (Photo) camera, as before.
pub const PHOTO_FOV: f32 = 40.0 * PI / 180.0;

/// The five places the game happens, in play order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Station {
    Buy,
    Roast,
    Bench,
    Cupping,
    Room,
}

impl Station {
    pub const ALL: [Station; 5] = [
        Self::Buy,
        Self::Roast,
        Self::Bench,
        Self::Cupping,
        Self::Room,
    ];

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Buy => "Buy",
            Self::Roast => "Roast",
            Self::Bench => "Bench",
            Self::Cupping => "Cupping",
            Self::Room => "Room",
        }
    }

    /// The digit key that jumps here.
    pub fn key(self) -> KeyCode {
        [
            KeyCode::Digit1,
            KeyCode::Digit2,
            KeyCode::Digit3,
            KeyCode::Digit4,
            KeyCode::Digit5,
        ][self.index()]
    }

    fn parse(raw: &str) -> Option<CameraMode> {
        let raw = raw.trim().to_ascii_lowercase();
        if raw == "photo" {
            return Some(CameraMode::Photo);
        }
        Self::ALL
            .into_iter()
            .find(|s| s.name().to_ascii_lowercase() == raw)
            .map(CameraMode::Station)
    }
}

/// Where the camera is: locked at a station, or free (Photo).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraMode {
    Station(Station),
    Photo,
}

/// Asks the camera to go to a station or to Photo mode. Tabs, keys and (later) the
/// game flow send it; [`StationAccess`] can refuse stations.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct StationRequest(pub CameraMode);

/// Which stations may be visited. Everything is open in the demo; while playing, the
/// game state (`game/plugin.rs`) closes the ones whose input is missing. Photo mode is
/// always allowed.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct StationAccess {
    pub open: [bool; 5],
}

impl Default for StationAccess {
    fn default() -> Self {
        Self { open: [true; 5] }
    }
}

impl StationAccess {
    pub fn allows(&self, mode: CameraMode) -> bool {
        match mode {
            CameraMode::Photo => true,
            CameraMode::Station(s) => self.open[s.index()],
        }
    }
}

/// The settings pop-up's "Reduce motion": a fly-over becomes a short fade.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReduceMotion(pub bool);

/// A viewpoint in orbit terms: the camera sits `radius` from `focus` at `yaw`
/// (0 = in front of the machine, looking toward -Z) and `pitch` above the horizon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OrbitPose {
    pub focus: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub radius: f32,
    /// Vertical field of view in radians. A small one is a long lens.
    pub fov: f32,
}

impl OrbitPose {
    pub fn eye(&self) -> Vec3 {
        self.focus
            + Vec3::new(
                self.yaw.sin() * self.pitch.cos(),
                self.pitch.sin(),
                self.yaw.cos() * self.pitch.cos(),
            ) * self.radius
    }

    /// Where a world point lands on a screen of `view` logical pixels.
    pub fn on_screen(&self, p: Vec3, view: Vec2) -> Vec2 {
        let camera = Transform::from_translation(self.eye()).looking_at(self.focus, Vec3::Y);
        let local = camera.compute_affine().inverse().transform_point3(p);
        let half = (self.fov / 2.0).tan() * -local.z;
        Vec2::new(
            view.x / 2.0 + local.x / half * view.y / 2.0,
            view.y / 2.0 - local.y / half * view.y / 2.0,
        )
    }

    /// The same view through the Photo lens: the camera moves along its line of
    /// sight so the subject keeps its size.
    pub fn as_photo(&self) -> Self {
        Self {
            radius: self.radius * (self.fov / 2.0).tan() / (PHOTO_FOV / 2.0).tan(),
            fov: PHOTO_FOV,
            ..*self
        }
    }
}

const fn deg(d: f32) -> f32 {
    d * PI / 180.0
}

/// The framing table. Metres; +Z toward the operator, back wall at z -2.3, left wall
/// at x -2.8.
///
/// Room uses a long-lens *perspective* (22 degrees, 15.6 m away) rather than an
/// orthographic projection: it reads as near-isometric (parallel lines nearly
/// parallel), but the lens blends smoothly with the other stations in a fly-over
/// (an ortho switch would pop), and the shadow cascades, bloom, fog and environment
/// light need no special case.
pub fn framing(s: Station) -> OrbitPose {
    let p = |focus: [f32; 3], yaw: f32, pitch: f32, radius: f32, fov: f32| OrbitPose {
        focus: Vec3::from_array(focus),
        yaw,
        pitch,
        radius,
        fov: deg(fov),
    };
    match s {
        // From high beside the machine, down on the pallets along the back wall, so the
        // prints of both lots on sale show left of the lot cards.
        Station::Buy => p([-1.0, 0.45, -1.45], 0.0, 0.80, 3.25, 42.0),
        // The operator's view: console and trier at the front, drum above, pan below.
        Station::Roast => p([-0.12, 1.25, 0.4], -0.16, 0.25, 2.8, 40.0),
        // From the front and above the bench, the scale in the middle.
        Station::Bench => p([2.25, 0.98, -1.85], 0.10, 0.55, 2.1, 40.0),
        // Close and low across the tray, along the bench from its right end.
        Station::Cupping => p([3.0, 0.95, -1.88], 0.95, 0.30, 1.1, 38.0),
        // The brick corner, near-isometric from high in the open corner: aimed right of
        // the machine, so the day summary on the right covers bare wall and floor.
        Station::Room => p([1.15, 0.75, -1.15], 0.78, 0.58, 15.6, 22.0),
    }
}

/// The things each framing must show (world points); the tests project them.
#[cfg(test)]
pub fn subjects(s: Station) -> Vec<Vec3> {
    match s {
        // Sacks of both lots: Colombia (the leaning one, the left pallet) and Brazil
        // (on top of the left pallet).
        Station::Buy => vec![
            Vec3::new(-1.22, 0.5, -0.94),
            Vec3::new(-2.3, 0.4, -1.48),
            Vec3::new(-1.88, 0.62, -1.92),
        ],
        // Console face, drum, trier.
        Station::Roast => vec![
            Vec3::new(-0.433, 0.98, 0.5),
            Vec3::new(0.0, 1.25, 0.4),
            Vec3::new(0.0, 1.16, 0.55),
        ],
        // Scale, bowl of beans and the retail bags.
        Station::Bench => vec![Vec3::new(1.75, 0.95, -1.86), Vec3::new(2.2, 1.0, -1.9)],
        // The tray with its six cups and a spoon.
        Station::Cupping => vec![
            Vec3::new(3.0, 0.93, -1.9),
            Vec3::new(2.86, 0.9, -1.72),
            Vec3::new(2.8, 0.93, -1.9),
            Vec3::new(3.2, 0.93, -1.9),
        ],
        // The machine, the bench and the pallets.
        Station::Room => vec![
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(2.25, 0.95, -1.9),
            Vec3::new(-2.0, 0.3, -1.7),
            Vec3::new(0.3, 2.4, -0.3),
        ],
    }
}

/// The machine with its cyclone, as an axis-aligned box fly-overs keep out of (a test
/// checks it contains the real parts).
pub const MACHINE_BOX: (Vec3, Vec3) = (Vec3::new(-0.7, 0.0, -0.85), Vec3::new(1.2, 2.45, 1.4));
/// How far a fly-over keeps from the box.
const CLEARANCE: f32 = 0.45;
/// The camera stays inside the room's two walls by this much.
const WALL_MARGIN: f32 = 0.35;

fn inside_box(p: Vec3, (lo, hi): (Vec3, Vec3), pad: f32) -> bool {
    p.cmpgt(lo - Vec3::splat(pad)).all() && p.cmplt(hi + Vec3::splat(pad)).all()
}

fn bezier(a: Vec3, c: Vec3, b: Vec3, s: f32) -> Vec3 {
    let u = 1.0 - s;
    a * (u * u) + c * (2.0 * u * s) + b * (s * s)
}

/// Whether the quadratic path through `c` enters the machine's box or leaves the room.
fn path_blocked(a: Vec3, c: Vec3, b: Vec3) -> bool {
    (0..=64).any(|i| {
        let p = bezier(a, c, b, i as f32 / 64.0);
        inside_box(p, MACHINE_BOX, CLEARANCE)
            || p.y < 0.25
            || p.x < crate::scenery::room::LEFT_X + WALL_MARGIN
            || p.z < crate::scenery::room::BACK_Z + WALL_MARGIN
    })
}

/// The control point of the fly-over between two camera positions. The straight
/// line when it is clear; otherwise a point out and above the machine on the side
/// the pair already lies. Depends only on the unordered pair, so the way back is
/// the same path reversed.
pub fn route_control(e0: Vec3, e1: Vec3) -> Vec3 {
    let key = |v: Vec3| (v.x.to_bits(), v.y.to_bits(), v.z.to_bits());
    let (a, b) = if key(e0) <= key(e1) {
        (e0, e1)
    } else {
        (e1, e0)
    };
    let mid = (a + b) / 2.0;
    if !path_blocked(a, mid, b) {
        return mid;
    }
    let (lo, hi) = MACHINE_BOX;
    let centre = Vec2::new((lo.x + hi.x) / 2.0, (lo.z + hi.z) / 2.0);
    let away = Vec2::new(mid.x, mid.z) - centre;
    let dir = if away.length() < 0.3 {
        Vec2::Y
    } else {
        away.normalize()
    };
    let mut best = mid;
    for out in [2.4_f32, 3.2, 4.2, 5.5, 7.5] {
        for lift in [0.0_f32, 0.8, 1.6, 2.8] {
            let c = Vec3::new(
                (centre.x + dir.x * out).max(crate::scenery::room::LEFT_X + WALL_MARGIN),
                mid.y.max(1.6) + lift,
                (centre.y + dir.y * out).max(crate::scenery::room::BACK_Z + WALL_MARGIN),
            );
            best = c;
            if !path_blocked(a, c, b) {
                return c;
            }
        }
    }
    best
}

fn smootherstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// A move in progress.
#[derive(Clone, Copy, Debug)]
struct Flight {
    from: OrbitPose,
    to: OrbitPose,
    control: Vec3,
    /// Linear progress 0..=1.
    t: f32,
    /// Frames since it began (a key pressed on the starting frame does not skip it).
    age: u32,
    reduced: bool,
    target: CameraMode,
}

impl Flight {
    fn new(from: OrbitPose, to: OrbitPose, target: CameraMode, reduced: bool) -> Self {
        Self {
            from,
            to,
            control: route_control(from.eye(), to.eye()),
            t: 0.0,
            age: 0,
            reduced,
            target,
        }
    }

    fn duration(&self) -> f32 {
        if self.reduced {
            REDUCED_SECS
        } else {
            FLIGHT_SECS
        }
    }

    /// Eye, look-at point and field of view at the current progress.
    fn pose(&self) -> (Vec3, Vec3, f32) {
        if self.reduced {
            let p = if self.t < 0.5 { &self.from } else { &self.to };
            return (p.eye(), p.focus, p.fov);
        }
        let s = smootherstep(self.t);
        (
            bezier(self.from.eye(), self.control, self.to.eye(), s),
            self.from.focus.lerp(self.to.focus, s),
            self.from.fov + (self.to.fov - self.from.fov) * s,
        )
    }

    /// Black overlay alpha for the reduced-motion dip.
    fn fade(&self) -> f32 {
        if self.reduced {
            ((0.5 - (self.t - 0.5).abs()) * 4.0).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

/// The camera's mode and any move in progress.
#[derive(Resource)]
pub struct CameraRig {
    pub mode: CameraMode,
    /// False in bench, record and shots runs: no flights, no lock.
    pub enabled: bool,
    last_station: Station,
    flight: Option<Flight>,
    /// Test and tour aid: freeze a flight's progress (set it with [`Self::set_progress`]).
    hold: bool,
}

impl CameraRig {
    pub(super) fn new(enabled: bool) -> Self {
        Self {
            mode: CameraMode::Photo,
            enabled,
            last_station: Station::Roast,
            flight: None,
            hold: false,
        }
    }

    /// Orbit and zoom are off: at a station, or on the way.
    pub fn locked(&self) -> bool {
        self.enabled && (matches!(self.mode, CameraMode::Station(_)) || self.flight.is_some())
    }

    pub fn flying(&self) -> bool {
        self.flight.is_some()
    }

    /// The tab to light: where the camera is going, or is.
    pub fn shown(&self) -> CameraMode {
        self.flight.map_or(self.mode, |f| f.target)
    }

    /// Where a request for "next station" goes: after the current one, skipping
    /// closed ones; from Photo mode, the first open station.
    pub fn next_station(&self, access: &StationAccess) -> Option<Station> {
        let from = match self.shown() {
            CameraMode::Station(s) => s.index() + 1,
            CameraMode::Photo => 0,
        };
        (0..5)
            .map(|i| Station::ALL[(from + i) % 5])
            .find(|s| access.open[s.index()])
    }

    /// The last station if it is still open, else the first open one after it.
    fn reopen(&self, access: &StationAccess) -> Option<Station> {
        (0..5)
            .map(|i| Station::ALL[(self.last_station.index() + i) % 5])
            .find(|s| access.open[s.index()])
    }

    fn set_mode(&mut self, mode: CameraMode) {
        self.mode = mode;
        if let CameraMode::Station(s) = mode {
            self.last_station = s;
        }
    }
}

fn current_pose(c: &OrbitCamera, proj: &Projection) -> OrbitPose {
    OrbitPose {
        focus: c.focus,
        yaw: c.yaw,
        pitch: c.pitch,
        radius: c.radius,
        fov: match proj {
            Projection::Perspective(p) => p.fov,
            _ => PHOTO_FOV,
        },
    }
}

fn apply_pose(c: &mut OrbitCamera, proj: &mut Projection, p: OrbitPose) {
    c.set_view(p.yaw, p.pitch, p.radius, p.focus);
    set_fov(proj, p.fov);
}

fn set_fov(proj: &mut Projection, fov: f32) {
    if let Projection::Perspective(p) = proj
        && p.fov != fov
    {
        p.fov = fov;
    }
}

/// Black full-screen overlay of the reduced-motion fade.
#[derive(Component)]
pub(super) struct FadeOverlay;

pub(super) fn add(app: &mut App) {
    let enabled = ![
        "COFFEEVISUAL_BENCH",
        "COFFEEVISUAL_RECORD",
        "COFFEEVISUAL_SHOTS",
    ]
    .iter()
    .any(|v| std::env::var_os(v).is_some_and(|x| !x.is_empty()));
    app.insert_resource(CameraRig::new(enabled))
        .init_resource::<StationAccess>()
        .init_resource::<ReduceMotion>()
        .add_message::<StationRequest>()
        .add_systems(Update, cutaway)
        .add_systems(
            Startup,
            (
                spawn_overlay,
                start_at_station.after(super::look::spawn_stage),
            ),
        );
    if let Ok(dir) = std::env::var("COFFEEVISUAL_STATIONS") {
        app.insert_resource(Tour::new(dir))
            .add_systems(Update, run_tour.after(fly));
    }
}

/// Hides the ceiling beams while the camera is above them at a station or on the way
/// (the same cutaway the one-sided walls give), so the Room view is not striped by them.
fn cutaway(
    rig: Res<CameraRig>,
    cams: Query<&Transform, With<OrbitCamera>>,
    mut beams: Query<(&Name, &mut Visibility)>,
    added: Query<(), Added<Name>>,
    mut last: Local<Option<bool>>,
) {
    let free = !rig.enabled || (rig.mode == CameraMode::Photo && !rig.flying());
    let above = cams
        .iter()
        .any(|t| t.translation.y > crate::scenery::room::BEAM_Y - 0.3);
    let hide = !free && above;
    if *last == Some(hide) && added.is_empty() {
        return;
    }
    *last = Some(hide);
    let want = if hide {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    for (name, mut v) in &mut beams {
        if name.as_str().starts_with("Beam") && *v != want {
            *v = want;
        }
    }
}

fn spawn_overlay(mut commands: Commands) {
    commands.spawn((
        FadeOverlay,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            display: Display::None,
            ..default()
        },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.0)),
        GlobalZIndex(8),
        Pickable::IGNORE,
    ));
}

/// `COFFEEVISUAL_STATION=<name>`: start locked at a station (no flight).
fn start_at_station(
    mut rig: ResMut<CameraRig>,
    mut cams: Query<(&mut OrbitCamera, &mut Projection)>,
) {
    let Some(mode) = std::env::var("COFFEEVISUAL_STATION")
        .ok()
        .and_then(|v| Station::parse(&v))
    else {
        return;
    };
    if !rig.enabled {
        return;
    }
    jump(&mut rig, &mut cams, mode);
}

/// Goes to `mode` at once, without a flight.
fn jump(
    rig: &mut CameraRig,
    cams: &mut Query<(&mut OrbitCamera, &mut Projection)>,
    mode: CameraMode,
) {
    rig.flight = None;
    for (mut c, mut proj) in cams.iter_mut() {
        let pose = match mode {
            CameraMode::Station(s) => framing(s),
            CameraMode::Photo => current_pose(&c, &proj).as_photo(),
        };
        apply_pose(&mut c, &mut proj, pose);
    }
    rig.set_mode(mode);
}

/// What the keys ask for this frame.
fn wanted_mode(
    keys: &ButtonInput<KeyCode>,
    rig: &CameraRig,
    access: &StationAccess,
) -> Option<CameraMode> {
    if let Some(s) = Station::ALL
        .into_iter()
        .find(|s| keys.just_pressed(s.key()))
    {
        return Some(CameraMode::Station(s));
    }
    if keys.just_pressed(KeyCode::Tab) {
        return rig.next_station(access).map(CameraMode::Station);
    }
    if keys.just_pressed(KeyCode::KeyP) {
        return Some(match rig.shown() {
            // Back to the last station, or the next open one if it has closed since.
            CameraMode::Photo => CameraMode::Station(rig.reopen(access)?),
            CameraMode::Station(_) => CameraMode::Photo,
        });
    }
    None
}

/// Requests, keys, skipping a flight and the view shortcuts. Runs before the orbit
/// input so a view key at a station has switched to Photo mode by then.
#[allow(clippy::too_many_arguments)]
pub(super) fn station_input(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    knob: Option<Res<KnobPointer>>,
    access: Res<StationAccess>,
    reduce: Res<ReduceMotion>,
    mut requests: MessageReader<StationRequest>,
    mut views: MessageReader<super::demo::CameraView>,
    mut rig: ResMut<CameraRig>,
    mut cams: Query<(&mut OrbitCamera, &mut Projection)>,
) {
    let asked: Vec<CameraMode> = requests.read().map(|r| r.0).collect();
    let view_asked = views.read().count() > 0
        || super::demo::CameraView::ALL
            .into_iter()
            .any(|v| keys.just_pressed(v.key()));
    if !rig.enabled {
        return;
    }
    // Any key or click lands the move at once (but not on the frame it began).
    // A press that takes hold of a console knob turns it; it does not skip.
    let on_knob = knob.is_some_and(|k| k.held.is_some());
    let pressed = keys.get_just_pressed().next().is_some()
        || mouse
            .get_just_pressed()
            .any(|&b| !(on_knob && b == MouseButton::Left));
    if let Some(f) = rig.flight
        && f.age > 0
        && pressed
    {
        let target = f.target;
        jump_to_pose(&mut rig, &mut cams, f.to, target);
    }
    // A view shortcut at a station switches to Photo mode first.
    if view_asked && rig.flight.is_none() && matches!(rig.mode, CameraMode::Station(_)) {
        jump(&mut rig, &mut cams, CameraMode::Photo);
    }
    let wanted = asked
        .last()
        .copied()
        .or_else(|| wanted_mode(&keys, &rig, &access));
    let Some(mode) = wanted else { return };
    if !access.allows(mode) || (rig.flight.is_none() && rig.mode == mode) {
        return;
    }
    // Land first, so a new move always starts from a settled pose.
    if let Some(f) = rig.flight {
        let target = f.target;
        jump_to_pose(&mut rig, &mut cams, f.to, target);
        if rig.mode == mode {
            return;
        }
    }
    for (c, proj) in &cams {
        let from = current_pose(c, proj);
        let to = match mode {
            CameraMode::Station(s) => framing(s),
            CameraMode::Photo => from.as_photo(),
        };
        if from.eye().distance(to.eye()) < 0.02
            && from.focus.distance(to.focus) < 0.02
            && (from.fov - to.fov).abs() < 0.001
        {
            rig.set_mode(mode);
            continue;
        }
        rig.flight = Some(Flight::new(from, to, mode, reduce.0));
    }
}

fn jump_to_pose(
    rig: &mut CameraRig,
    cams: &mut Query<(&mut OrbitCamera, &mut Projection)>,
    pose: OrbitPose,
    mode: CameraMode,
) {
    rig.flight = None;
    for (mut c, mut proj) in cams.iter_mut() {
        apply_pose(&mut c, &mut proj, pose);
    }
    rig.set_mode(mode);
}

/// Advances a flight, moves the camera along it, hides the HUD and draws the fade.
#[allow(clippy::too_many_arguments)]
pub(super) fn fly(
    time: Res<Time<Real>>,
    mut rig: ResMut<CameraRig>,
    mut cams: Query<(&mut OrbitCamera, &mut Projection, &mut Transform)>,
    slots: Option<Res<UiSlots>>,
    mut vis: Query<&mut Visibility>,
    mut overlay: Query<(&mut Node, &mut BackgroundColor), With<FadeOverlay>>,
) {
    let hold = rig.hold;
    let mut finished = None;
    let mut fade = 0.0;
    if let Some(f) = rig.flight.as_mut() {
        f.age += 1;
        if !hold {
            f.t += time.delta_secs().min(0.1) / f.duration();
        }
        fade = f.fade();
        if f.t >= 1.0 {
            finished = Some((f.to, f.target));
        } else {
            let (eye, look, fov) = f.pose();
            for (_, mut proj, mut tf) in &mut cams {
                *tf = Transform::from_translation(eye).looking_at(look, Vec3::Y);
                set_fov(&mut proj, fov);
            }
        }
    }
    if let Some((pose, mode)) = finished {
        rig.flight = None;
        for (mut c, mut proj, mut tf) in &mut cams {
            apply_pose(&mut c, &mut proj, pose);
            *tf = Transform::from_translation(pose.eye()).looking_at(pose.focus, Vec3::Y);
        }
        rig.set_mode(mode);
        fade = 0.0;
    }
    // HUD: hidden for the whole move.
    if let Some(slots) = slots {
        let want = if rig.flying() {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
        for e in [
            slots.top_left,
            slots.top_centre,
            slots.top_right,
            slots.bottom_centre,
        ] {
            if let Ok(mut v) = vis.get_mut(e)
                && *v != want
            {
                *v = want;
            }
        }
    }
    for (mut node, mut bg) in &mut overlay {
        let display = if fade > 0.0 {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
        bg.0 = Color::srgba(0.0, 0.0, 0.0, fade);
    }
}

impl CameraRig {
    /// Sets a held flight's progress (tour and tests).
    fn set_progress(&mut self, t: f32) {
        if let Some(f) = self.flight.as_mut() {
            f.t = t;
        }
    }
}

/// The station tour of `COFFEEVISUAL_STATIONS`: one screenshot per station and
/// Photo mode, then 25 frames of one fly-over (Roast to Bench).
#[derive(Resource)]
struct Tour {
    dir: String,
    frame: u32,
    steps: Vec<TourStep>,
}

#[derive(Clone, Copy)]
enum TourStep {
    Show(CameraMode),
    /// Photo mode at the demo's default view.
    ShowPhotoDefault,
    /// Start a held flight to this mode.
    Fly(CameraMode),
    /// Set the held flight's progress.
    Progress(f32),
    Shot(&'static str),
    /// Capture `flight_<n>.png`.
    FlightShot(u32),
    ToggleReduce,
}

impl Tour {
    fn new(dir: String) -> Self {
        use TourStep::*;
        let at = CameraMode::Station;
        let mut steps = Vec::new();
        for (s, name) in Station::ALL.into_iter().zip([
            "station_1_buy",
            "station_2_roast",
            "station_3_bench",
            "station_4_cupping",
            "station_5_room",
        ]) {
            steps.push(Show(at(s)));
            steps.push(Shot(name));
        }
        steps.push(ShowPhotoDefault);
        steps.push(Shot("photo"));
        steps.push(Show(at(Station::Roast)));
        steps.push(Fly(at(Station::Bench)));
        for k in 0..=FLIGHT_FRAMES {
            steps.push(Progress(k as f32 / FLIGHT_FRAMES as f32 * 0.999));
            steps.push(FlightShot(k));
        }
        steps.push(Show(at(Station::Roast)));
        steps.push(ToggleReduce);
        steps.push(Fly(at(Station::Bench)));
        steps.push(Progress(0.5));
        steps.push(Shot("reduced_motion_mid"));
        Self {
            dir,
            frame: 0,
            steps,
        }
    }
}

/// Screenshots of the fly-over (`flight_0.png` ..= `flight_<n>.png`).
const FLIGHT_FRAMES: u32 = 24;

/// Frames to let a step settle before the next one.
const TOUR_SETTLE: u32 = 45;

#[allow(clippy::too_many_arguments)]
fn run_tour(
    mut commands: Commands,
    tour: ResMut<Tour>,
    mut rig: ResMut<CameraRig>,
    mut reduce: ResMut<ReduceMotion>,
    mut cams: Query<(&mut OrbitCamera, &mut Projection)>,
    mut exit: MessageWriter<AppExit>,
    target: Option<Res<HeadlessTarget>>,
) {
    let tour = tour.into_inner();
    tour.frame += 1;
    const WARMUP: u32 = 120;
    if tour.frame < WARMUP {
        return;
    }
    let i = ((tour.frame - WARMUP) / TOUR_SETTLE) as usize;
    let phase = (tour.frame - WARMUP) % TOUR_SETTLE;
    let Some(&step) = tour.steps.get(i) else {
        if tour.frame > WARMUP + tour.steps.len() as u32 * TOUR_SETTLE + 240 {
            exit.write(AppExit::Success);
        }
        return;
    };
    if phase == 0 {
        match step {
            TourStep::Show(mode) => jump(&mut rig, &mut cams, mode),
            TourStep::ShowPhotoDefault => {
                jump(&mut rig, &mut cams, CameraMode::Photo);
                for (mut c, mut proj) in &mut cams {
                    let pose = OrbitPose {
                        focus: super::look::FOCUS,
                        yaw: 0.55,
                        pitch: 0.2,
                        radius: 5.8,
                        fov: PHOTO_FOV,
                    };
                    apply_pose(&mut c, &mut proj, pose);
                }
            }
            TourStep::Fly(mode) => {
                for (c, proj) in &cams {
                    let from = current_pose(c, proj);
                    let to = match mode {
                        CameraMode::Station(s) => framing(s),
                        CameraMode::Photo => from.as_photo(),
                    };
                    rig.flight = Some(Flight::new(from, to, mode, reduce.0));
                    rig.hold = true;
                }
            }
            TourStep::Progress(t) => rig.set_progress(t),
            TourStep::ToggleReduce => reduce.0 = !reduce.0,
            _ => {}
        }
    }
    if phase == TOUR_SETTLE - 12 {
        match step {
            TourStep::Shot(name) => {
                capture(
                    &mut commands,
                    target.as_deref(),
                    format!("{}/{name}.png", tour.dir),
                );
            }
            TourStep::FlightShot(k) => {
                capture(
                    &mut commands,
                    target.as_deref(),
                    format!("{}/flight_{k}.png", tour.dir),
                );
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenery::room::{BACK_Z, LEFT_X};

    const ASPECT: f32 = 16.0 / 9.0;

    /// Normalised device coordinates of `p` seen from the pose, and whether it is
    /// in front of the camera.
    fn project(pose: &OrbitPose, p: Vec3) -> (Vec2, bool) {
        let view = Transform::from_translation(pose.eye())
            .looking_at(pose.focus, Vec3::Y)
            .compute_affine()
            .inverse();
        let v = view.transform_point3(p);
        let h = (pose.fov / 2.0).tan();
        (
            Vec2::new(v.x / (-v.z * h * ASPECT), v.y / (-v.z * h)),
            v.z < 0.0,
        )
    }

    /// Whether the segment crosses the box (slab test).
    fn segment_hits(a: Vec3, b: Vec3, (lo, hi): (Vec3, Vec3)) -> bool {
        let d = b - a;
        let (mut t0, mut t1) = (0.0_f32, 1.0_f32);
        for axis in 0..3 {
            if d[axis].abs() < 1e-6 {
                if a[axis] < lo[axis] || a[axis] > hi[axis] {
                    return false;
                }
            } else {
                let (mut u, mut v) = (
                    (lo[axis] - a[axis]) / d[axis],
                    (hi[axis] - a[axis]) / d[axis],
                );
                if u > v {
                    std::mem::swap(&mut u, &mut v);
                }
                t0 = t0.max(u);
                t1 = t1.min(v);
                if t0 > t1 {
                    return false;
                }
            }
        }
        true
    }

    #[test]
    fn machine_box_contains_the_machine() {
        let (lo, hi) = crate::scenery::room::machine_bounds();
        let (blo, bhi) = MACHINE_BOX;
        assert!(
            blo.cmple(lo).all() && bhi.cmpge(hi).all(),
            "machine {lo} .. {hi} not inside {blo} .. {bhi}"
        );
        assert!(
            (lo - blo).max_element() < 0.6 && (bhi - hi).max_element() < 0.6,
            "box is much larger than the machine {lo} .. {hi}"
        );
    }

    #[test]
    fn every_framing_sees_its_subject() {
        for s in Station::ALL {
            let pose = framing(s);
            for p in subjects(s) {
                let (ndc, front) = project(&pose, p);
                assert!(front, "{s:?}: {p} is behind the camera");
                assert!(
                    ndc.x.abs() < 0.92 && ndc.y.abs() < 0.92,
                    "{s:?}: {p} lands at {ndc} (outside the view)"
                );
            }
        }
    }

    /// The console knobs are big enough to read and hit from the Roast camera, in
    /// front of it and not behind the cooling pan.
    #[test]
    fn the_roast_camera_can_read_and_reach_the_knobs() {
        let pose = framing(Station::Roast);
        let pan = (Vec3::new(-0.433, 0.72, 0.36), Vec3::new(0.433, 0.97, 1.23));
        for dial in ["GasDial", "AirDial"] {
            let world = crate::roaster::parts::world_of(dial);
            let centre = world.transform_point3(Vec3::ZERO);
            let (ndc, front) = project(&pose, centre);
            assert!(front && ndc.x.abs() < 0.8 && ndc.y.abs() < 0.7, "{ndc}");
            // The scale's width on a 1080-line screen.
            let left = project(&pose, world.transform_point3(Vec3::new(-0.037, 0.0, 0.0))).0;
            let right = project(&pose, world.transform_point3(Vec3::new(0.037, 0.0, 0.0))).0;
            let px = (right.x - left.x).abs() * 960.0;
            assert!(px > 32.0, "{dial} is only {px} px wide");
            for corner in [(-0.03, -0.03), (0.03, -0.03), (-0.03, 0.03), (0.03, 0.03)] {
                let p = world.transform_point3(Vec3::new(corner.0, corner.1, 0.02));
                // A square pan box is more than the round pan covers.
                let rim = |q: Vec3| (q.x * q.x + (q.z - 0.795).powi(2)).sqrt() < 0.4325;
                let eye = pose.eye();
                let blocked = (0..2000).any(|i| {
                    let q = eye.lerp(p, i as f32 / 2000.0);
                    rim(q) && q.y > pan.0.y && q.y < pan.1.y
                });
                assert!(!blocked, "the pan hides {dial} at {p}");
            }
        }
    }

    #[test]
    fn nothing_big_sits_between_the_camera_and_the_subject() {
        for s in Station::ALL {
            let pose = framing(s);
            let eye = pose.eye();
            assert!(
                !inside_box(eye, MACHINE_BOX, 0.1),
                "{s:?}: the camera is inside the machine"
            );
            // The machine is only a subject at Roast and Room.
            if matches!(s, Station::Roast | Station::Room) {
                continue;
            }
            for p in subjects(s) {
                assert!(
                    !segment_hits(eye, p, MACHINE_BOX),
                    "{s:?}: the machine hides {p}"
                );
            }
        }
    }

    #[test]
    fn sacks_and_cyclone_do_not_block_the_view() {
        // The camera looks over every sack and pallet at Buy, and no station camera
        // sits inside any of them.
        let props = crate::scenery::props::layout();
        for s in Station::ALL {
            let eye = framing(s).eye();
            for sack in &props.sacks {
                let b = crate::scenery::props::world_bounds(&sack.transform);
                assert!(!inside_box(eye, b, 0.05), "{s:?} camera inside a sack");
            }
        }
        // At Bench and Cupping the line to the subject clears every sack.
        for s in [Station::Bench, Station::Cupping] {
            let eye = framing(s).eye();
            for p in subjects(s) {
                for sack in &props.sacks {
                    let b = crate::scenery::props::world_bounds(&sack.transform);
                    assert!(!segment_hits(eye, p, b), "{s:?}: a sack hides {p}");
                }
            }
        }
    }

    #[test]
    fn no_station_camera_is_behind_a_wall() {
        for s in Station::ALL {
            let eye = framing(s).eye();
            assert!(
                eye.x > LEFT_X + WALL_MARGIN && eye.z > BACK_Z + WALL_MARGIN,
                "{s:?}: camera at {eye} is behind a one-sided wall"
            );
            assert!(eye.y > 0.3, "{s:?}: camera under the floor");
        }
    }

    #[test]
    fn station_cameras_do_not_zoom_in_through_the_bench_or_pallets() {
        // Bench stations keep above the bench top.
        for s in [Station::Bench, Station::Cupping] {
            assert!(framing(s).eye().y > crate::scenery::extras::BENCH_TOP + 0.2);
        }
    }

    #[test]
    fn the_room_lens_is_long() {
        assert!(framing(Station::Room).fov < deg(30.0));
        assert!(framing(Station::Room).radius >= 10.0);
        for s in [
            Station::Buy,
            Station::Roast,
            Station::Bench,
            Station::Cupping,
        ] {
            assert!(framing(s).fov >= deg(35.0));
        }
    }

    #[test]
    fn keys_and_names_line_up() {
        for (i, s) in Station::ALL.into_iter().enumerate() {
            assert_eq!(s.index(), i);
            assert_eq!(
                Station::parse(s.name()),
                Some(CameraMode::Station(s)),
                "{s:?}"
            );
        }
        assert_eq!(Station::parse(" PHOTO "), Some(CameraMode::Photo));
        assert_eq!(Station::parse("lab"), None);
    }

    /// Every ordered pair of stations, and each station to Photo and back.
    fn all_pairs() -> Vec<(OrbitPose, OrbitPose)> {
        let mut v = Vec::new();
        for a in Station::ALL {
            for b in Station::ALL {
                if a != b {
                    v.push((framing(a), framing(b)));
                }
            }
            v.push((framing(a), framing(a).as_photo()));
        }
        v
    }

    #[test]
    fn flights_route_round_the_machine_and_stay_in_the_room() {
        for (from, to) in all_pairs() {
            let flight = Flight::new(from, to, CameraMode::Photo, false);
            for i in 0..=100 {
                let mut f = flight;
                f.t = i as f32 / 100.0;
                let (eye, look, _) = f.pose();
                assert!(
                    !inside_box(eye, MACHINE_BOX, 0.1),
                    "path {from:?} -> {to:?} passes through the machine at {eye}"
                );
                assert!(eye.x > LEFT_X && eye.z > BACK_Z && eye.y > 0.1, "{eye}");
                assert!(look.is_finite() && eye.is_finite());
            }
        }
    }

    #[test]
    fn a_flight_is_the_same_path_both_ways_and_every_time() {
        for (from, to) in all_pairs() {
            let c = route_control(from.eye(), to.eye());
            assert_eq!(c, route_control(from.eye(), to.eye()));
            assert_eq!(c, route_control(to.eye(), from.eye()), "reverse differs");
        }
    }

    #[test]
    fn a_flight_starts_and_ends_exactly_on_its_poses() {
        let (from, to) = (framing(Station::Buy), framing(Station::Room));
        let mut f = Flight::new(from, to, CameraMode::Station(Station::Room), false);
        let (eye, look, fov) = f.pose();
        assert!(eye.distance(from.eye()) < 1e-4 && look.distance(from.focus) < 1e-4);
        assert!((fov - from.fov).abs() < 1e-6);
        f.t = 1.0;
        let (eye, look, fov) = f.pose();
        assert!(eye.distance(to.eye()) < 1e-4 && look.distance(to.focus) < 1e-4);
        assert!((fov - to.fov).abs() < 1e-6);
        // Eased: slow at both ends, quicker in the middle.
        let step = |t0: f32, t1: f32| {
            let (mut a, mut b) = (f, f);
            (a.t, b.t) = (t0, t1);
            a.pose().0.distance(b.pose().0)
        };
        assert!(step(0.0, 0.05) < step(0.45, 0.5));
        assert!(step(0.95, 1.0) < step(0.45, 0.5));
    }

    #[test]
    fn reduced_motion_cuts_at_the_dark_point() {
        let (from, to) = (framing(Station::Buy), framing(Station::Bench));
        let mut f = Flight::new(from, to, CameraMode::Station(Station::Bench), true);
        assert_eq!(f.duration(), REDUCED_SECS);
        assert_eq!(f.fade(), 0.0);
        f.t = 0.5;
        assert_eq!(f.fade(), 1.0, "fully dark at the cut");
        f.t = 0.49;
        assert!(f.pose().0.distance(from.eye()) < 1e-4);
        f.t = 0.51;
        assert!(f.pose().0.distance(to.eye()) < 1e-4);
    }

    #[test]
    fn photo_lens_keeps_the_subject_size() {
        let room = framing(Station::Room);
        let photo = room.as_photo();
        assert_eq!(photo.fov, PHOTO_FOV);
        let half = |p: &OrbitPose| p.radius * (p.fov / 2.0).tan();
        assert!((half(&room) - half(&photo)).abs() < 1e-3);
        assert_eq!(photo.focus, room.focus);
    }

    #[test]
    fn tab_goes_to_the_next_open_station() {
        let mut rig = CameraRig::new(true);
        let mut access = StationAccess::default();
        assert_eq!(rig.next_station(&access), Some(Station::Buy), "from photo");
        rig.set_mode(CameraMode::Station(Station::Roast));
        assert_eq!(rig.next_station(&access), Some(Station::Bench));
        rig.set_mode(CameraMode::Station(Station::Room));
        assert_eq!(rig.next_station(&access), Some(Station::Buy), "wraps");
        access.open[Station::Bench.index()] = false;
        rig.set_mode(CameraMode::Station(Station::Roast));
        assert_eq!(rig.next_station(&access), Some(Station::Cupping), "skips");
        assert!(!access.allows(CameraMode::Station(Station::Bench)));
        assert!(access.allows(CameraMode::Photo));
        access.open = [false; 5];
        assert_eq!(rig.next_station(&access), None);
    }

    #[test]
    fn p_skips_a_station_that_closed_meanwhile() {
        let mut access = StationAccess::default();
        let rig = CameraRig::new(true);
        assert_eq!(rig.reopen(&access), Some(Station::Roast));
        access.open[Station::Roast.index()] = false;
        access.open[Station::Bench.index()] = false;
        assert_eq!(rig.reopen(&access), Some(Station::Cupping));
    }

    #[test]
    fn the_rig_locks_at_stations_and_during_flights_unless_disabled() {
        let mut rig = CameraRig::new(true);
        assert!(!rig.locked(), "photo mode is free");
        rig.set_mode(CameraMode::Station(Station::Bench));
        assert!(rig.locked());
        rig.set_mode(CameraMode::Photo);
        rig.flight = Some(Flight::new(
            framing(Station::Buy),
            framing(Station::Roast),
            CameraMode::Station(Station::Roast),
            false,
        ));
        assert!(rig.locked() && rig.flying());
        assert_eq!(rig.shown(), CameraMode::Station(Station::Roast));
        let mut off = CameraRig::new(false);
        off.set_mode(CameraMode::Station(Station::Bench));
        assert!(!off.locked(), "bench, record and shots runs never lock");
    }

    /// An app with the camera, the rig and the station systems, no renderer.
    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_message::<super::super::demo::CameraView>();
        app.insert_resource(CameraRig::new(true))
            .init_resource::<StationAccess>()
            .init_resource::<ReduceMotion>()
            .add_message::<StationRequest>()
            .add_systems(Update, (station_input, fly).chain());
        let (yaw, pitch, radius) = (0.55, 0.2, 5.8);
        app.world_mut().spawn((
            OrbitCamera::new(crate::roaster::look::FOCUS, yaw, pitch, radius),
            Projection::Perspective(PerspectiveProjection {
                fov: PHOTO_FOV,
                ..default()
            }),
            Transform::default(),
        ));
        app.update();
        app
    }

    fn send(app: &mut App, mode: CameraMode) {
        app.world_mut().write_message(StationRequest(mode));
    }

    fn fov(app: &mut App) -> f32 {
        match app
            .world_mut()
            .query::<&Projection>()
            .single(app.world())
            .unwrap()
        {
            Projection::Perspective(p) => p.fov,
            _ => panic!(),
        }
    }

    #[test]
    fn a_request_starts_a_flight_that_lands_on_the_station() {
        let mut app = app();
        send(&mut app, CameraMode::Station(Station::Bench));
        app.update();
        assert!(app.world().resource::<CameraRig>().flying());
        app.world_mut()
            .resource_mut::<CameraRig>()
            .flight
            .as_mut()
            .unwrap()
            .t = 1.0;
        app.update();
        app.update();
        let rig = app.world().resource::<CameraRig>();
        assert!(!rig.flying());
        assert_eq!(rig.mode, CameraMode::Station(Station::Bench));
        assert!(rig.locked());
        assert!((fov(&mut app) - framing(Station::Bench).fov).abs() < 1e-5);
        let c = app
            .world_mut()
            .query::<&OrbitCamera>()
            .single(app.world())
            .unwrap();
        assert!(c.focus.distance(framing(Station::Bench).focus) < 1e-4);
    }

    #[test]
    fn closed_stations_are_refused_and_photo_is_not() {
        let mut app = app();
        app.world_mut().resource_mut::<StationAccess>().open[Station::Cupping.index()] = false;
        send(&mut app, CameraMode::Station(Station::Cupping));
        app.update();
        assert!(!app.world().resource::<CameraRig>().flying());
        assert_eq!(app.world().resource::<CameraRig>().mode, CameraMode::Photo);
    }

    #[test]
    fn a_key_press_lands_a_flight_but_not_on_the_frame_it_began() {
        let mut app = app();
        // Digit 2 starts the flight on this frame; the same press must not skip it.
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Digit2);
        app.update();
        assert!(app.world().resource::<CameraRig>().flying());
        // A later key lands it at once (and Digit4 asks for the next station).
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Space);
        app.update();
        let rig = app.world().resource::<CameraRig>();
        assert!(!rig.flying());
        assert_eq!(rig.mode, CameraMode::Station(Station::Roast));
    }

    #[test]
    fn a_press_on_a_knob_does_not_land_a_flight() {
        let mut app = app();
        app.insert_resource(KnobPointer {
            over: Some(crate::roaster::knobs::Dial::Gas),
            held: Some(crate::roaster::knobs::Dial::Gas),
        });
        send(&mut app, CameraMode::Station(Station::Bench));
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        app.update();
        assert!(app.world().resource::<CameraRig>().flying());
    }

    #[test]
    fn a_click_lands_a_flight() {
        let mut app = app();
        send(&mut app, CameraMode::Station(Station::Room));
        app.update();
        assert!(app.world().resource::<CameraRig>().flying());
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        app.update();
        assert_eq!(
            app.world().resource::<CameraRig>().mode,
            CameraMode::Station(Station::Room)
        );
    }

    #[test]
    fn p_toggles_photo_mode_and_digits_jump() {
        let mut app = app();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Digit5);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        app.world_mut()
            .resource_mut::<CameraRig>()
            .flight
            .as_mut()
            .unwrap()
            .t = 1.0;
        app.update();
        assert_eq!(
            app.world().resource::<CameraRig>().mode,
            CameraMode::Station(Station::Room)
        );
        // P: back to Photo mode (the lens returns to 40 degrees).
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyP);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        app.world_mut()
            .resource_mut::<CameraRig>()
            .flight
            .as_mut()
            .unwrap()
            .t = 1.0;
        app.update();
        let rig = app.world().resource::<CameraRig>();
        assert_eq!(rig.mode, CameraMode::Photo);
        assert!(!rig.locked());
        assert!((fov(&mut app) - PHOTO_FOV).abs() < 1e-5);
    }

    #[test]
    fn a_disabled_rig_ignores_everything() {
        let mut app = app();
        app.world_mut().resource_mut::<CameraRig>().enabled = false;
        send(&mut app, CameraMode::Station(Station::Room));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Digit1);
        app.update();
        let rig = app.world().resource::<CameraRig>();
        assert!(!rig.flying() && rig.mode == CameraMode::Photo);
    }

    #[test]
    fn a_view_key_at_a_station_switches_to_photo_mode() {
        let mut app = app();
        send(&mut app, CameraMode::Station(Station::Room));
        app.update();
        app.world_mut()
            .resource_mut::<CameraRig>()
            .flight
            .as_mut()
            .unwrap()
            .t = 1.0;
        app.update();
        assert!(app.world().resource::<CameraRig>().locked());
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyF);
        app.update();
        let rig = app.world().resource::<CameraRig>();
        assert_eq!(rig.mode, CameraMode::Photo);
        assert!((fov(&mut app) - PHOTO_FOV).abs() < 1e-5);
    }
}
