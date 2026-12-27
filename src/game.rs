//! The rules of the game. No clocks, sockets or global state: callers pass in the time
//! (milliseconds), so every rule can be tested exactly.

use crate::crew::{Crew, Side};
use crate::curses::{Amount, Curse, Sleep};
use crate::dict::{counts, fits, Counts, Dictionary, FormRule};
use crate::hindsight::Moment;
use crate::lesson::Lesson;
use crate::party::{known, subtract, Party};
use crate::pause::{Pause, PauseReason};
use crate::tools::{Tool, AWARD_MS};
use rand::{rngs::StdRng, seq::SliceRandom, Rng, SeedableRng};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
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

/// A player's place at the table, in turn order.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    player: PlayerId,
    side: Side,
    /// Players who left are skipped, but their words stay up for grabs.
    present: bool,
}

impl Place {
    pub fn new(player: PlayerId, crew: Option<Crew>) -> Self {
        Self { player, side: Side::of(player, crew), present: true }
    }
}

/// Everything in play: loose tiles, the words people own, and the people themselves.
#[derive(Clone, Debug, Default)]
pub struct Board {
    pub pot: Vec<Tile>,
    pub words: Vec<BoardWord>,
    pub places: Vec<Place>,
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

/// How a word would be made: which words it takes and which loose letters it uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// Positions in `Board::words`.
    pub steals: Vec<usize>,
    pub from_pot: Counts,
    pub letters_from_opponents: usize,
    /// From the player's own words and those of their crewmates.
    pub letters_from_own_side: usize,
}

impl Plan {
    /// The words it takes from this board.
    pub fn taken<'a>(&'a self, board: &'a Board) -> impl Iterator<Item = &'a BoardWord> {
        self.steals.iter().map(|&i| &board.words[i])
    }
}

impl Board {
    pub fn pot_counts(&self) -> Counts {
        let mut c = [0; 26];
        for t in &self.pot {
            c[(t.letter as u8 - b'a') as usize] += 1;
        }
        c
    }

    /// The letters that `word` adds to `target`, or nothing if `target` is gone or doesn't fit in it.
    pub fn letters_added(&self, word: &str, target: WordId) -> Option<Counts> {
        let old = counts(&self.words.iter().find(|w| w.id == target)?.text);
        let new = counts(word);
        fits(&old, &new).then(|| subtract(&new, &old))
    }

    pub fn score(&self, player: PlayerId) -> usize {
        self.words.iter().filter(|w| w.owner == player).map(|w| w.text.len()).sum()
    }

    pub fn side(&self, player: PlayerId) -> Side {
        let place = self.places.iter().find(|p| p.player == player);
        place.map_or(Side::Alone(player), |p| p.side)
    }

    /// The sides these players are on, each once.
    pub(crate) fn sides(&self, players: impl IntoIterator<Item = PlayerId>) -> Vec<Side> {
        let mut sides = vec![];
        for side in players.into_iter().map(|p| self.side(p)) {
            if !sides.contains(&side) {
                sides.push(side);
            }
        }
        sides
    }

    /// What `side` has between them. This is what wins.
    pub fn side_score(&self, side: Side) -> usize {
        self.words_of_side(side).map(|w| w.text.len()).sum()
    }

    pub(crate) fn words_of_side(&self, side: Side) -> impl Iterator<Item = &BoardWord> {
        self.words.iter().filter(move |w| self.side(w.owner) == side)
    }

    /// Work out how `player` would make `word`.
    ///
    /// A word uses whole words from the board plus loose tiles. Taking a single word needs at
    /// least one loose tile; joining two or more needs none. When there are several ways, pick
    /// the one that takes the most letters from opponents, then the one that uses fewest of the
    /// player's own and their crewmates', then the one that hurts the leader most.
    pub fn plan(&self, word: &str, player: PlayerId, dict: &Dictionary, rule: FormRule) -> Result<Plan, Reject> {
        self.planner(player, dict, rule).plan(word, &counts(word))
    }

    /// For planning many words on the same board.
    pub fn planner<'a>(&'a self, player: PlayerId, dict: &'a Dictionary, rule: FormRule) -> Planner<'a> {
        let words = self.words.iter().map(|w| counts(&w.text)).collect();
        Planner { board: self, pot: self.pot_counts(), words, side: self.side(player), dict, rule }
    }
}

/// Plans words on one board for one player. Counts the letters on the board only once.
pub struct Planner<'a> {
    board: &'a Board,
    pot: Counts,
    /// The letters of each of `Board::words`.
    words: Vec<Counts>,
    /// Who it's for.
    side: Side,
    dict: &'a Dictionary,
    rule: FormRule,
}

impl<'a> Planner<'a> {
    /// The best way to make `word`, or why there is none. `target` is the letters of `word`. See
    /// `Board::plan`.
    pub fn plan(&self, word: &str, target: &Counts) -> Result<Plan, Reject> {
        // Most words fail here, before anything slower is tried.
        if !self.in_reach(target) {
            return Err(Reject::MissingLetters);
        }
        let usable = self.usable(target);
        let (banned, allowed): (Vec<_>, Vec<_>) = usable.iter().partition(|(i, _)| self.bans(*i, word));
        if let Some(plan) = self.best(self.ways(&allowed, *target)) {
            return Ok(plan);
        }

        // What if there were no form rule?
        if let Some(plan) = self.best(self.ways(&usable, *target)) {
            if let Some(&i) = plan.steals.iter().find(|&&i| self.bans(i, word)) {
                return Err(Reject::BlockedForm { word: self.board.words[i].text.clone() });
            }
        }
        let same_letters = |words: &[(usize, Counts)]| words.iter().rfind(|(_, c)| c == target).map(|(i, _)| *i);
        match same_letters(&allowed).or(same_letters(&banned)) {
            Some(i) => Err(Reject::OnlyRearranged { word: self.board.words[i].text.clone() }),
            None => Err(Reject::MissingLetters),
        }
    }

