//! The rules of the game. No clocks, sockets or global state: callers pass in the time
//! (milliseconds), so every rule can be tested exactly.

use crate::curses::{Amount, Curse};
use crate::dict::{counts, fits, Counts, Dictionary, FormRule};
use crate::hindsight::Moment;
use crate::lesson::Lesson;
use crate::party::{known, Party};
use crate::tools::{Tool, AWARD_MS};
use rand::{rngs::StdRng, seq::SliceRandom, Rng, SeedableRng};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub type PlayerId = u32;
pub type WordId = u32;

/// Nobody can fish twice in a row faster than this, so a double tap doesn't fish two tiles.
pub const MIN_FISH_GAP_MS: u64 = 700;

// ---------------------------------------------------------------------------- settings

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TileSet {
    Bananagrams,
    Scrabble,
}

impl TileSet {
    /// Tiles per letter, A to Z.
    pub fn letters(self) -> Counts {
        match self {
            //                         A   B  C  D  E   F  G  H  I   J  K  L  M  N  O   P  Q  R  S  T  U  V  W  X  Y  Z
            TileSet::Bananagrams => [13, 3, 3, 6, 18, 3, 4, 3, 12, 2, 2, 5, 3, 8, 11, 3, 2, 9, 6, 9, 6, 3, 3, 2, 3, 2],
            TileSet::Scrabble => [9, 2, 2, 4, 12, 2, 3, 2, 9, 1, 1, 4, 2, 6, 8, 2, 1, 6, 4, 6, 4, 2, 2, 1, 2, 1],
        }
    }

    pub fn size(self) -> u16 {
        self.letters().iter().map(|&n| n as u16).sum()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub tile_set: TileSet,
    /// Put each tile back after drawing it, so letters never run out.
    pub replacement: bool,
    /// How many tiles are drawn over the whole game.
    pub tiles: u16,
    pub fish_secs: u16,
    pub last_call_secs: u16,
    pub min_len: u8,
    pub form_rule: FormRule,
    /// Curses on some tiles, and pirate tools for whoever is behind.
    pub party: bool,
    pub party_amount: Amount,
    /// Which curses can turn up.
    #[serde(deserialize_with = "known")]
    pub curses: Vec<Curse>,
    /// Which pirate tools can turn up.
    #[serde(deserialize_with = "known")]
    pub tools: Vec<Tool>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            tile_set: TileSet::Bananagrams,
            replacement: false,
            tiles: 144,
            fish_secs: 10,
            last_call_secs: 10,
            min_len: 3,
            form_rule: FormRule::Root,
            party: false,
            party_amount: Amount::Some,
            curses: Curse::ALL.to_vec(),
            tools: Tool::ALL.to_vec(),
        }
    }
}

impl Config {
    /// Bring every setting into its allowed range.
    pub fn clamped(mut self) -> Self {
        let most = if self.replacement { 300 } else { self.tile_set.size() };
        self.tiles = self.tiles.clamp(10, most);
        self.fish_secs = self.fish_secs.clamp(2, 60);
        self.last_call_secs = self.last_call_secs.clamp(3, 60);
        self.min_len = self.min_len.clamp(3, 6);
        self.curses = Curse::ALL.into_iter().filter(|c| self.curses.contains(c)).collect();
        self.tools = Tool::ALL.into_iter().filter(|t| self.tools.contains(t)).collect();
        self
    }
}

// ---------------------------------------------------------------------------- the board

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Tile {
    pub id: u16,
    pub letter: char,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PastWord {
    pub word: String,
    pub owner: PlayerId,
    /// The ids of its tiles, letter by letter.
    pub tiles: Vec<u16>,
}

#[derive(Clone, Debug, Serialize)]
pub struct BoardWord {
    pub id: WordId,
    pub owner: PlayerId,
    pub text: String,
    pub tiles: Vec<Tile>,
    /// Every word that was swallowed on the way to this one, oldest first.
    pub past: Vec<PastWord>,
}

impl BoardWord {
    fn to_past(&self) -> PastWord {
        PastWord { word: self.text.clone(), owner: self.owner, tiles: self.tiles.iter().map(|t| t.id).collect() }
    }
}

/// Everything in play: loose tiles and the words people own.
#[derive(Clone, Debug, Default)]
pub struct Board {
    pub pot: Vec<Tile>,
    pub words: Vec<BoardWord>,
}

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
    /// CARE -> CARES.
    SameRoot { word: String },
    // Party mode:
    /// Rum: still sleeping it off, until this many more tiles are fished.
    Asleep { tiles: u16 },
    /// Too short to call.
    Ballast { min: u8 },
    /// The game has stopped to announce a tool.
    Paused,
}

