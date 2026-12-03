//! The station tabs under the progress strip: Buy, Roast, Bench, Cupping, Room and
//! Photo. The tab of the station the camera is at (or flying to) is lit; clicking a
//! tab sends the same [`StationRequest`] its key sends. Tabs of stations the game
//! has closed ([`StationAccess`]) are greyed out.

use super::UiPointer;
use super::UiSlots;
use super::style::*;
use crate::roaster::{CameraMode, CameraRig, Station, StationAccess, StationRequest};
use bevy::prelude::*;

/// One tab.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct StationTab(pub CameraMode);

/// The tabs in order, with the key shown on each.
pub fn tabs() -> Vec<(CameraMode, String, &'static str)> {
    let keys = ["1", "2", "3", "4", "5"];
    Station::ALL
        .into_iter()
        .zip(keys)
        .map(|(s, k)| (CameraMode::Station(s), s.name().to_owned(), k))
        .chain([(CameraMode::Photo, "Photo".to_owned(), "P")])
        .collect()
}

/// How a tab looks given where the camera is and what is open.
pub fn tab_state(tab: CameraMode, shown: CameraMode, access: &StationAccess) -> ButtonState {
    ButtonState {
        lit: tab == shown,
        enabled: access.allows(tab),
    }
}

pub struct StationTabsPlugin;

impl Plugin for StationTabsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_tabs.after(super::spawn_root))
            .add_systems(Update, (update_tabs, click_tabs).chain());
    }
}

fn spawn_tabs(mut commands: Commands, font: Res<UiFont>, slots: Res<UiSlots>) {
    // A second row of the top-centre slot, under the progress strip and clear of its
    // gas / airflow line.
    let row = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(MARGIN + 90.0),
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(slots.top_centre),
        ))
        .id();
    let panel_id = commands
        .spawn((
            panel(Node {
                column_gap: Val::Px(5.0),
                padding: UiRect::axes(Val::Px(6.0), Val::Px(4.0)),
                ..default()
            }),
            ChildOf(row),
        ))
        .id();
    for (mode, label, key) in tabs() {
        commands.spawn((
            StationTab(mode),
            chip_button(&font, &label, key),
            ChildOf(panel_id),
        ));
    }
}

fn update_tabs(
    rig: Res<CameraRig>,
    access: Res<StationAccess>,
    mut tabs: Query<(&StationTab, &mut ButtonState)>,
) {
    let shown = rig.shown();
    for (tab, mut state) in &mut tabs {
        let want = tab_state(tab.0, shown, &access);
        if *state != want {
            *state = want;
        }
    }
}

fn click_tabs(
    tabs: Query<(&StationTab, &ButtonState, &Interaction), Changed<Interaction>>,
    mut ui: ResMut<UiPointer>,
    mut out: MessageWriter<StationRequest>,
) {
    for (tab, state, interaction) in &tabs {
        if *interaction == Interaction::Pressed && state.enabled {
            ui.press_on_ui = true;
            out.write(StationRequest(tab.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn six_tabs_in_play_order_ending_with_photo() {
        let t = tabs();
        assert_eq!(t.len(), 6);
        let names: Vec<_> = t.iter().map(|(_, n, _)| n.as_str()).collect();
        assert_eq!(names, ["Buy", "Roast", "Bench", "Cupping", "Room", "Photo"]);
        let keys: Vec<_> = t.iter().map(|(_, _, k)| *k).collect();
        assert_eq!(keys, ["1", "2", "3", "4", "5", "P"]);
        for (i, s) in Station::ALL.into_iter().enumerate() {
            assert_eq!(t[i].0, CameraMode::Station(s));
            let digit = format!("{:?}", s.key()).replace("Digit", "");
            assert_eq!(t[i].2, digit);
        }
    }

    #[test]
    fn the_current_tab_is_lit_and_closed_ones_are_greyed() {
        let mut access = StationAccess::default();
        let here = CameraMode::Station(Station::Bench);
        assert!(tab_state(here, here, &access).lit);
        assert!(!tab_state(CameraMode::Photo, here, &access).lit);
        access.open[Station::Cupping.index()] = false;
        let cupping = CameraMode::Station(Station::Cupping);
        assert!(!tab_state(cupping, here, &access).enabled);
        assert!(tab_state(CameraMode::Photo, here, &access).enabled);
    }
}
