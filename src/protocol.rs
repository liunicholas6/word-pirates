//! Messages between browser and server, as JSON over a WebSocket.
//! `web/src/protocol.ts` mirrors this file.

use crate::added_words::AddedWords;
use crate::board::{Board, PlayerId, TileId, Word, WordId};
use crate::bot::{Level, Play};
use crate::config::Config;
use crate::crew::Crew;
use crate::curses::{Curse, Sleep};
use crate::game::{Phase, Reject, Standing};
use crate::hindsight::Steal;
use crate::lesson::Lesson;
use crate::letters::Letter;
use crate::tools::Tool;
use serde::{Deserialize, Serialize, Serializer};

#[derive(Debug, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ClientMsg {
    // First message on a connection:
    Create { name: String },
    Join { code: String, name: String, token: Option<String> },
    /// Start a lesson. Also allowed after one, for another.
    Learn { name: String, lesson: Lesson },
    // While playing:
    Fish,
    Claim { word: String },
    /// Forget the word that is waiting.
    Unqueue,
    /// Make the word in this one of the ways that were offered.
    Choose { way: usize },
    /// Done reading about a tool.
    Ready,
    /// In a lesson: done reading.
    Next,
    Leave,
    /// After the game: how could this word have been stolen?
    Steals { word: WordId },
    /// Between games: make a player a lackey in somebody's crew, or the captain of their own. For oneself,
    /// or anyone if it's the host who asks. Somebody who joins during a game picks their crew once.
    Enlist { player: PlayerId, crew: Crew },
    /// Between games: a captain names their crew.
    NameCrew { name: String },
    // Host only:
    Start,
    Config { config: Config },
    /// Add the words in this text to the next game's dictionary, instead of the ones added before.
    AddedWords { text: String },
    AddBot { level: Level },
    Remove { player: PlayerId },
    EndGame,
}

#[derive(Debug, Serialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ServerMsg<'a> {
    Welcome { you: PlayerId, code: &'a str, token: &'a str },
    State(Box<State<'a>>),
    /// `queued`: the word had been waiting.
    Reject { word: &'a str, reason: Reject, queued: bool },
    Steals { word: WordId, steals: &'a [Steal] },
    Error { error: ErrorKind },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    NoSuchRoom,
    RoomFull,
    TooManyRooms,
    /// As many rooms are open from this address as there may be.
    TooManyRoomsFromAddress,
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
    /// The words added for the next game. Left out while one is being played, because the list can be long.
    pub added_words: Option<&'a AddedWords>,
    pub players: Vec<PlayerView>,
    pub game: Option<GameView<'a>>,
    pub coach: Option<CoachView>,
    /// What just happened, for animation and sound.
    pub events: Vec<RoomEventView>,
}

/// Who somebody is, and how they're doing.
#[derive(Clone, Debug, Serialize)]
pub struct SailorView {
    pub id: PlayerId,
    pub name: String,
    /// Which signal flag they fly, 0 to 7.
    pub flag: u8,
    pub crew: Crew,
    /// What they named the crew they're the captain of.
    pub crew_name: Option<String>,
    pub score: usize,
}

/// Somebody in the room.
#[derive(Debug, Serialize)]
pub struct PlayerView {
    #[serde(flatten)]
    pub sailor: SailorView,
    pub bot: Option<Level>,
    pub online: bool,
    pub left: bool,
    /// They joined during the game and still have to pick a crew.
    pub boarding: bool,
    pub wins: u32,
}

#[derive(Debug, Serialize)]
pub struct GameView<'a> {
    pub phase: Phase,
    pub current: Option<PlayerId>,
    /// How long the turn lasts, counted from when play goes on if it's standing still.
    pub ms_left: u64,
    pub ms_total: u64,
    pub tiles_left: u16,
    pub pot: Vec<TileView>,
    pub words: Vec<WordView>,
    /// What happened lately.
    pub log: Vec<EventView>,
    /// Cursed tiles this player knows about: their own and their crewmates', or all of them once the
    /// game is over.
    pub marks: Vec<(TileId, Curse)>,
    /// The curses this player has. Nobody else is told.
    pub curses: Vec<CurseView>,
    /// The tools this player and their crew have, and what those show. No other crew is told what they
    /// show.
    pub tools: Vec<ToolView>,
    /// The word this player will take as soon as they can. Nobody else is told.
    pub queued: Option<QueuedView>,
    /// Who can use which tools: a crew's are listed for each of its members.
    pub holders: Vec<HolderView>,
    /// What the game is standing still for.
    pub pause: Option<PauseView<'a>>,
    /// Once the game is over.
    pub aftermath: Option<AftermathView<'a>>,
}

/// How a game went.
#[derive(Debug, Serialize)]
pub struct AftermathView<'a> {
    /// Everyone who played, as they were when it ended. The room moves on, but the results don't.
    pub cast: &'a [SailorView],
    pub standings: Vec<Standing>,
    /// Every play.
    pub claims: Vec<ClaimView>,
    /// Words that nobody spotted.
    pub missed: &'a [Play],
    /// Words that a crew's tools pointed to, and that the crew never made.
    pub hints: Vec<HintView>,
}

