//! The rules of the game. No clocks, sockets or global state: callers pass in the time
//! (milliseconds), so every rule can be tested exactly.

use crate::board::{Board, BoardWord, PastWord, Place, PlayerId, Tile, TileId, WordId};
use crate::config::Config;
use crate::crew::Side;
use crate::curses::Sleep;
use crate::dict::Dictionary;
use crate::hindsight::Moment;
use crate::lesson::Lesson;
use crate::letters::{Counts, Letter};
use crate::party::Party;
use crate::pause::{Pause, PauseReason};
use crate::plan::Plan;
use crate::tools::{Tool, AWARD_MS};
use rand::{rngs::StdRng, seq::SliceRandom, Rng, SeedableRng};
use serde::Serialize;
use std::cmp::Reverse;
use std::collections::HashMap;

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
    Fish { player: PlayerId, tile: Tile, timed_out: bool },
    Claim(Claim),
    /// Party mode: whichever side is last got some help.
    Equipped { side: Side, tool: Tool },
    LastCall,
    Over,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Claim {
    pub player: PlayerId,
    pub word_id: WordId,
    pub word: String,
    /// The ids of its tiles, letter by letter. The ones that aren't in `took` were loose.
    pub tiles: Vec<TileId>,
    /// The words this one took, with their owners at the time.
    pub took: Vec<PastWord>,
    pub from_pot: usize,
}

