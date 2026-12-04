//! The settings pop-up: a gear "Settings" button in the top-right slot (key `S`) that
//! opens a compact panel with the bean count, bean physics, demo speed, the roastery
//! scenery, the roast graph, the FPS counter and the help hint. `Esc` or a click outside closes it.
//!
//! The panel holds no rules of its own: bean, physics and speed changes are
//! [`SettingsRequest`] messages that `roaster::settings` validates (Idle or Done only
//! for beans and physics); the FPS counter and help hint flip their own resources, the
//! same ones `F3` flips. Values and greyed-out states are refreshed only when something
//! they show changed.

use super::help::{HelpOpen, ShowHelpHint};
use super::hud::RoastHud;
use super::style::*;
use super::{UiOverlay, UiPointer, UiSlots};
use crate::fps::ShowFps;
use crate::roaster::ReduceMotion;
use crate::roaster::{
    BEAN_STEPS, BeanSettling, GAME_SPEEDS, PhysicsMode, RoastCycle, RoastPhase, Settings,
    SettingsRequest, Step, can_step, speed_label, step_in, thousands,
};
use crate::scenery::{Scenery, SceneryRequest};
use bevy::asset::RenderAssetUsages;
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

/// Whether the pop-up is showing. Closed by default.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingsOpen(pub bool);

/// The note under the bean controls while they cannot change.
pub const NOTE_BUSY: &str = "Finish or abort the roast to change";
pub const NOTE_SETTLING: &str = "Settling beans…";
const NOTE_LOCKED: &str = "Fixed for this run";

/// Every button in the panel.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    BeansDown,
    BeansUp,
    Physics,
    SpeedDown,
    SpeedUp,
    Pause,
    Auto,
    QuickWaits,
    CrackSlow,
    Scenery,
    ReduceMotion,
    Graph,
    Fps,
    HelpHint,
}

/// What a click on a [`Control`] does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Request(SettingsRequest),
    /// Show (`true`) or hide the room.
    Scenery(bool),
    ToggleReduceMotion,
    ToggleGraph,
    ToggleFps,
    ToggleHelpHint,
}

impl Control {
    /// The action a click sends, from the current values. Pure.
    pub fn action(self, settings: &Settings, mode: PhysicsMode, scenery: bool) -> Action {
        use SettingsRequest::*;
        match self {
            Self::BeansDown => {
                Action::Request(Beans(step_in(&BEAN_STEPS, settings.bean_count, Step::Down)))
            }
            Self::BeansUp => {
                Action::Request(Beans(step_in(&BEAN_STEPS, settings.bean_count, Step::Up)))
            }
            Self::Physics => Action::Request(Physics(mode != PhysicsMode::Custom)),
            Self::SpeedDown => {
                Action::Request(Speed(step_in(&GAME_SPEEDS, settings.speed, Step::Down)))
            }
            Self::SpeedUp => {
                Action::Request(Speed(step_in(&GAME_SPEEDS, settings.speed, Step::Up)))
            }
            Self::Pause => Action::Request(Pause(!settings.paused)),
            Self::Auto => Action::Request(Auto(!settings.auto_roast)),
            Self::QuickWaits => Action::Request(QuickWaits(!settings.quick_waits)),
            Self::CrackSlow => Action::Request(CrackSlow(!settings.slow_at_crack)),
            Self::Scenery => Action::Scenery(!scenery),
            Self::ReduceMotion => Action::ToggleReduceMotion,
            Self::Graph => Action::ToggleGraph,
            Self::Fps => Action::ToggleFps,
            Self::HelpHint => Action::ToggleHelpHint,
        }
    }
}

/// Everything the panel shows, so a redraw happens only when one of these changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub settings: Settings,
    pub mode: PhysicsMode,
    pub phase: RoastPhase,
    pub settling: bool,
    pub scenery: bool,
    pub reduce_motion: bool,
    /// The roast graph is switched on.
    pub graph: bool,
    pub fps: bool,
    pub hint: bool,
}

