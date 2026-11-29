//! Experimental real physics for the roast beans, behind
//! `COFFEEVISUAL_PHYSICS=off|custom|engine` (default `off`: the scripted
//! beans of `cycle.rs`, unchanged).
//!
//! With physics on, the beans are simulated from the moment they leave the
//! discharge door (`Drop`) until the end of `Cool`/`Done`; every other phase
//! keeps the scripted poses, and `Roast` stays hidden.
//!
//! * `custom`: our own sphere simulation (`sim.rs`, `grid.rs`,
//!   `geometry.rs`), no extra crates, stepped in `FixedUpdate`.
//! * `engine`: avian3d, only when built with `--features physics-engine`.

mod geometry;
mod grid;
mod sim;

#[cfg(feature = "physics-engine")]
mod engine;

use super::controls::AgitatorAngle;
use super::cycle::{Bean, DOOR_POS, RoastCycle, RoastPhase, TIME_SCALE, animate_beans, hash01};
use bevy::prelude::*;
use geometry::{BEAN_R, PAN_CENTRE_Z};
use sim::{INACTIVE, Report, Sim};
use std::sync::atomic::{AtomicU64, Ordering};

/// Which bean model is active.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PhysicsMode {
    #[default]
    Off,
    Custom,
    Engine,
}

impl PhysicsMode {
    pub fn parse(raw: Option<&str>) -> Self {
        match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("custom") => Self::Custom,
            Some("engine") => {
                if cfg!(feature = "physics-engine") {
                    Self::Engine
                } else {
                    eprintln!(
                        "COFFEEVISUAL_PHYSICS=engine needs `--features physics-engine`; using off"
                    );
                    Self::Off
                }
            }
            _ => Self::Off,
        }
    }

    pub fn from_env() -> Self {
        Self::parse(std::env::var("COFFEEVISUAL_PHYSICS").ok().as_deref())
    }

    /// Whether the simulation (not the script) poses the beans in `phase`.
    pub fn governs(self, phase: RoastPhase) -> bool {
        self != Self::Off
            && matches!(
                phase,
                RoastPhase::Drop | RoastPhase::Cool | RoastPhase::Done
            )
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
        let mode = PhysicsMode::from_env();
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
                    .add_systems(FixedUpdate, step_custom)
                    .add_systems(Update, apply_custom.after(animate_beans));
            }
            #[cfg(feature = "physics-engine")]
            PhysicsMode::Engine => engine::build(app),
            _ => {}
        }
    }
}

/// Seconds since the discharge door opened, as the cycle sees it.
pub(crate) fn pour_clock(cycle: &RoastCycle) -> f32 {
    let drop = RoastPhase::Drop.duration().unwrap_or(0.0);
    match cycle.phase {
        RoastPhase::Drop => cycle.elapsed / TIME_SCALE,
        RoastPhase::Cool => (drop + cycle.elapsed) / TIME_SCALE,
        _ => f32::MAX,
    }
}

/// Beans leave the door at this rate (per second), in this order.
pub(crate) const POUR_RATE: f32 = 700.0;
const POUR_START: f32 = 0.7;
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
    sim: Option<Sim>,
    /// Bean ids in the order they leave the door.
    order: Vec<u32>,
    yaw: Vec<f32>,
    cursor: usize,
    live: bool,
    last_elapsed: f32,
    last_log: f64,
}

