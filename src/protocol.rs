//! Messages between browser and server, as JSON over a WebSocket.
//! `web/src/protocol.ts` mirrors this file.

use crate::bot::{Level, Play};
use crate::game::{Claim, Config, Event, Phase, PlayerId, Reject, Standing, Tile, WordId};
use crate::hindsight::Steal;
use crate::lesson::Lesson;
use crate::party::Hex;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

#[derive(Debug, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ClientMsg {
    // First message on a connection:
    Create { name: String },
    Join { code: String, name: String, token: Option<String> },
    /// Start a lesson. Also allowed after one, for another.
    Learn { name: String, lesson: Lesson },
    // While playing:
    Flip,
    Claim { word: String },
    /// Done reading about a blessing.
    Ready,
    /// In a lesson: done reading.
    Next,
    /// In a lesson: help me find a word, or tell me more about the one I'm looking for.
    Hint,
    Leave,
    /// After the game: how could this word have been stolen?
    Steals { word: WordId },
    // Host only:
    Start,
    Config { config: Config },
    AddBot { level: Level },
    Remove { player: PlayerId },
    EndGame,
    ToLobby,
}

#[derive(Debug, Serialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ServerMsg<'a> {
    Welcome { you: PlayerId, code: &'a str, token: &'a str },
    State(Box<State<'a>>),
    Reject { word: &'a str, reason: Reject },
    Steals { word: WordId, steals: &'a [Steal] },
    Error { error: ErrorKind },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    NoSuchRoom,
    RoomFull,
    TooManyRooms,
    BadMessage,
    /// The host removed this player.
    Removed,
    /// The same player connected from somewhere else.
    Replaced,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Lobby,
    Playing,
    Over,
}

#[derive(Debug, Serialize)]
pub struct State<'a> {
    pub host: PlayerId,
    pub stage: Stage,
    pub config: &'a Config,
    pub players: Vec<PlayerView<'a>>,
    pub game: Option<GameView<'a>>,
    pub coach: Option<CoachView>,
    /// What just happened, for animation and sound.
    pub events: Cow<'a, [RoomEvent]>,
}

#[derive(Debug, Serialize)]
pub struct PlayerView<'a> {
    pub id: PlayerId,
    pub name: &'a str,
    /// Which signal flag they fly, 0 to 7.
    pub flag: u8,
    pub bot: Option<Level>,
    pub online: bool,
    pub left: bool,
    pub score: usize,
    pub wins: u32,
}

#[derive(Debug, Serialize)]
pub struct GameView<'a> {
    pub phase: Phase,
    pub current: Option<PlayerId>,
    pub ms_left: u64,
    pub ms_total: u64,
    pub paused: bool,
    pub tiles_left: u16,
    /// Tiles flipped while this player was asleep have a question mark for a letter.
    pub pot: Cow<'a, [Tile]>,
    pub words: Vec<WordView<'a>>,
    /// What happened lately.
    pub log: Vec<Event>,
    /// Every play, once the game is over.
    pub claims: &'a [Claim],
    /// Cursed tiles this player knows about, and whether each is active: their own, or all of
    /// them once the game is over.
    pub marks: Vec<(u16, Hex, bool)>,
    /// Curses and blessings this player holds, and what those show. Nobody else is told.
    pub effects: Vec<EffectView>,
    pub blessings: Vec<BlessingView>,
    /// The game has stopped to announce this.
    pub award: Option<AwardView<'a>>,
    pub standings: Option<Vec<Standing>>,
    pub missed: &'a [Play],
}

#[derive(Debug, Serialize)]
pub struct WordView<'a> {
    pub id: WordId,
    pub owner: PlayerId,
    pub tiles: Cow<'a, [Tile]>,
    /// Lost in Fog: the letters are question marks.
    pub hidden: bool,
}

/// Where a lesson is.
#[derive(Debug, Serialize)]
pub struct CoachView {
    pub lesson: Lesson,
    /// What the clock is waiting for, if it stands still.
    pub step: Option<StepView>,
    pub hint: Option<HintView>,
    /// There's something to find, and the player hasn't found anything for a while.
    pub nudge: bool,
}

#[derive(Debug, Serialize)]
pub struct StepView {
    pub kind: StepKind,
    pub id: &'static str,
    /// The curse or blessing it's about.
    pub hex: Option<Hex>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StepKind {
    /// Read something.
    Card,
    Flip,
    /// See what the bot does.
    Watch,
    /// Call a word.
    Call,
}

/// Help with finding a word. The more they ask, the more there is.
#[derive(Debug, Serialize)]
pub struct HintView {
    pub tiles: Vec<u16>,
    pub words: Vec<WordId>,
    pub length: usize,
    pub first: Option<char>,
    pub word: Option<String>,
}

/// A curse or blessing a player holds, with whatever its description needs.
#[derive(Debug, Serialize)]
pub struct EffectView {
    pub hex: Hex,
    /// Active tiles of this curse. More make it stronger, and none means it does nothing for now.
    /// Always 1 for a blessing.
    pub stacks: usize,
    /// Tiles of this curse that are dormant, because the player built on them.
    pub dormant: usize,
    /// The next tile (Spyglass).
    pub next: Option<char>,
    /// The shortest word that can be called (Ballast), or how many more treasures there are (Treasure
    /// Map).
    pub count: Option<u8>,
    /// How many tiles from now they wake up (Rum), or a blessing wears off.
    pub tiles: Option<u16>,
    pub map: Option<MapView>,
    /// For a Wanted Poster.
    pub posters: Vec<PosterView>,
}

impl EffectView {
    pub fn of(hex: Hex) -> Self {
        Self { hex, stacks: 0, dormant: 0, next: None, count: None, tiles: None, map: None, posters: vec![] }
    }
}

/// Where the Treasure Map says to look.
#[derive(Debug, Serialize)]
pub struct MapView {
    pub first: char,
    pub length: usize,
    /// How common the word is, from 0 (rare) to 100 (everyday).
    pub known: u8,
    /// Loose tiles it needs, and whole words it takes.
    pub tiles: Vec<u16>,
    pub words: Vec<WordId>,
}

#[derive(Debug, Serialize)]
pub struct PosterView {
    pub word: WordId,
    pub letters: Vec<char>,
    /// All of the letters are in the middle right now.
    pub ready: bool,
}

/// Which blessings people have is no secret, only what they show.
#[derive(Debug, Serialize)]
pub struct BlessingView {
    pub player: PlayerId,
    pub hex: Hex,
    /// How many tiles until it wears off.
    pub tiles: u16,
}

#[derive(Debug, Serialize)]
pub struct AwardView<'a> {
    pub player: PlayerId,
    pub hex: Hex,
    /// Until play goes on, if somebody isn't ready by then.
    pub ms_left: u64,
    pub ready: &'a [PlayerId],
}

#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum RoomEvent {
    Game(Event),
    People { kind: PeopleKind, player: PlayerId },
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PeopleKind {
    Joined,
    Returned,
    Left,
    Start,
}