    /// Every way to make `word`, in no particular order.
    pub fn plans(&self, word: &str, target: &Counts) -> Vec<Plan> {
        let mut allowed = self.usable(target);
        allowed.retain(|(i, _)| !self.bans(*i, word));
        self.ways(&allowed, *target).collect()
    }

    /// How good a plan is. Highest wins.
    pub fn rank(&self, plan: &Plan) -> Rank {
        let victims = plan.steals.iter().map(|&i| self.owned_by(i)).filter(|&side| side != self.side);
        Rank {
            from_opponents: plan.letters_from_opponents,
            from_own_side: Reverse(plan.letters_from_own_side),
            top_victim: victims.map(|side| self.board.side_score(side)).max().unwrap_or(0),
            words: Reverse(plan.steals.len()),
        }
    }

    /// The highest ranked of these. The first one, if several are level.
    fn best(&self, plans: impl Iterator<Item = Plan>) -> Option<Plan> {
        plans.min_by_key(|plan| Reverse(self.rank(plan)))
    }

    /// Whose word is at this position.
    fn owned_by(&self, i: usize) -> Side {
        self.board.side(self.board.words[i].owner)
    }

    /// The letters are all on the board, though perhaps not in words that can be taken whole.
    fn in_reach(&self, target: &Counts) -> bool {
        let mut reach = self.pot;
        for c in self.words.iter().filter(|c| fits_whole(c, target)) {
            reach.iter_mut().zip(c).for_each(|(r, c)| *r = r.saturating_add(*c));
        }
        fits(target, &reach)
    }

    /// The words that fit inside these letters, with their positions.
    fn usable(&self, target: &Counts) -> Vec<(usize, Counts)> {
        self.words.iter().enumerate().filter(|(_, c)| fits_whole(c, target)).map(|(i, c)| (i, *c)).collect()
    }

    /// The form rule keeps `word` from taking the word at this position.
    fn bans(&self, i: usize, word: &str) -> bool {
        self.dict.is_blocked(word, &self.board.words[i].text, self.rule)
    }

    /// Every way to make `target` out of some of these words and the pot.
    fn ways<'s>(&'s self, usable: &'s [(usize, Counts)], target: Counts) -> impl Iterator<Item = Plan> + 's {
        let start = Partial { steals: vec![], left: target, next: 0 };
        Ways { usable, pot: &self.pot, todo: vec![start] }.map(|way| {
            let (mut theirs, mut ours) = (0, 0);
            for &i in &way.steals {
                *(if self.owned_by(i) == self.side { &mut ours } else { &mut theirs }) += self.board.words[i].text.len();
            }
            Plan { steals: way.steals, from_pot: way.left, letters_from_opponents: theirs, letters_from_own_side: ours }
        })
    }
}

/// Same as `fits`, but always looks at every letter, which the compiler turns into a few vector
/// instructions. Faster when there is no telling which letter will rule a word out.
fn fits_whole(small: &Counts, big: &Counts) -> bool {
    small.iter().zip(big).fold(true, |ok, (s, b)| ok & (s <= b))
}

/// How good a plan is: compared field by field, from the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Rank {
    from_opponents: usize,
    from_own_side: Reverse<usize>,
    /// The score of the leading side it takes from.
    top_victim: usize,
    words: Reverse<usize>,
}

/// Some words taken, and the letters they leave to be found.
struct Partial {
    steals: Vec<usize>,
    left: Counts,
    /// Which of the usable words to try next.
    next: usize,
}

/// Goes through every set of words that can be taken whole, where the pot covers what is left.
struct Ways<'a> {
    usable: &'a [(usize, Counts)],
    pot: &'a Counts,
    todo: Vec<Partial>,
}

impl Iterator for Ways<'_> {
    type Item = Partial;

    fn next(&mut self) -> Option<Partial> {
        while let Some(way) = self.todo.pop() {
            for (n, (i, c)) in self.usable.iter().enumerate().skip(way.next).rev() {
                if fits(c, &way.left) {
                    let steals = way.steals.iter().copied().chain([*i]).collect();
                    let left = std::array::from_fn(|l| way.left[l] - c[l]);
                    self.todo.push(Partial { steals, left, next: n + 1 });
                }
            }
            let only_rearranged = way.steals.len() == 1 && way.left == [0; 26];
            if fits(&way.left, self.pot) && !only_rearranged {
                return Some(way);
            }
        }
        None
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
    pub tiles: Vec<u16>,
    /// The words this one took, with their owners at the time.
    pub took: Vec<PastWord>,
    pub from_pot: usize,
}

impl Claim {
    /// The loose letters it used.
    pub fn loose_letters(&self) -> Counts {
        self.took.iter().fold(counts(&self.word), |left, w| subtract(&left, &counts(&w.word)))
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
    bag: Vec<char>,
    /// The tile that will be fished next.
    next: Option<char>,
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
        let mut bag: Vec<char> = config
            .tile_set
            .letters()
            .iter()
            .enumerate()
            .flat_map(|(i, &n)| std::iter::repeat((b'a' + i as u8) as char).take(n as usize))
            .collect();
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
            self.every_word.entry(w.id).or_insert_with(|| (w.text.clone(), counts(&w.text)));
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
        let tile = Tile { id: self.drawn, letter };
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
                (row, longest.map_or(WordId::MAX, |w| w.id))
            })
            .collect();
        let key = |r: &(Standing, WordId)| (Reverse((r.0.score, r.0.longest.len())), r.1);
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