fn step_custom(
    time: Res<Time<Fixed>>,
    cycle: Res<RoastCycle>,
    agitator: Res<AgitatorAngle>,
    mode: Res<PhysicsMode>,
    beans: Query<&Bean>,
    mut cp: ResMut<CustomPhysics>,
) {
    if !mode.governs(cycle.phase) {
        cp.live = false;
        return;
    }
    let t0 = std::time::Instant::now();
    let cp = &mut *cp;
    if cp.sim.is_none() {
        let mut list: Vec<&Bean> = beans.iter().collect();
        list.sort_by_key(|b| b.idx());
        cp.sim = Some(Sim::new(list.len(), |i| {
            BEAN_R * (0.92 + 0.16 * hash01(i as u32, 30))
        }));
        cp.yaw = list.iter().map(|b| b.yaw()).collect();
        let mut order: Vec<u32> = (0..list.len() as u32).collect();
        order.sort_by(|&a, &b| {
            list[a as usize]
                .drop_rank()
                .total_cmp(&list[b as usize].drop_rank())
        });
        cp.order = order;
    }
    let sim = cp.sim.as_mut().expect("just made");
    let restart = cycle.phase == RoastPhase::Drop && cycle.elapsed < cp.last_elapsed;
    cp.last_elapsed = cycle.elapsed;
    if !cp.live || restart {
        sim.deactivate_all();
        cp.cursor = 0;
        if !cp.live && cycle.phase != RoastPhase::Drop {
            // Entered mid-cycle (Cool or Done): the beans are already in the pan.
            let spots = sim::pan_lattice(sim.count(), |i| {
                (hash01(i as u32, 31), hash01(i as u32, 32), 0.0)
            });
            for (k, &id) in cp.order.iter().enumerate() {
                let id = id as usize;
                sim.activate(
                    id,
                    spots[k],
                    Vec3::ZERO,
                    Vec3::ZERO,
                    Quat::from_rotation_y(cp.yaw[id]),
                );
            }
            cp.cursor = cp.order.len();
        }
        cp.live = true;
    }
    let clock = pour_clock(&cycle);
    while cp.cursor < cp.order.len() {
        let k = cp.cursor;
        let at = POUR_START + k as f32 / POUR_RATE;
        if at > clock {
            break;
        }
        let id = cp.order[k] as usize;
        let (pos, vel) = door_state(k, clock - at);
        let spin = Vec3::new(
            hash01(id as u32, 33) - 0.5,
            hash01(id as u32, 34) - 0.5,
            hash01(id as u32, 35) - 0.5,
        ) * 12.0;
        sim.activate(id, pos, vel, spin, Quat::from_rotation_y(cp.yaw[id]));
        cp.cursor += 1;
    }
    sim.step(time.timestep().as_secs_f32(), agitator.0);
    add_physics_time(t0.elapsed());
}

fn apply_custom(
    cycle: Res<RoastCycle>,
    mode: Res<PhysicsMode>,
    time: Res<Time<Real>>,
    mut cp: ResMut<CustomPhysics>,
    mut q: Query<(&Bean, &mut Transform, &mut Visibility)>,
) {
    if !mode.governs(cycle.phase) || !cp.live {
        return;
    }
    let cp = &mut *cp;
    let Some(sim) = cp.sim.as_ref() else { return };
    for (bean, mut t, mut vis) in &mut q {
        let i = bean.idx() as usize;
        if sim.state[i] == INACTIVE {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
            continue;
        }
        if *vis != Visibility::Inherited {
            *vis = Visibility::Inherited;
        }
        // The bean mesh is flatter than the sphere, so sink it a little.
        let p = sim.pos[i];
        t.translation = Vec3::new(p.x, p.y - 0.0025, p.z + PAN_CENTRE_Z);
        t.rotation = sim.rot[i];
    }
    if std::env::var_os("COFFEEVISUAL_BENCH").is_some() {
        let now = time.elapsed_secs_f64();
        if now - cp.last_log >= 1.0 {
            cp.last_log = now;
            println!("{}", format_report(now, &sim.report()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_parsing() {
        assert_eq!(PhysicsMode::parse(None), PhysicsMode::Off);
        assert_eq!(PhysicsMode::parse(Some("off")), PhysicsMode::Off);
        assert_eq!(PhysicsMode::parse(Some("nonsense")), PhysicsMode::Off);
        assert_eq!(PhysicsMode::parse(Some(" Custom ")), PhysicsMode::Custom);
        let engine = PhysicsMode::parse(Some("engine"));
        assert_eq!(
            engine == PhysicsMode::Engine,
            cfg!(feature = "physics-engine")
        );
    }

    #[test]
    fn only_drop_cool_done_are_simulated() {
        use RoastPhase::*;
        for p in [Idle, Preheat, Charge, Roast] {
            assert!(!PhysicsMode::Custom.governs(p));
        }
        for p in [Drop, Cool, Done] {
            assert!(PhysicsMode::Custom.governs(p));
            assert!(!PhysicsMode::Off.governs(p));
        }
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
