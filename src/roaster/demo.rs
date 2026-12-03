//! Demo scene support: floor, lighting and a hand-written orbit camera.
//!
//! Left-drag orbits, scroll zooms, `F`/`B`/`L`/`R` snap to the front, rear,
//! left and right views and `T` to a three-quarter view; `G` flies in to the coffee bean. Setting the
//! environment variable `COFFEEVISUAL_SHOTS=<dir>` makes the app save a
//! screenshot of each standard view into `<dir>` and exit.

use super::shared::ClaimKeys;
use super::{look, station};
use bevy::camera::RenderTarget;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::render::render_resource::{TextureFormat, TextureUsages};
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::ui::IsDefaultUiCamera;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// Default window size, also the default off-screen image size.
const DEFAULT_SIZE: (u32, u32) = (1280, 720);
/// Off-screen size of clip recordings (`COFFEEVISUAL_RECORD_PHASE`), as before.
const CLIP_SIZE: (u32, u32) = (640, 360);

/// Parses `WxH` (for example `1920x1080`).
pub fn parse_size(raw: &str) -> Option<(u32, u32)> {
    let (w, h) = raw
        .trim()
        .to_ascii_lowercase()
        .split_once('x')
        .map(|(w, h)| (w.to_owned(), h.to_owned()))?;
    let (w, h) = (w.trim().parse::<u32>().ok()?, h.trim().parse::<u32>().ok()?);
    (w > 0 && h > 0 && w <= 8192 && h <= 8192).then_some((w, h))
}

fn env_on(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|v| !v.is_empty())
}

/// Headless mode: no OS window at all, the main camera renders into an image.
/// On with `COFFEEVISUAL_HEADLESS=1`, and automatically with `COFFEEVISUAL_BENCH`,
/// `COFFEEVISUAL_RECORD` or `COFFEEVISUAL_SHOTS`, unless `COFFEEVISUAL_HEADLESS=0`.
pub fn headless() -> bool {
    match std::env::var("COFFEEVISUAL_HEADLESS")
        .ok()
        .as_deref()
        .map(str::trim)
    {
        Some("0") => false,
        Some("1") => true,
        _ => {
            env_on("COFFEEVISUAL_BENCH")
                || env_on("COFFEEVISUAL_RECORD")
                || env_on("COFFEEVISUAL_STATIONS")
                || env_on("COFFEEVISUAL_GAME_TOUR")
                || env_on("COFFEEVISUAL_SHOTS")
        }
    }
}

/// Size in pixels of the off-screen image (`COFFEEVISUAL_SIZE=WxH`).
fn headless_size() -> UVec2 {
    let (w, h) = std::env::var("COFFEEVISUAL_SIZE")
        .ok()
        .and_then(|v| parse_size(&v))
        .unwrap_or(
            if env_on("COFFEEVISUAL_RECORD_PHASE") && env_on("COFFEEVISUAL_RECORD") {
                CLIP_SIZE
            } else {
                DEFAULT_SIZE
            },
        );
    UVec2::new(w, h)
}

/// The image the main camera renders into in headless mode. Absent in windowed mode.
#[derive(Resource, Clone)]
pub(crate) struct HeadlessTarget(pub Handle<Image>);

/// Saves what the main camera sees to `path` (PNG): a readback of the off-screen
/// image in headless mode, of the primary window otherwise.
pub(crate) fn capture(commands: &mut Commands, target: Option<&HeadlessTarget>, path: String) {
    let shot = match target {
        Some(t) => Screenshot::image(t.0.clone()),
        None => Screenshot::primary_window(),
    };
    commands.spawn(shot).observe(save_to_disk(path));
}

pub struct DemoPlugin {
    pub headless: bool,
}

impl Plugin for DemoPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(look::LookSettings::from_env())
            .add_message::<CameraView>()
            .add_systems(
                Startup,
                ((look::spawn_stage, spawn_camera).chain(), setup_shots),
            )
            .add_systems(
                Update,
                (
                    station::station_input,
                    orbit_input,
                    station::fly,
                    orbit_apply,
                    run_shots,
                )
                    .chain(),
            )
            .configure_sets(
                Update,
                ClaimKeys.after(station::station_input).before(station::fly),
            )
            .add_systems(Update, look::stop_env_generation);
        station::add(app);
        if self.headless {
            // Created here, not in a Startup system, so every system can rely on it.
            let size = headless_size();
            let mut image =
                Image::new_target_texture(size.x, size.y, TextureFormat::Rgba8UnormSrgb, None);
            image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
            let handle = app.world_mut().resource_mut::<Assets<Image>>().add(image);
            app.insert_resource(HeadlessTarget(handle));
        }
    }
}

