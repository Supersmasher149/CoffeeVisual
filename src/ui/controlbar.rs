//! The clickable control bar along the bottom centre: cycle buttons, the five
//! machine toggles, E-STOP and Reset, the gas and airflow dials with Pause, and the
//! camera views.
//!
//! Every button sends the same message its key sends ([`CycleAction`],
//! [`RoasterCommand`], [`CameraView`]); there is no logic of its own beyond what
//! lights up and what is greyed out.

use super::hud::RoastHud;
use super::style::*;
use super::{UiPointer, UiSlots};
use crate::roaster::DIAL_KEYS;
use crate::roaster::{
    BeanSettling, CameraRig, CameraView, CycleAction, CycleGate, DialKeys, RoastCycle, RoastPhase,
    RoasterCommand, RoasterControls, Settings, SettingsRequest,
};
use bevy::prelude::*;

/// What a bar button does.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub enum BarAction {
    /// Enter: Start / Skip / New roast. Never the drop.
    Next,
    /// `D`: drop the roast.
    Drop,
    /// Esc.
    Abort,
    Hopper,
    Discharge,
    Trier,
    Drum,
    Agitator,
    EStop,
    Reset,
    GasDown,
    GasUp,
    AirDown,
    AirUp,
    /// `.`: pause and resume.
    Pause,
    /// `M`: show or hide the roast graph.
    Graph,
    View(CameraView),
}

/// The message a button sends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dispatch {
    Cycle(CycleAction),
    Roaster(RoasterCommand),
    View(CameraView),
    /// Flip pause (the message depends on the current state, see `clicks`).
    TogglePause,
    /// What the `M` key does where the camera is.
    ToggleGraph,
}

impl BarAction {
    pub const MACHINE: [BarAction; 5] = [
        Self::Hopper,
        Self::Discharge,
        Self::Trier,
        Self::Drum,
        Self::Agitator,
    ];

    /// The heat dials, in the order of [`DIAL_KEYS`] (up and down are gas).
    pub const DIALS: [BarAction; 4] = [Self::GasUp, Self::GasDown, Self::AirUp, Self::AirDown];

    /// The same message the matching key sends.
    pub fn dispatch(self) -> Dispatch {
        use RoasterCommand::*;
        match self {
            Self::Next => Dispatch::Cycle(CycleAction::Next),
            Self::Drop => Dispatch::Cycle(CycleAction::Drop),
            Self::Abort => Dispatch::Cycle(CycleAction::Abort),
            Self::Hopper => Dispatch::Roaster(ToggleHopperGate),
            Self::Discharge => Dispatch::Roaster(ToggleDischarge),
            Self::Trier => Dispatch::Roaster(ToggleTrier),
            Self::Drum => Dispatch::Roaster(ToggleDrum),
            Self::Agitator => Dispatch::Roaster(ToggleAgitator),
            Self::EStop => Dispatch::Roaster(EmergencyStop),
            Self::Reset => Dispatch::Roaster(Reset),
            Self::GasUp => Dispatch::Roaster(DIAL_KEYS[0].1),
            Self::GasDown => Dispatch::Roaster(DIAL_KEYS[1].1),
            Self::AirUp => Dispatch::Roaster(DIAL_KEYS[2].1),
            Self::AirDown => Dispatch::Roaster(DIAL_KEYS[3].1),
            Self::Pause => Dispatch::TogglePause,
            Self::Graph => Dispatch::ToggleGraph,
            Self::View(v) => Dispatch::View(v),
        }
    }

