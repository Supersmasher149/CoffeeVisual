//! Real physics for the roast beans, selected by
//! `COFFEEVISUAL_PHYSICS=off|custom|engine` (default `custom`; `off` keeps the
//! scripted beans of `cycle.rs`, unchanged).
//!
//! With physics on, the beans are simulated everywhere they are visible: the
//! settled pile in the hopper, the hopper draining through the gate
//! (`Charge`), the pour out of the discharge door (`Drop`) and the heap
//! stirred in the cooling pan (`Cool`/`Done`). `Roast` hides them (they are
//! in the drum).
//!
//! * `custom`: our own sphere simulation (`sim.rs`, `grid.rs`,
//!   `geometry.rs`, scenes in `pan.rs` and `hopper.rs`, orchestration in
//!   `driver.rs`), no extra crates, stepped in `FixedUpdate` and drawn
//!   interpolated between the last two steps.
//! * `engine`: avian3d, only when built with `--features physics-engine`;
//!   it simulates the drop and cool phases only.

mod driver;
mod geometry;
mod grid;
mod hopper;
mod pan;
mod sim;

#[cfg(feature = "physics-engine")]
mod engine;

use super::HopperGate;
use super::controls::{AgitatorAngle, RoasterCommand};
use super::cycle::apply_settings;
use super::cycle::{
    Bean, CycleAction, DOOR_POS, RespawnBeans, RoastCycle, RoastPhase, TIME_SCALE, animate_beans,
    hash01, parse_bean_count,
};
use super::settings::{BeanSettling, Settings};
use bevy::prelude::*;
use bevy::tasks::futures::check_ready;
use bevy::tasks::{AsyncComputeTaskPool, Task};
use driver::{Driver, Tick};
use geometry::PAN_CENTRE_Z;
use sim::Report;
use std::sync::atomic::{AtomicU64, Ordering};

/// Above this many beans the physics is switched off (the funnel cannot hold
/// more, and the cost grows past a smooth frame rate); the scripted beans
/// take over.
pub const PHYSICS_MAX_BEANS: usize = 8_000;

/// Which bean model is active.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PhysicsMode {
    Off,
    #[default]
    Custom,
    Engine,
}

impl PhysicsMode {
    /// `None` (unset) and anything unrecognised give the default, `Custom`.
    pub fn parse(raw: Option<&str>) -> Self {
        match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("off") => Self::Off,
            Some("engine") => {
                if cfg!(feature = "physics-engine") {
                    Self::Engine
                } else {
                    eprintln!(
                        "COFFEEVISUAL_PHYSICS=engine needs `--features physics-engine`; using custom"
                    );
                    Self::Custom
                }
            }
            Some("custom") | None => Self::Custom,
            Some(other) => {
                eprintln!("COFFEEVISUAL_PHYSICS={other:?} not understood; using custom");
                Self::Custom
            }
        }
    }

    pub fn from_env() -> Self {
        Self::parse(std::env::var("COFFEEVISUAL_PHYSICS").ok().as_deref())
    }

    /// Whether the simulation (not the script) poses the beans in `phase`.
    pub fn governs(self, phase: RoastPhase) -> bool {
        match self {
            Self::Off => false,
            Self::Custom => phase != RoastPhase::Roast,
            Self::Engine => matches!(
                phase,
                RoastPhase::Drop | RoastPhase::Cool | RoastPhase::Done
            ),
        }
    }
}

// ------------------------------------------------------------ statistics

static PHYS_NANOS: AtomicU64 = AtomicU64::new(0);

pub(crate) fn add_physics_time(d: std::time::Duration) {
    PHYS_NANOS.fetch_add(d.as_nanos() as u64, Ordering::Relaxed);
}

/// Total wall milliseconds spent in physics since the last reset.
pub fn physics_ms() -> f64 {
    PHYS_NANOS.load(Ordering::Relaxed) as f64 / 1e6
}

pub fn reset_physics_stats() {
    PHYS_NANOS.store(0, Ordering::Relaxed);
}

/// One `PHYS_TICK` line (printed once a second in bench mode).
pub(crate) fn format_report(t: f64, r: &Report) -> String {
    format!(
        "PHYS_TICK t={t:.0} active={} asleep={} below_floor={} outside_wall={} in_arm={} nonfinite={} max_speed={:.2} ke={:.4}",
        r.active,
        r.asleep,
        r.below_floor,
        r.outside_wall,
        r.in_box,
        r.nonfinite,
        r.max_speed,
        r.kinetic
    )
}

// --------------------------------------------------------------- the plugin

pub struct PhysicsPlugin;