/// A camera shortcut: what the `F`/`B`/`L`/`R`/`T`/`G` keys and the on-screen
/// view buttons ask for. Send as a message.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraView {
    Front,
    Back,
    Left,
    Right,
    ThreeQuarter,
    /// Fly in to the coffee bean.
    Bean,
}

impl CameraView {
    /// The key that selects this view.
    pub fn key(self) -> KeyCode {
        match self {
            Self::Front => KeyCode::KeyF,
            Self::Back => KeyCode::KeyB,
            Self::Left => KeyCode::KeyL,
            Self::Right => KeyCode::KeyR,
            Self::ThreeQuarter => KeyCode::KeyT,
            Self::Bean => KeyCode::KeyG,
        }
    }

    /// Orbit yaw of a roaster view; `None` for the bean close-up.
    fn yaw(self) -> Option<f32> {
        match self {
            Self::Front => Some(0.0),
            Self::Back => Some(PI),
            Self::Left => Some(-FRAC_PI_2),
            Self::Right => Some(FRAC_PI_2),
            Self::ThreeQuarter => Some(0.6),
            Self::Bean => None,
        }
    }

    pub const ALL: [CameraView; 6] = [
        Self::Front,
        Self::Back,
        Self::Left,
        Self::Right,
        Self::ThreeQuarter,
        Self::Bean,
    ];
}

/// Orbit camera state. `yaw` 0 looks at the roaster's front from +Z.
#[derive(Component)]
pub(super) struct OrbitCamera {
    pub(super) focus: Vec3,
    pub(super) yaw: f32,
    pub(super) pitch: f32,
    pub(super) radius: f32,
    target_yaw: f32,
    target_pitch: f32,
    target_radius: f32,
    target_focus: Vec3,
}

/// Closest zoom distance, small enough to inspect a real-size coffee bean.
const MIN_RADIUS: f32 = 0.04;

/// Orbit distance used by the `G` key to frame the bean.
const BEAN_VIEW_RADIUS: f32 = 0.12;

const FOCUS: Vec3 = look::FOCUS;

fn spawn_camera(
    mut commands: Commands,
    settings: Res<look::LookSettings>,
    env: Option<Res<look::StudioEnv>>,
    target: Option<Res<HeadlessTarget>>,
) {
    let (yaw, pitch, radius) = (0.55, 0.2, 5.8);
    let mut camera = commands.spawn((
        Name::new("OrbitCamera"),
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            fov: 40f32.to_radians(),
            near: 0.005,
            ..default()
        }),
        Transform::default(),
        OrbitCamera::new(FOCUS, yaw, pitch, radius),
    ));
    look::camera_look(&mut camera, &settings, env.map(|e| e.0.clone()));
    // Headless: the only difference is the render target. Every other camera setting
    // (HDR, tonemapping, bloom, AA, AO, environment map...) goes on the entity above
    // and carries over unchanged. The UI renders onto the same camera.
    if let Some(t) = target {
        camera.insert((RenderTarget::Image(t.0.clone().into()), IsDefaultUiCamera));
    }
}

impl OrbitCamera {
    pub(super) fn new(focus: Vec3, yaw: f32, pitch: f32, radius: f32) -> Self {
        Self {
            focus,
            yaw,
            pitch,
            radius,
            target_yaw: yaw,
            target_pitch: pitch,
            target_radius: radius,
            target_focus: focus,
        }
    }

    /// Jumps straight to a view (used by the cycle's recording mode).
    pub(super) fn set_view(&mut self, yaw: f32, pitch: f32, radius: f32, focus: Vec3) {
        (self.yaw, self.target_yaw) = (yaw, yaw);
        (self.pitch, self.target_pitch) = (pitch, pitch);
        (self.radius, self.target_radius) = (radius, radius);
        (self.focus, self.target_focus) = (focus, focus);
    }
}

fn wrap_angle(a: f32) -> f32 {
    (a + PI).rem_euclid(TAU) - PI
}

