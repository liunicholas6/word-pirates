//! Two guided first games, against a bot that leaves plenty to steal.
//!
//! A lesson starts with a few scripted steps while the clock stands still. After that it's a real
//! game, except that it stops now and then to explain something new, and that there are hints. The
//! tiles always come in the same order, picked so that there's hardly ever nothing to do (see
//! `tests/lesson_lab.rs`).
//!
//! What a step says is up to the browser: `web/src/lesson.tsx` has the words.

use crate::game::Config;
use crate::party::Hex;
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
    /// Both flip in turn until this many tiles have been flipped.
    Flip(u16),
    /// The bot calls this word.
    Rob(&'static str),
    /// The player calls a word, any word.
    Call(&'static str),
}

impl Lesson {
    /// The steps before the real game starts. They rely on the first few letters of `tiles`.
    pub fn script(self) -> &'static [Step] {
        use Step::*;
        match self {
            Lesson::Basics => &[
                Card("welcome"),
                Flip(3),
                Call("first"),
                Flip(6),
                Rob("ten"),
                Flip(7),
                Call("steal"),
                Card("rules"),
                Flip(8),
                Call("build"),
                Card("go"),
            ],
            Lesson::Party => {
                &[Card("party_welcome"), Flip(3), Call("party_first"), Card("curse"), Flip(4), Call("lift"), Card("party_go")]
            }
        }
    }

    pub fn tiles(self) -> &'static str {
        match self {
            Lesson::Basics => "ctantewhesriusiryamboersedciadreomnaglilabhalodkeutogpenepno",
            Lesson::Party => "dgolsirnamgefcuaderpeatsaluhetceonrintonhidwoaraipseptelmebo",
        }
    }

    /// The curses the player is sure to get: on the first word they take once this many tiles have
    /// been flipped.
    pub fn curses(self) -> &'static [(u16, Hex)] {
        match self {
            Lesson::Basics => &[],
            Lesson::Party => &[(0, Hex::Ballast), (10, Hex::Fog), (21, Hex::Rum), (36, Hex::Ballast)],
        }
    }

    pub fn config(self) -> Config {
        Config {
            tiles: self.tiles().len() as u16,
            flip_secs: 15,
            last_call_secs: 20,
            party: self == Lesson::Party,
            ..Config::default()
        }
    }
}

/// Something that comes up during the game and is explained the first time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Note {
    pub id: &'static str,
    pub hex: Option<Hex>,
}

/// How far a player is through a lesson.
pub struct Coach {
    pub lesson: Lesson,
    pub player: u32,
    pub bot: u32,
    step: usize,
    /// Explanations waiting to be read. The first one is on screen, and the game waits for it.
    notes: VecDeque<Note>,
    explained: HashSet<&'static str>,
    /// How many of the lesson's curses have been handed out.
    pub cursed: usize,
    /// How many active curses the player had when tiles last moved.
    pub held: usize,
    /// When the bot does its part of the script.
    pub act_at: Option<u64>,
    /// The word the player is being helped to find, and how much of it they've been told: 1 is where
    /// to look, 2 is the first letter as well, 3 is the word.
    pub hint: Option<(String, u8)>,
    /// Tiles flipped since the player last took a word.
    pub idle: u16,
    /// There's something to find, and the player hasn't found anything for a while.
    pub nudge: bool,
}

impl Coach {
    /// The bot's part of the script takes this long, so that it can be followed.
    pub const PAUSE_MS: u64 = 1400;
    /// A hint is offered after this many tiles without a word.
    pub const IDLE: u16 = 4;

    pub fn new(lesson: Lesson, player: u32, bot: u32) -> Self {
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
            hint: None,
            idle: 0,
            nudge: false,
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

    /// Explain something, but only the first time.
    pub fn explain(&mut self, id: &'static str) {
        if !self.scripted() && self.explained.insert(id) {
            self.notes.push_back(Note { id, hex: None });
        }
    }

    /// Explain a curse or blessing the player just got.
    pub fn explain_hex(&mut self, id: &'static str, hex: Hex) {
        if !self.scripted() {
            self.notes.push_back(Note { id, hex: Some(hex) });
        }
    }

    /// The player has read what was on screen.
    pub fn read(&mut self) {
        if self.notes.pop_front().is_none() && matches!(self.step(), Some(Step::Card(_))) {
            self.advance();
        }
    }
}
