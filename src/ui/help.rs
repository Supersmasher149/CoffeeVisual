//! The "H  Help" hint (top left) and the centred help panel it opens.
//!
//! `H` toggles the panel. `Esc` closes it *before* anything else sees the key (so it
//! does not also abort a roast), and so does a click outside it.

use super::style::*;
use super::{UiOverlay, UiPointer, UiSlots};
use bevy::input::InputSystems;
use bevy::prelude::*;

/// Whether the help panel is showing. Hidden by default.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HelpOpen(pub bool);

/// Every key and mouse action, grouped. The panel is built from this, and a test
/// checks it against the real bindings.
pub const HELP: [(&str, &[(&str, &str)]); 8] = [
    (
        "Stations",
        &[
            ("1-5", "Buy / Roast / Bench / Cupping / Room"),
            ("Tab", "next station"),
            ("P", "Photo mode (free camera)"),
            ("Any key", "skips a fly-over"),
            ("← →", "Buy: pick a coffee (or click it)"),
            ("Enter", "buy · at the Bench: confirm"),
        ],
    ),
    (
        "Photo camera",
        &[
            ("Drag", "orbit"),
            ("Scroll", "zoom"),
            ("F B L R", "front / back / left / right"),
            ("T", "three-quarter view"),
            ("G", "fly in to the coffee bean"),
        ],
    ),
    (
        "Machine",
        &[
            ("Click", "a part or console button"),
            ("Z", "hopper gate"),
            ("X", "discharge gate"),
            ("C", "trier"),
            ("V", "drum motor"),
            ("N", "agitator motor"),
            ("Space", "emergency stop"),
            ("Backspace", "reset machine"),
        ],
    ),
    (
        "Roast",
        &[
            ("Enter", "start / skip a wait / new roast"),
            ("D", "drop the roast"),
            ("Up Down", "gas up / down (5%)"),
            ("Right Left", "airflow up / down (5%)"),
            ("Knobs", "drag or scroll: gas / airflow"),
            (".", "pause / resume"),
            ("M", "roast graph show / hide"),
            ("[ ]", "slower / faster: 1x 3x 6x 12x"),
            ("Esc", "abort (emergency stop)"),
        ],
    ),
    (
        "Display",
        &[("S", "settings"), ("F3", "FPS counter"), ("H", "this help")],
    ),
    (
        "Cupping (in the game)",
        &[
            ("Click", "a cup on the tray or its chip"),
            ("Left Right", "choose a cup"),
            ("Enter", "pick your cup, then reveal"),
        ],
    ),
    (
        "Result card (in the game)",
        &[("Enter", "roast the same lot again"), ("O", "change lot")],
    ),
    (
        "Room (in the game)",
        &[
            ("Click", "an object or its sign: go there"),
            ("E", "end the day (press again to confirm)"),
        ],
    ),
];

/// Whether the "H  Help" hint (top left) is showing; on by default. The `H` key works
/// either way. The settings pop-up flips it.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShowHelpHint(pub bool);

impl Default for ShowHelpHint {
    fn default() -> Self {
        Self(true)
    }
}

#[derive(Component)]
pub(super) struct HelpBackdrop;
#[derive(Component)]
struct HelpHint;

pub struct HelpPlugin;

impl Plugin for HelpPlugin {
    fn build(&self, app: &mut App) {
        let open = std::env::var_os("COFFEEVISUAL_UI_HELP").is_some_and(|v| !v.is_empty());
        app.insert_resource(HelpOpen(open))
            .init_resource::<ShowHelpHint>()
            .add_systems(Startup, spawn_help.after(super::spawn_root))
            // Before the roast cycle and the orbit camera read the keyboard.
            .add_systems(PreUpdate, close_on_escape.after(InputSystems))
            .add_systems(
                Update,
                (toggle_on_key, hint_click, show_hide, show_hint).chain(),
            );
    }
}

