//! The roast HUD (slice task 5 of `docs/game-design.md` 6.1): a panel on the right with
//! a live graph of BT, ET and rate of rise over roast time against a faint target (the
//! default auto recipe on the current lot), turning point and first crack markers, gas
//! and airflow readouts, development after first crack against the brief's window and a
//! strip that names defects in plain words.
//!
//! It shows at the Roast station, and in Photo mode when asked for (`M`, the "Graph"
//! chip); it hides during fly-overs and at the other stations. The settings row "Roast
//! graph" turns it off. After the drop the finished roast stays up until the next
//! charge. It reads the cycle and never changes it.
//!
//! - `model.rs`: the rules as plain data (visibility, layout, axes, downsampling,
//!   ghost, warnings, development, redraw gate), unit-tested.
//! - `raster.rs`, `graph.rs`: the graph is one texture painted on the CPU, with its
//!   labels as ordinary UI text.
//! - `tour.rs`: headless screenshots and a frame-cost run (`COFFEEVISUAL_HUD_SHOTS`,
//!   `COFFEEVISUAL_HUD_COST`).
//!
//! Nothing is redrawn unless a shown value changed, and never more than 10 times a
//! second ([`model::Gate`]); while hidden nothing is computed at all.

mod graph;
mod model;
mod raster;
mod tour;

#[cfg(test)]
pub use model::panel_rect;
pub use model::{RoastHud, TOP, speed_rect};

use super::UiOverlay;
use super::style::*;
use crate::game::result::CardCurve;
use crate::game::{Lot, Recipe, SLICE_BRIEF, ThermalModel};
use crate::roaster::{CameraRig, RoastCycle, RoasterControls};
use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use model::{Axes, DEV_BAR_MAX, Development, Gate, Status, Tracker, Warning, Window};
use raster::Canvas;
use std::time::Instant;

/// Shows and hides the graph.
pub const KEY: KeyCode = KeyCode::KeyM;
/// Text nodes kept for the graph's labels: 2 titles, up to 13 temperatures, 4 rates of
/// rise, 7 times, the two markers and 3 defects.
const LABELS: usize = 2 + 13 + 4 + 7 + 2 + 3 + 3;
/// Lines of the defect strip (there are four kinds of defect).
const WARNING_ROWS: usize = 4;

#[derive(Component)]
struct HudPanel;
#[derive(Component)]
struct GraphArea;
#[derive(Component)]
struct GraphImage;
#[derive(Component)]
struct GraphLabel(usize);
#[derive(Component)]
struct WarningRow(usize);
#[derive(Component)]
struct DevFill;

/// The texts the panel keeps up to date.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
enum Readout {
    Title,
    Bt,
    Et,
    Ror,
    Gas,
    Air,
    Development,
    WarningTitle,
}

#[derive(Component, Clone, Copy)]
enum Dial {
    Gas,
    Air,
}

/// Everything the panel shows, quantised so equal means "nothing to redraw".
#[derive(Clone, PartialEq, Debug)]
struct Shown {
    status: Status,
    lot: &'static str,
    samples: usize,
    /// Whole roast seconds, BT and ET in °C, RoR in tenths.
    readings: [i32; 4],
    development: String,
    gas: u8,
    air: u8,
    /// The graph area in physical pixels.
    size: UVec2,
}

#[derive(Clone, PartialEq, Debug)]
struct Painted {
    status: Status,
    lot: &'static str,
    samples: usize,
    size: UVec2,
    warnings: Vec<Warning>,
}

#[derive(Resource, Default)]
struct HudState {
    tracker: Tracker,
    gate: Gate<Shown>,
    painted: Option<Painted>,
    ghost: Option<(Lot, ThermalModel)>,
    /// Warnings and the `(status, samples)` they were worked out for.
    warnings: Option<((Status, usize), Vec<Warning>)>,
}

