//! Party mode: curses for whoever holds them, and blessings for whoever is behind.
//!
//! Some tiles secretly carry a curse. Whoever holds a word with that tile is cursed, and only they
//! know. The more active tiles of one curse a player holds, the stronger it gets. The curse moves
//! with the tile when the word is stolen. Building on your own word makes the cursed tiles in it
//! dormant, until they change hands.
//!
//! Blessings belong to players, not tiles. Every quarter of the game but the first starts with
//! one for whoever is last, and everybody is told. It lends a skill that good players have, until
//! the quarter is over.

use crate::dict::{Counts, FormRule};
use crate::game::{Board, BoardWord, Config, Event, Game, Phase, PlayerId, Tile, WordId};
use rand::{rngs::StdRng, seq::SliceRandom, Rng};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{HashMap, HashSet};

// ---------------------------------------------------------------------------- the numbers
//
// How strong each curse is, by its number of stacks: the active tiles of that curse a player holds.
// Tables start at one stack, and their last entry also covers everything above it.

/// Ballast: the shortest word that can be called.
const BALLAST_MIN: [u8; 3] = [4, 5, 6];
/// Fog: how many quarters of the other players' words are hidden.
const FOG_QUARTERS: [usize; 4] = [1, 2, 3, 4];
/// Rum: how many tiles each stack adds to the ones that must be flipped before a player wakes up
/// after taking a word.
const RUM_TILES: u16 = 1;

/// The game is split into this many parts. Each but the first brings one blessing, until it's over.
const PARTS: u16 = 4;
/// It goes to whoever is last, once they are at least this many letters behind the leader.
const AWARD_GAP: usize = 5;
/// The game stops for this long to announce a blessing, unless everybody is ready sooner.
pub const AWARD_MS: u64 = 10_000;
/// How many treasures a map leads to.
const TREASURES: u8 = 3;

fn level<T: Copy>(table: &[T], stacks: usize) -> Option<T> {
    table.get(stacks.min(table.len()).checked_sub(1)?).copied()
}

pub fn ballast_min(stacks: usize) -> Option<u8> {
    level(&BALLAST_MIN, stacks)
}

/// How many of the `words` that all other players hold together are hidden. Rounded up.
pub fn fog_hides(stacks: usize, words: usize) -> usize {
    (words * level(&FOG_QUARTERS, stacks).unwrap_or(0)).div_ceil(4)
}

pub fn rum_tiles(stacks: usize) -> u16 {
    RUM_TILES * stacks as u16
}

// ---------------------------------------------------------------------------- the hexes

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hex {
    // Curses
    /// Words must have a minimum length.
    Ballast,
    /// The oldest words of the other players are hidden.
    Fog,
    /// No calls after taking a word until some more tiles are flipped, and those stay face down.
    Rum,
    // Blessings
    /// Shows the next tile in the bag.
    Spyglass,
    /// Shows which letters would steal the opponents' best words.
    WantedPoster,
    /// Shows where the pieces of a good word are, a few times.
    TreasureMap,
}

impl Hex {
    /// Everything that can be on a tile.
    pub const CURSES: [Hex; 3] = [Hex::Ballast, Hex::Fog, Hex::Rum];
    pub const BLESSINGS: [Hex; 3] = [Hex::Spyglass, Hex::WantedPoster, Hex::TreasureMap];
}

/// Read a list of hexes, skipping any this version doesn't have, so that settings saved by another
/// version still load.
pub fn known_hexes<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<Hex>, D::Error> {
    let names = Vec::<serde_json::Value>::deserialize(from)?;
    Ok(names.into_iter().filter_map(|n| serde_json::from_value(n).ok()).collect())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Amount {
    Few,
    Some,
    Many,
}

impl Amount {
    /// How many of the tiles are cursed.
    fn share(self) -> f64 {
        match self {
            Amount::Few => 0.04,
            Amount::Some => 0.07,
            Amount::Many => 0.11,
        }
    }
}

/// The board as one player sees it, and what they may do with it.
#[derive(Clone, Debug)]
pub struct Sight {
    pub board: Board,
    pub forms: FormRule,
    pub min_len: u8,
}

impl Sight {
    pub fn plain(board: &Board, config: &Config) -> Self {
        Self { board: board.clone(), forms: config.form_rule, min_len: config.min_len }
    }
}

/// A blessing somebody has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Blessing {
    pub hex: Hex,
    /// Wears off when this many tiles have been drawn.
    pub until: u16,
    /// Or once it has led to this many more words, for a Treasure Map.
    pub treasures: Option<u8>,
}

pub struct Party {
    /// The curse on each cursed tile, by tile id.
    pub tiles: HashMap<u16, Hex>,
    /// Cursed tiles whose holder has built on them. Kept up to date whenever tiles move.
    dormant: HashSet<u16>,
    pub blessings: HashMap<PlayerId, Vec<Blessing>>,
    /// Blessings still to come, and when, in tiles drawn. In a close game one waits until somebody is
    /// far enough behind, or goes to nobody if its part of the game ends first.
    awards: Vec<(Hex, std::ops::Range<u16>)>,
    /// How many tiles had been drawn when each player last took a word, for Rum.
    took_at: HashMap<PlayerId, u16>,
    /// In a lesson, all blessings go to this player.
    student: Option<PlayerId>,
}