#[allow(clippy::too_many_arguments)]
fn orbit_input(
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    ui: Res<crate::ui::UiPointer>,
    knob: Option<Res<super::knobs::KnobPointer>>,
    rig: Res<station::CameraRig>,
    mut requests: MessageReader<CameraView>,
    mut cams: Query<&mut OrbitCamera>,
) {
    // At a station (and during a fly-over) orbit, zoom and the view keys are off;
    // a view key there has already switched to Photo mode (`station_input`).
    let locked = rig.locked();
    let mut views: Vec<CameraView> = requests.read().copied().collect();
    views.extend(
        CameraView::ALL
            .into_iter()
            .filter(|v| keys.just_pressed(v.key())),
    );
    if locked {
        return;
    }
    // Nor does turning or scrolling a console knob.
    let (on_knob, held) = knob.map_or((false, false), |k| (k.busy(), k.held.is_some()));
    for mut c in &mut cams {
        // A drag that started on a panel or button must not orbit, nor must
        // scrolling over one zoom.
        if buttons.pressed(MouseButton::Left) && !ui.press_on_ui && !held {
            c.target_yaw -= motion.delta.x * 0.006;
            c.target_pitch = (c.target_pitch + motion.delta.y * 0.006).clamp(-0.1, 1.45);
            // Dragging should feel immediate.
            c.yaw = c.target_yaw;
            c.pitch = c.target_pitch;
        }
        let lines = match scroll.unit {
            MouseScrollUnit::Line => scroll.delta.y,
            MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
        };
        if lines != 0.0 && !ui.over_ui && !on_knob {
            c.target_radius = (c.target_radius * (1.0 - lines * 0.08)).clamp(MIN_RADIUS, 16.0);
        }
        for &view in &views {
            match view.yaw() {
                None => {
                    // Fly in close to the real-size bean.
                    c.target_focus = crate::bean::BEAN_POSITION;
                    c.target_radius = BEAN_VIEW_RADIUS;
                    c.target_pitch = 0.35;
                }
                Some(yaw) => {
                    // Take the short way round from wherever the camera is.
                    c.target_yaw = c.yaw + wrap_angle(yaw - c.yaw);
                    c.target_pitch = 0.2;
                    c.target_focus = FOCUS;
                    c.target_radius = c.target_radius.max(1.2);
                }
            }
        }
    }
}

fn orbit_apply(
    time: Res<Time>,
    rig: Res<station::CameraRig>,
    mut cams: Query<(&mut OrbitCamera, &mut Transform)>,
) {
    if rig.flying() {
        return; // the fly-over writes the camera itself
    }
    let k = 1.0 - (-12.0 * time.delta_secs()).exp();
    for (mut c, mut t) in &mut cams {
        c.yaw += (c.target_yaw - c.yaw) * k;
        c.pitch += (c.target_pitch - c.pitch) * k;
        c.radius += (c.target_radius - c.radius) * k;
        c.focus = c.focus.lerp(c.target_focus, k);
        let dir = Vec3::new(
            c.yaw.sin() * c.pitch.cos(),
            c.pitch.sin(),
            c.yaw.cos() * c.pitch.cos(),
        );
        *t = Transform::from_translation(c.focus + dir * c.radius).looking_at(c.focus, Vec3::Y);
    }
}