    /// Key hint shown on the button.
    pub fn key(self) -> &'static str {
        match self {
            Self::Next => "Enter",
            Self::Drop => "D",
            Self::Abort => "Esc",
            Self::Hopper => "Z",
            Self::Discharge => "X",
            Self::Trier => "C",
            Self::Drum => "V",
            Self::Agitator => "N",
            Self::EStop => "Space",
            Self::Reset => "Backspace",
            Self::GasUp => "Up",
            Self::GasDown => "Down",
            Self::AirUp => "Right",
            Self::AirDown => "Left",
            Self::Pause => ".",
            Self::Graph => "M",
            Self::View(CameraView::Front) => "F",
            Self::View(CameraView::Back) => "B",
            Self::View(CameraView::Left) => "L",
            Self::View(CameraView::Right) => "R",
            Self::View(CameraView::ThreeQuarter) => "T",
            Self::View(CameraView::Bean) => "G",
        }
    }

    /// Button text (the Next button's changes with the phase, see [`next_label`]).
    pub fn label(self) -> &'static str {
        match self {
            Self::Next => "Start",
            Self::Drop => "Drop",
            Self::Abort => "Abort",
            Self::Hopper => "Hopper",
            Self::Discharge => "Discharge",
            Self::Trier => "Trier",
            Self::Drum => "Drum",
            Self::Agitator => "Agitator",
            Self::EStop => "E-STOP",
            Self::Reset => "Reset",
            Self::GasUp => "Gas +",
            Self::GasDown => "Gas -",
            Self::AirUp => "Air +",
            Self::AirDown => "Air -",
            Self::Pause => "Pause",
            Self::Graph => "Graph",
            Self::View(CameraView::Front) => "Front",
            Self::View(CameraView::Back) => "Back",
            Self::View(CameraView::Left) => "Left",
            Self::View(CameraView::Right) => "Right",
            Self::View(CameraView::ThreeQuarter) => "3/4",
            Self::View(CameraView::Bean) => "Bean",
        }
    }

    /// Lit when the part it toggles is on (open, out or running).
    #[cfg(test)]
    pub fn lit(self, c: &RoasterControls) -> bool {
        self.lit_with(c, false)
    }

    /// As [`Self::lit`], and Pause is lit while time is stopped.
    pub fn lit_with(self, c: &RoasterControls, paused: bool) -> bool {
        match self {
            Self::Pause => paused,
            Self::Hopper => c.hopper_gate_open,
            Self::Discharge => c.discharge_gate_open,
            Self::Trier => c.trier_out,
            Self::Drum => c.drum_running,
            Self::Agitator => c.agitator_running,
            _ => false,
        }
    }

    /// Greyed out when it makes no sense in `phase`: there is nothing to abort while
    /// idle, the roast is the one phase that is dropped and not skipped. The machine toggles stay usable in
    /// every phase because the cycle only touches a part when its wanted state
    /// changes, so a manual toggle is never fought.
    ///
    /// While `settling` (a fresh bean pile is still settling) the cycle ignores
    /// input, so Start/Next and Abort are greyed out too.
    pub fn enabled(self, phase: RoastPhase, settling: bool) -> bool {
        match self {
            Self::Next => !settling && phase != RoastPhase::Roast,
            Self::Abort => !settling && phase != RoastPhase::Idle,
            Self::Drop => phase == RoastPhase::Roast,
            _ => true,
        }
    }
}

/// Text of the Next button: what Enter does in `phase`.
pub fn next_label(phase: RoastPhase) -> &'static str {
    match phase {
        RoastPhase::Idle => "Start",
        RoastPhase::Done => "New roast",
        _ => "Skip",
    }
}

pub struct ControlBarPlugin;

/// The bar's panel (the layout test keeps other panels off it).
#[derive(Component)]
pub(super) struct BarPanel;

impl Plugin for ControlBarPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_bar.after(super::spawn_root))
            .add_systems(Update, (update_states, clicks).chain());
    }
}

fn spawn_bar(mut commands: Commands, font: Res<UiFont>, slots: Res<UiSlots>) {
    let font = &*font;
    let bar = commands
        .spawn((
            BarPanel,
            panel(Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Px(GAP),
                ..default()
            }),
            ChildOf(slots.bottom_centre),
        ))
        .id();
    let row = |commands: &mut Commands| {
        commands
            .spawn((
                Node {
                    column_gap: Val::Px(6.0),
                    align_items: AlignItems::Stretch,
                    ..default()
                },
                Pickable::IGNORE,
                ChildOf(bar),
            ))
            .id()
    };
    let main = row(&mut commands);
    let put = |commands: &mut Commands, parent: Entity, action: BarAction| {
        let kind = match action {
            BarAction::Next | BarAction::Drop => ButtonKind::Primary,
            BarAction::EStop => ButtonKind::Danger,
            _ => ButtonKind::Normal,
        };
        commands.spawn((
            action,
            button(font, kind, action.label(), action.key()),
            ChildOf(parent),
        ));
    };
    put(&mut commands, main, BarAction::Next);
    put(&mut commands, main, BarAction::Drop);
    put(&mut commands, main, BarAction::Abort);
    commands.spawn((separator(), ChildOf(main)));
    for a in BarAction::MACHINE {
        put(&mut commands, main, a);
    }
    commands.spawn((separator(), ChildOf(main)));
    put(&mut commands, main, BarAction::EStop);
    put(&mut commands, main, BarAction::Reset);

    let heat = row(&mut commands);
    commands.entity(heat).insert(Node {
        column_gap: Val::Px(5.0),
        align_items: AlignItems::Center,
        ..default()
    });
    commands.spawn((text(font, FONT_SMALL, TEXT_DIM, "HEAT"), ChildOf(heat)));
    for action in BarAction::DIALS.into_iter().chain([BarAction::Pause]) {
        commands.spawn((
            action,
            chip_button(font, action.label(), action.key()),
            ChildOf(heat),
        ));
    }
    commands.spawn((text(font, FONT_SMALL, TEXT_DIM, "[ ] speed"), ChildOf(heat)));

    let views = row(&mut commands);
    commands.entity(views).insert(Node {
        column_gap: Val::Px(5.0),
        align_items: AlignItems::Center,
        ..default()
    });
    commands.spawn((text(font, FONT_SMALL, TEXT_DIM, "VIEW"), ChildOf(views)));
    commands.spawn((
        BarAction::Graph,
        chip_button(font, BarAction::Graph.label(), BarAction::Graph.key()),
        ChildOf(heat),
    ));
    for v in CameraView::ALL {
        let action = BarAction::View(v);
        // Camera buttons are small: one line, the key beside the name.
        commands.spawn((
            action,
            chip_button(font, action.label(), action.key()),
            ChildOf(views),
        ));
    }
}

