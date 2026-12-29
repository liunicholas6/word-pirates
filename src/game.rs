//! The rules of the game. Nothing here looks at the time, or uses sockets or global state: callers pass in
//! the time (milliseconds), so every rule can be tested exactly.

use crate::bag::Bag;
use crate::board::{Board, Place, PlayerId, Tile, TileId, Word, WordId};
use crate::clock::{Clock, PauseReason};
use crate::config::Config;
use crate::crew::Crew;
use crate::curses::{curse_some, Sleep};
use crate::dict::Dictionary;
use crate::hindsight::{History, Moment};
use crate::lesson::Lesson;
use crate::letters::{Counts, Letter};
use crate::party::Party;
use crate::plan::Plan;
use crate::tools::{Tool, AWARD_PAUSE};
use rand::{rngs::StdRng, Rng, SeedableRng};
use serde::Serialize;
use std::cmp::Reverse;
use std::time::Duration;

/// Nobody can fish twice in a row faster than this, so a double tap doesn't fish two tiles.
pub const MIN_FISH_GAP_MS: u64 = 700;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "why", rename_all = "snake_case")]
pub enum Reject {
    NotPlaying,
    TooShort { min: u8 },
    NotAWord,
    /// The letters aren't in play.
    MissingLetters,
    /// The letters were there a moment ago, but `by` got to them first.
    TooLate { by: PlayerId },
    /// EAT -> TEA: takes one word and adds nothing.
    OnlyRearranged { word: String },
    /// CARE -> CARES, or whatever else `Config::form_rule` blocks.
    BlockedForm { word: String },
    // Party mode:
    /// Rum: still sleeping it off.
    Asleep(Sleep),
    /// Too short to call.
    Ballast { min: u8 },
    /// The game is standing still.
    Paused,
    /// The word was waiting for its letters, but the Bounty License it was called with is gone.
    LicenseExpired,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Fishing,
    /// The bag is empty. Any play restarts the countdown.
    LastCall,
    Over,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Fish { player: PlayerId, tile: TileId, timed_out: bool },
    Claim(WordId),
    /// Party mode: whichever crew is last got some help.
    Equipped { crew: Crew, tool: Tool },
    LastCall,
    Over,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Standing {
    pub crew: Crew,
    pub score: usize,
    pub longest: String,
    pub words: usize,
    /// Tied crews share a rank only if every tie-break is level too.
    pub rank: usize,
}

pub struct Game {
    pub config: Config,
    pub board: Board,
    pub phase: Phase,
    pub clock: Clock,
    /// Claims and party events, in order.
    pub log: Vec<Event>,
    pub party: Option<Party>,
    pub history: History,
    pub bag: Bag,
    /// Whose turn it is: a position in `Board::places`.
    turn: usize,
    last_fish: Option<LastFish>,
    last_claim: Option<LastClaim>,
    pub(crate) rng: StdRng,
}

struct LastFish {
    by: PlayerId,
    at: u64,
}

/// Remembered to tell "too late" from "never there".
struct LastClaim {
    by: PlayerId,
    at: u64,
    /// The board as it was until then.
    before: Board,
}

/// How long after a claim a losing call is told it was beaten to it.
const TOO_LATE_MS: u64 = 4000;

impl Game {
    /// A game where everyone plays for themselves.
    pub fn new(config: Config, players: &[PlayerId], seed: u64, now: u64) -> Self {
        Self::with_crews(config, &players.iter().map(|&p| Place::new(p, Crew::under(p))).collect::<Vec<_>>(), seed, now)
    }

    /// A game where players may share a crew.
    pub fn with_crews(config: Config, places: &[Place], seed: u64, now: u64) -> Self {
        let mut game = Self::set_up(config, places, seed, now);
        if game.config.party {
            curse_some(game.bag.tiles_mut(), &game.config.curses, game.config.party_amount, &mut game.rng);
        }
        game.party = Party::new(&game.config, &mut game.rng);
        game
    }

    /// A game where the tiles come in this order, and the first player starts.
    pub fn stacked(config: Config, players: &[PlayerId], tiles: &str, seed: u64, now: u64) -> Self {
        let mut game = Self::new(Config { tiles: tiles.len() as u16, ..config }, players, seed, now);
        game.rig(tiles);
        game
    }