/// Screenshot tour driven by `COFFEEVISUAL_SHOTS`.
#[derive(Resource)]
struct ShotPlan {
    dir: String,
    views: Vec<(&'static str, f32, f32, f32, Vec3)>,
    frame: u32,
}

fn setup_shots(mut commands: Commands) {
    let Ok(dir) = std::env::var("COFFEEVISUAL_SHOTS") else {
        return;
    };
    let f = FOCUS;
    commands.insert_resource(ShotPlan {
        dir,
        views: vec![
            ("front", 0.0, 0.12, 5.2, f),
            ("left", -FRAC_PI_2, 0.12, 5.2, f),
            ("right", FRAC_PI_2, 0.12, 5.6, f),
            ("rear", PI, 0.12, 5.6, f),
            ("three_quarter", 0.6, 0.22, 5.6, f),
            ("console", -0.15, 0.35, 1.5, Vec3::new(-0.43, 0.98, 0.5)),
            ("default", 0.55, 0.2, 5.8, f),
            ("bean_close", 0.3, 0.3, 0.6, Vec3::new(-1.12, 0.1, 1.04)),
            ("bean_zoom", 0.0, 0.35, 0.12, crate::bean::BEAN_POSITION),
            ("front_close", 0.0, 0.15, 2.4, Vec3::new(0.0, 1.2, 0.4)),
            // The console knobs, face on.
            (
                "knobs_close",
                -0.05,
                0.6,
                0.55,
                Vec3::new(-0.433, 1.06, 0.5),
            ),
            // The brick wall up close (only the room has one; off, it shows the floor).
            ("brick_close", 0.35, 0.05, 0.9, Vec3::new(-0.6, 1.3, -2.3)),
            // The sacks on pallets (the room's props): a stack, the printed top
            // face of a sack, the partly used stack with its leaning sack, a pallet.
            ("sacks_close", 0.45, 0.22, 2.4, Vec3::new(-2.0, 0.4, -1.7)),
            ("sack_print", 0.2, 0.95, 1.0, Vec3::new(-2.0, 0.6, -1.6)),
            (
                "leaning_close",
                -0.25,
                0.15,
                2.0,
                Vec3::new(-0.9, 0.4, -1.4),
            ),
            // The finishing props: the packing bench, the shelf, the extinguisher
            // with its sign, and the floor drain with the hazard tape.
            ("bench_close", 0.2, 0.28, 1.9, Vec3::new(2.3, 0.95, -1.9)),
            ("shelf_close", 0.1, 0.08, 1.5, Vec3::new(2.45, 1.6, -2.15)),
            (
                "extinguisher_close",
                0.25,
                0.1,
                1.4,
                Vec3::new(0.35, 1.3, -2.2),
            ),
            ("floor_close", 0.5, 0.55, 2.8, Vec3::new(1.5, 0.0, -0.4)),
            (
                "pallet_close",
                FRAC_PI_2,
                0.1,
                1.9,
                Vec3::new(-2.1, 0.2, 0.0),
            ),
        ],
        frame: 0,
    });
}

fn run_shots(
    mut commands: Commands,
    plan: Option<ResMut<ShotPlan>>,
    mut cams: Query<&mut OrbitCamera>,
    mut exit: MessageWriter<AppExit>,
    target: Option<Res<HeadlessTarget>>,
) {
    let Some(mut plan) = plan else { return };
    const WARMUP: u32 = 120;
    const PER_VIEW: u32 = 60;
    plan.frame += 1;
    if plan.frame < WARMUP {
        return;
    }
    let step = (plan.frame - WARMUP) / PER_VIEW;
    let phase = (plan.frame - WARMUP) % PER_VIEW;
    let Some(&(name, yaw, pitch, radius, focus)) = plan.views.get(step as usize) else {
        // Give the last screenshot's read-back time to finish before exiting.
        if plan.frame > WARMUP + plan.views.len() as u32 * PER_VIEW + 240 {
            exit.write(AppExit::Success);
        }
        return;
    };
    for mut c in &mut cams {
        if phase == 0 {
            c.target_yaw = yaw;
            c.yaw = yaw;
            c.target_pitch = pitch;
            c.pitch = pitch;
            c.target_radius = radius;
            c.radius = radius;
            c.target_focus = focus;
            c.focus = focus;
        }
    }
    if phase == PER_VIEW - 10 {
        let path = format!("{}/{name}.png", plan.dir);
        capture(&mut commands, target.as_deref(), path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragging_or_scrolling_a_knob_leaves_the_camera_alone() {
        use crate::roaster::knobs::{Dial, KnobPointer};
        let mut app = App::new();
        let mut buttons = ButtonInput::<MouseButton>::default();
        buttons.press(MouseButton::Left);
        app.insert_resource(buttons)
            .init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(AccumulatedMouseMotion {
                delta: Vec2::new(50.0, 30.0),
            })
            .insert_resource(AccumulatedMouseScroll {
                unit: MouseScrollUnit::Line,
                delta: Vec2::new(0.0, 2.0),
            })
            .init_resource::<crate::ui::UiPointer>()
            .insert_resource(station::CameraRig::new(false))
            .insert_resource(KnobPointer {
                over: Some(Dial::Gas),
                held: Some(Dial::Gas),
            })
            .add_message::<CameraView>()
            .add_systems(Update, orbit_input);
        let cam = app
            .world_mut()
            .spawn(OrbitCamera::new(Vec3::ZERO, 0.5, 0.2, 3.0))
            .id();
        let view = |app: &App| {
            let c = app.world().entity(cam).get::<OrbitCamera>().unwrap();
            (c.target_yaw, c.target_pitch, c.target_radius)
        };
        app.update();
        assert_eq!(view(&app), (0.5, 0.2, 3.0));
        // The same mouse away from a knob does orbit and zoom.
        *app.world_mut().resource_mut::<KnobPointer>() = KnobPointer::default();
        app.update();
        let (yaw, pitch, radius) = view(&app);
        assert!(yaw != 0.5 && pitch != 0.2 && radius != 3.0);
    }

    #[test]
    fn size_parsing() {
        assert_eq!(parse_size("1920x1080"), Some((1920, 1080)));
        assert_eq!(parse_size(" 640X360 "), Some((640, 360)));
        for bad in ["", "1920", "0x10", "10x0", "axb", "99999x10", "10x-3"] {
            assert_eq!(parse_size(bad), None, "{bad}");
        }
    }
}