/// Redraws done and the CPU time they took; the cost run prints it.
#[derive(Resource, Default, Clone, Copy, Debug)]
pub struct HudStats {
    pub redraws: u32,
    pub paints: u32,
    pub total_ms: f64,
    pub max_ms: f64,
}

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(RoastHud::parse(
            std::env::var("COFFEEVISUAL_HUD").ok().as_deref(),
        ))
        .init_resource::<HudState>()
        .init_resource::<HudStats>()
        .add_systems(Startup, spawn_hud.after(super::spawn_root))
        .add_systems(Update, (toggle_key, show_hide, redraw).chain());
        tour::add(app);
    }
}

fn blank_image(size: UVec2, pixels: Vec<u8>) -> Image {
    Image::new(
        Extent3d {
            width: size.x,
            height: size.y,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )
}

fn colour(c: raster::Rgba) -> Color {
    Color::srgba_u8(c[0], c[1], c[2], c[3])
}

fn ink(tone: graph::Tone) -> Color {
    match tone {
        graph::Tone::Dim => TEXT_DIM,
        graph::Tone::Bright => TEXT,
        graph::Tone::Crack => colour(graph::CRACK),
        graph::Tone::Defect => colour(graph::DEFECT),
    }
}

/// The colours of the BT, ET, rate-of-rise and target lines, for a legend.
pub fn line_colours() -> [Color; 4] {
    [graph::BT, graph::ET, graph::ROR, graph::GHOST].map(colour)
}

/// A finished roast painted small, for the result card: the picture (`size` logical
/// pixels at `scale` physical ones each) and its labels as place, text and colour. The
/// target is the default auto recipe on the same lot.
pub fn card_graph(
    size: Vec2,
    scale: f32,
    lot: &Lot,
    roast: &CardCurve,
) -> (Image, Vec<(Vec2, String, Color)>) {
    let pixels = (size * scale).round().as_uvec2().max(UVec2::ONE);
    let mut canvas = Canvas::new(pixels.x, pixels.y, scale);
    let ghost = model::ghost(&Recipe::default_auto(), lot);
    let labels = graph::paint(
        &mut canvas,
        size,
        &graph::Scene {
            axes: Axes::fit(&roast.samples),
            roast: Some(graph::Trace {
                curve: &roast.samples,
                turning_point: roast.turning_point,
                first_crack: roast.first_crack,
            }),
            ghost: &ghost,
            warnings: &model::marks(&roast.defects, roast.first_crack),
        },
    );
    let labels = labels
        .into_iter()
        .map(|l| (l.at, l.text, ink(l.tone)))
        .collect();
    (blank_image(pixels, canvas.into_pixels()), labels)
}

/// Font size of the graph's labels.
pub const LABEL_SIZE: f32 = graph::LABEL_SIZE;

fn row(gap: f32) -> Node {
    Node {
        align_items: AlignItems::Center,
        column_gap: Val::Px(gap),
        ..default()
    }
}

/// A legend swatch: `dashes` pieces of `width` x `height`, so each line is told apart
/// by its pattern as on the graph.
fn swatch(commands: &mut Commands, parent: Entity, c: raster::Rgba, dashes: u32, size: Vec2) {
    let holder = commands
        .spawn((row(3.0), Pickable::IGNORE, ChildOf(parent)))
        .id();
    for _ in 0..dashes {
        commands.spawn((
            Node {
                width: Val::Px(size.x),
                height: Val::Px(size.y),
                ..default()
            },
            BackgroundColor(colour(c)),
            Pickable::IGNORE,
            ChildOf(holder),
        ));
    }
}

fn spawn_hud(mut commands: Commands, font: Res<UiFont>, mut images: ResMut<Assets<Image>>) {
    let font = &*font;
    let root = commands
        .spawn((
            HudPanel,
            Name::new("RoastHud"),
            panel(Node {
                position_type: PositionType::Absolute,
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(5.0),
                display: Display::None,
                ..default()
            }),
        ))
        .id();
    // Denser than other panels: thin lines and small labels sit on it.
    commands
        .entity(root)
        .insert(BackgroundColor(PANEL_BG.with_alpha(0.985)));
    let line = |commands: &mut Commands, node: Node| {
        commands.spawn((node, Pickable::IGNORE, ChildOf(root))).id()
    };

    commands.spawn((
        Readout::Title,
        text(font, FONT_BODY, TEXT, "ROAST CURVE"),
        ChildOf(root),
    ));

    // Legend with the current readings.
    let legend = line(
        &mut commands,
        Node {
            justify_content: JustifyContent::SpaceBetween,
            ..row(4.0)
        },
    );
    let entry = |commands: &mut Commands| {
        commands
            .spawn((row(5.0), Pickable::IGNORE, ChildOf(legend)))
            .id()
    };
    for (what, c, dashes, size) in [
        (Some(Readout::Bt), graph::BT, 1, Vec2::new(16.0, 3.0)),
        (Some(Readout::Et), graph::ET, 3, Vec2::new(4.0, 2.0)),
        (Some(Readout::Ror), graph::ROR, 1, Vec2::new(14.0, 2.0)),
        (None, graph::GHOST, 4, Vec2::new(2.0, 2.0)),
    ] {
        let e = entry(&mut commands);
        swatch(&mut commands, e, c, dashes, size);
        match what {
            Some(r) => commands.spawn((r, text(font, FONT_SMALL, TEXT, ""), ChildOf(e))),
            None => commands.spawn((text(font, FONT_SMALL, TEXT_DIM, "target"), ChildOf(e))),
        };
    }

    // The graph: it takes whatever height is left.
    let area = commands
        .spawn((
            GraphArea,
            Node {
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(root),
        ))
        .id();
    let image = images.add(blank_image(UVec2::ONE, vec![0; 4]));
    commands.spawn((
        GraphImage,
        ImageNode::new(image).with_mode(NodeImageMode::Stretch),
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
        Pickable::IGNORE,
        ChildOf(area),
    ));
    for i in 0..LABELS {
        commands.spawn((
            GraphLabel(i),
            text(font, graph::LABEL_SIZE, TEXT_DIM, ""),
            Node {
                position_type: PositionType::Absolute,
                display: Display::None,
                ..default()
            },
            ChildOf(area),
        ));
    }

    // Gas and airflow, side by side (the graph needs the height).
    let dials = line(&mut commands, row(14.0));
    for (dial, readout, name) in [
        (Dial::Gas, Readout::Gas, "GAS"),
        (Dial::Air, Readout::Air, "AIR"),
    ] {
        let r = commands
            .spawn((
                Node {
                    flex_grow: 1.0,
                    flex_basis: Val::Px(0.0),
                    ..row(8.0)
                },
                Pickable::IGNORE,
                ChildOf(dials),
            ))
            .id();
        commands.spawn((
            Node {
                width: Val::Px(24.0),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(r),
            children![text(font, FONT_SMALL, TEXT_DIM, name)],
        ));
        commands.spawn((
            Node {
                flex_grow: 1.0,
                height: Val::Px(8.0),
                border_radius: BorderRadius::all(Val::Px(4.0)),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.10)),
            Pickable::IGNORE,
            ChildOf(r),
            children![(
                dial,
                Node {
                    width: Val::Percent(0.0),
                    height: Val::Percent(100.0),
                    ..default()
                },
                BackgroundColor(ACCENT),
                Pickable::IGNORE,
            )],
        ));
        commands.spawn((
            Node {
                width: Val::Px(34.0),
                justify_content: JustifyContent::FlexEnd,
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(r),
            children![(readout, text(font, FONT_BODY, TEXT, ""))],
        ));
    }

    // Development after first crack, with the brief's window as a band.
    commands.spawn((
        text(
            font,
            FONT_SMALL,
            TEXT_DIM,
            "DEVELOPMENT (share after first crack)",
        ),
        ChildOf(root),
    ));
    commands.spawn((
        Readout::Development,
        text(font, FONT_SMALL, TEXT, ""),
        ChildOf(root),
    ));
    let bar = line(
        &mut commands,
        Node {
            height: Val::Px(10.0),
            border: UiRect::all(Val::Px(1.0)),
            ..default()
        },
    );
    commands
        .entity(bar)
        .insert(BorderColor::all(Color::srgba(1.0, 1.0, 1.0, 0.18)));
    commands.spawn((
        DevFill,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(0.0),
            height: Val::Percent(100.0),
            ..default()
        },
        BackgroundColor(ACCENT.with_alpha(0.75)),
        Pickable::IGNORE,
        ChildOf(bar),
    ));
    // The window: an outlined band drawn over the fill, so it reads without colour.
    let share = |r: f32| Val::Percent((r / DEV_BAR_MAX * 100.0).clamp(0.0, 100.0));
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: share(SLICE_BRIEF.dtr_min),
            width: share(SLICE_BRIEF.dtr_max - SLICE_BRIEF.dtr_min),
            top: Val::Px(-2.0),
            bottom: Val::Px(-2.0),
            border: UiRect::all(Val::Px(2.0)),
            ..default()
        },
        BorderColor::all(DONE),
        Pickable::IGNORE,
        ChildOf(bar),
    ));

    // The defect strip.
    commands.spawn((
        Readout::WarningTitle,
        text(font, FONT_SMALL, TEXT_DIM, "WARNINGS"),
        ChildOf(root),
    ));
    let strip = line(
        &mut commands,
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(1.0),
            // Room for every defect, so the graph does not jump when one appears.
            height: Val::Px(WARNING_ROWS as f32 * 15.0),
            ..default()
        },
    );
    for i in 0..WARNING_ROWS {
        commands.spawn((
            WarningRow(i),
            text(font, FONT_SMALL, TEXT_DIM, ""),
            ChildOf(strip),
        ));
    }
}