impl Party {
    pub fn new(config: &Config, rng: &mut StdRng) -> Option<Self> {
        if !config.party || config.hexes.is_empty() && config.blessings.is_empty() {
            return None;
        }
        // Tile ids are the order they are drawn in. Spread the cursed ones over the whole game, and
        // deal the curses like a deck so that each turns up about equally often.
        let total = config.tiles as usize;
        let mut tiles = HashMap::new();
        if !config.hexes.is_empty() {
            let n = ((total as f64 * config.party_amount.share()).round() as usize).max(1);
            let mut deck: Vec<Hex> = vec![];
            for i in 0..n {
                if deck.is_empty() {
                    deck = config.hexes.clone();
                    deck.shuffle(rng);
                }
                tiles.insert(rng.gen_range(i * total / n..(i + 1) * total / n) as u16, deck.pop().unwrap());
            }
        }
        // Dealt like a deck as well.
        let mut deck = config.blessings.clone();
        deck.shuffle(rng);
        let start = |i: u16| i * config.tiles / PARTS;
        let awards = deck.into_iter().cycle().zip((1..PARTS).map(|i| start(i)..start(i + 1))).collect();
        Some(Self { tiles, dormant: HashSet::new(), blessings: HashMap::new(), awards, took_at: HashMap::new(), student: None })
    }

    /// Nothing is left to chance in a lesson: no curses until the player gets one (see `Game::curse`),
    /// and each blessing in turn, whoever is last.
    pub(crate) fn for_lesson(&mut self, student: PlayerId, tiles: u16) {
        self.tiles.clear();
        let start = |i: u16| i * tiles / PARTS;
        self.awards = Hex::BLESSINGS.into_iter().zip((1..PARTS).map(|i| start(i)..start(i + 1))).collect();
        self.student = Some(student);
    }

    /// The curse on a tile, if any, and whether it is active.
    pub fn curse(&self, tile: u16) -> Option<(Hex, bool)> {
        self.tiles.get(&tile).map(|hex| (*hex, !self.dormant.contains(&tile)))
    }

    /// Tiles have moved. The ones that come from words their new owner already `held` go dormant,
    /// and the rest wake up.
    pub(crate) fn settle(&mut self, tiles: &[Tile], held: &[u16]) {
        for t in tiles {
            if held.contains(&t.id) && self.tiles.contains_key(&t.id) {
                self.dormant.insert(t.id);
            } else {
                self.dormant.remove(&t.id);
            }
        }
    }
}

impl Game {
    fn words_of(&self, player: PlayerId) -> impl Iterator<Item = &BoardWord> {
        self.board.words.iter().filter(move |w| w.owner == player)
    }

    // ------------------------------------------------------------------ curses