impl Plugin for PhysicsPlugin {
    fn build(&self, app: &mut App) {
        let mut mode = PhysicsMode::from_env();
        let count = parse_bean_count(std::env::var("COFFEEVISUAL_BEANS").ok().as_deref());
        if mode == PhysicsMode::Custom && count > PHYSICS_MAX_BEANS {
            eprintln!(
                "{count} beans is more than the physics handles ({PHYSICS_MAX_BEANS}); using the scripted beans"
            );
            mode = PhysicsMode::Off;
        }
        app.insert_resource(mode);
        #[cfg(feature = "physics-engine")]
        if mode == PhysicsMode::Engine {
            app.world_mut()
                .resource_mut::<Time<Virtual>>()
                .set_max_delta(std::time::Duration::from_millis(100));
            engine::build(app);
            return;
        }
        // If physics ever costs more than a frame, slow the simulation down
        // instead of spiralling into ever more catch-up steps.
        app.world_mut()
            .resource_mut::<Time<Virtual>>()
            .set_max_delta(std::time::Duration::from_millis(100));
        // Registered even when the physics starts off, so the settings pop-up can
        // switch it on live; every system does nothing unless the mode is `Custom`.
        app.init_resource::<CustomPhysics>()
            .add_systems(PostStartup, init_custom)
            .add_systems(
                FixedUpdate,
                step_custom.run_if(|m: Res<PhysicsMode>| *m == PhysicsMode::Custom),
            )
            .add_systems(Update, custom_systems());
    }
}

/// The physics chain in `Update`. `rebuild_custom` runs after `apply_settings` (and its
/// commands are applied first), so the driver is dropped in the same frame the new
/// batch of beans appears, before `apply_custom` reads any pose.
fn custom_systems() -> impl IntoScheduleConfigs<bevy::ecs::system::ScheduleSystem, ()> {
    (
        watch_resets,
        rebuild_custom.after(apply_settings),
        poll_settle,
        apply_custom.after(animate_beans),
    )
        .chain()
}

/// Seconds since the discharge door opened, as the cycle sees it.
pub(crate) fn pour_clock_at(phase: RoastPhase, elapsed: f32) -> f32 {
    let drop = RoastPhase::Drop.duration().unwrap_or(0.0);
    match phase {
        RoastPhase::Drop => elapsed / TIME_SCALE,
        RoastPhase::Cool => (drop + elapsed) / TIME_SCALE,
        _ => f32::MAX,
    }
}

#[cfg(feature = "physics-engine")]
pub(crate) fn pour_clock(cycle: &RoastCycle) -> f32 {
    pour_clock_at(cycle.phase, cycle.elapsed)
}

/// Beans leave the door at this rate (per second), in this order.
pub(crate) const POUR_RATE: f32 = 700.0;
pub(crate) const POUR_START: f32 = 0.7;
const COLUMNS: usize = 12;

/// Where and how fast the `k`-th bean is `age` seconds after leaving the
/// door: a 4 x 3 lattice of columns keeps consecutive beans from overlapping.
pub(crate) fn door_state(k: usize, age: f32) -> (Vec3, Vec3) {
    let c = k % COLUMNS;
    let jx = hash01(k as u32, 21) - 0.5;
    let jz = hash01(k as u32, 22) - 0.5;
    let start = Vec3::new(
        ((c % 4) as f32 - 1.5) * 0.021 + jx * 0.002,
        DOOR_POS.y,
        DOOR_POS.z - PAN_CENTRE_Z + ((c / 4) as f32 - 1.0) * 0.021 + jz * 0.002,
    );
    let v0 = Vec3::new(0.0, -1.2, 0.25);
    let g = Vec3::new(0.0, -9.81, 0.0);
    (start + v0 * age + 0.5 * g * age * age, v0 + g * age)
}

#[derive(Resource, Default)]
struct CustomPhysics {
    driver: Option<Driver>,
    /// A driver being built off the main thread (settling a fresh pile).
    task: Option<Task<Driver>>,
    /// Esc (or Reset while idle) was pressed: put every bean back.
    pending_reset: bool,
    last_log: f64,
}

/// A driver for a batch of `count` beans, with its starting pile settled (about a
/// second of work at 3,000 beans).
fn build_driver(count: usize) -> Driver {
    let beans: Vec<Bean> = (0..count as u32)
        .map(|i| Bean::for_count(i, count))
        .collect();
    Driver::new(
        beans.iter().map(|b| b.yaw()).collect(),
        beans.iter().map(|b| b.drop_rank()).collect(),
    )
}

/// Builds the driver (and settles the starting pile) at startup, on the main thread.
fn init_custom(settings: Res<Settings>, mode: Res<PhysicsMode>, mut cp: ResMut<CustomPhysics>) {
    if *mode == PhysicsMode::Custom {
        cp.driver = Some(build_driver(settings.bean_count));
    }
}

