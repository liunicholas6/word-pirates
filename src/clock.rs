//! The game can stand still for a while. Until it goes on, nobody can fish or call, and whoever's
//! turn it is loses no time.

use crate::board::PlayerId;
use crate::choice::Choice;
use crate::crew::Side;
use crate::game::Game;
use crate::tools::Tool;

/// Something the whole game is waiting for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pause {
    /// Play goes on by itself at this time.
    pub until: u64,
    pub why: PauseReason,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PauseReason {
    /// Everyone is told that `side` got a tool.
    Award {
        side: Side,
        tool: Tool,
        /// Who is done reading.
        ready: Vec<PlayerId>,
    },
    /// Somebody is choosing how to make their word.
    Choice(Choice),
}

impl Game {
    /// Stand still for `ms`, unless `resume` comes first. The turn keeps the time it had left.
    pub(crate) fn pause(&mut self, why: PauseReason, ms: u64, now: u64) {
        debug_assert_eq!(self.paused_for(now), 0, "one pause at a time");
        self.pause = Some(Pause { until: now + ms, why });
        self.deadline = self.deadline.saturating_add(ms);
    }

    /// How much longer everything stands still.
    pub fn paused_for(&self, now: u64) -> u64 {
        self.pause.as_ref().map_or(0, |p| p.until.saturating_sub(now))
    }

    /// Cut a pause short. Returns by how much.
    pub fn resume(&mut self, now: u64) -> u64 {
        let rest = self.paused_for(now);
        self.pause = None;
        self.deadline -= rest;
        rest
    }

    /// The pause that has run out, if one has. It's returned only once.
    pub(crate) fn finished_pause(&mut self, now: u64) -> Option<PauseReason> {
        self.pause.take_if(|p| p.until <= now).map(|p| p.why)
    }
}