fn toggle_key(keys: Res<ButtonInput<KeyCode>>, rig: Res<CameraRig>, mut hud: ResMut<RoastHud>) {
    if keys.just_pressed(KEY) {
        hud.toggle(rig.shown());
    }
}

/// Follows the cycle (also while hidden, so a roast watched from elsewhere is kept
/// right), shows or hides the panel and keeps it in place.
fn show_hide(
    hud: Res<RoastHud>,
    rig: Res<CameraRig>,
    cycle: Res<RoastCycle>,
    overlay: Res<UiOverlay>,
    computed: Query<&ComputedNode>,
    mut state: ResMut<HudState>,
    mut panel: Query<&mut Node, With<HudPanel>>,
) {
    state.tracker.follow(&cycle);
    let visible = hud.visible(rig.mode, rig.flying());
    let view = computed
        .get(overlay.0)
        .ok()
        .map(|c| c.size() * c.inverse_scale_factor())
        .filter(|v| v.x > 1.0 && v.y > 1.0);
    for mut node in &mut panel {
        let display = if visible {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
            // Draw at once when it comes back.
            state.gate.reset();
        }
        if let Some(view) = view {
            let r = model::panel_rect(view);
            let want = [r.min.x, r.min.y, r.width(), r.height()].map(Val::Px);
            if [node.left, node.top, node.width, node.height] != want {
                [node.left, node.top, node.width, node.height] = want;
            }
        }
    }
}