    /// A lesson for `player`, against `bot`. No tile is cursed until the player gets a curse (see
    /// `Game::curse`).
    pub fn lesson(lesson: Lesson, player: PlayerId, bot: PlayerId, seed: u64, now: u64) -> Self {
        let mut game = Self::set_up(lesson.config(), &[player, bot].map(|p| Place::new(p, Crew::under(p))), seed, now);
        game.rig(lesson.tiles());
        game.party = game.config.party.then(|| Party::for_lesson(player, game.config.tiles));
        game
    }

    /// Everything but party mode.
    fn set_up(config: Config, places: &[Place], seed: u64, now: u64) -> Self {
        assert!(!places.is_empty(), "a game needs at least one player");
        let config = config.clamped();
        let mut rng = StdRng::seed_from_u64(seed);
        let bag = Bag::new(&config, &mut rng);
        let turn = rng.gen_range(0..places.len());
        Self {
            clock: Clock::start(Duration::from_secs(config.fish_secs as u64), now),
            board: Board { places: places.to_vec(), ..Board::default() },
            phase: Phase::Fishing,
            log: vec![],
            party: None,
            history: History::default(),
            bag,
            turn,
            last_fish: None,
            last_claim: None,
            rng,
            config,
        }
    }

    /// Leave nothing to chance: the tiles come in this order, and the first player starts.
    fn rig(&mut self, tiles: &str) {
        self.bag.stack(tiles);
        self.turn = 0;
    }

    pub fn tiles_left(&self) -> u16 {
        self.bag.len() as u16
    }

    /// How many tiles have been fished.
    pub fn drawn(&self) -> u16 {
        self.config.tiles - self.tiles_left()
    }

    /// The tile that will be fished next. A secret, except from a Spyglass.
    pub fn next_tile(&self) -> Option<Letter> {
        self.bag.next().map(|t| t.letter)
    }

    /// How many of each letter will still be fished, or could be if tiles go back into the bag.
    pub fn undrawn(&self) -> Counts {
        match self.next_tile() {
            Some(next) if self.config.replacement => self.config.tile_set.letters() + [next].into_iter().collect(),
            _ => self.bag.counts(),
        }
    }

    /// Whose turn it is to fish.
    pub fn current(&self) -> Option<PlayerId> {
        (self.phase == Phase::Fishing).then(|| self.board.places[self.turn].player)
    }

    pub fn turn_order(&self) -> impl Iterator<Item = PlayerId> + '_ {
        self.board.places.iter().map(|s| s.player)
    }