/// Lights toggles from the machine state, greys out Next, Drop and Abort, relabels Next. Writes
/// only when something differs, so the styling system sees real changes only.
#[allow(clippy::too_many_arguments)]
fn update_states(
    controls: Res<RoasterControls>,
    cycle: Res<RoastCycle>,
    settling: Res<BeanSettling>,
    settings: Res<Settings>,
    gate: Res<CycleGate>,
    hud: Res<RoastHud>,
    rig: Res<CameraRig>,
    dials: Res<DialKeys>,
    mut last_graph: Local<Option<(bool, bool)>>,
    mut last_phase: Local<Option<RoastPhase>>,
    mut buttons: Query<(&BarAction, &mut ButtonState, &Children)>,
    mut labels: Query<&mut Text, With<ButtonLabel>>,
) {
    let phase_changed = *last_phase != Some(cycle.phase);
    // (lit, usable) of the Graph chip: it follows the camera as well as the switch.
    let mode = rig.shown();
    let graph = (hud.visible(mode, false), RoastHud::can_toggle(mode));
    if !controls.is_changed()
        && !phase_changed
        && !settling.is_changed()
        && !settings.is_changed()
        && !gate.is_changed()
        && !dials.is_changed()
        && *last_graph == Some(graph)
    {
        return;
    }
    *last_phase = Some(cycle.phase);
    *last_graph = Some(graph);
    for (action, mut state, children) in &mut buttons {
        let want = if *action == BarAction::Graph {
            ButtonState {
                lit: graph.0,
                enabled: graph.1,
            }
        } else {
            ButtonState {
                lit: action.lit_with(&controls, settings.paused),
                enabled: action.enabled(cycle.phase, settling.0)
                    && (*action != BarAction::Next || gate.allows_next(cycle.phase))
                    // The Cupping tray has the arrows: the dials rest.
                    && (dials.0 || !BarAction::DIALS.contains(action)),
            }
        };
        if *state != want {
            *state = want;
        }
        if phase_changed && *action == BarAction::Next {
            for child in children.iter() {
                if let Ok(mut t) = labels.get_mut(child) {
                    t.0 = next_label(cycle.phase).to_owned();
                }
            }
        }
    }
}

