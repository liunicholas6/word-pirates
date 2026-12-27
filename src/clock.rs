//! When the turn ends. The clock can also stand still for a while: until it goes on, nobody can fish or
//! call, and whoever's turn it is loses no time.

use crate::board::PlayerId;
use crate::choice::Choice;
use crate::crew::Side;
use crate::tools::Tool;
use std::time::Duration;

pub struct Clock {
    deadline: u64,
    pause: Option<Pause>,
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
    /// The first turn lasts this long.
    pub(crate) fn start(turn: Duration, now: u64) -> Self {
        Self { deadline: now + ms(turn), pause: None }
    }

    /// A new turn, which starts when the pause is over if there is one.
    pub(crate) fn restart(&mut self, turn: Duration, now: u64) {
        self.deadline = self.goes_on_at(now) + ms(turn);
    }

    /// Nothing is ever due again.
    pub(crate) fn stop(&mut self) {
        *self = Self { deadline: u64::MAX, pause: None };
    }

    /// When the turn ends, or the game does once the bag is empty.
    pub fn deadline(&self) -> u64 {
        self.deadline
    }

    /// How much of the turn is left, not counting what is left of a pause.
    pub(crate) fn turn_left(&self, now: u64) -> Duration {
        Duration::from_millis(self.deadline.saturating_sub(self.goes_on_at(now)))
    }

    /// The turn ends early.
    pub(crate) fn end_turn(&mut self, now: u64) {
        self.deadline = now;
    }

    /// Push everything back, for example while everyone is disconnected.
    pub(crate) fn extend(&mut self, by: Duration) {
        self.deadline = self.deadline.saturating_add(ms(by));
        if let Some(p) = &mut self.pause {
            p.until += ms(by);
        }
    }

    /// Stand still for `length`, unless `resume` comes first. The turn keeps the time it had left.
    pub(crate) fn pause(&mut self, why: PauseReason, length: Duration, now: u64) {
        debug_assert!(!self.is_paused(now), "one pause at a time");
        self.pause = Some(Pause { until: now + ms(length), why });
        self.deadline = self.deadline.saturating_add(ms(length));
    }

    /// What everything is standing still for.
    pub(crate) fn current_pause(&self) -> Option<&Pause> {
        self.pause.as_ref()
    }

    pub fn is_paused(&self, now: u64) -> bool {
        !self.paused_for(now).is_zero()
    }

    /// How much longer everything stands still.
    pub fn paused_for(&self, now: u64) -> Duration {
        Duration::from_millis(self.pause.as_ref().map_or(0, |p| p.until.saturating_sub(now)))
    }

    /// When play goes on: now, or when the pause is over.
    pub(crate) fn goes_on_at(&self, now: u64) -> u64 {
        now + ms(self.paused_for(now))
    }

    /// `player` is done reading about a new tool. Returns whether that's news.
    pub(crate) fn ready(&mut self, player: PlayerId) -> bool {
        let Some(PauseReason::Award { ready, .. }) = self.pause.as_mut().map(|p| &mut p.why) else { return false };
        let news = !ready.contains(&player);
        if news {
            ready.push(player);
        }
        news
    }

    /// Cut a pause short. Returns by how much.
    pub fn resume(&mut self, now: u64) -> Duration {
        let rest = self.paused_for(now);
        self.pause = None;
        self.deadline -= ms(rest);
        rest
    }

    /// The pause that has run out, if one has. It's returned only once.
    pub(crate) fn finished_pause(&mut self, now: u64) -> Option<PauseReason> {
        self.pause.take_if(|p| p.until <= now).map(|p| p.why)
    }
}

/// Points in time are plain milliseconds since the room was opened. This is for adding to those.
pub(crate) fn ms(length: Duration) -> u64 {
    length.as_millis() as u64
}
