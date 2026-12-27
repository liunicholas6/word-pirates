//! When the turn ends. The clock can also stand still for a while: until it goes on, nobody can fish or
//! call, and whoever's turn it is loses no time.

use crate::board::PlayerId;
use crate::choice::Choice;
use crate::crew::Side;
use crate::tools::Tool;

pub struct Clock {
    /// When the turn ends, or the game does once the bag is empty.
    pub deadline: u64,
    /// What everything is standing still for.
    pub(crate) pause: Option<Pause>,
}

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

impl Clock {
    /// The first turn ends after `ms`.
    pub(crate) fn start(ms: u64, now: u64) -> Self {
        Self { deadline: now + ms, pause: None }
    }

    /// Time runs out after `ms` more, not counting what is left of a pause.
    pub(crate) fn restart(&mut self, ms: u64, now: u64) {
        self.deadline = now + self.paused_for(now) + ms;
    }

    /// Nothing is ever due again.
    pub(crate) fn stop(&mut self) {
        *self = Self { deadline: u64::MAX, pause: None };
    }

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

    /// Push everything back, for example while everyone is disconnected.
    pub(crate) fn extend(&mut self, ms: u64) {
        self.deadline = self.deadline.saturating_add(ms);
        if let Some(p) = &mut self.pause {
            p.until += ms;
        }
    }
}
