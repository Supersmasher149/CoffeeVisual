//! Bench, record and clip modes (`COFFEEVISUAL_BENCH`, `COFFEEVISUAL_RECORD`): fixed
//! plans that drive the cycle for measurements and recordings, then exit.

use super::beans::animate_beans;
use super::drive_cycle;
use super::phase::RoastCycle;
use crate::roaster::controls::RoasterCommand;
use crate::roaster::shared::{RoastPhase, bean_count, physics_ms, reset_physics_stats};
use bevy::prelude::*;

/// `COFFEEVISUAL_RECORD=<dir>`: runs one full cycle at a fixed 15 frames per
/// second of virtual time, saving every frame as a PNG, then exits.
#[derive(Resource)]
struct RecordPlan {
    dir: String,
    frame: u32,
    done_at: Option<u32>,
    /// Clip mode (`COFFEEVISUAL_RECORD_PHASE=drop`): start in this phase with
    /// a close-up of the cooling pan and stop after `clip_frames` frames.
    clip_phase: Option<RoastPhase>,
    clip_frames: u32,
}

const RECORD_FPS: f64 = 15.0;

/// Frames per second of virtual time (`COFFEEVISUAL_RECORD_FPS`, default 15).
fn record_fps() -> f64 {
    std::env::var("COFFEEVISUAL_RECORD_FPS")
        .ok()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|f| *f > 0.0)
        .unwrap_or(RECORD_FPS)
}

fn record(
    mut commands: Commands,
    plan: Option<ResMut<RecordPlan>>,
    mut cycle: ResMut<RoastCycle>,
    mut cams: Query<&mut crate::roaster::demo::OrbitCamera>,
    mut windows: Query<&mut Window, With<bevy::window::PrimaryWindow>>,
    mut exit: MessageWriter<AppExit>,
    target: Option<Res<crate::roaster::demo::HeadlessTarget>>,
) {
    let Some(mut plan) = plan else { return };
    plan.frame += 1;
    let f = plan.frame;
    if f == 1 && plan.clip_phase.is_some() {
        // Clips use a small window so the frames stay small on disk.
        for mut w in &mut windows {
            w.resolution.set(640.0, 360.0);
        }
    }
    if f == 2 {
        for mut c in &mut cams {
            if plan.clip_phase == Some(RoastPhase::Charge) {
                // The hopper funnel, seen from the front and a little above.
                c.set_view(0.25, 0.55, 1.25, Vec3::new(0.0, 1.76, 0.5));
            } else if plan.clip_phase.is_some() {
                c.set_view(0.35, 0.8, 1.35, Vec3::new(0.0, 0.88, 0.72));
            } else {
                c.set_view(0.45, 0.4, 3.3, Vec3::new(0.0, 1.2, 0.45));
            }
        }
    }
    if f == 40 && cycle.phase == RoastPhase::Idle {
        match plan.clip_phase {
            Some(p) => cycle.enter(p),
            None => cycle.press_enter(),
        }
    }
    if plan.clip_phase.is_some() && f >= 30 + plan.clip_frames {
        exit.write(AppExit::Success);
    }
    if f >= 30 {
        let path = format!("{}/f{:05}.png", plan.dir, f - 30);
        crate::roaster::demo::capture(&mut commands, target.as_deref(), path);
    }
    if cycle.phase == RoastPhase::Done && plan.done_at.is_none() {
        plan.done_at = Some(f);
    }
    if plan.done_at.is_some_and(|d| f > d + 45) {
        exit.write(AppExit::Success);
    }
}

/// `COFFEEVISUAL_BENCH=<seconds>`: starts the cycle at once, holds one busy
/// phase (`COFFEEVISUAL_BENCH_PHASE` = cool (default) | charge | drop), logs
/// frame-time stats every second, prints one summary line and exits.
/// Vsync is off so the numbers are not capped at the display rate.
#[derive(Resource)]
pub(crate) struct BenchPlan {
    secs: f64,
    phase: RoastPhase,
    beans: usize,
    frame: u32,
    started: Option<std::time::Instant>,
    last_log: f64,
    /// Frame times in ms since the run began.
    frames: Vec<f32>,
    window_frames: u32,
    window_max_ms: f32,
    /// Wall ms spent inside `animate_beans` (whole run and current window).
    pub(super) animate_ms: f64,
    animate_window_ms: f64,
}

/// Frames to let the scene and pipelines warm up before measuring.
const BENCH_WARMUP_FRAMES: u32 = 60;