/// How a word would be made: which words it takes and which loose letters it uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// Positions in `Board::words`.
    pub steals: Vec<usize>,
    pub from_pot: Counts,
    pub letters_from_opponents: usize,
    pub letters_from_self: usize,
}

impl Board {
    pub fn pot_counts(&self) -> Counts {
        let mut c = [0; 26];
        for t in &self.pot {
            c[(t.letter as u8 - b'a') as usize] += 1;
        }
        c
    }

    pub fn score(&self, player: PlayerId) -> usize {
        self.words.iter().filter(|w| w.owner == player).map(|w| w.text.len()).sum()
    }

    /// Work out how `player` would make `word`.
    ///
    /// A word uses whole words from the board plus loose tiles. Taking a single word needs at
    /// least one loose tile; joining two or more needs none. When there are several ways, pick
    /// the one that takes the most letters from opponents, then the one that uses fewest of the
    /// player's own, then the one that hurts the leader most.
    pub fn plan(&self, word: &str, player: PlayerId, dict: &Dictionary, rule: FormRule) -> Result<Plan, Reject> {
        let planner = self.planner(player, dict, rule);
        let target = counts(word);
        planner.plan(word, &target).ok_or_else(|| planner.why_not(word, target))
    }

    /// For planning many words on the same board.
    pub fn planner<'a>(&'a self, player: PlayerId, dict: &'a Dictionary, rule: FormRule) -> Planner<'a> {
        let words = self.words.iter().map(|w| counts(&w.text)).collect();
        Planner { board: self, pot: self.pot_counts(), words, player, dict, rule }
    }
}

/// Plans words on one board for one player. Counts the letters on the board only once.
pub struct Planner<'a> {
    board: &'a Board,
    pot: Counts,
    /// The letters of each of `Board::words`.
    words: Vec<Counts>,
    player: PlayerId,
    dict: &'a Dictionary,
    rule: FormRule,
}

impl<'a> Planner<'a> {
    /// See `Board::plan`. `target` is the letters of `word`.
    pub fn plan(&self, word: &str, target: &Counts) -> Option<Plan> {
        // What the loose tiles can't cover has to come from words. Most words fail here.
        let mut missing = [0; 26];
        for i in 0..26 {
            missing[i] = target[i].saturating_sub(self.pot[i]);
        }
        let mut usable = self.usable(target);
        if missing != [0; 26] {
            let mut reach = [0u8; 26];
            for (_, c) in &usable {
                reach.iter_mut().zip(c).for_each(|(r, c)| *r = r.saturating_add(*c));
            }
            if !fits(&missing, &reach) {
                return None;
            }
        }
        usable.retain(|(i, _)| !self.dict.is_form_of(word, &self.board.words[*i].text, self.rule));
        self.search(&usable, *target).best.map(|(_, plan)| plan)
    }

    /// The words that fit inside these letters, with their positions.
    fn usable(&self, target: &Counts) -> Vec<(usize, Counts)> {
        self.words.iter().enumerate().filter(|(_, c)| fits_whole(c, target)).map(|(i, c)| (i, *c)).collect()
    }

    fn search(&self, usable: &[(usize, Counts)], target: Counts) -> Search<'_> {
        let mut search = Search::new(self.board, &self.pot, self.player);
        search.run(usable, target);
        search
    }

    /// Why there is no plan for `word`.
    fn why_not(&self, word: &str, target: Counts) -> Reject {
        let usable = self.usable(&target);
        let banned = |i: usize| self.dict.is_form_of(word, &self.board.words[i].text, self.rule);
        let legal: Vec<_> = usable.iter().filter(|(i, _)| !banned(*i)).copied().collect();
        let rearranged = self.search(&legal, target).only_rearranged;
        // Look again with the banned words included.
        let search = self.search(&usable, target);
        if let Some((_, plan)) = &search.best {
            if let Some(&i) = plan.steals.iter().find(|&&i| banned(i)) {
                return Reject::SameRoot { word: self.board.words[i].text.clone() };
            }
        }
        match rearranged.or(search.only_rearranged) {
            Some(i) => Reject::OnlyRearranged { word: self.board.words[i].text.clone() },
            None => Reject::MissingLetters,
        }
    }
}

/// Same as `fits`, but always looks at every letter, which the compiler turns into a few vector
/// instructions. Faster when there is no telling which letter will rule a word out.
fn fits_whole(small: &Counts, big: &Counts) -> bool {
    small.iter().zip(big).fold(true, |ok, (s, b)| ok & (s <= b))
}