    pub fn present(&self) -> impl Iterator<Item = PlayerId> + '_ {
        self.board.places.iter().filter(|s| s.present).map(|s| s.player)
    }

    /// The players on `crew` who are still in the game.
    pub fn members(&self, crew: Crew) -> impl Iterator<Item = PlayerId> + '_ {
        self.present().filter(move |&p| self.board.crew_of(p) == crew)
    }

    /// Remember the board for the questions people ask afterwards.
    pub(crate) fn record(&mut self, now: u64) {
        self.history.record(Moment { at: now, pot: self.board.pot_counts(), words: self.board.in_play.clone() });
    }

    /// Whether `player` has a place at the table, even if they've left it.
    pub fn has_place(&self, player: PlayerId) -> bool {
        self.turn_order().any(|p| p == player)
    }

    /// Sit a newcomer at the end of the turn order.
    pub fn add_player(&mut self, player: PlayerId, crew: Crew) {
        debug_assert!(!self.has_place(player));
        self.board.places.push(Place::new(player, crew));
    }

    /// Someone who left takes their place again, if they had one.
    pub fn bring_back(&mut self, player: PlayerId) {
        if let Some(place) = self.board.places.iter_mut().find(|s| s.player == player) {
            place.present = true;
        }
    }

    pub fn remove_player(&mut self, player: PlayerId, now: u64) {
        let was_current = self.current() == Some(player);
        if let Some(s) = self.board.places.iter_mut().find(|s| s.player == player) {
            s.present = false;
        }
        self.unqueue(player);
        if was_current {
            self.pass_turn();
            self.restart_clock(now);
        }
    }

    pub fn fish(&mut self, player: PlayerId, now: u64) -> Option<Vec<Event>> {
        let too_soon = self.last_fish.as_ref().is_some_and(|f| f.by == player && now < f.at + MIN_FISH_GAP_MS);
        (self.current() == Some(player) && !too_soon && !self.clock.is_paused(now)).then(|| self.draw(now, false))
    }

    /// Call when `Clock::deadline` passes.
    pub fn tick(&mut self, now: u64) -> Vec<Event> {
        if now < self.clock.deadline() {
            return vec![];
        }
        match self.phase {
            Phase::Fishing => self.draw(now, true),
            Phase::LastCall => self.finish(now),
            Phase::Over => vec![],
        }
    }

    pub fn finish(&mut self, now: u64) -> Vec<Event> {
        if self.phase == Phase::Over {
            return vec![];
        }
        self.phase = Phase::Over;
        self.clock.stop();
        self.clear_queue();
        self.history.end(now);
        vec![Event::Over]
    }

    fn draw(&mut self, now: u64, timed_out: bool) -> Vec<Event> {
        let tile = self.board.add_to_pot(self.bag.take().expect("the game is over once the bag is empty"));
        let player = self.board.places[self.turn].player;
        self.last_fish = Some(LastFish { by: player, at: now });
        self.fished_tile();
        self.next_tile_is_here();
        let mut events = vec![Event::Fish { player, tile, timed_out }];
        self.pass_turn();
        if self.tiles_left() == 0 {
            self.phase = Phase::LastCall;
            events.push(Event::LastCall);
        }
        self.restart_clock(now);
        if let Some((crew, tool)) = self.tile_drawn() {
            let e = Event::Equipped { crew, tool };
            self.log.push(e.clone());
            events.push(e);
            if !self.party.as_ref().is_some_and(|p| p.tools.in_a_lesson()) {
                self.clock.pause(PauseReason::Award { crew, tool, ready: vec![] }, AWARD_PAUSE, now);
            }
        }
        self.record(now);
        events
    }

    fn pass_turn(&mut self) {
        for step in 1..=self.board.places.len() {
            let next = (self.turn + step) % self.board.places.len();
            if self.board.places[next].present {
                self.turn = next;
                return;
            }
        }
    }

    /// Give whoever's turn it is their full time.
    pub fn restart_clock(&mut self, now: u64) {
        let secs = match self.phase {
            Phase::Fishing => self.config.fish_secs,
            Phase::LastCall => self.config.last_call_secs,
            Phase::Over => return,
        };
        self.clock.restart(Duration::from_secs(secs as u64), now);
    }

    /// `player` calls out `word`. On success they own it and fish the next tile.
    pub fn call(&mut self, player: PlayerId, word: &str, now: u64, dict: &Dictionary) -> Result<Vec<Event>, Reject> {
        if self.clock.is_paused(now) {
            return Err(Reject::Paused);
        }
        self.take(player, word, now, dict)
    }

    /// Like `call`, but even during a pause.
    pub(crate) fn take(&mut self, player: PlayerId, word: &str, now: u64, dict: &Dictionary) -> Result<Vec<Event>, Reject> {
        let word = self.may_call(player, word, dict)?;
        let plan = self.plan_for(player, &word, now, dict)?;
        Ok(self.make(player, word, plan, now))
    }

    /// `player` makes `word` like this, and fishes the next tile.
    pub(crate) fn make(&mut self, player: PlayerId, word: String, plan: Plan, now: u64) -> Vec<Event> {
        self.last_claim = Some(LastClaim { by: player, at: now, before: self.board.clone() });
        if self.queued(player).is_some_and(|q| q.word == word) {
            self.unqueue(player);
        }
        let id = self.apply(player, word, plan);
        if let Some(place) = self.board.places.iter().position(|s| s.player == player) {
            self.turn = place;
        }
        self.restart_clock(now);
        self.took_word(player);
        self.record(now);
        self.log.push(Event::Claim(id));
        vec![Event::Claim(id)]
    }

    /// Everything that can be wrong with a call, except where its letters come from. Returns the
    /// word in lower case.
    pub(crate) fn may_call(&self, player: PlayerId, word: &str, dict: &Dictionary) -> Result<String, Reject> {
        let word = self.may_queue(player, word, dict)?;
        self.asleep(player).map_or(Ok(word), |sleep| Err(Reject::Asleep(sleep)))
    }

    /// Everything that can be wrong with a word that may have to wait, whatever it's waiting for. Returns
    /// it in lower case.
    pub(crate) fn may_queue(&self, player: PlayerId, word: &str, dict: &Dictionary) -> Result<String, Reject> {
        self.check_seated(player)?;
        let word = word.trim().to_ascii_lowercase();
        if word.chars().count() < self.config.min_len as usize {
            return Err(Reject::TooShort { min: self.config.min_len });
        }
        if !dict.contains(&word) {
            return Err(Reject::NotAWord);
        }
        self.long_enough(player, &word)?;
        Ok(word)
    }

    fn check_seated(&self, player: PlayerId) -> Result<(), Reject> {
        let playing = self.phase != Phase::Over && self.present().any(|p| p == player);
        playing.then_some(()).ok_or(Reject::NotPlaying)
    }

    pub(crate) fn plan_for(&self, player: PlayerId, word: &str, now: u64, dict: &Dictionary) -> Result<Plan, Reject> {
        let rule = self.config.form_rule;
        self.board.plan(word, player, dict, rule).map_err(|why| match &self.last_claim {
            Some(last)
                if last.by != player && now < last.at + TOO_LATE_MS && last.before.plan(word, player, dict, rule).is_ok() =>
            {
                Reject::TooLate { by: last.by }
            }
            _ => why,
        })
    }

    fn apply(&mut self, player: PlayerId, text: String, plan: Plan) -> WordId {
        let mut took = plan.steals;
        took.sort_unstable();
        let Board { tiles: all, pot, words, .. } = &mut self.board;
        let mut from: Vec<TileId> = took.iter().flat_map(|&id| words[id].tiles.iter().copied()).collect();
        let mut need = plan.from_pot;
        pot.retain(|&t| {
            let take = need.take(all[t].letter);
            if take {
                from.push(t);
            }
            !take
        });
        let mut place = |l| from.swap_remove(from.iter().position(|&t| all[t].letter == l).expect("the plan covers every letter"));
        let tiles = Letter::each_in(&text).map(&mut place).collect();
        debug_assert!(from.is_empty());
        self.board.add_word(Word { owner: player, text, tiles, took })
    }

    /// Most letters first. Ties go to the longest word, then to whoever made theirs first.
    pub fn standings(&self) -> Vec<Standing> {
        let mut rows: Vec<(Standing, Option<WordId>)> = self
            .board
            .crews(self.turn_order())
            .into_iter()
            .map(|crew| {
                let longest = self.board.words_of_crew(crew).max_by_key(|(id, w)| (w.text.len(), Reverse(*id)));
                let row = Standing {
                    crew,
                    score: self.board.crew_score(crew),
                    longest: longest.map(|(_, w)| w.text.clone()).unwrap_or_default(),
                    words: self.board.words_of_crew(crew).count(),
                    rank: 0,
                };
                (row, longest.map(|(id, _)| id))
            })
            .collect();
        let key = |r: &(Standing, Option<WordId>)| (Reverse((r.0.score, r.0.longest.len())), r.1);
        rows.sort_by_key(key);
        let keys: Vec<_> = rows.iter().map(key).collect();
        for (i, row) in rows.iter_mut().enumerate() {
            row.0.rank = 1 + keys.iter().position(|k| *k == keys[i]).unwrap();
        }
        rows.into_iter().map(|r| r.0).collect()
    }

    #[doc(hidden)]
    pub fn put_in_pot(&mut self, letters: &str) {
        for letter in Letter::each_in(letters) {
            self.board.add_to_pot(Tile::new(letter));
        }
    }

    #[doc(hidden)]
    pub fn skip_to_last_tile(&mut self) {
        while self.bag.len() > 1 {
            self.bag.take();
        }
    }
}