    /// Every cursed tile in `player`'s words, and whether it is active.
    pub fn curses(&self, player: PlayerId) -> impl Iterator<Item = (Tile, Hex, bool)> + '_ {
        self.words_of(player).flat_map(|w| &w.tiles).filter_map(|t| {
            let (hex, active) = self.party.as_ref()?.curse(t.id)?;
            Some((*t, hex, active))
        })
    }

    /// How many active tiles of a curse `player` holds.
    pub fn stacks(&self, player: PlayerId, hex: Hex) -> usize {
        self.curses(player).filter(|(_, h, active)| *h == hex && *active).count()
    }

    /// How many tiles of a curse `player` holds that do nothing for now.
    pub fn dormant(&self, player: PlayerId, hex: Hex) -> usize {
        self.curses(player).filter(|(_, h, active)| *h == hex && !active).count()
    }

    /// The shortest word Ballast lets `player` call, if they have any.
    pub fn ballast(&self, player: PlayerId) -> Option<u8> {
        ballast_min(self.stacks(player, Hex::Ballast)).map(|min| min.max(self.config.min_len))
    }

    /// Words hidden from `player` by Fog: the oldest of everyone else's, whoever holds them.
    pub fn fogged(&self, player: PlayerId) -> Vec<WordId> {
        let mut others: Vec<WordId> = self.board.words.iter().filter(|w| w.owner != player).map(|w| w.id).collect();
        others.sort_unstable();
        others.truncate(fog_hides(self.stacks(player, Hex::Fog), others.len()));
        others
    }

    /// How many more tiles must be flipped before `player` wakes from their Rum. Losing the Rum
    /// wakes them at once, and so does the end of the bag, or they'd never get up.
    pub fn asleep_for(&self, player: PlayerId) -> u16 {
        let took_at = self.party.as_ref().and_then(|p| p.took_at.get(&player));
        match took_at {
            Some(at) if self.phase == Phase::Flipping => {
                (at + rum_tiles(self.stacks(player, Hex::Rum))).saturating_sub(self.drawn)
            }
            _ => 0,
        }
    }

    /// Loose tiles that were flipped while `player` was asleep. They can't see those until they wake.
    pub fn face_down(&self, player: PlayerId) -> Vec<u16> {
        if self.asleep_for(player) == 0 {
            return vec![];
        }
        let from = self.party.as_ref().map_or(0, |p| p.took_at[&player]);
        self.board.pot.iter().map(|t| t.id).filter(|id| *id >= from).collect()
    }

    /// The board and rules as `player` knows them, for bots and for blessings that give advice.
    pub fn sight(&self, player: PlayerId) -> Sight {
        let (fog, down) = (self.fogged(player), self.face_down(player));
        let words = self.board.words.iter().filter(|w| !fog.contains(&w.id)).cloned().collect();
        let pot = self.board.pot.iter().filter(|t| !down.contains(&t.id)).copied().collect();
        Sight {
            board: Board { pot, words },
            forms: self.config.form_rule,
            min_len: self.ballast(player).unwrap_or(self.config.min_len),
        }
    }

    // ------------------------------------------------------------------ blessings

    pub fn blessings(&self, player: PlayerId) -> &[Blessing] {
        self.party.as_ref().and_then(|p| p.blessings.get(&player)).map_or(&[], |b| b)
    }

    pub fn blessed(&self, player: PlayerId, hex: Hex) -> bool {
        self.blessings(player).iter().any(|b| b.hex == hex)
    }

    /// Give `player` a blessing until this many tiles have been drawn.
    pub fn bless(&mut self, player: PlayerId, hex: Hex, until: u16) {
        let treasures = (hex == Hex::TreasureMap).then_some(TREASURES);
        if let Some(party) = &mut self.party {
            party.blessings.entry(player).or_default().push(Blessing { hex, until, treasures });
        }
    }

    /// Curse a tile in this word.
    pub fn curse(&mut self, word: WordId, hex: Hex) {
        let Some(party) = &mut self.party else { return };
        let word = self.board.words.iter().find(|w| w.id == word);
        if let Some(t) = word.and_then(|w| w.tiles.iter().find(|t| !party.tiles.contains_key(&t.id))) {
            party.tiles.insert(t.id, hex);
        }
    }

    /// `player` took the word their Treasure Map led to. After a few of those it's used up.
    pub fn found_treasure(&mut self, player: PlayerId) {
        if let Some(held) = self.party.as_mut().and_then(|p| p.blessings.get_mut(&player)) {
            held.iter_mut().filter_map(|b| b.treasures.as_mut()).for_each(|n| *n -= 1);
            held.retain(|b| b.treasures != Some(0));
        }
    }

    /// Letters that may still turn up for `player`: tiles that are yet to be flipped, and those that
    /// are face down until they wake.
    pub fn to_come(&self, player: PlayerId) -> Counts {
        let mut to_come = self.undrawn();
        let down = self.face_down(player);
        for t in self.board.pot.iter().filter(|t| down.contains(&t.id)) {
            to_come[(t.letter as u8 - b'a') as usize] += 1;
        }
        to_come
    }

    /// A tile was drawn: a blessing may wear off, and it may be time for a new one.
    pub(crate) fn tile_drawn(&mut self) -> Option<Event> {
        let drawn = self.drawn;
        // The last one stays through last call.
        let party = self.party.as_mut().filter(|_| self.phase == Phase::Flipping)?;
        party.blessings.values_mut().for_each(|b| b.retain(|b| drawn < b.until));
        let student = party.student;
        let due = party.awards.iter().position(|(_, when)| when.contains(&drawn))?;
        let scores: Vec<(PlayerId, usize)> = self.present().map(|p| (p, self.board.score(p))).collect();
        let least = scores.iter().map(|s| s.1).min()?;
        let most = scores.iter().map(|s| s.1).max()?;
        let last: Vec<PlayerId> = scores.iter().filter(|s| s.1 == least).map(|s| s.0).collect();
        let player = match student {
            Some(student) => student,
            None if most < least + AWARD_GAP => return None,
            None => *last.choose(&mut self.rng)?,
        };
        let (hex, when) = self.party.as_mut()?.awards.remove(due);
        self.bless(player, hex, when.end);
        Some(Event::Blessed { player, hex })
    }

    /// `player` took a word. That's when Rum kicks in.
    pub(crate) fn took_word(&mut self, player: PlayerId) {
        if let Some(party) = &mut self.party {
            party.took_at.insert(player, self.drawn);
        }
    }
}

/// A word's frequency on a scale from 0 (rare) to 100 (everyday). Advice only points at words from
/// 30 up, and those past 52 are as familiar as words get.
pub fn how_known(frequency: u8) -> u8 {
    ((frequency.clamp(30, 52) - 30) as u16 * 100 / 22) as u8
}

pub fn subtract(a: &Counts, b: &Counts) -> Counts {
    std::array::from_fn(|i| a[i] - b[i])
}