#[derive(Debug, Serialize)]
pub struct HintView {
    pub crew: Crew,
    pub tool: Tool,
    pub word: String,
    /// The words it would have taken.
    pub took: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct WordView {
    pub id: WordId,
    pub owner: PlayerId,
    pub tiles: Vec<TileView>,
    /// Lost in Fog, along with the letters on its tiles.
    pub hidden: bool,
}

/// A tile as far as a player can see it.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct TileView {
    pub id: TileId,
    /// Nothing if it's lost in Fog. That's sent as a question mark.
    #[serde(serialize_with = "letter_or_question_mark")]
    pub letter: Option<Letter>,
}

impl TileView {
    pub fn new(id: TileId, board: &Board) -> Self {
        Self { id, letter: Some(board.tiles[id].letter) }
    }

    /// A tile that is lost in Fog.
    pub fn hidden(id: TileId) -> Self {
        Self { id, letter: None }
    }
}

fn letter_or_question_mark<S: Serializer>(letter: &Option<Letter>, to: S) -> Result<S::Ok, S::Error> {
    to.serialize_char(letter.map_or('?', char::from))
}

/// Where a lesson is.
#[derive(Debug, Serialize)]
pub struct CoachView {
    pub lesson: Lesson,
    /// What the clock is waiting for, if it stands still.
    pub step: Option<StepView>,
}

