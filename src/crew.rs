//! Pirate crews: players who win or lose together.
//!
//! Everyone is in a crew. Those who play for themselves are the captain of a crew of one. A crew has one
//! score and shares its pirate tools. Crewmates keep their own words, though, and with them the curses,
//! so one of them can take a curse off another by building on the word that has it.

use crate::board::PlayerId;
use serde::{Deserialize, Serialize};

/// A crew, known by its captain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Crew(PlayerId);

impl Crew {
    pub fn under(captain: PlayerId) -> Self {
        Self(captain)
    }

    pub fn captain(self) -> PlayerId {
        self.0
    }
}

/// What somebody is in their crew.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Role {
    /// The name is for the captain to choose, and there may not be one yet.
    Captain { crew_name: Option<String> },
    Lackey { of: Crew },
}