/// After the beans were respawned: drop the old driver and settle a new pile on a
/// background thread, so the app stays responsive. The beans stay hidden and the cycle
/// cannot start until it is ready ([`BeanSettling`]).
fn rebuild_custom(
    mut respawned: MessageReader<RespawnBeans>,
    mode: Res<PhysicsMode>,
    mut cp: ResMut<CustomPhysics>,
    mut settling: ResMut<BeanSettling>,
) {
    let Some(last) = respawned.read().last().copied() else {
        return;
    };
    cp.driver = None;
    cp.task = None;
    cp.pending_reset = false;
    if *mode != PhysicsMode::Custom {
        settling.0 = false;
        return;
    }
    let count = last.count;
    cp.task = Some(AsyncComputeTaskPool::get().spawn(async move { build_driver(count) }));
    settling.0 = true;
}

fn poll_settle(mut cp: ResMut<CustomPhysics>, mut settling: ResMut<BeanSettling>) {
    let Some(task) = cp.task.as_mut() else {
        return;
    };
    if let Some(driver) = check_ready(task) {
        cp.driver = Some(driver);
        cp.task = None;
        settling.0 = false;
    }
}

fn watch_resets(
    mut actions: MessageReader<CycleAction>,
    mut commands: MessageReader<RoasterCommand>,
    cycle: Res<RoastCycle>,
    mut cp: ResMut<CustomPhysics>,
) {
    if actions.read().any(|a| *a == CycleAction::Abort) {
        cp.pending_reset = true;
    }
    for c in commands.read() {
        if *c == RoasterCommand::Reset && cycle.phase == RoastPhase::Idle {
            cp.pending_reset = true;
        }
    }
}

fn step_custom(
    time: Res<Time<Fixed>>,
    cycle: Res<RoastCycle>,
    agitator: Res<AgitatorAngle>,
    gate: Query<&Transform, With<HopperGate>>,
    mut cp: ResMut<CustomPhysics>,
) {
    let cp = &mut *cp;
    let Some(driver) = cp.driver.as_mut() else {
        return;
    };
    let t0 = std::time::Instant::now();
    if std::mem::take(&mut cp.pending_reset) {
        driver.reset();
    }
    let gate = gate.iter().next().map_or(0.0, |t| {
        ((t.translation.x - hopper::GATE_REST_X) / hopper::GATE_TRAVEL).clamp(0.0, 1.0)
    });
    driver.tick(&Tick {
        phase: cycle.phase,
        elapsed: cycle.elapsed,
        agitator: agitator.0,
        gate,
        dt: time.timestep().as_secs_f32(),
    });
    add_physics_time(t0.elapsed());
}

