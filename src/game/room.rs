//! The Room station's rules (slice task 12 of `docs/game-design.md` 6.1) as plain data:
//! which stations its objects lead to, what a click on one does, and where the player
//! goes back to.

use super::state::{GameState, Stage};
use crate::roaster::{CameraMode, Station};
use bevy::prelude::{Message, Resource};

/// The stations with an object in the Room view.
pub const PLACES: [Station; 4] = [
    Station::Buy,
    Station::Roast,
    Station::Bench,
    Station::Cupping,
];

/// What the player does at the Room (object, sign, button or key).
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomInput {
    /// The pointer is on this station's object or sign, or on none.
    Hover(Option<Station>),
    /// A click on it.
    Go(Station),
    /// Back to where the player came from.
    Back,
    EndDay,
}

/// What a click on a station's object does: fly there, or the reason it is closed (the
/// same one its tab gives).
pub fn click(game: &GameState, place: Station) -> Result<CameraMode, &'static str> {
    match game.closed(place) {
        None => Ok(CameraMode::Station(place)),
        Some(why) => Err(why),
    }
}

/// The station this point of the loop is at; always an open one.
pub fn home(game: &GameState) -> Station {
    match game.stage() {
        Stage::ChooseLot => Station::Buy,
        Stage::Roast => Station::Roast,
        Stage::Bench => Station::Bench,
        Stage::Cup | Stage::Result => Station::Cupping,
    }
}

/// Where the camera was before it came to the Room.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RoomVisit {
    last: Option<CameraMode>,
    from: Option<CameraMode>,
}

impl RoomVisit {
    /// Follows where the camera is, or is flying to.
    pub fn follow(&mut self, shown: CameraMode) {
        if self.last == Some(shown) {
            return;
        }
        if shown == CameraMode::Station(Station::Room) {
            self.from = self.last;
        }
        self.last = Some(shown);
    }

    /// Where the player goes back to: where they were, or, when that has closed since,
    /// the station the batch is at.
    pub fn back(&self, game: &GameState) -> CameraMode {
        match self.from {
            Some(CameraMode::Photo) => CameraMode::Photo,
            Some(CameraMode::Station(s)) if s != Station::Room && game.closed(s).is_none() => {
                CameraMode::Station(s)
            }
            _ => CameraMode::Station(home(game)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::state::tests::points;

    const ROOM: CameraMode = CameraMode::Station(Station::Room);

    fn at(s: Station) -> CameraMode {
        CameraMode::Station(s)
    }

    /// At every point of the loop a click flies exactly where the tabs do, and says the
    /// tab's reason otherwise.
    #[test]
    fn clicks_follow_the_gates() {
        use Station::*;
        let open: [(&str, &[Station]); 9] = [
            ("demo", &[Buy, Roast, Bench, Cupping]),
            ("choose", &[Buy]),
            ("loaded", &[Buy, Roast]),
            ("heating", &[Roast]),
            ("cooling", &[Roast]),
            ("bench", &[Bench]),
            ("weighed", &[Bench]),
            ("cup", &[Cupping]),
            ("result", &[Cupping]),
        ];
        for ((name, game), (want_name, want)) in points().into_iter().zip(open) {
            assert_eq!(name, want_name);
            for place in PLACES {
                match click(&game, place) {
                    Ok(mode) => {
                        assert!(want.contains(&place), "{name}: {place:?} is open");
                        assert_eq!(mode, at(place));
                    }
                    Err(why) => {
                        assert!(!want.contains(&place), "{name}: {place:?} {why}");
                        assert_eq!(game.closed(place), Some(why));
                    }
                }
            }
        }
    }

    /// From any open station at any point of the loop, the Room leads back to it.
    #[test]
    fn the_room_leads_back_to_where_the_player_was() {
        for (name, game) in points() {
            assert_eq!(game.closed(Station::Room), None, "{name}");
            assert_eq!(game.closed(home(&game)), None, "{name}: home is open");
            let came_from = PLACES
                .into_iter()
                .filter(|s| game.closed(*s).is_none())
                .map(at)
                .chain([CameraMode::Photo]);
            for from in came_from {
                let mut visit = RoomVisit::default();
                visit.follow(from);
                visit.follow(ROOM);
                visit.follow(ROOM);
                assert_eq!(visit.back(&game), from, "{name}");
                // Away and back again from elsewhere.
                visit.follow(CameraMode::Photo);
                visit.follow(ROOM);
                assert_eq!(visit.back(&game), CameraMode::Photo, "{name}");
            }
        }
    }

    #[test]
    fn a_station_that_closed_meanwhile_leads_to_the_batch() {
        for (name, game) in points() {
            for from in PLACES.into_iter().filter(|s| game.closed(*s).is_some()) {
                let mut visit = RoomVisit::default();
                visit.follow(at(from));
                visit.follow(ROOM);
                assert_eq!(visit.back(&game), at(home(&game)), "{name} from {from:?}");
            }
            // Started at the Room: nowhere to go back to but the batch.
            let mut visit = RoomVisit::default();
            visit.follow(ROOM);
            assert_eq!(visit.back(&game), at(home(&game)), "{name}");
        }
    }
}
