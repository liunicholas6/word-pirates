//! Pirate crews: players who win or lose together.
//!
//! Every player is on a side: a crew, or just themselves. A side has one score and shares its pirate
//! tools. Crewmates keep their own words, though, and with them the curses, so one of them can take a
//! curse off another by building on the word that has it.

use crate::board::PlayerId;
use serde::{Deserialize, Serialize};

/// The crews that players can sign up for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Crew {
    Kraken,
    Siren,
    Tempest,
    Marlin,
}

/// Whoever wins or loses as one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Crew(Crew),
    Alone(PlayerId),
}

impl Side {
    pub fn of(player: PlayerId, crew: Option<Crew>) -> Self {
        crew.map_or(Side::Alone(player), Side::Crew)
    }
}