impl View {
    /// Whether `control` can be used now (otherwise it is greyed out).
    pub fn enabled(&self, control: Control) -> bool {
        let s = &self.settings;
        let beans = s.can_change_beans(self.phase, self.settling);
        match control {
            Control::BeansDown => beans && can_step(&BEAN_STEPS, s.bean_count, Step::Down),
            Control::BeansUp => beans && can_step(&BEAN_STEPS, s.bean_count, Step::Up),
            Control::Physics => s.can_toggle_physics(self.phase, self.mode, self.settling),
            Control::SpeedDown => {
                s.can_change_speed() && can_step(&GAME_SPEEDS, s.speed, Step::Down)
            }
            Control::SpeedUp => s.can_change_speed() && can_step(&GAME_SPEEDS, s.speed, Step::Up),
            Control::Pause => s.can_change_speed(),
            Control::Auto | Control::QuickWaits | Control::CrackSlow => !s.locked,
            Control::Scenery
            | Control::ReduceMotion
            | Control::Graph
            | Control::Fps
            | Control::HelpHint => true,
        }
    }

    /// Lit toggles.
    pub fn lit(&self, control: Control) -> bool {
        match control {
            Control::Physics => self.mode != PhysicsMode::Off,
            Control::Pause => self.settings.paused,
            Control::Auto => self.settings.auto_roast,
            Control::QuickWaits => self.settings.quick_waits,
            Control::CrackSlow => self.settings.slow_at_crack,
            Control::Scenery => self.scenery,
            Control::ReduceMotion => self.reduce_motion,
            Control::Graph => self.graph,
            Control::Fps => self.fps,
            Control::HelpHint => self.hint,
            _ => false,
        }
    }

    /// The hint under the bean controls: text and whether it is accented (progress)
    /// rather than dim (a reason they are greyed out). `None` when there is nothing to say.
    pub fn note(&self) -> Option<(&'static str, bool)> {
        if self.settling {
            Some((NOTE_SETTLING, true))
        } else if self.settings.locked {
            Some((NOTE_LOCKED, false))
        } else if !matches!(self.phase, RoastPhase::Idle | RoastPhase::Done) {
            Some((NOTE_BUSY, false))
        } else {
            None
        }
    }

    fn physics_text(&self) -> &'static str {
        match self.mode {
            PhysicsMode::Off => "Off",
            _ => "On",
        }
    }
}