fn spawn_help(
    mut commands: Commands,
    font: Res<UiFont>,
    slots: Res<UiSlots>,
    overlay: Res<UiOverlay>,
) {
    let font = &*font;
    commands
        .entity(slots.top_left)
        .with_child((HelpHint, chip_button(font, "Help", "H")));

    // A full-screen, pointer-catching backdrop: it blocks picking and orbiting behind
    // the panel and closes the help when clicked.
    let backdrop = commands
        .spawn((
            HelpBackdrop,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                display: Display::None,
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.5)),
            GlobalZIndex(20),
            ChildOf(overlay.0),
        ))
        .observe(|click: On<Pointer<Click>>, mut open: ResMut<HelpOpen>| {
            if click.button == PointerButton::Primary {
                open.0 = false;
            }
        })
        .id();

    let panel_id = commands
        .spawn((
            panel(Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(14.0),
                padding: UiRect::all(Val::Px(20.0)),
                ..default()
            }),
            ChildOf(backdrop),
        ))
        // Clicks inside the panel must not reach the backdrop and close it.
        .observe(|mut click: On<Pointer<Click>>| click.propagate(false))
        .id();
    commands.spawn((
        text(font, FONT_TITLE, TEXT, "Keyboard and mouse"),
        ChildOf(panel_id),
    ));
    let columns = commands
        .spawn((
            Node {
                column_gap: Val::Px(34.0),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(panel_id),
        ))
        .id();
    // Two columns: Stations, Photo camera, Cupping, Result, Room; Machine, Roast,
    // Display.
    let layout: [&[usize]; 2] = [&[0, 1, 5, 6, 7], &[2, 3, 4]];
    for col in layout {
        let column = commands
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(9.0),
                    ..default()
                },
                Pickable::IGNORE,
                ChildOf(columns),
            ))
            .id();
        for &i in col {
            let (title, rows) = HELP[i];
            let f = font;
            let section = commands
                .spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(4.0),
                        ..default()
                    },
                    Pickable::IGNORE,
                    ChildOf(column),
                ))
                .id();
            commands.spawn((
                text(f, FONT_BODY, ACCENT, title.to_uppercase()),
                ChildOf(section),
            ));
            for &(key, what) in rows.iter() {
                commands.spawn((
                    Node {
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(10.0),
                        ..default()
                    },
                    Pickable::IGNORE,
                    ChildOf(section),
                    children![
                        // Fixed width keeps the descriptions aligned.
                        (
                            Node {
                                width: Val::Px(96.0),
                                ..default()
                            },
                            Pickable::IGNORE,
                            children![key_chip(f, key)],
                        ),
                        text(f, FONT_BODY, TEXT_DIM, what),
                    ],
                ));
            }
        }
    }
    commands.spawn((
        text(
            font,
            FONT_SMALL,
            TEXT_OFF,
            "Esc or a click outside closes this panel",
        ),
        ChildOf(panel_id),
    ));
}

/// Runs right after the keyboard is read, before any other system sees it: with the
/// panel open, Esc closes it and is swallowed (so it does not abort the roast).
fn close_on_escape(mut keys: ResMut<ButtonInput<KeyCode>>, mut open: ResMut<HelpOpen>) {
    if open.0 && keys.just_pressed(KeyCode::Escape) {
        keys.clear_just_pressed(KeyCode::Escape);
        open.0 = false;
    }
}

fn toggle_on_key(keys: Res<ButtonInput<KeyCode>>, mut open: ResMut<HelpOpen>) {
    if keys.just_pressed(KeyCode::KeyH) {
        open.0 = !open.0;
    }
}

fn hint_click(
    hint: Query<&Interaction, (With<HelpHint>, Changed<Interaction>)>,
    mut open: ResMut<HelpOpen>,
) {
    if hint.iter().any(|i| *i == Interaction::Pressed) {
        open.0 = !open.0;
    }
}

fn show_hide(
    open: Res<HelpOpen>,
    mut backdrop: Query<&mut Node, With<HelpBackdrop>>,
    mut hint: Query<&mut ButtonState, With<HelpHint>>,
    mut ui: ResMut<UiPointer>,
) {
    if !open.is_changed() {
        return;
    }
    for mut n in &mut backdrop {
        n.display = if open.0 { Display::Flex } else { Display::None };
    }
    for mut s in &mut hint {
        s.lit = open.0;
    }
    if open.0 {
        // A click that opens the panel must not also start an orbit drag.
        ui.press_on_ui = true;
    }
}