fn set(text: &mut Mut<Text>, s: &str) {
    if text.0 != s {
        text.0 = s.to_owned();
    }
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn redraw(
    time: Res<Time<Real>>,
    cycle: Res<RoastCycle>,
    controls: Res<RoasterControls>,
    mut state: ResMut<HudState>,
    mut stats: ResMut<HudStats>,
    mut images: ResMut<Assets<Image>>,
    panel: Query<&Node, With<HudPanel>>,
    area: Query<&ComputedNode, With<GraphArea>>,
    graph_image: Query<&ImageNode, With<GraphImage>>,
    mut labels: Query<
        (&GraphLabel, &mut Text, &mut TextColor, &mut Node),
        (Without<HudPanel>, Without<Dial>, Without<DevFill>),
    >,
    mut readouts: Query<(&Readout, &mut Text), (Without<GraphLabel>, Without<WarningRow>)>,
    mut warning_rows: Query<
        (&WarningRow, &mut Text, &mut TextColor),
        (Without<GraphLabel>, Without<Readout>),
    >,
    mut dials: Query<(&Dial, &mut Node), (Without<HudPanel>, Without<DevFill>)>,
    mut dev_fill: Query<&mut Node, (With<DevFill>, Without<HudPanel>, Without<Dial>)>,
) {
    if panel.iter().all(|n| n.display == Display::None) {
        return;
    }
    let Ok(area) = area.single() else { return };
    let size = area.size().round().as_uvec2();
    if size.x < 80 || size.y < 80 {
        return; // not laid out yet
    }
    let started = Instant::now();
    let state = &mut *state;
    let status = state.tracker.status;
    let lot = state.tracker.lot.unwrap_or(cycle.lot);
    let roast = (status != Status::Waiting && cycle.heat.is_charged()).then_some(&cycle.heat);
    let samples = roast.map_or(0, |m| m.curve().len());
    let development: Development =
        model::development(roast.unwrap_or(&cycle.heat), &SLICE_BRIEF, status);
    let tenth = |v: f32| (v * 10.0).round() as i32;
    let shown = Shown {
        status,
        lot: lot.origin,
        samples,
        readings: roast.map_or([0; 4], |m| {
            [
                m.elapsed() as i32,
                m.bt().round() as i32,
                m.et().round() as i32,
                tenth(m.ror()),
            ]
        }),
        development: development.text.clone(),
        gas: controls.gas.round() as u8,
        air: controls.air.round() as u8,
        size,
    };
    // A resized graph (the first layout settles over a few frames) is repainted at
    // once: until then the old picture is stretched and no longer fits its labels.
    if state.painted.as_ref().is_some_and(|p| p.size != size) {
        state.gate.reset();
    }
    if !state.gate.due(time.elapsed_secs(), shown.clone()) {
        return;
    }

    // The defect search walks the whole curve: only when the curve or status changed.
    if state
        .warnings
        .as_ref()
        .is_none_or(|w| w.0 != (status, samples))
    {
        let planned = model::planned_secs();
        let found = roast.map_or_else(Vec::new, |m| {
            model::warnings(m, &lot, &SLICE_BRIEF, status != Status::Dropped, planned)
        });
        state.warnings = Some(((status, samples), found));
    }
    let warnings = state
        .warnings
        .as_ref()
        .map_or_else(Vec::new, |w| w.1.clone());

    // Texts.
    let title = match status {
        Status::Waiting => format!("ROAST CURVE · {} · target", lot.origin),
        Status::Live => format!("ROAST CURVE · {} · live", lot.origin),
        Status::Dropped => format!("ROAST CURVE · {} · dropped", lot.origin),
        Status::Aborted => format!("ROAST CURVE · {} · aborted", lot.origin),
    };
    let reading = |v: Option<String>| v.unwrap_or_else(|| "--".to_owned());
    for (what, mut t) in &mut readouts {
        let s = match what {
            Readout::Title => title.clone(),
            Readout::Bt => format!("BT {}", reading(roast.map(|m| format!("{:.0}°", m.bt())))),
            Readout::Et => format!("ET {}", reading(roast.map(|m| format!("{:.0}°", m.et())))),
            Readout::Ror => format!(
                "RoR {}",
                reading(
                    roast
                        .filter(|m| m.turning_point().is_some())
                        .map(|m| format!("{:.1}", m.ror()))
                )
            ),
            Readout::Gas => format!("{}%", shown.gas),
            Readout::Air => format!("{}%", shown.air),
            Readout::Development => development.text.clone(),
            Readout::WarningTitle => match status {
                Status::Dropped => "DEFECTS (final)".to_owned(),
                _ => "WARNINGS".to_owned(),
            },
        };
        set(&mut t, &s);
    }
    for (row, mut t, mut c) in &mut warning_rows {
        let (s, ink) = match warnings.get(row.0) {
            Some(w) => (format!("! {}", w.text), colour(graph::DEFECT)),
            None if row.0 == 0 => (
                match status {
                    Status::Waiting => "none yet".to_owned(),
                    Status::Dropped => "√ no defects".to_owned(),
                    _ => "√ none".to_owned(),
                },
                TEXT_DIM,
            ),
            None => (String::new(), TEXT_DIM),
        };
        set(&mut t, &s);
        if c.0 != ink {
            c.0 = ink;
        }
    }
    for (dial, mut node) in &mut dials {
        let percent = Val::Percent(match dial {
            Dial::Gas => shown.gas as f32,
            Dial::Air => shown.air as f32,
        });
        if node.width != percent {
            node.width = percent;
        }
    }
    for mut node in &mut dev_fill {
        let w = if development.window == Window::Waiting {
            0.0
        } else {
            (development.ratio / DEV_BAR_MAX * 100.0).clamp(0.0, 100.0)
        };
        if node.width != Val::Percent(w) {
            node.width = Val::Percent(w);
        }
    }

    // The graph.
    let painted = Painted {
        status,
        lot: lot.origin,
        samples,
        size,
        warnings: warnings.clone(),
    };
    if state.painted.as_ref() != Some(&painted) {
        if state.ghost.as_ref().is_none_or(|g| g.0 != lot) {
            state.ghost = Some((lot, model::ghost(&cycle.recipe, &lot)));
        }
        let Some((_, ghost)) = state.ghost.as_ref() else {
            return;
        };
        let scale = 1.0 / area.inverse_scale_factor();
        let logical = size.as_vec2() / scale;
        let mut canvas = Canvas::new(size.x, size.y, scale);
        let text = graph::paint(
            &mut canvas,
            logical,
            &graph::Scene {
                axes: Axes::fit(roast.map_or(&[], |m| m.curve())),
                roast: roast.map(graph::Trace::from),
                ghost,
                warnings: &warnings,
            },
        );
        if let Ok(node) = graph_image.single()
            && let Some(image) = images.get_mut(&node.image)
        {
            *image = blank_image(size, canvas.into_pixels());
            state.painted = Some(painted);
            stats.paints += 1;
        }
        for (slot, mut t, mut c, mut node) in &mut labels {
            match text.get(slot.0) {
                Some(l) => {
                    set(&mut t, &l.text);
                    let ink = ink(l.tone);
                    if c.0 != ink {
                        c.0 = ink;
                    }
                    node.left = Val::Px(l.at.x);
                    node.top = Val::Px(l.at.y);
                    node.display = Display::Flex;
                }
                None => node.display = Display::None,
            }
        }
    }
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    stats.redraws += 1;
    stats.total_ms += ms;
    stats.max_ms = stats.max_ms.max(ms);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roaster::{CameraMode, Station, StationRequest, smoke_app};
    use bevy::time::TimeUpdateStrategy;
    use std::time::Duration;

    /// The picture is always the size of the space it is drawn in, also right after the
    /// panel first appears, so it is never stretched against its labels.
    #[test]
    fn the_picture_fits_its_space_as_soon_as_the_panel_settles() {
        let mut app = smoke_app(false);
        // Quick frames, as headless runs have them: well inside the redraw interval.
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(1)));
        for _ in 0..3 {
            app.update();
        }
        app.world_mut()
            .write_message(StationRequest(CameraMode::Station(Station::Roast)));
        let mut shown = 0;
        for _ in 0..4000 {
            app.update();
            let world = app.world_mut();
            if world
                .query_filtered::<&Node, With<HudPanel>>()
                .single(world)
                .unwrap()
                .display
                == Display::None
            {
                continue;
            }
            shown += 1;
            // Two frames to be laid out, one more to follow.
            if shown < 4 {
                continue;
            }
            let area = world
                .query_filtered::<&ComputedNode, With<GraphArea>>()
                .single(world)
                .unwrap()
                .size()
                .round()
                .as_uvec2();
            let image = world
                .query_filtered::<&ImageNode, With<GraphImage>>()
                .single(world)
                .unwrap()
                .image
                .clone();
            let picture = world
                .resource::<Assets<Image>>()
                .get(&image)
                .unwrap()
                .size();
            assert_eq!(picture, area, "frame {shown} of the panel");
            if shown > 40 {
                break;
            }
        }
        assert!(shown >= 4, "the panel appeared");
    }
}