fn bench_setup(mut windows: Query<&mut Window, With<bevy::window::PrimaryWindow>>) {
    for mut w in &mut windows {
        w.present_mode = bevy::window::PresentMode::AutoNoVsync;
    }
}

fn bench(
    plan: Option<ResMut<BenchPlan>>,
    time: Res<Time<Real>>,
    mut cycle: ResMut<RoastCycle>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(mut plan) = plan else { return };
    plan.frame += 1;
    if cycle.phase != plan.phase {
        // Jump to (and loop in) the phase under test.
        cycle.enter(plan.phase);
    }
    if plan.frame < BENCH_WARMUP_FRAMES {
        return;
    }
    if plan.frame == BENCH_WARMUP_FRAMES {
        reset_physics_stats();
    }
    let t0 = *plan.started.get_or_insert_with(std::time::Instant::now);
    let ms = time.delta_secs() * 1000.0;
    plan.frames.push(ms);
    plan.window_frames += 1;
    plan.window_max_ms = plan.window_max_ms.max(ms);
    let now = t0.elapsed().as_secs_f64();
    if now - plan.last_log >= 1.0 {
        let dt = now - plan.last_log;
        println!(
            "BENCH_TICK t={now:.0} fps={:.1} max_ms={:.1} animate_ms={:.3}",
            plan.window_frames as f64 / dt,
            plan.window_max_ms,
            plan.animate_window_ms_per_frame(),
        );
        plan.last_log = now;
        plan.window_frames = 0;
        plan.window_max_ms = 0.0;
        plan.animate_window_ms = plan.animate_ms;
    }
    if now >= plan.secs {
        println!("{}", plan.summary());
        exit.write(AppExit::Success);
    }
}

impl BenchPlan {
    fn animate_window_ms_per_frame(&self) -> f64 {
        (self.animate_ms - self.animate_window_ms) / self.window_frames.max(1) as f64
    }

    /// One line: beans, avg fps, 1%-low fps, avg and max frame ms, animate ms.
    fn summary(&self) -> String {
        let n = self.frames.len().max(1);
        let total: f32 = self.frames.iter().sum();
        let avg_ms = total / n as f32;
        let mut sorted = self.frames.clone();
        sorted.sort_by(|a, b| b.total_cmp(a));
        let worst = &sorted[..(n / 100).max(1).min(sorted.len())];
        let low_ms = worst.iter().sum::<f32>() / worst.len().max(1) as f32;
        format!(
            "BENCH_SUMMARY beans={} phase={} frames={} avg_fps={:.1} low1_fps={:.1} avg_ms={:.2} max_ms={:.2} animate_ms={:.3} physics_ms={:.3}",
            self.beans,
            self.phase.name(),
            n,
            1000.0 / avg_ms.max(1e-6),
            1000.0 / low_ms.max(1e-6),
            avg_ms,
            sorted.first().copied().unwrap_or(0.0),
            self.animate_ms / (self.frame.saturating_sub(BENCH_WARMUP_FRAMES) as f64).max(1.0),
            physics_ms() / (self.frame.saturating_sub(BENCH_WARMUP_FRAMES) as f64).max(1.0),
        )
    }
}

fn bench_phase(raw: Option<&str>) -> RoastPhase {
    match raw.map(str::to_ascii_lowercase).as_deref() {
        Some("charge") => RoastPhase::Charge,
        Some("drop") => RoastPhase::Drop,
        _ => RoastPhase::Cool,
    }
}

/// Registers whichever of the record and bench plans the environment asks for.
pub(super) fn add_plans(app: &mut App) {
    add_steer(app);
    if let Ok(dir) = std::env::var("COFFEEVISUAL_RECORD") {
        app.insert_resource(RecordPlan {
            dir,
            frame: 0,
            done_at: None,
            clip_phase: std::env::var("COFFEEVISUAL_RECORD_PHASE")
                .ok()
                .map(|v| bench_phase(Some(&v))),
            clip_frames: (record_fps()
                * std::env::var("COFFEEVISUAL_RECORD_SECS")
                    .ok()
                    .and_then(|v| v.trim().parse::<f64>().ok())
                    .unwrap_or(15.0)) as u32,
        })
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_secs_f64(1.0 / record_fps()),
        ))
        .add_systems(Update, record.before(drive_cycle));
    }
    if let Some(secs) = std::env::var("COFFEEVISUAL_BENCH")
        .ok()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|s| *s > 0.0)
    {
        let phase = bench_phase(std::env::var("COFFEEVISUAL_BENCH_PHASE").ok().as_deref());
        app.insert_resource(BenchPlan {
            secs,
            phase,
            beans: bean_count(),
            frame: 0,
            started: None,
            last_log: 0.0,
            frames: Vec::new(),
            window_frames: 0,
            window_max_ms: 0.0,
            animate_ms: 0.0,
            animate_window_ms: 0.0,
        })
        .add_systems(Startup, bench_setup)
        .add_systems(Update, bench.after(drive_cycle).before(animate_beans));
    }
}