fn show_hint(show: Res<ShowHelpHint>, mut hint: Query<&mut Node, With<HelpHint>>) {
    if !show.is_changed() {
        return;
    }
    for mut n in &mut hint {
        n.display = if show.0 { Display::Flex } else { Display::None };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys() -> Vec<&'static str> {
        HELP.iter()
            .flat_map(|(_, rows)| rows.iter().map(|(k, _)| *k))
            .collect()
    }

    #[test]
    fn every_binding_is_listed() {
        let listed = keys().join(" ");
        for k in [
            "Drag",
            "Scroll",
            "F B L R",
            "T",
            "G",
            "Click",
            "1-5",
            "← →",
            "Tab",
            "P",
            "Z",
            "X",
            "C",
            "V",
            "N",
            "Space",
            "Backspace",
            "Enter",
            "Up Down",
            "Right Left",
            "Left Right",
            ".",
            "[ ]",
            "M",
            "Esc",
            "F3",
            "H",
            "S",
        ] {
            assert!(keys().contains(&k), "help does not list {k}: {listed}");
        }
        let groups: Vec<_> = HELP.iter().map(|(g, _)| *g).collect();
        assert_eq!(
            groups,
            [
                "Stations",
                "Photo camera",
                "Machine",
                "Roast",
                "Display",
                "Cupping (in the game)",
                "Result card (in the game)",
                "Room (in the game)"
            ]
        );
    }

    #[test]
    fn part_keys_in_the_help_match_the_bindings() {
        for ((key, _), listed) in crate::roaster::PART_KEYS
            .iter()
            .zip(["Z", "X", "C", "V", "N"])
        {
            assert_eq!(format!("{key:?}"), format!("Key{listed}"));
            assert!(keys().contains(&listed));
        }
    }

    #[test]
    fn heat_keys_in_the_help_match_the_bindings() {
        let names = ["ArrowUp", "ArrowDown", "ArrowRight", "ArrowLeft"];
        for ((key, _), name) in crate::roaster::DIAL_KEYS.iter().zip(names) {
            assert_eq!(format!("{key:?}"), name);
        }
        assert_eq!(crate::roaster::PAUSE_KEY, KeyCode::Period);
        assert_eq!(
            crate::roaster::SPEED_KEYS,
            (KeyCode::BracketLeft, KeyCode::BracketRight)
        );
    }

    #[test]
    fn the_result_card_key_matches_the_binding() {
        assert_eq!(crate::ui::result::CHANGE_LOT_KEY, KeyCode::KeyO);
        assert!(keys().contains(&"O"));
    }

    #[test]
    fn the_end_day_key_matches_the_binding() {
        assert_eq!(crate::ui::room::END_DAY_KEY, KeyCode::KeyE);
        assert!(keys().contains(&"E"));
    }

    #[test]
    fn the_graph_key_matches_the_binding() {
        assert_eq!(crate::ui::hud::KEY, KeyCode::KeyM);
        assert!(keys().contains(&"M"));
    }

    #[test]
    fn the_hint_can_be_hidden_without_losing_the_key() {
        let mut app = App::new();
        app.init_resource::<ShowHelpHint>()
            .init_resource::<HelpOpen>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, (toggle_on_key, show_hint).chain());
        let hint = app.world_mut().spawn((HelpHint, Node::default())).id();
        app.update();
        assert_eq!(
            app.world().get::<Node>(hint).unwrap().display,
            Display::Flex
        );
        app.world_mut().resource_mut::<ShowHelpHint>().0 = false;
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyH);
        app.update();
        assert_eq!(
            app.world().get::<Node>(hint).unwrap().display,
            Display::None
        );
        assert!(app.world().resource::<HelpOpen>().0, "H still opens help");
    }

    #[test]
    fn help_starts_hidden() {
        assert!(!HelpOpen::default().0);
    }

    #[test]
    fn escape_closes_help_and_is_swallowed() {
        let mut app = App::new();
        app.insert_resource(HelpOpen(true))
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, close_on_escape);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        app.update();
        assert!(!app.world().resource::<HelpOpen>().0);
        assert!(
            !app.world()
                .resource::<ButtonInput<KeyCode>>()
                .just_pressed(KeyCode::Escape),
            "Esc must not reach the roast cycle"
        );
    }

    #[test]
    fn escape_passes_through_when_help_is_closed() {
        let mut app = App::new();
        app.insert_resource(HelpOpen(false))
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, close_on_escape);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        app.update();
        assert!(
            app.world()
                .resource::<ButtonInput<KeyCode>>()
                .just_pressed(KeyCode::Escape)
        );
    }

    #[test]
    fn h_toggles() {
        let mut app = App::new();
        app.init_resource::<HelpOpen>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, toggle_on_key);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyH);
        app.update();
        assert!(app.world().resource::<HelpOpen>().0);
    }
}
