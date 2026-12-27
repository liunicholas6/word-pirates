//! Pirate crews: players who win or lose together.
//!
//! Every player is on a side: a crew, or just themselves. A side has one score and shares its pirate
//! tools. Crewmates keep their own words, though, and with them the curses, so one of them can take a
//! curse off another by building on the word that has it.

use crate::game::PlayerId;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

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

/// Who is in which crew. Anyone else sails alone.
#[derive(Clone, Debug, Default)]
pub struct Crews(HashMap<PlayerId, Crew>);

impl Crews {
    pub fn side(&self, player: PlayerId) -> Side {
        self.0.get(&player).map_or(Side::Alone(player), |&crew| Side::Crew(crew))
    }
}

impl FromIterator<(PlayerId, Crew)> for Crews {
    fn from_iter<I: IntoIterator<Item = (PlayerId, Crew)>>(members: I) -> Self {
        Self(members.into_iter().collect())
    }
}