impl Claim {
    /// The loose letters it used.
    pub fn loose_letters(&self) -> Counts {
        self.took.iter().fold(Counts::of(&self.word), |left, w| left - Counts::of(&w.word))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Standing {
    pub side: Side,
    pub score: usize,
    pub longest: String,
    pub words: usize,
    /// Tied sides share a rank only if every tie-break is level too.
    pub rank: usize,
}

pub struct Game {
    pub config: Config,
    pub board: Board,
    pub phase: Phase,
    pub deadline: u64,
    /// What everything is standing still for.
    pub(crate) pause: Option<Pause>,
    pub claims: Vec<Claim>,
    /// Claims and party events, in order.
    pub log: Vec<Event>,
    pub party: Option<Party>,
    pub history: Vec<Moment>,
    /// Every word anyone has owned this game.
    pub every_word: HashMap<WordId, (String, Counts)>,
    pub over_at: u64,
    pub drawn: u16,
    bag: Vec<Letter>,
    /// The tile that will be fished next.
    next: Option<Letter>,
    /// Whose turn it is: a position in `Board::places`.
    turn: usize,
    last_fish: Option<(PlayerId, u64)>,
    next_word: WordId,
    /// The board before the latest claim, to tell "too late" from "never there".
    before: Option<(Board, PlayerId, u64)>,
    pub(crate) rng: StdRng,
    /// Whoever runs the game announces tools, so it doesn't stop by itself.
    quiet: bool,
}

/// How long after a claim a losing call is told it was beaten to it.
const TOO_LATE_MS: u64 = 4000;

impl Game {
    /// A game where everyone sails alone.
    pub fn new(config: Config, players: &[PlayerId], seed: u64, now: u64) -> Self {
        Self::with_crews(config, &players.iter().map(|&p| Place::new(p, None)).collect::<Vec<_>>(), seed, now)
    }

    /// A game where some players may be in crews.
    pub fn with_crews(config: Config, places: &[Place], seed: u64, now: u64) -> Self {
        assert!(!places.is_empty(), "a game needs at least one player");
        let config = config.clamped();
        let mut rng = StdRng::seed_from_u64(seed);
        let mut bag: Vec<Letter> = config.tile_set.letters().letters().collect();
        bag.shuffle(&mut rng);
        let turn = rng.gen_range(0..places.len());
        let party = Party::new(&config, &mut rng);
        let mut game = Self {
            deadline: now + config.fish_secs as u64 * 1000,
            pause: None,
            board: Board { places: places.to_vec(), ..Board::default() },
            phase: Phase::Fishing,
            claims: vec![],
            log: vec![],
            party,
            history: vec![],
            every_word: HashMap::new(),
            over_at: now,
            drawn: 0,
            bag,
            next: None,
            turn,
            last_fish: None,
            next_word: WordId(1),
            before: None,
            rng,
            config,
            quiet: false,
        };
        game.next = game.pick();
        game
    }

    /// A game where the tiles come in this order, and the first player starts.
    pub fn stacked(config: Config, players: &[PlayerId], tiles: &str, seed: u64, now: u64) -> Self {
        let mut game = Self::new(Config { tiles: tiles.len() as u16, ..config }, players, seed, now);
        game.bag = Letter::each_in(tiles).collect();
        game.bag.reverse();
        game.next = game.pick();
        game.turn = 0;
        game
    }

    /// A lesson for `player`, against `bot`.
    pub fn lesson(lesson: Lesson, player: PlayerId, bot: PlayerId, seed: u64, now: u64) -> Self {
        let mut game = Self::stacked(lesson.config(), &[player, bot], lesson.tiles(), seed, now);
        game.quiet = true;
        game.party = game.party.map(|_| Party::for_lesson(player, game.config.tiles));
        game
    }

    /// Take a tile out of the bag.
    fn pick(&mut self) -> Option<Letter> {
        match self.config.replacement {
            true => self.bag.choose(&mut self.rng).copied(),
            false => self.bag.pop(),
        }
    }

    pub fn tiles_left(&self) -> u16 {
        self.config.tiles - self.drawn
    }

    /// The tile that will be fished next. A secret, except from a Spyglass.
    pub fn next_tile(&self) -> Option<Letter> {
        self.next
    }

    /// How many of each letter will still be fished, or could be if tiles go back into the bag.
    pub(crate) fn undrawn(&self) -> Counts {
        let n = match self.tiles_left() {
            0 => 0,
            _ if self.config.replacement => self.bag.len(),
            left => left as usize - 1,
        };
        self.bag.iter().rev().take(n).chain(&self.next).copied().collect()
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

    /// The players on `side` who are still in the game.
    pub fn members(&self, side: Side) -> impl Iterator<Item = PlayerId> + '_ {
        self.present().filter(move |&p| self.board.side(p) == side)
    }

    /// Remember the board for the questions people ask afterwards.
    pub(crate) fn record(&mut self, now: u64) {
        for w in &self.board.words {
            self.every_word.entry(w.id).or_insert_with(|| (w.text.clone(), Counts::of(&w.text)));
        }
        let words = self.board.words.iter().map(|w| w.id).collect();
        self.history.push(Moment { at: now, pot: self.board.pot_counts(), words });
    }

    /// Sit a newcomer at the end of the turn order, or bring back someone who left.
    pub fn add_player(&mut self, player: PlayerId) {
        match self.board.places.iter_mut().find(|s| s.player == player) {
            Some(s) => s.present = true,
            None => self.board.places.push(Place::new(player, None)),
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
        let too_soon = self.last_fish.is_some_and(|(p, t)| p == player && now < t + MIN_FISH_GAP_MS);
        let paused = self.paused_for(now) > 0;
        (self.current() == Some(player) && !too_soon && !paused).then(|| self.draw(now, false))
    }

    /// Call when `deadline` passes.
    pub fn tick(&mut self, now: u64) -> Vec<Event> {
        if now < self.deadline {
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
        self.pause = None;
        self.deadline = u64::MAX;
        self.over_at = now;
        vec![Event::Over]
    }

    /// Push the deadline back, for example while everyone is disconnected.
    pub fn extend(&mut self, ms: u64) {
        self.deadline = self.deadline.saturating_add(ms);
        if let Some(p) = &mut self.pause {
            p.until += ms;
        }
    }

    fn draw(&mut self, now: u64, timed_out: bool) -> Vec<Event> {
        let letter = self.next.take().expect("the tile limit is never above the bag size");
        let tile = Tile { id: TileId(self.drawn), letter };
        self.drawn += 1;
        self.board.pot.push(tile);
        self.last_fish = Some((self.board.places[self.turn].player, now));
        self.fished_tile(self.board.places[self.turn].player);
        let mut events = vec![Event::Fish { player: self.board.places[self.turn].player, tile, timed_out }];
        self.pass_turn();
        if self.tiles_left() == 0 {
            self.phase = Phase::LastCall;
            events.push(Event::LastCall);
        } else {
            self.next = self.pick();
        }
        self.restart_clock(now);
        if let Some((side, tool)) = self.tile_drawn() {
            let e = Event::Equipped { side, tool };
            self.log.push(e.clone());
            events.push(e);
            if !self.quiet {
                self.pause(PauseReason::Award { side, tool, ready: vec![] }, AWARD_MS, now);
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
        self.deadline = now + self.paused_for(now) + secs as u64 * 1000;
    }

    /// `player` calls out `word`. On success they own it and fish the next tile.
    pub fn call(&mut self, player: PlayerId, word: &str, now: u64, dict: &Dictionary) -> Result<Vec<Event>, Reject> {
        if self.paused_for(now) > 0 {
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
        self.before = Some((self.board.clone(), player, now));
        let claim = self.apply(player, word, plan);
        if self.queued(player).is_some_and(|q| q.word == claim.word) {
            self.unqueue(player);
        }
        self.claims.push(claim.clone());
        if let Some(place) = self.board.places.iter().position(|s| s.player == player) {
            self.turn = place;
        }
        self.restart_clock(now);
        self.took_word(player);
        self.record(now);
        let events = vec![Event::Claim(claim)];
        self.log.extend(events.iter().cloned());
        events
    }

    /// Everything that can be wrong with a call, except where its letters come from. Returns the
    /// word in lower case.
    pub(crate) fn may_call(&self, player: PlayerId, word: &str, dict: &Dictionary) -> Result<String, Reject> {
        self.check_seated(player)?;
        let word = word.trim().to_ascii_lowercase();
        if word.chars().count() < self.config.min_len as usize {
            return Err(Reject::TooShort { min: self.config.min_len });
        }
        if let Some(sleep) = self.asleep(player) {
            return Err(Reject::Asleep(sleep));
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

    fn plan_for(&self, player: PlayerId, word: &str, now: u64, dict: &Dictionary) -> Result<Plan, Reject> {
        let rule = self.config.form_rule;
        self.board.plan(word, player, dict, rule).map_err(|why| match &self.before {
            Some((board, by, at))
                if *by != player && now < at + TOO_LATE_MS && board.plan(word, player, dict, rule).is_ok() =>
            {
                Reject::TooLate { by: *by }
            }
            _ => why,
        })
    }

    fn apply(&mut self, player: PlayerId, word: String, plan: Plan) -> Claim {
        let mut steals = plan.steals;
        steals.sort_unstable();
        let mut taken: Vec<BoardWord> = steals.iter().rev().map(|&i| self.board.words.remove(i)).collect();
        taken.reverse();

        let mut loose: Vec<Tile> = taken.iter().flat_map(|w| w.tiles.iter().copied()).collect();
        let mut need = plan.from_pot;
        let from_pot = need.total();
        self.board.pot.retain(|t| {
            let take = need.take(t.letter);
            if take {
                loose.push(*t);
            }
            !take
        });
        let tiles: Vec<Tile> = Letter::each_in(&word)
            .map(|l| loose.swap_remove(loose.iter().position(|t| t.letter == l).expect("the plan covers every letter")))
            .collect();
        debug_assert!(loose.is_empty());

        let took: Vec<PastWord> = taken.iter().map(BoardWord::to_past).collect();
        let mut past: Vec<PastWord> = taken.into_iter().flat_map(|w| w.past).collect();
        past.extend(took.iter().cloned());
        let id = self.next_word;
        self.next_word.0 += 1;
        let tile_ids = tiles.iter().map(|t| t.id).collect();
        self.board.words.push(BoardWord { id, owner: player, text: word.clone(), tiles, past });
        Claim { player, word_id: id, word, tiles: tile_ids, took, from_pot }
    }

    /// Most letters first. Ties go to the longest word, then to whoever made theirs first.
    pub fn standings(&self) -> Vec<Standing> {
        let mut rows: Vec<(Standing, Option<WordId>)> = self
            .board
            .sides(self.turn_order())
            .into_iter()
            .map(|side| {
                let longest = self.board.words_of_side(side).max_by_key(|w| (w.text.len(), Reverse(w.id)));
                let row = Standing {
                    side,
                    score: self.board.side_score(side),
                    longest: longest.map(|w| w.text.clone()).unwrap_or_default(),
                    words: self.board.words_of_side(side).count(),
                    rank: 0,
                };
                (row, longest.map(|w| w.id))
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
            let id = TileId(1000 + self.board.pot.len() as u16 + 100 * self.next_word.0 as u16);
            self.board.pot.push(Tile { id, letter });
        }
    }
}