#[derive(Debug, Serialize)]
pub struct StepView {
    pub kind: StepKind,
    pub id: &'static str,
    /// The curse it's about, if any.
    pub curse: Option<Curse>,
    /// Or the tool.
    pub tool: Option<Tool>,
    /// A word that would do, for whoever can't find one.
    pub word: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StepKind {
    /// Read something.
    Card,
    Fish,
    /// See what the bot does.
    Watch,
    /// Call a word.
    Call,
}

/// A curse a player has, with whatever its description needs.
#[derive(Debug, Serialize)]
pub struct CurseView {
    /// Tiles of this curse. More make it stronger.
    pub stacks: usize,
    #[serde(flatten)]
    pub effect: Effect,
}

/// What a curse does to a player.
#[derive(Debug, Serialize)]
#[serde(tag = "curse", rename_all = "snake_case")]
pub enum Effect {
    Ballast {
        /// The shortest word that can be called.
        min_len: u8,
    },
    /// The words it hides say it all.
    Fog,
    Rum {
        /// What it takes to wake them up after they take a word.
        full_sleep: Sleep,
        /// What it still takes, if they're asleep now.
        asleep: Option<Sleep>,
    },
}

/// A tool a player's crew has, and what it shows them.
#[derive(Debug, Serialize)]
pub struct ToolView {
    /// How many tiles until it's gone.
    pub tiles: u16,
    #[serde(flatten)]
    pub shows: Shows,
}

#[derive(Debug, Serialize)]
#[serde(tag = "tool", rename_all = "snake_case")]
pub enum Shows {
    Spyglass {
        /// The next tile.
        next: Option<Letter>,
    },
    BountyLicense {
        bounties: Vec<BountyView>,
    },
    TreasureMap {
        /// How many more treasures it's good for.
        left: u8,
        map: Option<MapView>,
    },
}

/// A word that has been called, but can't be taken yet.
#[derive(Debug, Serialize)]
pub struct QueuedView {
    pub word: String,
    /// The letters it's waiting for.
    pub letters: Vec<Letter>,
    /// The tool that lets it wait for those. Without one, it only waits for this player to wake up.
    pub tool: Option<Tool>,
}

/// Where the Treasure Map says to look.
#[derive(Debug, Serialize)]
pub struct MapView {
    pub length: usize,
    /// How common the word is, from 0 (rare) to 100 (everyday).
    pub known: u8,
    /// Loose tiles it needs, and whole words it takes.
    pub tiles: Vec<TileId>,
    pub words: Vec<WordId>,
    /// The tiles for its first letters, as many as have been given away, and for its last. They are
    /// loose or in one of those words.
    pub opening: Vec<TileView>,
    pub end: TileView,
}

/// A word worth taking, and the letters that would do it.
#[derive(Debug, Serialize)]
pub struct BountyView {
    pub word: WordId,
    pub letters: Vec<Letter>,
    /// How the word that they would make begins, as far as that has been given away.
    pub opening: String,
    /// All of the letters are in the middle right now.
    pub ready: bool,
}

/// Which tools people have is no secret, only what they show.
#[derive(Debug, Serialize)]
pub struct HolderView {
    pub player: PlayerId,
    pub tool: Tool,
    /// How many tiles until it's gone.
    pub tiles: u16,
}

#[derive(Debug, Serialize)]
pub struct PauseView<'a> {
    /// Until play goes on by itself.
    pub ms_left: u64,
    #[serde(flatten)]
    pub why: PauseWhy<'a>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PauseWhy<'a> {
    Award { crew: Crew, tool: Tool, ready: &'a [PlayerId] },
    /// `player` is choosing how to make a word. Only they are told which word, and how.
    Choice { player: PlayerId, offer: Option<OfferView<'a>> },
}

#[derive(Debug, Serialize)]
pub struct OfferView<'a> {
    pub word: &'a str,
    /// Every word that can be stolen for it.
    pub words: Vec<OfferedWord>,
    /// Which of those each way takes. Best first: that one is taken if time runs out.
    pub ways: Vec<Vec<WordId>>,
}

/// A word that can be stolen. Its letters are sent even if it's lost in Fog, or it would be too hard
/// to tell what a steal is made of.
#[derive(Debug, Serialize)]
pub struct OfferedWord {
    pub id: WordId,
    /// In alphabetical order, which doesn't spell the word out.
    pub letters: String,
}

/// A word that was made, and what of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ClaimView {
    pub player: PlayerId,
    pub word_id: WordId,
    pub word: String,
    /// The ids of its tiles, letter by letter. The ones that aren't in `took` were loose.
    pub tiles: Vec<TileId>,
    /// The words this one took.
    pub took: Vec<TakenWord>,
    /// How many of its letters were loose.
    pub from_pot: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TakenWord {
    pub word: String,
    pub owner: PlayerId,
    /// The ids of its tiles, letter by letter.
    pub tiles: Vec<TileId>,
}

impl ClaimView {
    pub fn new(id: WordId, board: &Board) -> Self {
        let word = &board.words[id];
        let taken = |w: &Word| TakenWord { word: w.text.clone(), owner: w.owner, tiles: w.tiles.clone() };
        Self {
            player: word.owner,
            word_id: id,
            word: word.text.clone(),
            tiles: word.tiles.clone(),
            took: word.took.iter().map(|&id| taken(&board.words[id])).collect(),
            from_pot: board.loose_letters(id).total(),
        }
    }
}

/// Something that happened in the game, as far as a player may know.
#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EventView {
    Fish { player: PlayerId, tile: TileView, timed_out: bool },
    Claim(ClaimView),
    Equipped { crew: Crew, tool: Tool },
    LastCall,
    Over,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum RoomEventView {
    Game(EventView),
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