fn apply_custom(
    cycle: Res<RoastCycle>,
    mode: Res<PhysicsMode>,
    fixed: Res<Time<Fixed>>,
    time: Res<Time<Real>>,
    mut cp: ResMut<CustomPhysics>,
    mut q: Query<(&Bean, &mut Transform, &mut Visibility)>,
) {
    if !mode.governs(cycle.phase) {
        return;
    }
    let cp = &mut *cp;
    let Some(driver) = cp.driver.as_ref() else {
        return;
    };
    let alpha = fixed.overstep_fraction();
    for (bean, mut t, mut vis) in &mut q {
        match driver.pose_at(bean.idx() as usize, alpha) {
            None => {
                if *vis != Visibility::Hidden {
                    *vis = Visibility::Hidden;
                }
            }
            Some((p, q)) => {
                if *vis != Visibility::Inherited {
                    *vis = Visibility::Inherited;
                }
                t.translation = p;
                t.rotation = q;
            }
        }
    }
    if std::env::var_os("COFFEEVISUAL_BENCH").is_some() {
        let now = time.elapsed_secs_f64();
        if now - cp.last_log >= 1.0 {
            cp.last_log = now;
            println!("{}", format_report(now, &driver.report()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_respawn_settles_a_new_pile_in_the_background() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<CustomPhysics>()
            .init_resource::<BeanSettling>()
            .insert_resource(PhysicsMode::Custom)
            .add_message::<RespawnBeans>()
            .add_systems(Update, (rebuild_custom, poll_settle).chain());
        app.update();
        assert!(!app.world().resource::<BeanSettling>().0);
        app.world_mut().write_message(RespawnBeans { count: 300 });
        app.update();
        // The frame that asked for it returns at once; the pile settles meanwhile.
        let mut frames = 0;
        while app.world().resource::<BeanSettling>().0 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            app.update();
            frames += 1;
            assert!(frames < 4_000, "never finished settling");
        }
        let cp = app.world().resource::<CustomPhysics>();
        assert_eq!(cp.driver.as_ref().map(|d| d.count()), Some(300));
        assert!(cp.task.is_none());
        // Physics off: no driver, nothing settling.
        *app.world_mut().resource_mut::<PhysicsMode>() = PhysicsMode::Off;
        app.world_mut().write_message(RespawnBeans { count: 1_000 });
        app.update();
        assert!(!app.world().resource::<BeanSettling>().0);
        assert!(app.world().resource::<CustomPhysics>().driver.is_none());
    }

    #[test]
    fn changing_the_bean_count_keeps_driver_and_beans_in_step() {
        use super::super::cycle::spawn_beans;
        use super::super::settings::SettingsRequest;
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_resource::<RoastCycle>()
            .init_resource::<CustomPhysics>()
            .init_resource::<BeanSettling>()
            .init_resource::<AgitatorAngle>()
            .insert_resource(Settings::new(300, false))
            .insert_resource(PhysicsMode::Custom)
            .add_message::<SettingsRequest>()
            .add_message::<RespawnBeans>()
            .add_message::<CycleAction>()
            .add_message::<RoasterCommand>()
            .add_systems(Startup, spawn_beans)
            .add_systems(PostStartup, init_custom)
            .add_systems(
                Update,
                (apply_settings, animate_beans.after(apply_settings)),
            )
            .add_systems(Update, custom_systems());
        app.update();
        let count = |app: &mut App| app.world_mut().query::<&Bean>().iter(app.world()).count();
        let others = app.world().entities().count_spawned() - 300;
        assert_eq!(count(&mut app), 300);
        for n in [1_000, 300, 3_000] {
            app.world_mut().write_message(SettingsRequest::Beans(n));
            // The frame that respawns must already have dropped the stale driver.
            app.update();
            assert_eq!(count(&mut app), n);
            let cp = app.world().resource::<CustomPhysics>();
            assert!(
                cp.driver.as_ref().is_none_or(|d| d.count() == n),
                "stale driver after the respawn frame"
            );
            assert!(app.world().resource::<BeanSettling>().0);
            let mut frames = 0;
            while app.world().resource::<BeanSettling>().0 {
                std::thread::sleep(std::time::Duration::from_millis(5));
                app.update();
                frames += 1;
                assert!(frames < 4_000, "never finished settling");
            }
            app.update();
            let cp = app.world().resource::<CustomPhysics>();
            assert_eq!(cp.driver.as_ref().map(|d| d.count()), Some(n));
            assert_eq!(count(&mut app), n);
            assert_eq!(
                app.world().entities().count_spawned(),
                others + n as u32,
                "no leak"
            );
        }
        assert_eq!(app.world().resource::<RoastCycle>().phase, RoastPhase::Idle);
    }

    #[test]
    fn mode_parsing() {
        assert_eq!(PhysicsMode::parse(None), PhysicsMode::Custom);
        assert_eq!(PhysicsMode::parse(Some("off")), PhysicsMode::Off);
        assert_eq!(PhysicsMode::parse(Some(" OFF ")), PhysicsMode::Off);
        assert_eq!(PhysicsMode::parse(Some("nonsense")), PhysicsMode::Custom);
        assert_eq!(PhysicsMode::parse(Some(" Custom ")), PhysicsMode::Custom);
        let engine = PhysicsMode::parse(Some("engine"));
        assert_eq!(
            engine == PhysicsMode::Engine,
            cfg!(feature = "physics-engine")
        );
    }

    #[test]
    fn custom_simulates_every_phase_but_roast() {
        use RoastPhase::*;
        for p in [Idle, Preheat, Charge, Drop, Cool, Done] {
            assert!(PhysicsMode::Custom.governs(p), "{p:?}");
            assert!(!PhysicsMode::Off.governs(p));
        }
        assert!(!PhysicsMode::Custom.governs(Roast));
        assert!(!PhysicsMode::Engine.governs(Charge));
        assert!(PhysicsMode::Engine.governs(Cool));
    }

    #[test]
    fn door_columns_do_not_overlap_when_released_in_sequence() {
        // Beans k and k + 12 share a column; they must be a bean apart.
        let (a, _) = door_state(0, 0.05);
        let (b, _) = door_state(COLUMNS, 0.05 - COLUMNS as f32 / POUR_RATE);
        assert!(
            a.distance(b) > 2.0 * geometry::BEAN_R_MAX,
            "{}",
            a.distance(b)
        );
        // Different columns of the same moment are a bean apart sideways.
        let (c, _) = door_state(1, 0.05);
        assert!(a.distance(c) > 0.015);
    }
}
