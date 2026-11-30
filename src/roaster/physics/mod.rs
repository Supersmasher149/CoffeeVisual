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
use super::cycle::{
    Bean, CycleAction, DOOR_POS, RoastCycle, RoastPhase, TIME_SCALE, animate_beans, hash01,
    parse_bean_count,
};
use bevy::prelude::*;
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
        "PHYS_TICK t={t:.0} active={} asleep={} below_floor={} outside_wall={} in_arm={} max_speed={:.2} ke={:.4}",
        r.active, r.asleep, r.below_floor, r.outside_wall, r.in_box, r.max_speed, r.kinetic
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
        if mode == PhysicsMode::Off {
            return;
        }
        // If physics ever costs more than a frame, slow the simulation down
        // instead of spiralling into ever more catch-up steps.
        app.world_mut()
            .resource_mut::<Time<Virtual>>()
            .set_max_delta(std::time::Duration::from_millis(100));
        match mode {
            PhysicsMode::Custom => {
                app.init_resource::<CustomPhysics>()
                    .add_systems(PostStartup, init_custom)
                    .add_systems(FixedUpdate, step_custom)
                    .add_systems(
                        Update,
                        (watch_resets, apply_custom.after(animate_beans)).chain(),
                    );
            }
            #[cfg(feature = "physics-engine")]
            PhysicsMode::Engine => engine::build(app),
            _ => {}
        }
    }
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
    /// Esc (or Reset while idle) was pressed: put every bean back.
    pending_reset: bool,
    last_log: f64,
}

/// Builds the driver (and settles the starting pile) once the beans exist.
fn init_custom(beans: Query<&Bean>, mut cp: ResMut<CustomPhysics>) {
    let mut list: Vec<&Bean> = beans.iter().collect();
    list.sort_by_key(|b| b.idx());
    cp.driver = Some(Driver::new(
        list.iter().map(|b| b.yaw()).collect(),
        list.iter().map(|b| b.drop_rank()).collect(),
    ));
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
