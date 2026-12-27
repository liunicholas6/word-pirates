//! Two guided first games, against a bot that leaves plenty to steal.
//!
//! A lesson starts with a few scripted steps while the clock stands still. After that it's a real
//! game, except that it stops now and then to explain something new. The tiles always come in the same order, picked so that there's hardly ever nothing to do (see
//! `tests/lesson_lab.rs`).
//!
//! What a step says is up to the browser: `web/src/lesson.tsx` has the words.

use crate::board::PlayerId;
use crate::config::Config;
use crate::curses::Curse;
use crate::tools::Tool;
use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lesson {
    Basics,
    Party,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Something to read. Goes on when the player says so.
    Card(&'static str),
    /// Both fish in turn until this many tiles have been fished.
    Fish(u16),
    /// The bot calls this word.
    Rob(&'static str),
    /// The player calls a word. Any will do, but there's always at least this one.
    Call(&'static str, &'static str),
}

impl Lesson {
    /// The steps before the real game starts. They rely on the first few letters of `tiles`.
    pub fn script(self) -> &'static [Step] {
        use Step::*;
        match self {
            Lesson::Basics => &[
                Card("welcome"),
                Fish(3),
                Call("first", "cat"),
                Fish(6),
                Rob("ten"),
                Fish(7),
                Call("steal", "went"),
                Card("rules"),
                Fish(8),
                Call("build", "chat"),
                // Nothing is loose by now, so whatever they call has to join words.
                Fish(11),
                Rob("par"),
                Fish(15),
                Rob("ties"),
                Call("fuse", "pirates"),
                Card("go"),
            ],
            Lesson::Party => {
                &[Card("party_welcome"), Fish(3), Call("party_first", "dog"), Card("curse"), Fish(4), Rob("gold"), Card("party_go")]
            }
        }
    }

    pub fn tiles(self) -> &'static str {
        match self {
            Lesson::Basics => "ctantewhpraisterelfiarhoenmubdelnisceaspabdoalgietdeyunwomro",
            Lesson::Party => "dgolidpatailupehebfoaperomoelwasniahkertisnonrecgewnuytatbec",
        }
    }

    /// The curses the player is sure to get: on the first word they take once this many tiles have
    /// been fished.
    pub fn curses(self) -> &'static [(u16, Curse)] {
        match self {
            Lesson::Basics => &[],
            Lesson::Party => &[(0, Curse::Rum), (10, Curse::Fog), (28, Curse::Ballast)],
        }
    }

    pub fn config(self) -> Config {
        Config {
            tiles: self.tiles().len() as u16,
            fish_secs: 15,
            last_call_secs: 20,
            party: self == Lesson::Party,
            ..Config::default()
        }
    }
}

/// Something that comes up during the game and is explained the first time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    /// Something that happened, by the name the browser knows it by.
    Event(&'static str),
    /// A curse the player just got.
    Cursed(Curse),
    /// A pirate tool the player just got.
    Equipped(Tool),
}

/// How far a player is through a lesson.
pub struct Coach {
    pub lesson: Lesson,
    pub player: PlayerId,
    pub bot: PlayerId,
    step: usize,
    /// Explanations waiting to be read. The first one is on screen, and the game waits for it.
    notes: VecDeque<Note>,
    explained: HashSet<&'static str>,
    /// How many of the lesson's curses have been handed out.
    pub cursed: usize,
    /// How many curses the player had when tiles last moved.
    pub held: usize,
    /// When the bot does its part of the script.
    pub act_at: Option<u64>,
}

impl Coach {
    /// The bot's part of the script takes this long, so that it can be followed.
    pub const PAUSE_MS: u64 = 1400;

    pub fn new(lesson: Lesson, player: PlayerId, bot: PlayerId) -> Self {
        Self {
            lesson,
            player,
            bot,
            step: 0,
            notes: VecDeque::new(),
            explained: HashSet::new(),
            cursed: 0,
            held: 0,
            act_at: None,
        }
    }

    pub fn note(&self) -> Option<Note> {
        self.notes.front().copied()
    }

    /// The scripted step to do now, unless there is something to read first.
    pub fn step(&self) -> Option<Step> {
        self.lesson.script().get(self.step).copied().filter(|_| self.notes.is_empty())
    }

    /// The clock stands still, and the bot does only what the script says.
    pub fn holding(&self) -> bool {
        !self.notes.is_empty() || self.step < self.lesson.script().len()
    }

    /// The real game hasn't started yet.
    pub fn scripted(&self) -> bool {
        self.step < self.lesson.script().len()
    }

    pub fn advance(&mut self) {
        self.step += 1;
        self.act_at = None;
    }

    #[cfg(test)]
    pub fn skip_script(&mut self) {
        self.step = self.lesson.script().len();
    }

    /// Explain something that happened, but only the first time.
    pub fn explain(&mut self, id: &'static str) {
        if !self.scripted() && self.explained.insert(id) {
            self.notes.push_back(Note::Event(id));
        }
    }

    /// Explain a curse or tool the player just got.
    pub fn explain_new(&mut self, note: Note) {
        if !self.scripted() {
            self.notes.push_back(note);
        }
    }

    /// The player has read what was on screen.
    pub fn read(&mut self) {
        if self.notes.pop_front().is_none() && matches!(self.step(), Some(Step::Card(_))) {
            self.advance();
        }
    }
}
