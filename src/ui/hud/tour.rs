//! Headless proof runs for the HUD: one real roast watched from the Roast station at
//! 12x. Needs `COFFEEVISUAL_HEADLESS=1`; works with `COFFEEVISUAL_STEER`.
//!
//! - `COFFEEVISUAL_HUD_SHOTS=<dir>`: saves `hud_before.png` (Idle, target only),
//!   `hud_roast_<s>.png` at the roast seconds of `COFFEEVISUAL_HUD_AT` (default
//!   `150,330,510`) and `hud_after.png` (cooling), then exits.
//! - `COFFEEVISUAL_HUD_COST=1`: no pictures; measures frame times from roast second 20
//!   to the drop, prints one `HUD_COST` line and exits. Run it with and without
//!   `COFFEEVISUAL_HUD=0` to compare.

use super::{HudStats, RoastHud};
use crate::roaster::{
    BeanSettling, CameraMode, CameraRig, CycleAction, HeadlessTarget, RoastCycle, RoastPhase,
    SettingsRequest, Station, StationRequest, capture,
};
use bevy::prelude::*;

#[derive(Resource)]
struct Tour {
    /// Where the screenshots go; `None` is the cost run.
    dir: Option<String>,
    at: Vec<f32>,
    next: usize,
    frame: u32,
    /// Frames since the beans settled and the camera landed. Headless frames are so
    /// quick that either can outlast any fixed frame number.
    calm: u32,
    started: bool,
    after_shot: Option<u32>,
    frames_ms: Vec<f32>,
    reported: bool,
}

const WARMUP: u32 = 240;
/// Frames left after the last picture for it to be written.
const LINGER: u32 = 180;
/// Roast seconds at which the cost run starts measuring.
const MEASURE_FROM: f32 = 20.0;

fn parse_at(raw: &str) -> Vec<f32> {
    let mut at: Vec<f32> = raw
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .filter(|v: &f32| v.is_finite())
        .collect();
    at.sort_by(f32::total_cmp);
    at
}

/// Average and the average of the slowest 1% of frames, in ms.
fn frame_summary(frames: &[f32]) -> (f32, f32) {
    if frames.is_empty() {
        return (0.0, 0.0);
    }
    let avg = frames.iter().sum::<f32>() / frames.len() as f32;
    let mut sorted = frames.to_vec();
    sorted.sort_by(|a, b| b.total_cmp(a));
    let worst = &sorted[..(sorted.len() / 100).max(1)];
    (avg, worst.iter().sum::<f32>() / worst.len() as f32)
}

pub(super) fn add(app: &mut App) {
    let dir = std::env::var("COFFEEVISUAL_HUD_SHOTS")
        .ok()
        .filter(|d| !d.is_empty());
    let cost = std::env::var_os("COFFEEVISUAL_HUD_COST").is_some_and(|v| !v.is_empty());
    if dir.is_none() && !cost {
        return;
    }
    if let Some(d) = &dir
        && let Err(e) = std::fs::create_dir_all(d)
    {
        eprintln!("COFFEEVISUAL_HUD_SHOTS: cannot create {d}: {e}");
    }
    let at = std::env::var("COFFEEVISUAL_HUD_AT").unwrap_or_else(|_| "150,330,510".to_owned());
    app.insert_resource(Tour {
        dir,
        at: parse_at(&at),
        next: 0,
        frame: 0,
        calm: 0,
        started: false,
        after_shot: None,
        frames_ms: Vec::new(),
        reported: false,
    })
    .add_systems(Update, run);
}

#[allow(clippy::too_many_arguments)]
fn run(
    mut commands: Commands,
    mut tour: ResMut<Tour>,
    time: Res<Time<Real>>,
    cycle: Res<RoastCycle>,
    rig: Res<CameraRig>,
    settling: Res<BeanSettling>,
    hud: Res<RoastHud>,
    mut stats: ResMut<HudStats>,
    target: Option<Res<HeadlessTarget>>,
    mut stations: MessageWriter<StationRequest>,
    mut settings: MessageWriter<SettingsRequest>,
    mut actions: MessageWriter<CycleAction>,
    mut exit: MessageWriter<AppExit>,
) {
    tour.frame += 1;
    let frame = tour.frame;
    if frame == 2 {
        stations.write(StationRequest(CameraMode::Station(Station::Roast)));
        settings.write(SettingsRequest::Speed(12.0));
    }
    if frame < WARMUP || settling.0 || rig.flying() {
        return;
    }
    if !tour.started {
        tour.calm += 1;
        if tour.calm == 30
            && let Some(dir) = &tour.dir
        {
            capture(
                &mut commands,
                target.as_deref(),
                format!("{dir}/hud_before.png"),
            );
        }
        if tour.calm >= 90 {
            tour.started = true;
            actions.write(CycleAction::Next);
        }
        return;
    }
    let roasting = cycle.phase == RoastPhase::Roast;
    if tour.dir.is_none() {
        if roasting && cycle.heat.elapsed() >= MEASURE_FROM {
            if tour.frames_ms.is_empty() {
                *stats = HudStats::default();
            }
            tour.frames_ms.push(time.delta_secs() * 1000.0);
        } else if !roasting && !tour.frames_ms.is_empty() && !tour.reported {
            tour.reported = true;
            let (avg, low) = frame_summary(&tour.frames_ms);
            println!(
                "HUD_COST hud={} frames={} avg_ms={avg:.3} slowest1_ms={low:.3} redraws={} paints={} redraw_avg_ms={:.3} redraw_max_ms={:.3}",
                if hud.enabled { "on" } else { "off" },
                tour.frames_ms.len(),
                stats.redraws,
                stats.paints,
                stats.total_ms / stats.redraws.max(1) as f64,
                stats.max_ms,
            );
            exit.write(AppExit::Success);
        }
        return;
    }
    let Some(dir) = tour.dir.clone() else { return };
    if roasting
        && let Some(&s) = tour.at.get(tour.next)
        && cycle.heat.elapsed() >= s
    {
        tour.next += 1;
        capture(
            &mut commands,
            target.as_deref(),
            format!("{dir}/hud_roast_{s:.0}.png"),
        );
    }
    if cycle.phase == RoastPhase::Cool && cycle.elapsed >= 40.0 && tour.after_shot.is_none() {
        tour.after_shot = Some(frame);
        capture(
            &mut commands,
            target.as_deref(),
            format!("{dir}/hud_after.png"),
        );
    }
    if tour.after_shot.is_some_and(|f| frame > f + LINGER) {
        exit.write(AppExit::Success);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shot_times_parse_and_sort() {
        assert_eq!(parse_at("330, 150,x,nan"), [150.0, 330.0]);
    }

    #[test]
    fn frame_summary_picks_the_slowest() {
        let mut f = vec![2.0; 199];
        f.push(10.0);
        let (avg, low) = frame_summary(&f);
        assert!((avg - 2.04).abs() < 1e-3 && (low - 6.0).abs() < 1e-3);
        assert_eq!(frame_summary(&[]), (0.0, 0.0));
    }
}