/// A press on an enabled button sends its message.
#[allow(clippy::too_many_arguments)]
fn clicks(
    buttons: Query<(&BarAction, &ButtonState, &Interaction), Changed<Interaction>>,
    mut ui: ResMut<UiPointer>,
    mut cycle: MessageWriter<CycleAction>,
    mut roaster: MessageWriter<RoasterCommand>,
    mut views: MessageWriter<CameraView>,
    settings: Res<Settings>,
    mut requests: MessageWriter<SettingsRequest>,
    mut hud: ResMut<RoastHud>,
    rig: Res<CameraRig>,
) {
    for (action, state, interaction) in &buttons {
        if *interaction != Interaction::Pressed || !state.enabled {
            continue;
        }
        ui.press_on_ui = true;
        match action.dispatch() {
            Dispatch::Cycle(a) => drop(cycle.write(a)),
            Dispatch::Roaster(c) => drop(roaster.write(c)),
            Dispatch::View(v) => drop(views.write(v)),
            Dispatch::TogglePause => drop(requests.write(SettingsRequest::Pause(!settings.paused))),
            Dispatch::ToggleGraph => hud.toggle(rig.shown()),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use RoasterCommand::*;

    #[test]
    fn buttons_send_what_the_keys_send() {
        let expect = [
            (BarAction::Next, Dispatch::Cycle(CycleAction::Next)),
            (BarAction::Drop, Dispatch::Cycle(CycleAction::Drop)),
            (BarAction::Abort, Dispatch::Cycle(CycleAction::Abort)),
            (BarAction::Hopper, Dispatch::Roaster(ToggleHopperGate)),
            (BarAction::Discharge, Dispatch::Roaster(ToggleDischarge)),
            (BarAction::Trier, Dispatch::Roaster(ToggleTrier)),
            (BarAction::Drum, Dispatch::Roaster(ToggleDrum)),
            (BarAction::Agitator, Dispatch::Roaster(ToggleAgitator)),
            (BarAction::EStop, Dispatch::Roaster(EmergencyStop)),
            (BarAction::Reset, Dispatch::Roaster(Reset)),
        ];
        for (a, d) in expect {
            assert_eq!(a.dispatch(), d, "{a:?}");
        }
        for v in CameraView::ALL {
            assert_eq!(BarAction::View(v).dispatch(), Dispatch::View(v));
        }
    }

    #[test]
    fn key_hints_match_the_bindings() {
        // The machine keys, in order, as the keyboard handler maps them.
        for (action, (key, cmd)) in BarAction::MACHINE.iter().zip(crate::roaster::PART_KEYS) {
            let letter = format!("{key:?}").replace("Key", "");
            assert_eq!(action.key(), letter, "{action:?}");
            assert_eq!(action.dispatch(), Dispatch::Roaster(cmd), "{action:?}");
        }
        for v in CameraView::ALL {
            let letter = format!("{:?}", v.key()).replace("Key", "");
            assert_eq!(BarAction::View(v).key(), letter, "{v:?}");
        }
    }

    #[test]
    fn heat_buttons_send_what_the_dial_keys_send() {
        for (action, (key, cmd)) in BarAction::DIALS.iter().zip(DIAL_KEYS) {
            let name = format!("{key:?}").replace("Arrow", "");
            assert_eq!(action.key(), name, "{action:?}");
            assert_eq!(action.dispatch(), Dispatch::Roaster(cmd), "{action:?}");
        }
        assert_eq!(BarAction::Graph.key(), "M");
        assert_eq!(BarAction::Graph.dispatch(), Dispatch::ToggleGraph);
        assert_eq!(crate::ui::hud::KEY, KeyCode::KeyM);
        assert_eq!(BarAction::Pause.key(), ".");
        assert_eq!(crate::roaster::PAUSE_KEY, KeyCode::Period);
        assert_eq!(BarAction::Pause.dispatch(), Dispatch::TogglePause);
        let c = RoasterControls::default();
        assert!(!BarAction::Pause.lit_with(&c, false) && BarAction::Pause.lit_with(&c, true));
    }

    #[test]
    fn toggles_light_from_the_controls() {
        let mut c = RoasterControls::default();
        assert!(BarAction::Drum.lit(&c) && BarAction::Agitator.lit(&c));
        assert!(!BarAction::Hopper.lit(&c) && !BarAction::Discharge.lit(&c));
        c.apply(ToggleHopperGate);
        c.apply(ToggleTrier);
        assert!(BarAction::Hopper.lit(&c) && BarAction::Trier.lit(&c));
        c.apply(EmergencyStop);
        assert!(!BarAction::Hopper.lit(&c) && !BarAction::Drum.lit(&c));
        assert!(BarAction::Trier.lit(&c), "e-stop leaves the trier");
        assert!(!BarAction::EStop.lit(&c) && !BarAction::Next.lit(&c));
    }

    #[test]
    fn the_roast_is_dropped_everything_else_is_skipped() {
        use RoastPhase::*;
        for phase in [Idle, Preheat, Charge, Roast, Drop, Cool, Done] {
            for a in [BarAction::EStop, BarAction::Reset, BarAction::Drum] {
                assert!(a.enabled(phase, false));
            }
            assert_eq!(BarAction::Abort.enabled(phase, false), phase != Idle);
            // Never both: the press that skips cannot be the one that drops.
            assert_eq!(BarAction::Drop.enabled(phase, false), phase == Roast);
            assert_eq!(BarAction::Next.enabled(phase, false), phase != Roast);
        }
        let key = format!("{:?}", crate::roaster::DROP_KEY).replace("Key", "");
        assert_eq!(BarAction::Drop.key(), key);
    }

    #[test]
    fn start_and_abort_are_disabled_while_settling() {
        use RoastPhase::*;
        for phase in [Idle, Preheat, Charge, Roast, Drop, Cool, Done] {
            assert!(!BarAction::Next.enabled(phase, true), "{phase:?}");
            assert!(!BarAction::Abort.enabled(phase, true), "{phase:?}");
            for a in [BarAction::EStop, BarAction::Reset, BarAction::Drum] {
                assert!(a.enabled(phase, true));
            }
        }
    }

    #[test]
    fn next_label_follows_the_phase() {
        assert_eq!(next_label(RoastPhase::Idle), "Start");
        assert_eq!(next_label(RoastPhase::Roast), "Skip");
        assert_eq!(next_label(RoastPhase::Cool), "Skip");
        assert_eq!(next_label(RoastPhase::Done), "New roast");
    }
}