/// How good a way to make a word is. Highest wins.
type Rank = (usize, isize, usize, isize);

struct Search<'a> {
    board: &'a Board,
    pot: &'a Counts,
    player: PlayerId,
    steals: Vec<usize>,
    best: Option<(Rank, Plan)>,
    only_rearranged: Option<usize>,
}

impl<'a> Search<'a> {
    fn new(board: &'a Board, pot: &'a Counts, player: PlayerId) -> Self {
        Self { board, pot, player, steals: vec![], best: None, only_rearranged: None }
    }

    fn run(&mut self, usable: &[(usize, Counts)], left: Counts) {
        if fits(&left, self.pot) {
            let nothing_added = left.iter().all(|&n| n == 0);
            if nothing_added && self.steals.len() == 1 {
                self.only_rearranged = Some(self.steals[0]);
            } else {
                self.consider(left);
            }
        }
        for (n, (i, c)) in usable.iter().enumerate() {
            if fits(c, &left) {
                let mut rest = left;
                rest.iter_mut().zip(c).for_each(|(r, c)| *r -= c);
                self.steals.push(*i);
                self.run(&usable[n + 1..], rest);
                self.steals.pop();
            }
        }
    }

    fn consider(&mut self, from_pot: Counts) {
        let words = || self.steals.iter().map(|&i| &self.board.words[i]);
        let mine: usize = words().filter(|w| w.owner == self.player).map(|w| w.text.len()).sum();
        let theirs: usize = words().filter(|w| w.owner != self.player).map(|w| w.text.len()).sum();
        let top_victim =
            words().filter(|w| w.owner != self.player).map(|w| self.board.score(w.owner)).max().unwrap_or(0);
        let rank = (theirs, -(mine as isize), top_victim, -(self.steals.len() as isize));
        if self.best.as_ref().map_or(true, |(r, _)| rank > *r) {
            let plan = Plan {
                steals: self.steals.clone(),
                from_pot,
                letters_from_opponents: theirs,
                letters_from_self: mine,
            };
            self.best = Some((rank, plan));
        }
    }
}