// ------------------------------------------------------------------ steering script

/// One step of a scripted steer: at roast second `t` set the gas or airflow, or drop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum SteerEvent {
    Gas(f32),
    Air(f32),
    Drop,
}

/// `COFFEEVISUAL_STEER`: a comma-separated script for a headless run, as if a player
/// held the dials: `gas=60@0,gas=35@300,air=80@330,drop@420`. Times are roast seconds
/// since the charge; a time of 0 or less is applied as soon as the cycle starts (before
/// the charge). The commands go through the normal `RoasterCommand` route, so the first
/// one switches auto roast off exactly as a player's key press does. Bad tokens are
/// skipped with a warning.
pub(super) fn parse_steer(raw: &str) -> Vec<(f32, SteerEvent)> {
    let mut out: Vec<(f32, SteerEvent)> = Vec::new();
    for tok in raw.split(',').map(str::trim).filter(|t| !t.is_empty()) {
        let parsed = (|| {
            let (what, at) = tok.split_once('@')?;
            let t: f32 = at.trim().parse().ok().filter(|t: &f32| t.is_finite())?;
            let ev = match what.trim().split_once('=') {
                Some(("gas", v)) => SteerEvent::Gas(v.trim().parse().ok()?),
                Some(("air", v)) => SteerEvent::Air(v.trim().parse().ok()?),
                None if what.trim() == "drop" => SteerEvent::Drop,
                _ => return None,
            };
            Some((t, ev))
        })();
        match parsed {
            Some(e) => out.push(e),
            None => eprintln!("COFFEEVISUAL_STEER: ignoring {tok:?}"),
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

#[derive(Resource)]
struct SteerPlan {
    events: Vec<(f32, SteerEvent)>,
    next: usize,
}

/// Plays the steering script: events fire once, in order, as the roast clock passes them.
fn steer(
    plan: Option<ResMut<SteerPlan>>,
    cycle: Res<RoastCycle>,
    mut commands: MessageWriter<RoasterCommand>,
    mut actions: MessageWriter<super::CycleAction>,
) {
    let Some(mut plan) = plan else { return };
    // Roast seconds so far: before the charge nothing has run, after the drop everything has.
    let now = match cycle.phase {
        RoastPhase::Idle => return,
        RoastPhase::Preheat | RoastPhase::Charge => 0.0,
        RoastPhase::Roast => cycle.heat.elapsed(),
        _ => f32::INFINITY,
    };
    while let Some((t, ev)) = plan.events.get(plan.next).copied() {
        if t > now {
            break;
        }
        plan.next += 1;
        match ev {
            SteerEvent::Gas(v) => {
                commands.write(RoasterCommand::SetGas(v));
            }
            SteerEvent::Air(v) => {
                commands.write(RoasterCommand::SetAir(v));
            }
            SteerEvent::Drop if cycle.phase == RoastPhase::Roast => {
                actions.write(super::CycleAction::Next);
            }
            SteerEvent::Drop => {}
        }
    }
}

pub(super) fn add_steer(app: &mut App) {
    if let Ok(raw) = std::env::var("COFFEEVISUAL_STEER") {
        app.insert_resource(SteerPlan {
            events: parse_steer(&raw),
            next: 0,
        })
        .add_systems(Update, steer.before(drive_cycle));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steer_script_parses_sorts_and_skips_bad_tokens() {
        let got = parse_steer("air=80@330, gas=60@0,drop@420,gas=35@300,bogus,gas=x@5,gas=5@nan");
        assert_eq!(
            got,
            [
                (0.0, SteerEvent::Gas(60.0)),
                (300.0, SteerEvent::Gas(35.0)),
                (330.0, SteerEvent::Air(80.0)),
                (420.0, SteerEvent::Drop),
            ]
        );
        assert!(parse_steer("").is_empty());
    }
}