/// A greyscale gear (eight teeth, a hole) with anti-aliased edges, drawn in code.
pub fn gear_image() -> Image {
    const N: u32 = 64;
    let mut data = Vec::with_capacity((N * N * 4) as usize);
    let c = (N as f32 - 1.0) / 2.0;
    for y in 0..N {
        for x in 0..N {
            let (dx, dy) = (x as f32 - c, y as f32 - c);
            let r = (dx * dx + dy * dy).sqrt();
            let a = dy.atan2(dx);
            // Tooth profile: a rounded square wave around the rim.
            let tooth = (8.0 * a).cos().mul_add(2.2, 0.0).clamp(-1.0, 1.0);
            let outer = 25.0 + 5.5 * tooth;
            let alpha = (outer - r + 0.5).clamp(0.0, 1.0) * (r - 9.5 + 0.5).clamp(0.0, 1.0);
            data.extend_from_slice(&[255, 255, 255, (alpha * 255.0).round() as u8]);
        }
    }
    Image::new(
        Extent3d {
            width: N,
            height: N,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )
}

#[derive(Component)]
struct GearButton;
#[derive(Component)]
struct SettingsBackdrop;
#[derive(Component)]
struct SettleChip;

/// A piece of text the panel keeps up to date.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
enum Value {
    Beans,
    Speed,
    Paused,
    AutoRoast,
    QuickWaits,
    CrackSlow,
    Physics,
    Scenery,
    ReduceMotion,
    Graph,
    Fps,
    HelpHint,
    Note,
}

pub struct SettingsPlugin;

impl Plugin for SettingsPlugin {
    fn build(&self, app: &mut App) {
        let open = std::env::var_os("COFFEEVISUAL_UI_SETTINGS").is_some_and(|v| !v.is_empty());
        app.insert_resource(SettingsOpen(open))
            .add_systems(Startup, spawn_settings.after(super::spawn_root))
            .add_systems(PreUpdate, close_on_escape.after(InputSystems))
            .add_systems(
                Update,
                (
                    toggle_on_key,
                    gear_click,
                    exclusive_with_help,
                    show_hide,
                    click_controls,
                    refresh,
                )
                    .chain(),
            );
    }
}

fn spawn_settings(
    mut commands: Commands,
    font: Res<UiFont>,
    slots: Res<UiSlots>,
    overlay: Res<UiOverlay>,
    mut images: ResMut<Assets<Image>>,
) {
    let font = &*font;
    let gear = images.add(gear_image());
    let button = commands
        .spawn((GearButton, chip_button(font, "Settings", "S")))
        .id();
    let icon = commands
        .spawn((
            ImageNode::new(gear).with_color(TEXT),
            Node {
                width: Val::Px(16.0),
                height: Val::Px(16.0),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    commands.entity(button).insert_children(0, &[icon]);
    commands.entity(slots.top_right).add_child(button);

    // Full-screen backdrop: blocks picking and orbiting behind the panel and closes it
    // when clicked. The panel sits under the gear, in the top-right corner.
    let backdrop = commands
        .spawn((
            SettingsBackdrop,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::FlexEnd,
                align_items: AlignItems::FlexStart,
                padding: UiRect {
                    top: Val::Px(MARGIN + 88.0),
                    right: Val::Px(MARGIN),
                    ..default()
                },
                display: Display::None,
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.25)),
            GlobalZIndex(20),
            ChildOf(overlay.0),
        ))
        .observe(
            |click: On<Pointer<Click>>, mut open: ResMut<SettingsOpen>| {
                if click.button == PointerButton::Primary {
                    open.0 = false;
                }
            },
        )
        .id();

    let panel_id = commands
        .spawn((
            panel(Node {
                width: Val::Px(310.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(10.0),
                padding: UiRect::all(Val::Px(16.0)),
                ..default()
            }),
            ChildOf(backdrop),
        ))
        .observe(|mut click: On<Pointer<Click>>| click.propagate(false))
        .id();
    // Dense: it opens over the roast graph, which must not show through the rows.
    commands
        .entity(panel_id)
        .insert(BackgroundColor(PANEL_BG.with_alpha(0.99)));
    commands.spawn((text(font, FONT_TITLE, TEXT, "Settings"), ChildOf(panel_id)));

    let row = |commands: &mut Commands, label: &str, key: Option<&str>| -> Entity {
        let r = commands
            .spawn((
                Node {
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(GAP),
                    ..default()
                },
                Pickable::IGNORE,
                ChildOf(panel_id),
            ))
            .id();
        let left = commands
            .spawn((
                Node {
                    column_gap: Val::Px(6.0),
                    align_items: AlignItems::Center,
                    ..default()
                },
                Pickable::IGNORE,
                ChildOf(r),
            ))
            .id();
        commands.spawn((
            text(font, FONT_BODY, TEXT_DIM, label.to_uppercase()),
            ChildOf(left),
        ));
        if let Some(k) = key {
            commands.spawn((key_chip(font, k), ChildOf(left)));
        }
        r
    };
    let group = |commands: &mut Commands, parent: Entity| -> Entity {
        commands
            .spawn((
                Node {
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(6.0),
                    ..default()
                },
                Pickable::IGNORE,
                ChildOf(parent),
            ))
            .id()
    };
    let stepper = |commands: &mut Commands, parent: Entity, down, up, value, initial: &str| {
        let g = group(commands, parent);
        commands.spawn((down, step_button(font, "−"), ChildOf(g)));
        commands.spawn((
            Node {
                width: Val::Px(66.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(g),
            children![(value, text(font, FONT_BODY, TEXT, initial))],
        ));
        commands.spawn((up, step_button(font, "+"), ChildOf(g)));
    };
    let toggle = |commands: &mut Commands, parent: Entity, control, value, initial: &str| {
        let g = group(commands, parent);
        let b = commands
            .spawn((control, toggle_button(font, initial), ChildOf(g)))
            .id();
        // The label inside the toggle is the value text.
        commands.queue(move |world: &mut World| {
            let label = world.get::<Children>(b).and_then(|c| c.first().copied());
            if let Some(l) = label {
                world.entity_mut(l).insert(value);
            }
        });
    };

    let r = row(&mut commands, "Beans", None);
    stepper(
        &mut commands,
        r,
        Control::BeansDown,
        Control::BeansUp,
        Value::Beans,
        "3,000",
    );
    let r = row(&mut commands, "Physics", None);
    toggle(&mut commands, r, Control::Physics, Value::Physics, "On");
    // Why the bean controls are greyed out, or that the pile is settling.
    commands.spawn((
        Value::Note,
        text(font, FONT_SMALL, TEXT_DIM, ""),
        Node {
            display: Display::None,
            ..default()
        },
        ChildOf(panel_id),
    ));
    commands.spawn((separator_h(), ChildOf(panel_id)));
    let r = row(&mut commands, "Game speed", Some("[ ]"));
    stepper(
        &mut commands,
        r,
        Control::SpeedDown,
        Control::SpeedUp,
        Value::Speed,
        "3x",
    );
    let r = row(&mut commands, "Pause", Some("."));
    toggle(&mut commands, r, Control::Pause, Value::Paused, "Off");
    let r = row(&mut commands, "Auto roast", None);
    toggle(&mut commands, r, Control::Auto, Value::AutoRoast, "On");
    let r = row(&mut commands, "Quick waits", None);
    toggle(
        &mut commands,
        r,
        Control::QuickWaits,
        Value::QuickWaits,
        "On",
    );
    let r = row(&mut commands, "Slow at 1st crack", None);
    toggle(&mut commands, r, Control::CrackSlow, Value::CrackSlow, "On");
    commands.spawn((separator_h(), ChildOf(panel_id)));
    let r = row(&mut commands, "Scenery", None);
    toggle(&mut commands, r, Control::Scenery, Value::Scenery, "On");
    let r = row(&mut commands, "Reduce motion", None);
    toggle(
        &mut commands,
        r,
        Control::ReduceMotion,
        Value::ReduceMotion,
        "Off",
    );
    let r = row(&mut commands, "Roast graph", Some("M"));
    toggle(&mut commands, r, Control::Graph, Value::Graph, "On");
    let r = row(&mut commands, "FPS counter", Some("F3"));
    toggle(&mut commands, r, Control::Fps, Value::Fps, "On");
    let r = row(&mut commands, "Help hint", Some("H"));
    toggle(&mut commands, r, Control::HelpHint, Value::HelpHint, "On");
    commands.spawn((
        text(
            font,
            FONT_SMALL,
            TEXT_OFF,
            "Esc or a click outside closes this panel",
        ),
        ChildOf(panel_id),
    ));

    // A small note under the progress strip while a new pile settles, whether or not
    // the panel is open.
    commands.spawn((
        SettleChip,
        panel(Node {
            position_type: PositionType::Absolute,
            top: Val::Px(MARGIN + 52.0),
            left: Val::Percent(50.0),
            margin: UiRect::left(Val::Px(-80.0)),
            width: Val::Px(160.0),
            justify_content: JustifyContent::Center,
            padding: UiRect::axes(Val::Px(PAD), Val::Px(6.0)),
            display: Display::None,
            ..default()
        }),
        Pickable::IGNORE,
        children![text(font, FONT_BODY, ACCENT, NOTE_SETTLING)],
    ));
}

/// A thin horizontal rule between groups of rows.
fn separator_h() -> impl Bundle {
    (
        Node {
            height: Val::Px(1.0),
            align_self: AlignSelf::Stretch,
            ..default()
        },
        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.12)),
        Pickable::IGNORE,
    )
}

/// Runs right after the keyboard is read: with the pop-up open, Esc closes it and is
/// swallowed, so it does not also abort the roast.
fn close_on_escape(mut keys: ResMut<ButtonInput<KeyCode>>, mut open: ResMut<SettingsOpen>) {
    if open.0 && keys.just_pressed(KeyCode::Escape) {
        keys.clear_just_pressed(KeyCode::Escape);
        open.0 = false;
    }
}

fn toggle_on_key(keys: Res<ButtonInput<KeyCode>>, mut open: ResMut<SettingsOpen>) {
    if keys.just_pressed(KeyCode::KeyS) {
        open.0 = !open.0;
    }
}

fn gear_click(
    gear: Query<&Interaction, (With<GearButton>, Changed<Interaction>)>,
    mut open: ResMut<SettingsOpen>,
) {
    if gear.iter().any(|i| *i == Interaction::Pressed) {
        open.0 = !open.0;
    }
}

/// The help panel and this pop-up never show together: whichever opened last wins.
fn exclusive_with_help(mut open: ResMut<SettingsOpen>, mut help: ResMut<HelpOpen>) {
    if open.is_changed() && open.0 && help.0 {
        help.0 = false;
    } else if help.is_changed() && help.0 && open.0 {
        open.0 = false;
    }
}

fn show_hide(
    open: Res<SettingsOpen>,
    mut backdrop: Query<&mut Node, With<SettingsBackdrop>>,
    mut gear: Query<&mut ButtonState, With<GearButton>>,
    mut ui: ResMut<UiPointer>,
) {
    if !open.is_changed() {
        return;
    }
    for mut n in &mut backdrop {
        n.display = if open.0 { Display::Flex } else { Display::None };
    }
    for mut s in &mut gear {
        s.lit = open.0;
    }
    if open.0 {
        // A click that opens the panel must not also start an orbit drag.
        ui.press_on_ui = true;
    }
}

#[allow(clippy::too_many_arguments)]
fn click_controls(
    buttons: Query<(&Control, &Interaction, &ButtonState), Changed<Interaction>>,
    settings: Res<Settings>,
    mode: Res<PhysicsMode>,
    scenery: Res<Scenery>,
    mut requests: MessageWriter<SettingsRequest>,
    mut room: MessageWriter<SceneryRequest>,
    mut reduce: ResMut<ReduceMotion>,
    mut graph: ResMut<RoastHud>,
    mut fps: ResMut<ShowFps>,
    mut hint: ResMut<ShowHelpHint>,
) {
    for (control, interaction, state) in &buttons {
        if *interaction != Interaction::Pressed || !state.enabled {
            continue;
        }
        match control.action(&settings, *mode, scenery.0) {
            Action::Request(r) => {
                requests.write(r);
            }
            Action::Scenery(on) => {
                room.write(SceneryRequest(on));
            }
            Action::ToggleReduceMotion => reduce.0 = !reduce.0,
            Action::ToggleGraph => graph.enabled = !graph.enabled,
            Action::ToggleFps => fps.0 = !fps.0,
            Action::ToggleHelpHint => hint.0 = !hint.0,
        }
    }
}

/// Brings the buttons and texts up to date, only when something they show changed.
#[allow(clippy::too_many_arguments)]
fn refresh(
    settings: Res<Settings>,
    mode: Res<PhysicsMode>,
    cycle: Res<RoastCycle>,
    settling: Res<BeanSettling>,
    scenery: Res<Scenery>,
    reduce: Res<ReduceMotion>,
    graph: Res<RoastHud>,
    fps: Res<ShowFps>,
    hint: Res<ShowHelpHint>,
    mut last: Local<Option<View>>,
    mut buttons: Query<(&Control, &mut ButtonState)>,
    mut texts: Query<(&Value, &mut Text, &mut TextColor)>,
    mut notes: Query<(&Value, &mut Node), Without<SettleChip>>,
    mut chip: Query<&mut Node, (With<SettleChip>, Without<Value>)>,
) {
    let view = View {
        settings: *settings,
        mode: *mode,
        phase: cycle.phase,
        settling: settling.0,
        scenery: scenery.0,
        reduce_motion: reduce.0,
        graph: graph.enabled,
        fps: fps.0,
        hint: hint.0,
    };
    if *last == Some(view) {
        return;
    }
    *last = Some(view);
    for (control, mut state) in &mut buttons {
        let new = ButtonState {
            lit: view.lit(*control),
            enabled: view.enabled(*control),
        };
        if *state != new {
            *state = new;
        }
    }
    let on_off = |b: bool| if b { "On" } else { "Off" };
    for (value, mut text, mut color) in &mut texts {
        let s = match value {
            Value::Beans => thousands(view.settings.bean_count),
            Value::Speed => speed_label(view.settings.speed),
            Value::Paused => on_off(view.settings.paused).to_string(),
            Value::AutoRoast => on_off(view.settings.auto_roast).to_string(),
            Value::QuickWaits => on_off(view.settings.quick_waits).to_string(),
            Value::CrackSlow => on_off(view.settings.slow_at_crack).to_string(),
            Value::Physics => view.physics_text().to_string(),
            Value::Scenery => on_off(view.scenery).to_string(),
            Value::ReduceMotion => on_off(view.reduce_motion).to_string(),
            Value::Graph => on_off(view.graph).to_string(),
            Value::Fps => on_off(view.fps).to_string(),
            Value::HelpHint => on_off(view.hint).to_string(),
            Value::Note => {
                if let Some((note, accent)) = view.note() {
                    color.0 = if accent { ACCENT } else { TEXT_DIM };
                    note.to_string()
                } else {
                    String::new()
                }
            }
        };
        if text.0 != s {
            text.0 = s;
        }
    }
    for (_, mut n) in notes.iter_mut().filter(|(v, _)| **v == Value::Note) {
        let d = if view.note().is_some() {
            Display::Flex
        } else {
            Display::None
        };
        if n.display != d {
            n.display = d;
        }
    }
    for mut n in &mut chip {
        let d = if view.settling {
            Display::Flex
        } else {
            Display::None
        };
        if n.display != d {
            n.display = d;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(phase: RoastPhase) -> View {
        View {
            settings: Settings::new(3_000, false),
            mode: PhysicsMode::Custom,
            phase,
            settling: false,
            scenery: true,
            reduce_motion: false,
            graph: true,
            fps: true,
            hint: true,
        }
    }

    #[test]
    fn the_roast_graph_row_toggles_any_time() {
        let s = Settings::new(3_000, false);
        let m = PhysicsMode::Custom;
        assert_eq!(Control::Graph.action(&s, m, true), Action::ToggleGraph);
        let mut v = view(RoastPhase::Roast);
        assert!(v.enabled(Control::Graph) && v.lit(Control::Graph));
        v.graph = false;
        assert!(!v.lit(Control::Graph));
    }

    #[test]
    fn reduce_motion_toggles_any_time() {
        let s = Settings::new(3_000, true);
        let m = PhysicsMode::Custom;
        assert_eq!(
            Control::ReduceMotion.action(&s, m, true),
            Action::ToggleReduceMotion
        );
        for phase in [RoastPhase::Idle, RoastPhase::Roast, RoastPhase::Cool] {
            let v = view(phase);
            assert!(v.enabled(Control::ReduceMotion));
            assert!(!v.lit(Control::ReduceMotion));
        }
    }

    #[test]
    fn scenery_button_flips_the_room_any_time() {
        let s = Settings::new(3_000, true);
        let m = PhysicsMode::Custom;
        assert_eq!(Control::Scenery.action(&s, m, true), Action::Scenery(false));
        assert_eq!(Control::Scenery.action(&s, m, false), Action::Scenery(true));
        for phase in [RoastPhase::Idle, RoastPhase::Roast] {
            assert!(view(phase).enabled(Control::Scenery));
        }
        let mut v = view(RoastPhase::Idle);
        v.settings.locked = true;
        assert!(v.enabled(Control::Scenery), "bench runs still allow it");
        assert!(v.lit(Control::Scenery));
    }

    #[test]
    fn buttons_send_the_next_step_of_each_list() {
        let s = Settings::new(3_000, false);
        let m = PhysicsMode::Custom;
        use SettingsRequest::*;
        assert_eq!(
            Control::BeansDown.action(&s, m, true),
            Action::Request(Beans(1_000))
        );
        assert_eq!(
            Control::BeansUp.action(&s, m, true),
            Action::Request(Beans(5_000))
        );
        assert_eq!(
            Control::SpeedDown.action(&s, m, true),
            Action::Request(Speed(1.0))
        );
        assert_eq!(
            Control::SpeedUp.action(&s, m, true),
            Action::Request(Speed(6.0))
        );
        assert_eq!(
            Control::Physics.action(&s, m, true),
            Action::Request(Physics(false))
        );
        assert_eq!(
            Control::Physics.action(&s, PhysicsMode::Off, true),
            Action::Request(Physics(true))
        );
        assert_eq!(Control::Fps.action(&s, m, true), Action::ToggleFps);
        assert_eq!(
            Control::HelpHint.action(&s, m, true),
            Action::ToggleHelpHint
        );
    }

    #[test]
    fn bean_and_physics_controls_grey_out_unless_idle_or_done() {
        for (phase, ok) in [
            (RoastPhase::Idle, true),
            (RoastPhase::Done, true),
            (RoastPhase::Preheat, false),
            (RoastPhase::Roast, false),
            (RoastPhase::Cool, false),
        ] {
            let v = view(phase);
            assert_eq!(v.enabled(Control::BeansUp), ok, "{phase:?}");
            assert_eq!(v.enabled(Control::BeansDown), ok);
            assert_eq!(v.enabled(Control::Physics), ok);
            assert_eq!(v.note().is_some(), !ok);
            // Speed, FPS and the hint always work.
            assert!(v.enabled(Control::SpeedUp) && v.enabled(Control::SpeedDown));
            assert!(v.enabled(Control::Fps) && v.enabled(Control::HelpHint));
        }
        assert_eq!(view(RoastPhase::Roast).note(), Some((NOTE_BUSY, false)));
    }

    #[test]
    fn steppers_stop_at_the_ends() {
        let mut v = view(RoastPhase::Idle);
        v.settings.bean_count = 5_000;
        assert!(!v.enabled(Control::BeansUp) && v.enabled(Control::BeansDown));
        v.settings.bean_count = 300;
        assert!(v.enabled(Control::BeansUp) && !v.enabled(Control::BeansDown));
        v.settings.speed = 12.0;
        assert!(!v.enabled(Control::SpeedUp) && v.enabled(Control::SpeedDown));
        v.settings.speed = 1.0;
        assert!(v.enabled(Control::SpeedUp) && !v.enabled(Control::SpeedDown));
    }

    #[test]
    fn settling_greys_everything_and_says_so() {
        let mut v = view(RoastPhase::Idle);
        v.settling = true;
        assert!(!v.enabled(Control::BeansUp) && !v.enabled(Control::Physics));
        assert_eq!(v.note(), Some((NOTE_SETTLING, true)));
    }

    #[test]
    fn physics_cannot_come_on_for_too_many_beans() {
        let mut v = view(RoastPhase::Idle);
        v.mode = PhysicsMode::Off;
        v.settings.bean_count = 20_000;
        assert!(!v.enabled(Control::Physics));
        assert_eq!(v.physics_text(), "Off");
        assert!(!v.lit(Control::Physics));
        v.settings.bean_count = 5_000;
        assert!(v.enabled(Control::Physics));
    }

    #[test]
    fn escape_closes_the_popup_and_is_swallowed() {
        let mut app = App::new();
        app.insert_resource(SettingsOpen(true))
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, close_on_escape);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        app.update();
        assert!(!app.world().resource::<SettingsOpen>().0);
        assert!(
            !app.world()
                .resource::<ButtonInput<KeyCode>>()
                .just_pressed(KeyCode::Escape),
            "Esc must not reach the roast cycle"
        );
    }

    #[test]
    fn s_toggles_and_the_help_panel_gives_way() {
        let mut app = App::new();
        app.init_resource::<SettingsOpen>()
            .insert_resource(HelpOpen(true))
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, (toggle_on_key, exclusive_with_help).chain());
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyS);
        app.update();
        assert!(app.world().resource::<SettingsOpen>().0);
        assert!(!app.world().resource::<HelpOpen>().0, "help closed");
        // Opening help closes the pop-up.
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        app.world_mut().resource_mut::<HelpOpen>().0 = true;
        app.update();
        assert!(!app.world().resource::<SettingsOpen>().0);
        assert!(app.world().resource::<HelpOpen>().0);
    }

    #[test]
    fn the_gear_has_a_hole_and_teeth() {
        let img = gear_image();
        let data = img.data.as_ref().expect("pixels");
        let alpha = |x: u32, y: u32| data[((y * 64 + x) * 4 + 3) as usize];
        assert_eq!(alpha(32, 32), 0, "hole in the middle");
        assert_eq!(alpha(0, 0), 0, "transparent corner");
        assert_eq!(alpha(32 + 17, 32), 255, "solid body");
    }

    #[test]
    fn refresh_updates_values_and_only_hides_the_note_when_idle() {
        let mut app = App::new();
        app.insert_resource(Settings::new(1_000, false))
            .insert_resource(PhysicsMode::Off)
            .init_resource::<RoastCycle>()
            .init_resource::<BeanSettling>()
            .init_resource::<ShowFps>()
            .init_resource::<ShowHelpHint>()
            .init_resource::<ReduceMotion>()
            .init_resource::<RoastHud>()
            .insert_resource(Scenery(true))
            .add_systems(Update, refresh);
        let spawn = |app: &mut App, v: Value| {
            app.world_mut()
                .spawn((v, Text::new("?"), TextColor(TEXT), Node::default()))
                .id()
        };
        let beans = spawn(&mut app, Value::Beans);
        let physics = spawn(&mut app, Value::Physics);
        let note = spawn(&mut app, Value::Note);
        let button = app
            .world_mut()
            .spawn((Control::BeansUp, ButtonState::default()))
            .id();
        app.update();
        let w = app.world();
        assert_eq!(w.get::<Text>(beans).unwrap().0, "1,000");
        assert_eq!(w.get::<Text>(physics).unwrap().0, "Off");
        assert_eq!(
            w.get::<Node>(beans).unwrap().display,
            Display::Flex,
            "values stay visible when idle"
        );
        assert_eq!(w.get::<Node>(note).unwrap().display, Display::None);
        assert!(w.get::<ButtonState>(button).unwrap().enabled);
        // Mid-roast the bean controls grey out and the note appears.
        app.world_mut().resource_mut::<RoastCycle>().phase = RoastPhase::Roast;
        app.update();
        let w = app.world();
        assert!(!w.get::<ButtonState>(button).unwrap().enabled);
        assert_eq!(w.get::<Node>(note).unwrap().display, Display::Flex);
        assert_eq!(w.get::<Text>(note).unwrap().0, NOTE_BUSY);
        assert_eq!(w.get::<Node>(beans).unwrap().display, Display::Flex);
    }
}