// ---------------------------------------------------------------------------- the game

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Fishing,
    /// The bag is empty. Any play restarts the countdown.
    LastCall,
    Over,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    Fish { player: PlayerId, tile: Tile, timed_out: bool },
    Claim(Claim),
    /// Party mode: whoever is last got some help.
    Equipped { player: PlayerId, tool: Tool },
    LastCall,
    Over,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Claim {
    pub player: PlayerId,
    pub word_id: WordId,
    pub word: String,
    /// The ids of its tiles, letter by letter. The ones that aren't in `took` were loose.
    pub tiles: Vec<u16>,
    /// The words this one took, with their owners at the time.
    pub took: Vec<PastWord>,
    pub from_pot: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Standing {
    pub player: PlayerId,
    pub score: usize,
    pub longest: String,
    pub words: usize,
    /// Tied players share a rank only if every tie-break is level too.
    pub rank: usize,
}

#[derive(Clone, Debug)]
struct Seat {
    player: PlayerId,
    /// Players who left are skipped, but their words stay up for grabs.
    present: bool,
}

pub struct Game {
    pub config: Config,
    pub board: Board,
    pub phase: Phase,
    pub deadline: u64,
    /// Nobody can do anything until then, while a tool is announced.
    resume_at: u64,
    pub claims: Vec<Claim>,
    /// Claims and party events, in order.
    pub log: Vec<Event>,
    pub party: Option<Party>,
    pub history: Vec<Moment>,
    /// Every word anyone has owned this game.
    pub every_word: HashMap<WordId, (String, Counts)>,
    pub over_at: u64,
    pub drawn: u16,
    bag: Vec<char>,
    /// The tile that will be fished next.
    next: Option<char>,
    seats: Vec<Seat>,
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
    pub fn new(config: Config, players: &[PlayerId], seed: u64, now: u64) -> Self {
        assert!(!players.is_empty(), "a game needs at least one player");
        let config = config.clamped();
        let mut rng = StdRng::seed_from_u64(seed);
        let mut bag: Vec<char> = config
            .tile_set
            .letters()
            .iter()
            .enumerate()
            .flat_map(|(i, &n)| std::iter::repeat((b'a' + i as u8) as char).take(n as usize))
            .collect();
        bag.shuffle(&mut rng);
        let turn = rng.gen_range(0..players.len());
        let party = Party::new(&config, &mut rng);
        let mut game = Self {
            deadline: now + config.fish_secs as u64 * 1000,
            resume_at: 0,
            board: Board::default(),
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
            seats: players.iter().map(|&player| Seat { player, present: true }).collect(),
            turn,
            last_fish: None,
            next_word: 1,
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
        game.bag = tiles.chars().rev().collect();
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
    fn pick(&mut self) -> Option<char> {
        match self.config.replacement {
            true => self.bag.choose(&mut self.rng).copied(),
            false => self.bag.pop(),
        }
    }

    pub fn tiles_left(&self) -> u16 {
        self.config.tiles - self.drawn
    }

    /// The tile that will be fished next. A secret, except from a Spyglass.
    pub fn next_tile(&self) -> Option<char> {
        self.next
    }

    /// How many of each letter will still be fished, or could be if tiles go back into the bag.
    pub(crate) fn undrawn(&self) -> Counts {
        let n = match self.tiles_left() {
            0 => 0,
            _ if self.config.replacement => self.bag.len(),
            left => left as usize - 1,
        };
        let mut c = [0; 26];
        self.bag.iter().rev().take(n).chain(&self.next).for_each(|l| c[(*l as u8 - b'a') as usize] += 1);
        c
    }

    /// Whose turn it is to fish.
    pub fn current(&self) -> Option<PlayerId> {
        (self.phase == Phase::Fishing).then(|| self.seats[self.turn].player)
    }

    pub fn turn_order(&self) -> impl Iterator<Item = PlayerId> + '_ {
        self.seats.iter().map(|s| s.player)
    }

    pub fn present(&self) -> impl Iterator<Item = PlayerId> + '_ {
        self.seats.iter().filter(|s| s.present).map(|s| s.player)
    }

    /// Remember the board for the questions people ask afterwards.
    pub(crate) fn record(&mut self, now: u64) {
        for w in &self.board.words {
            self.every_word.entry(w.id).or_insert_with(|| (w.text.clone(), counts(&w.text)));
        }
        let words = self.board.words.iter().map(|w| w.id).collect();
        self.history.push(Moment { at: now, pot: self.board.pot_counts(), words });
    }

    /// Sit a newcomer at the end of the turn order, or bring back someone who left.
    pub fn add_player(&mut self, player: PlayerId) {
        match self.seats.iter_mut().find(|s| s.player == player) {
            Some(s) => s.present = true,
            None => self.seats.push(Seat { player, present: true }),
        }
    }

    pub fn remove_player(&mut self, player: PlayerId, now: u64) {
        let was_current = self.current() == Some(player);
        if let Some(s) = self.seats.iter_mut().find(|s| s.player == player) {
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
        self.deadline = u64::MAX;
        self.over_at = now;
        vec![Event::Over]
    }

    /// Push the deadline back, for example while everyone is disconnected.
    pub fn extend(&mut self, ms: u64) {
        self.deadline = self.deadline.saturating_add(ms);
        self.resume_at += ms;
    }

    /// How much longer everything stands still.
    pub fn paused_for(&self, now: u64) -> u64 {
        if self.phase == Phase::Over { 0 } else { self.resume_at.saturating_sub(now) }
    }

    /// Cut a pause short. Returns by how much.
    pub fn resume(&mut self, now: u64) -> u64 {
        let rest = self.paused_for(now);
        self.resume_at -= rest;
        self.deadline -= rest;
        rest
    }

    fn draw(&mut self, now: u64, timed_out: bool) -> Vec<Event> {
        let letter = self.next.take().expect("the tile limit is never above the bag size");
        let tile = Tile { id: self.drawn, letter };
        self.drawn += 1;
        self.board.pot.push(tile);
        self.last_fish = Some((self.seats[self.turn].player, now));
        let mut events = vec![Event::Fish { player: self.seats[self.turn].player, tile, timed_out }];
        self.pass_turn();
        if self.tiles_left() == 0 {
            self.phase = Phase::LastCall;
            events.push(Event::LastCall);
        } else {
            self.next = self.pick();
        }
        if let Some(e) = self.tile_drawn() {
            self.log.push(e.clone());
            events.push(e);
            if !self.quiet {
                self.resume_at = now + AWARD_MS;
            }
        }
        self.restart_clock(now);
        self.record(now);
        events
    }

    fn pass_turn(&mut self) {
        for step in 1..=self.seats.len() {
            let next = (self.turn + step) % self.seats.len();
            if self.seats[next].present {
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
        self.deadline = now.max(self.resume_at) + secs as u64 * 1000;
    }

    /// `player` calls out `word`. On success they own it and fish the next tile.
    pub fn call(&mut self, player: PlayerId, word: &str, now: u64, dict: &Dictionary) -> Result<Vec<Event>, Reject> {
        if self.paused_for(now) > 0 {
            return Err(Reject::Paused);
        }
        self.take(player, word, now, dict)
    }

    /// Like `call`, but even while a tool is announced.
    pub(crate) fn take(&mut self, player: PlayerId, word: &str, now: u64, dict: &Dictionary) -> Result<Vec<Event>, Reject> {
        let (seat, word) = self.may_call(player, word, dict)?;
        let plan = self.plan_for(player, &word, now, dict)?;

        self.before = Some((self.board.clone(), player, now));
        let claim = self.apply(player, word, plan);
        if self.queued(player) == Some(&claim.word) {
            self.unqueue(player);
        }
        self.claims.push(claim.clone());
        self.turn = seat;
        self.restart_clock(now);
        self.took_word(player);
        self.record(now);
        let events = vec![Event::Claim(claim)];
        self.log.extend(events.iter().cloned());
        Ok(events)
    }

    /// Everything that can be wrong with a call, except where its letters come from. Returns the
    /// player's seat and the word in lower case.
    pub(crate) fn may_call(&self, player: PlayerId, word: &str, dict: &Dictionary) -> Result<(usize, String), Reject> {
        let seat = self.seat(player)?;
        let word = word.trim().to_ascii_lowercase();
        if word.chars().count() < self.config.min_len as usize {
            return Err(Reject::TooShort { min: self.config.min_len });
        }
        if let tiles @ 1.. = self.asleep_for(player) {
            return Err(Reject::Asleep { tiles });
        }
        if !dict.contains(&word) {
            return Err(Reject::NotAWord);
        }
        if let Some(min) = self.ballast(player).filter(|&min| word.len() < min as usize) {
            return Err(Reject::Ballast { min });
        }
        Ok((seat, word))
    }

    fn seat(&self, player: PlayerId) -> Result<usize, Reject> {
        let seat = self.seats.iter().position(|s| s.player == player && s.present);
        seat.filter(|_| self.phase != Phase::Over).ok_or(Reject::NotPlaying)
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
        let from_pot = need.iter().map(|&n| n as usize).sum();
        self.board.pot.retain(|t| {
            let n = &mut need[(t.letter as u8 - b'a') as usize];
            let take = *n > 0;
            if take {
                *n -= 1;
                loose.push(*t);
            }
            !take
        });
        let tiles: Vec<Tile> = word
            .chars()
            .map(|c| loose.swap_remove(loose.iter().position(|t| t.letter == c).expect("the plan covers every letter")))
            .collect();
        debug_assert!(loose.is_empty());

        let took: Vec<PastWord> = taken.iter().map(BoardWord::to_past).collect();
        let mut past: Vec<PastWord> = taken.into_iter().flat_map(|w| w.past).collect();
        past.extend(took.iter().cloned());
        let id = self.next_word;
        self.next_word += 1;
        let tile_ids = tiles.iter().map(|t| t.id).collect();
        self.board.words.push(BoardWord { id, owner: player, text: word.clone(), tiles, past });
        Claim { player, word_id: id, word, tiles: tile_ids, took, from_pot }
    }

    /// Most letters first. Ties go to the longest word, then to whoever made theirs first.
    pub fn standings(&self) -> Vec<Standing> {
        let mut rows: Vec<(Standing, WordId)> = self
            .seats
            .iter()
            .map(|s| {
                let mine = || self.board.words.iter().filter(|w| w.owner == s.player);
                let longest = mine().max_by_key(|w| (w.text.len(), std::cmp::Reverse(w.id)));
                let row = Standing {
                    player: s.player,
                    score: self.board.score(s.player),
                    longest: longest.map(|w| w.text.clone()).unwrap_or_default(),
                    words: mine().count(),
                    rank: 0,
                };
                (row, longest.map_or(WordId::MAX, |w| w.id))
            })
            .collect();
        let key = |r: &(Standing, WordId)| (std::cmp::Reverse((r.0.score, r.0.longest.len())), r.1);
        rows.sort_by_key(key);
        let keys: Vec<_> = rows.iter().map(key).collect();
        for (i, row) in rows.iter_mut().enumerate() {
            row.0.rank = 1 + keys.iter().position(|k| *k == keys[i]).unwrap();
        }
        rows.into_iter().map(|r| r.0).collect()
    }

    #[doc(hidden)]
    pub fn put_in_pot(&mut self, letters: &str) {
        for letter in letters.chars() {
            let id = 1000 + self.board.pot.len() as u16 + 100 * self.next_word as u16;
            self.board.pot.push(Tile { id, letter });
        }
    }
}
