//! One task per room. It owns the game, so calls are judged strictly in the order they arrive.

use axum::extract::ws::Utf8Bytes;
use crate::added_words::AddedWords;
use crate::advice::{self, Bounty, Hint, Map};
use crate::board::{Place, PlayerId, TileId, Word, WordId};
use crate::bot::{self, Bait, Idea, Level, Play};
use crate::choice::{Choice, CHOICE_PAUSE};
use crate::clock::{ms, PauseReason};
use crate::config::Config;
use crate::crew::{Crew, Role};
use crate::curses::Curse;
use crate::dict::{Dictionary, WordList};
use crate::game::{Event, Game, Phase, Reject};
use crate::hindsight::{self, Steal};
use crate::lesson::{Coach, Lesson, Note, Step};
use crate::letters::{Counts, Letter};
use crate::party::{how_known, Sight};
use crate::protocol::*;
use crate::queue::{Dropped, WaitsFor};
use crate::tools::{HeldTool, Tool};
use rand::{rngs::StdRng, seq::SliceRandom, Rng, SeedableRng};
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

pub const MAX_PLAYERS: usize = 8;
const MAX_ROOMS: usize = 200;
/// How many of those can be open from one address. A household or a school often shares one, so this leaves
/// space for everyone there.
const MAX_ROOMS_PER_ADDRESS: usize = 20;
/// A disconnected player's turn is fished for them after this long.
const ABSENT_FISH_MS: u64 = 2000;
/// The host has this long to come back before someone else takes over.
const HOST_GRACE_MS: u64 = 20_000;
/// A room with nobody connected closes after this long.
const EMPTY_ROOM_MS: u64 = 15 * 60_000;
/// How much of the log is sent during play.
const LOG_ENTRIES: usize = 40;
const NEVER: u64 = u64::MAX;

pub type Outbox = mpsc::Sender<Utf8Bytes>;

pub enum Cmd {
    Join {
        name: String,
        token: Option<String>,
        /// Start this lesson right away.
        lesson: Option<Lesson>,
        out: Outbox,
        reply: oneshot::Sender<Result<Seat, ErrorKind>>,
    },
    Msg { seat: Seat, msg: ClientMsg },
    Gone { seat: Seat },
    BotIdea { player: PlayerId, version: u64, idea: Option<Idea> },
    Finds { crew: Crew, version: u64, finds: Finds },
}

/// What a crew's tools have found for them.
#[derive(Clone, Default)]
pub struct Finds {
    map: Map,
    bounties: Vec<Bounty>,
}

impl Finds {
    /// The bounty that `word` would collect. Any word made of the same letters will do.
    fn bounty_for(&self, word: &str) -> Option<&Bounty> {
        let letters = Counts::of(&word.trim().to_ascii_lowercase());
        self.bounties.iter().find(|b| Counts::of(&b.answer) == letters)
    }

    /// Every word that these point to, as `crew` could make it on this board.
    fn hints(&self, crew: Crew, sight: &Sight, dict: &Dictionary) -> Vec<Hint> {
        let treasure = self.map.treasure.iter().filter_map(|word| {
            let plan = sight.planner(crew, dict).plan(word, &Counts::of(word)).ok()?;
            Some(Hint { tool: Tool::TreasureMap, word: word.clone(), takes: plan.steals })
        });
        let bounties = self.bounties.iter().map(|b| Hint { tool: Tool::BountyLicense, word: b.answer.clone(), takes: vec![b.word] });
        treasure.chain(bounties).collect()
    }
}

/// What a crew's tools are given to work out new finds.
struct Survey {
    crew: Crew,
    sight: Sight,
    to_come: Counts,
    /// What was found before stays up until the new finds are in.
    was: Finds,
    has_map: bool,
    has_license: bool,
}

impl Survey {
    fn look(self, dict: &Dictionary) -> Finds {
        let Self { crew, sight, to_come, was, has_map, has_license } = self;
        let map = has_map.then(|| {
            let treasure = advice::treasure(dict, &sight, &to_come, crew, was.map.treasure.as_deref());
            was.map.moved_to(treasure)
        });
        let bounties = has_license.then(|| advice::bounties(dict, &sight, &to_come, &was.bounties));
        Finds { map: map.unwrap_or_default(), bounties: bounties.unwrap_or_default() }
    }
}

/// A player on one particular connection. Old connections are ignored after a rejoin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seat {
    pub player: PlayerId,
    conn: u64,
}

#[derive(Clone)]
pub struct RoomHandle {
    pub code: String,
    pub tx: mpsc::Sender<Cmd>,
}

// ---------------------------------------------------------------------------- directory

/// An internet address that somebody plays from. People in one house usually share it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Address(pub IpAddr);

struct OpenRoom {
    handle: RoomHandle,
    /// Not known on a home network.
    opened_by: Option<Address>,
}

pub struct Harbor {
    words: Arc<WordList>,
    bait: Arc<Bait>,
    rooms: Mutex<HashMap<String, OpenRoom>>,
    /// Picks the room codes, and everything that's left to chance in each room.
    rng: Mutex<StdRng>,
}

impl Harbor {
    pub fn new(words: Arc<WordList>) -> Arc<Self> {
        Self::with_rng(words, StdRng::from_entropy())
    }

    /// For tests: the same seed always leads to the same games, as long as people do the same things.
    #[doc(hidden)]
    pub fn seeded(words: Arc<WordList>, seed: u64) -> Arc<Self> {
        Self::with_rng(words, StdRng::seed_from_u64(seed))
    }

    fn with_rng(words: Arc<WordList>, rng: StdRng) -> Arc<Self> {
        let bait = Arc::new(Bait::new(words.entries().iter()));
        Arc::new(Self { words, bait, rooms: Mutex::default(), rng: Mutex::new(rng) })
    }

    pub fn find(&self, code: &str) -> Option<RoomHandle> {
        self.rooms.lock().unwrap().get(&code.trim().to_ascii_uppercase()).map(|r| r.handle.clone())
    }

    pub fn open(self: &Arc<Self>, address: Option<Address>) -> Result<RoomHandle, ErrorKind> {
        // Consonants only, so codes never spell anything.
        const LETTERS: &[u8] = b"BCDFGHJKLMNPQRSTVWXZ";
        let mut rooms = self.rooms.lock().unwrap();
        if rooms.len() >= MAX_ROOMS {
            return Err(ErrorKind::TooManyRooms);
        }
        let from_here = rooms.values().filter(|r| address.is_some() && r.opened_by == address).count();
        if from_here >= MAX_ROOMS_PER_ADDRESS {
            return Err(ErrorKind::TooManyRoomsFromAddress);
        }
        let mut rng = self.rng.lock().unwrap();
        let code = loop {
            let code: String = (0..4).map(|_| *LETTERS.choose(&mut *rng).unwrap() as char).collect();
            if !rooms.contains_key(&code) {
                break code;
            }
        };
        let (tx, rx) = mpsc::channel(256);
        let handle = RoomHandle { code: code.clone(), tx: tx.clone() };
        rooms.insert(code.clone(), OpenRoom { handle: handle.clone(), opened_by: address });
        let harbor = self.clone();
        let room = Room::new(code.clone(), self.words.clone(), self.bait.clone(), tx, split(&mut rng));
        tokio::spawn(async move {
            // Run inside its own task so that even a panic removes the room from the list.
            let _ = tokio::spawn(room.run(rx)).await;
            harbor.rooms.lock().unwrap().remove(&code);
        });
        Ok(handle)
    }
}

/// A new source of chance for something that runs on its own, so that its timing changes nothing for the rest.
fn split(rng: &mut StdRng) -> StdRng {
    StdRng::from_seed(rng.gen())
}

// ---------------------------------------------------------------------------- the room

struct Player {
    id: PlayerId,
    name: String,
    token: String,
    flag: u8,
    conn: Option<(u64, Outbox)>,
    bot: Option<Bot>,
    /// Settled while they have a place in a game that's being played, which keeps a copy of their crew in
    /// `Place`. After that it's for the next game, and `Place` still has the crew they played in.
    role: Role,
    left: bool,
    wins: u32,
}

struct Bot {
    level: Level,
    idea: Option<Plan>,
    fish_at: u64,
}

/// A word a bot has in mind. It hasn't noticed it yet until `spotted_at`.
struct Plan {
    word: String,
    spotted_at: u64,
    call_at: u64,
}

impl Player {
    fn online(&self) -> bool {
        self.bot.is_some() || self.conn.is_some()
    }

    fn crew(&self) -> Crew {
        match self.role {
            Role::Captain { .. } => Crew::under(self.id),
            Role::Lackey { of } => of,
        }
    }

    fn crew_name(&self) -> Option<&str> {
        match &self.role {
            Role::Captain { crew_name } => crew_name.as_deref(),
            Role::Lackey { .. } => None,
        }
    }
}

/// Something that happened in the room since everyone was last told.
enum RoomEvent {
    Game(Event),
    People { kind: PeopleKind, player: PlayerId },
}

/// What there is to tell about a game once it's over.
struct Aftermath {
    /// Everyone who played, as they were when it ended. After that, people go and crews change.
    cast: Vec<SailorView>,
    /// Words that nobody spotted.
    missed: Vec<Play>,
    /// Answers to "how could this have been stolen?", worked out once each.
    steals: HashMap<WordId, Vec<Steal>>,
}

struct Room {
    code: String,
    /// The words that every game has.
    words: Arc<WordList>,
    /// For `game`, with the words that were added for it. `added_words` is for the next one.
    dict: Arc<Dictionary>,
    bait: Arc<Bait>,
    tx: mpsc::Sender<Cmd>,
    started: Instant,
    rng: StdRng,
    config: Config,
    added_words: AddedWords,
    players: Vec<Player>,
    host: PlayerId,
    host_away_since: Option<u64>,
    empty_since: Option<u64>,
    game: Option<Game>,
    /// Only while `game` is over.
    aftermath: Option<Aftermath>,
    finds: HashMap<Crew, Finds>,
    /// Every word that each crew's tools have pointed to in this game, in that order.
    hints: HashMap<Crew, Vec<Hint>>,
    /// This room is a lesson.
    coach: Option<Coach>,
    next_id: u64,
    /// Goes up whenever tiles move, so stale bot ideas can be told apart.
    version: u64,
    events: Vec<RoomEvent>,
    dirty: bool,
}

impl Room {
    fn new(code: String, words: Arc<WordList>, bait: Arc<Bait>, tx: mpsc::Sender<Cmd>, rng: StdRng) -> Self {
        Self {
            code,
            dict: Arc::new(Dictionary::new(words.clone(), &AddedWords::default())),
            words,
            bait,
            tx,
            started: Instant::now(),
            rng,
            config: Config::default(),
            added_words: AddedWords::default(),
            players: vec![],
            host: PlayerId(0), // Nobody yet.
            host_away_since: None,
            empty_since: Some(0),
            game: None,
            aftermath: None,
            finds: HashMap::new(),
            hints: HashMap::new(),
            coach: None,
            next_id: 1,
            version: 0,
            events: vec![],
            dirty: false,
        }
    }

    fn now(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    async fn run(mut self, mut rx: mpsc::Receiver<Cmd>) {
        loop {
            let wake = self.next_wake();
            let sleep = async {
                match wake {
                    NEVER => std::future::pending().await,
                    at => tokio::time::sleep_until(self.started + Duration::from_millis(at)).await,
                }
            };
            tokio::select! {
                biased;
                cmd = rx.recv() => match cmd {
                    Some(cmd) => self.handle(cmd),
                    None => return,
                },
                _ = sleep => {}
            }
            if !self.tick() {
                return;
            }
            self.publish();
        }
    }

    // ------------------------------------------------------------------ people

    fn player(&mut self, id: PlayerId) -> Option<&mut Player> {
        self.players.iter_mut().find(|p| p.id == id)
    }

    fn fresh_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    fn seated(&self) -> usize {
        self.players.iter().filter(|p| !p.left).count()
    }

    fn add_player(&mut self, name: &str, bot: Option<Level>) -> Option<PlayerId> {
        // Someone who left mid-game keeps a row for their words, but not a seat.
        if self.seated() >= MAX_PLAYERS || self.players.len() >= 4 * MAX_PLAYERS {
            return None;
        }
        let flags = |left: bool| self.players.iter().filter(move |p| !p.left || left).map(|p| p.flag);
        let flag = (0..MAX_PLAYERS as u8)
            .find(|f| !flags(true).any(|u| u == *f))
            .or_else(|| (0..MAX_PLAYERS as u8).find(|f| !flags(false).any(|u| u == *f)))?;
        let name = self.unique_name(name);
        let id = PlayerId(self.fresh_id() as u32);
        let token = new_token();
        let bot = bot.map(|level| Bot { level, idea: None, fish_at: NEVER });
        self.players.push(Player { id, name, token, flag, conn: None, bot, role: Role::Captain { crew_name: None }, left: false, wins: 0 });
        Some(id)
    }

    fn unique_name(&self, name: &str) -> String {
        let base = tidy_name(name, 16).unwrap_or_else(|| "Sailor".to_string());
        let taken = |n: &str| self.players.iter().any(|p| !p.left && p.name.eq_ignore_ascii_case(n));
        (1..)
            .map(|i| if i == 1 { base.clone() } else { format!("{base} {i}") })
            .find(|n| !taken(n))
            .unwrap()
    }

    fn join(&mut self, name: &str, token: Option<String>, out: Outbox) -> Result<Seat, ErrorKind> {
        let now = self.now();
        let known = token.and_then(|t| self.players.iter().position(|p| p.bot.is_none() && p.token == t));
        let (id, kind) = match known {
            Some(i) => {
                if self.players[i].left && self.seated() >= MAX_PLAYERS {
                    return Err(ErrorKind::RoomFull);
                }
                let p = &mut self.players[i];
                p.left = false;
                let id = p.id;
                if let Some((_, old)) = p.conn.take() {
                    send(&old, &ServerMsg::Error { error: ErrorKind::Replaced });
                }
                if let Some(g) = self.game.as_mut().filter(|g| g.phase != Phase::Over) {
                    g.bring_back(id);
                }
                (id, PeopleKind::Returned)
            }
            // A lesson is for one.
            None if self.coach.is_some() => return Err(ErrorKind::RoomFull),
            None => (self.add_player(name, None).ok_or(ErrorKind::RoomFull)?, PeopleKind::Joined),
        };
        let conn = self.fresh_id();
        let code = self.code.clone();
        let p = self.player(id).unwrap();
        send(&out, &ServerMsg::Welcome { you: id, code: &code, token: &p.token });
        p.conn = Some((conn, out));
        if self.player(self.host).is_none() {
            self.host = id;
        }
        if self.host == id {
            self.host_away_since = None;
        }
        // The clock stood still while nobody was here.
        if let (Some(since), Some(g)) = (self.empty_since.take(), &mut self.game) {
            g.clock.extend(Duration::from_millis(now - since));
            self.shift_bots((now - since) as i64);
        }
        self.events.push(RoomEvent::People { kind, player: id });
        self.dirty = true;
        Ok(Seat { player: id, conn })
    }

    /// Give up a seat for good. In the middle of a game their words stay on the table.
    fn vacate(&mut self, id: PlayerId) {
        let now = self.now();
        match self.game.as_mut() {
            Some(g) if g.phase != Phase::Over && g.has_place(id) => {
                g.remove_player(id, now);
                if let Some(p) = self.player(id) {
                    p.left = true;
                    p.conn = None;
                }
            }
            _ => self.forget(|p| p.id == id),
        }
        self.events.push(RoomEvent::People { kind: PeopleKind::Left, player: id });
        self.dirty = true;
        self.schedule_bot_fish();
        self.check_presence();
        self.resume_if_all_ready();
        if self.pending_choice().is_some_and(|c| c.player == id) {
            self.resume();
        }
        if self.host == id {
            self.pass_host();
        }
    }

    /// These players are gone for good, and no game being played has a place for them. The results of the last
    /// one have their own list of who played.
    fn forget(&mut self, gone: impl Fn(&Player) -> bool) {
        let (gone, stay): (Vec<_>, Vec<_>) = std::mem::take(&mut self.players).into_iter().partition(gone);
        self.players = stay;
        for p in gone {
            if let Role::Captain { crew_name } = p.role {
                self.pass_command(p.id, crew_name);
            }
        }
    }

    /// A captain has left their crew. The first of their lackeys takes over, and the crew keeps its name.
    fn pass_command(&mut self, captain: PlayerId, crew_name: Option<String>) {
        let old = Crew::under(captain);
        let mut lackeys = self.players.iter_mut().filter(|p| p.role == Role::Lackey { of: old });
        let Some(heir) = lackeys.next() else { return };
        heir.role = Role::Captain { crew_name };
        let of = Crew::under(heir.id);
        lackeys.for_each(|p| p.role = Role::Lackey { of });
    }

    /// `player` joins this crew. If it's their own, they leave the one they were in.
    fn enlist(&mut self, player: PlayerId, crew: Crew) {
        let exists = player == crew.captain() || self.players.iter().any(|p| p.crew() == crew);
        let Some(p) = self.player(player).filter(|p| exists && p.crew() != crew) else { return };
        let role = match crew.captain() == player {
            true => Role::Captain { crew_name: None },
            false => Role::Lackey { of: crew },
        };
        if let Role::Captain { crew_name } = std::mem::replace(&mut p.role, role) {
            self.pass_command(player, crew_name);
        }
        self.dirty = true;
    }

    /// Whether this player joined during the game and still has to pick a crew. Until then they only watch.
    fn is_boarding(&self, player: PlayerId) -> bool {
        self.game.as_ref().is_some_and(|g| g.phase != Phase::Over && !g.has_place(player))
    }

    /// Somebody who is boarding picks their own crew, or one that still has players, and joins the game.
    fn come_aboard(&mut self, player: PlayerId, crew: Crew) {
        let Some(game) = &self.game else { return };
        if crew.captain() != player && game.members(crew).next().is_none() {
            return;
        }
        self.enlist(player, crew);
        self.take_place(player);
    }

    /// Sit a newcomer at the table, with the crew they're in.
    fn take_place(&mut self, player: PlayerId) {
        let Some(crew) = self.player(player).map(|p| p.crew()) else { return };
        if let Some(game) = &mut self.game {
            game.add_player(player, crew);
        }
        self.board_changed();
    }

    fn pass_host(&mut self) {
        let next = self.players.iter().find(|p| p.conn.is_some() && p.id != self.host).map(|p| p.id);
        if let Some(id) = next {
            self.host = id;
            self.host_away_since = None;
            self.dirty = true;
        }
    }

    fn check_presence(&mut self) {
        let now = self.now();
        if self.players.iter().any(|p| p.conn.is_some()) {
            self.empty_since = None;
        } else if self.empty_since.is_none() {
            self.empty_since = Some(now);
        }
        let host_here = self.players.iter().any(|p| p.id == self.host && p.conn.is_some());
        if host_here {
            self.host_away_since = None;
        } else if self.host_away_since.is_none() {
            self.host_away_since = Some(now);
        }
    }

    // ------------------------------------------------------------------ messages

    fn handle(&mut self, cmd: Cmd) {
        self.end_finished_pause();
        match cmd {
            Cmd::Join { name, token, lesson, out, reply } => {
                let seat = self.join(&name, token, out);
                if let (Ok(seat), Some(lesson)) = (&seat, lesson) {
                    self.learn(lesson, seat.player);
                }
                let _ = reply.send(seat);
            }
            Cmd::Gone { seat } => {
                if self.is_live(seat) {
                    self.player(seat.player).unwrap().conn = None;
                    self.dirty = true;
                    self.check_presence();
                    self.resume_if_all_ready();
                }
            }
            Cmd::Msg { seat, msg } if self.is_live(seat) => self.message(seat.player, msg),
            Cmd::Msg { .. } => {}
            Cmd::BotIdea { player, version, idea } => self.bot_idea(player, version, idea),
            Cmd::Finds { crew, version, finds } => {
                if version == self.version {
                    self.remember_hints(crew, &finds);
                    self.finds.insert(crew, finds);
                    self.dirty = true;
                }
            }
        }
    }

    fn is_live(&self, seat: Seat) -> bool {
        self.players.iter().any(|p| p.id == seat.player && p.conn.as_ref().is_some_and(|c| c.0 == seat.conn))
    }

    fn message(&mut self, id: PlayerId, msg: ClientMsg) {
        let now = self.now();
        let is_host = id == self.host;
        let playing = self.game.as_ref().is_some_and(|g| g.phase != Phase::Over);
        let step = self.coach.as_ref().filter(|c| playing && c.holding()).map(|c| c.step());
        match msg {
            ClientMsg::Next => self.read(),
            ClientMsg::Learn { lesson, .. } if self.coach.is_some() && !playing => self.learn(lesson, id),
            // First things first.
            ClientMsg::Fish if step.is_some_and(|s| !matches!(s, Some(Step::Fish(_)))) => {}
            ClientMsg::Claim { word } if step.is_some_and(|s| !matches!(s, Some(Step::Call(..)))) => {
                self.refuse(id, &word, Reject::Paused, false);
            }
            ClientMsg::Config { .. } | ClientMsg::AddedWords { .. } | ClientMsg::Enlist { .. } | ClientMsg::AddBot { .. } | ClientMsg::Remove { .. } | ClientMsg::NameCrew { .. }
                if self.coach.is_some() => {}
            ClientMsg::Fish => {
                if let Some(events) = self.game.as_mut().and_then(|g| g.fish(id, now)) {
                    self.game_events(events);
                }
            }
            ClientMsg::Claim { word } => {
                if let Err(reason) = self.claim(id, &word) {
                    self.refuse(id, &word, reason, false);
                }
            }
            ClientMsg::Unqueue => {
                if let Some(g) = &mut self.game {
                    g.unqueue(id);
                    self.dirty = true;
                }
            }
            ClientMsg::Choose { way } => self.choose(id, way),
            ClientMsg::Ready => self.ready(id),
            ClientMsg::Leave => self.vacate(id),
            ClientMsg::Steals { word } => self.explain(id, word),
            ClientMsg::Enlist { player, crew } if (is_host || player == id) && !playing => {
                self.enlist(player, crew);
            }
            ClientMsg::Enlist { player, crew } if player == id && self.is_boarding(id) => self.come_aboard(id, crew),
            ClientMsg::NameCrew { name } if !playing => {
                if let Some(Player { role: Role::Captain { crew_name }, .. }) = self.player(id) {
                    *crew_name = tidy_name(&name, 20);
                    self.dirty = true;
                }
            }
            ClientMsg::Start if is_host && !playing => self.start(),
            ClientMsg::Config { config } if is_host && !playing => {
                self.config = config.clamped();
                self.dirty = true;
            }
            ClientMsg::AddedWords { text } if is_host && !playing => {
                if let Some(added) = AddedWords::parse(&text) {
                    self.added_words = added;
                    self.dirty = true;
                }
            }
            ClientMsg::AddBot { level } if is_host => {
                const NAMES: [&str; 8] = [
                    "Barnacle Bess", "Gunner Gus", "Salty Quill", "Cutlass Kate", "Bilge Boris", "Anchor Ann",
                    "Rusty Hook", "Mizzen Max",
                ];
                let free: Vec<_> = NAMES.iter().filter(|n| self.players.iter().all(|p| p.name != **n)).collect();
                let name = free.choose(&mut self.rng).map_or("Deckhand", |n| **n);
                if let Some(player) = self.add_player(name, Some(level)) {
                    self.events.push(RoomEvent::People { kind: PeopleKind::Joined, player });
                    self.dirty = true;
                    if playing {
                        self.take_place(player);
                    }
                }
            }
            ClientMsg::Remove { player } if is_host && player != id => {
                if let Some((_, out)) = self.player(player).and_then(|p| p.conn.take()) {
                    send(&out, &ServerMsg::Error { error: ErrorKind::Removed });
                }
                if let Some(p) = self.player(player).filter(|p| !p.left) {
                    // A removed player can't walk back in with their old token.
                    p.token = new_token();
                    self.vacate(player);
                }
            }
            ClientMsg::EndGame if is_host => {
                if let Some(events) = self.game.as_mut().map(|g| g.finish(now)) {
                    self.game_events(events);
                }
            }
            _ => {}
        }
    }

    fn start(&mut self) {
        let now = self.now();
        self.dict = Arc::new(Dictionary::new(self.words.clone(), &self.added_words));
        self.game = Some(match &mut self.coach {
            Some(c) => {
                *c = Coach::new(c.lesson, c.player, c.bot);
                Game::lesson(c.lesson, c.player, c.bot, self.rng.gen(), now)
            }
            None => {
                let places: Vec<_> = self.players.iter().map(|p| Place::new(p.id, p.crew())).collect();
                Game::with_crews(self.config.clone(), &places, self.rng.gen(), now)
            }
        });
        self.aftermath = None;
        self.finds.clear();
        self.hints.clear();
        // Any events of the last game were about tiles that are gone now.
        self.events.retain(|e| matches!(e, RoomEvent::People { .. }));
        self.events.push(RoomEvent::People { kind: PeopleKind::Start, player: self.host });
        self.board_changed();
    }

    // ------------------------------------------------------------------ lessons

    fn learn(&mut self, lesson: Lesson, player: PlayerId) {
        let bot = match &self.coach {
            Some(c) => Some(c.bot),
            None => self.add_player("Gunner Gus", Some(Level::Tutor)),
        };
        let Some(bot) = bot else { return };
        self.config = lesson.config();
        self.coach = Some(Coach::new(lesson, player, bot));
        self.start();
    }

    /// The clock stands still for a lesson.
    fn holding(&self) -> bool {
        let playing = self.game.as_ref().is_some_and(|g| g.phase != Phase::Over);
        playing && self.coach.as_ref().is_some_and(Coach::holding)
    }

    /// The player has read what was on screen.
    fn read(&mut self) {
        if self.holding() {
            self.coach.as_mut().unwrap().read();
            self.dirty = true;
            self.carry_on();
        }
    }

    /// Start the clock again if nothing holds it any more.
    fn carry_on(&mut self) {
        if self.holding() {
            return;
        }
        let now = self.now();
        if let Some(g) = &mut self.game {
            g.restart_clock(now);
        }
        for b in self.players.iter_mut().filter_map(|p| p.bot.as_mut()) {
            (b.idea, b.fish_at) = (None, NEVER);
        }
        self.board_changed();
    }

    /// Do the bot's part of the script, and move on to the next step once this one is done.
    fn follow_script(&mut self) {
        let now = self.now();
        let (Some(coach), Some(game)) = (&mut self.coach, &mut self.game) else { return };
        let bot = coach.bot;
        let bots_move = match coach.step() {
            Some(Step::Fish(n)) if game.drawn() >= n => {
                coach.advance();
                self.dirty = true;
                return self.follow_script();
            }
            Some(Step::Fish(_)) => game.current() == Some(bot),
            Some(Step::Rob(_)) => true,
            _ => false,
        };
        match coach.act_at {
            _ if !bots_move => coach.act_at = None,
            None => coach.act_at = Some(now + Coach::PAUSE_MS),
            Some(at) if now < at => {}
            Some(_) => {
                coach.act_at = None;
                match coach.step() {
                    Some(Step::Rob(word)) => {
                        coach.advance();
                        let _ = self.claim(bot, word);
                    }
                    _ => {
                        let events = game.fish(bot, now).unwrap_or_default();
                        self.game_events(events);
                    }
                }
                self.follow_script();
            }
        }
    }

    /// See whether anything that just happened needs explaining.
    fn teach(&mut self, events: &[Event]) {
        let (Some(coach), Some(game)) = (&mut self.coach, &mut self.game) else { return };
        let me = coach.player;
        for e in events {
            match e {
                &Event::Claim(word) if game.board.words[word].owner == me => {
                    if let Some(&(from, curse)) = coach.lesson.curses().get(coach.cursed) {
                        if game.drawn() >= from {
                            coach.cursed += 1;
                            game.curse(word, curse);
                            coach.explain_new(Note::Cursed(curse));
                        }
                    }
                    if matches!(coach.step(), Some(Step::Call(..))) {
                        coach.advance();
                    }
                }
                &Event::Claim(word) if game.board.words[word].took.iter().any(|&w| game.board.words[w].owner == me) => {
                    coach.explain(if game.curses(me).count() < coach.held { "curse_taken" } else { "robbed" });
                }
                Event::Equipped { tool, .. } => coach.explain_new(Note::Equipped(*tool)),
                Event::LastCall => coach.explain("last_call"),
                _ => {}
            }
        }
        coach.held = game.curses(me).count();
    }

    fn claim(&mut self, id: PlayerId, word: &str) -> Result<(), Reject> {
        let now = self.now();
        let bot = self.player(id).is_some_and(|p| p.bot.is_some());
        if !bot && self.ask(id, word) {
            return Ok(());
        }
        let game = self.game.as_mut().ok_or(Reject::NotPlaying)?;
        let events = match game.call(id, word, now, &self.dict) {
            // Bots don't plan ahead.
            Err(why) if !bot && !game.clock.is_paused(now) => {
                return self.queue(id, word, why);
            }
            called => called?,
        };
        self.took(id, word, events);
        Ok(())
    }

    /// `id` can't take `word` yet, and this is why. Have it wait for whatever is missing. If that won't
    /// do either, says what's wrong with it.
    fn queue(&mut self, id: PlayerId, word: &str, why: Reject) -> Result<(), Reject> {
        let now = self.now();
        let game = self.game.as_mut().ok_or(Reject::NotPlaying)?;
        let queued = match why {
            Reject::Asleep(_) => game.queue_for_waking(id, word, now, &self.dict),
            why => Err(why),
        };
        let queued = queued.or_else(|why| {
            // The letters may be there, or on their way, but that's not all it takes.
            let missing = why == Reject::MissingLetters;
            self.queue_with_tool(id, word).map_err(|not_even_then| if missing { not_even_then } else { why })
        });
        self.dirty |= queued.is_ok();
        queued
    }

    /// Have `word` wait for the tile in a Spyglass, or for the letters of a bounty. If neither will do,
    /// says why the next tile won't.
    fn queue_with_tool(&mut self, id: PlayerId, word: &str) -> Result<(), Reject> {
        let game = self.game.as_mut().ok_or(Reject::NotPlaying)?;
        let bounty = self.finds.get(&game.board.crew_of(id)).and_then(|f| f.bounty_for(word));
        game.queue_for_next_tile(id, word, &self.dict)
            .or_else(|why| bounty.and_then(|b| game.queue_steal(id, word, b.word, &self.dict).ok()).ok_or(why))
    }

    /// Let `id` choose how to make `word`, if it matters. Returns whether they have to.
    fn ask(&mut self, id: PlayerId, word: &str) -> bool {
        let now = self.now();
        // A lesson that is waiting for a word has its own idea of how to make it.
        let asked = !self.holding() && self.game.as_mut().is_some_and(|g| g.ask(id, word, now, &self.dict));
        if asked {
            self.shift_bots(ms(CHOICE_PAUSE) as i64);
            self.dirty = true;
        }
        asked
    }

    /// The word that somebody is choosing how to make.
    fn pending_choice(&self) -> Option<&Choice> {
        match &self.game.as_ref()?.clock.current_pause()?.why {
            PauseReason::Choice(choice) => Some(choice),
            PauseReason::Award { .. } => None,
        }
    }

    /// `id` picked one of the ways to make their word.
    fn choose(&mut self, id: PlayerId, way: usize) {
        let choice = self.pending_choice().filter(|c| c.player == id && way < c.plans.len()).cloned();
        if let Some(choice) = choice {
            self.resume();
            self.settle(choice, way);
        }
    }

    fn settle(&mut self, choice: Choice, way: usize) {
        let now = self.now();
        let Some(game) = &mut self.game else { return };
        let (id, word) = (choice.player, choice.word.clone());
        let events = game.settle(choice, way, now);
        self.took(id, &word, events);
    }

    /// `id` made `word`, which led to these events.
    fn took(&mut self, id: PlayerId, word: &str, events: Vec<Event>) {
        let Some(game) = &mut self.game else { return };
        let crew = game.board.crew_of(id);
        // Any word made of the marked letters will do. Bots don't look at the map, so if there's nobody
        // else to read it, all of their words count.
        let only_bots = !self.players.iter().any(|p| p.bot.is_none() && !p.left && game.board.crew_of(p.id) == crew);
        let map = self.finds.get(&crew).and_then(|f| f.map.treasure.as_ref());
        if only_bots || map.is_some_and(|m| Counts::of(m) == Counts::of(&word.to_ascii_lowercase())) {
            game.found_treasure(id);
            // The next treasure starts over.
            if let Some(finds) = self.finds.get_mut(&crew) {
                finds.map = Map::default();
            }
        }
        self.game_events(events);
    }

    /// Tiles moved. Take the waiting words that can be made now, and drop those that never will be.
    fn check_queue(&mut self, taken_by: Option<PlayerId>) {
        let now = self.now();
        let Some(game) = &mut self.game else { return };
        let mut off = vec![];
        let mut due = game.queue_due(&self.dict).into_iter().peekable();
        while let Some((id, word)) = due.next() {
            // Whoever is choosing must have the board to themselves.
            if due.peek().is_none() && self.ask(id, &word) {
                break;
            }
            let Some(game) = &mut self.game else { return };
            match game.take(id, &word, now, &self.dict) {
                Ok(events) => self.took(id, &word, events),
                Err(why) => off.push(Dropped { player: id, word, why }),
            }
        }
        if let Some(game) = &mut self.game {
            off.extend(game.recheck_queue(taken_by, &self.dict));
        }
        for Dropped { player, word, why } in off {
            self.refuse(player, &word, why, true);
        }
    }

    /// `id` has read about the tool.
    fn ready(&mut self, id: PlayerId) {
        self.dirty |= self.game.as_mut().is_some_and(|g| g.clock.ready(id));
        self.resume_if_all_ready();
    }

    /// Go on with the game as soon as everyone who is here has read about the tool.
    fn resume_if_all_ready(&mut self) {
        let pause = self.game.as_ref().and_then(|g| g.clock.current_pause());
        let Some(PauseReason::Award { ready, .. }) = pause.map(|p| &p.why) else { return };
        let mut here = self.players.iter().filter(|p| p.conn.is_some() && !self.is_boarding(p.id)).peekable();
        if here.peek().is_some() && here.all(|p| ready.contains(&p.id)) {
            self.resume();
        }
    }

    /// A pause has run out. Whoever was still choosing gets the best way to make their word.
    fn end_finished_pause(&mut self) {
        // Pauses don't run out while nobody is here.
        if self.empty_since.is_some() {
            return;
        }
        let now = self.now();
        let Some(why) = self.game.as_mut().and_then(|g| g.clock.finished_pause(now)) else { return };
        self.dirty = true;
        match why {
            PauseReason::Choice(choice) => self.settle(choice, 0),
            PauseReason::Award { .. } => {}
        }
    }

    /// Cut a pause short.
    fn resume(&mut self) {
        let now = self.now();
        if let Some(game) = &mut self.game {
            let rest = game.clock.resume(now);
            self.shift_bots(-(ms(rest) as i64));
            self.dirty = true;
        }
    }

    fn refuse(&mut self, id: PlayerId, word: &str, mut reason: Reject, queued: bool) {
        // A refusal names the word it is about, which may be one this player can't see.
        if let (Some(g), Reject::BlockedForm { word } | Reject::OnlyRearranged { word }) = (&self.game, &mut reason) {
            hide(word, g, &g.fogged(id));
        }
        let word: String = word.chars().take(20).collect();
        if let Some((_, out)) = self.player(id).and_then(|p| p.conn.as_ref()) {
            send(out, &ServerMsg::Reject { word: &word, reason, queued });
        }
    }

    fn explain(&mut self, id: PlayerId, word: WordId) {
        let (Some(game), Some(aftermath)) = (&self.game, &mut self.aftermath) else { return };
        let dict = &self.dict;
        let steals = aftermath.steals.entry(word).or_insert_with(|| hindsight::steals(game, dict, word, 3));
        if let Some((_, out)) = self.players.iter().find(|p| p.id == id).and_then(|p| p.conn.as_ref()) {
            send(out, &ServerMsg::Steals { word, steals });
        }
    }

    fn game_events(&mut self, events: Vec<Event>) {
        if events.is_empty() {
            return;
        }
        let over = events.contains(&Event::Over);
        let pause = self.game.as_ref().map_or(Duration::ZERO, |g| g.clock.paused_for(self.now()));
        if !pause.is_zero() && events.iter().any(|e| matches!(e, Event::Equipped { .. })) {
            self.shift_bots(ms(pause) as i64);
        }
        let claim = events.iter().find_map(|e| match e {
            Event::Claim(word) => Some(*word),
            _ => None,
        });
        self.teach(&events);
        self.events.extend(events.into_iter().map(RoomEvent::Game));
        if over {
            self.wrap_up();
        }
        let caller = claim.zip(self.game.as_ref()).map(|(word, g)| g.board.words[word].owner);
        if let (Some(word), Some(player), Some(game)) = (claim, caller, &self.game) {
            self.finds.values_mut().for_each(|f| f.map.reveal());
            let used = game.board.loose_letters(word);
            let by = game.board.crew_of(player);
            for (&crew, finds) in self.finds.iter_mut().filter(|(&crew, _)| crew != by) {
                let sight = game.shared_sight(crew);
                finds.bounties.iter_mut().filter(|b| b.missed(&used, &sight)).for_each(Bounty::reveal);
            }
        }
        self.check_queue(caller);
        self.board_changed();
    }

    /// The game has just ended. Get the room ready for the next one.
    fn wrap_up(&mut self) {
        // While everyone who played is still here.
        self.aftermath = self.game.as_ref().map(|g| self.look_back(g));
        self.credit_winners();
        self.forget(|p| p.left);
    }

    fn look_back(&self, game: &Game) -> Aftermath {
        Aftermath {
            cast: self.players.iter().filter(|p| game.has_place(p.id)).map(|p| self.sailor(p)).collect(),
            missed: bot::missed(&self.dict, &game.board, &game.config),
            steals: HashMap::new(),
        }
    }

    fn credit_winners(&mut self) {
        let Some(game) = &self.game else { return };
        let winners: Vec<Crew> = game.standings().iter().filter(|s| s.rank == 1 && s.score > 0).map(|s| s.crew).collect();
        self.players.iter_mut().filter(|p| winners.contains(&game.board.crew_of(p.id))).for_each(|p| p.wins += 1);
    }

    /// Tiles moved: tell everyone and let the bots take another look.
    fn board_changed(&mut self) {
        let now = self.now();
        self.version += 1;
        self.dirty = true;
        self.schedule_bot_fish();
        let Some(game) = &self.game else { return };
        let playing = game.phase != Phase::Over;
        let holding = self.holding();
        let mut thinkers = vec![];
        for p in self.players.iter_mut().filter(|p| !p.left) {
            if let Some(b) = &mut p.bot {
                if !playing || b.idea.as_ref().is_some_and(|i| now < i.spotted_at) {
                    b.idea = None;
                }
                // Whoever is asleep looks again once they wake up.
                if playing && !holding && b.idea.is_none() && game.asleep(p.id).is_none() {
                    thinkers.push((p.id, b.level.with_help(game.tools(p.id)), game.sight(p.id)));
                }
            }
        }
        self.finds.retain(|&crew, _| playing && !game.tools_of(crew).is_empty());
        let surveys = if playing { self.surveys(game) } else { vec![] };
        if thinkers.is_empty() && surveys.is_empty() {
            return;
        }
        let (dict, bait) = (self.dict.clone(), self.bait.clone());
        let (tx, version, mut rng) = (self.tx.clone(), self.version, split(&mut self.rng));
        tokio::task::spawn_blocking(move || {
            for survey in surveys {
                let (crew, finds) = (survey.crew, survey.look(&dict));
                let _ = tx.blocking_send(Cmd::Finds { crew, version, finds });
            }
            for (player, level, sight) in thinkers {
                let idea = bot::look(&dict, &bait, &sight, player, level, &mut rng);
                let _ = tx.blocking_send(Cmd::BotIdea { player, version, idea });
            }
        });
    }

    /// One for each crew that has people on it and a tool to give them advice.
    fn surveys(&self, game: &Game) -> Vec<Survey> {
        let people = self.players.iter().filter(|p| !p.left && p.bot.is_none()).map(|p| p.id);
        let survey = |crew| {
            let has = |tool| game.tools_of(crew).iter().any(|t| t.tool == tool);
            let (has_map, has_license) = (has(Tool::TreasureMap), has(Tool::BountyLicense));
            let was = self.finds.get(&crew).cloned().unwrap_or_default();
            let survey = || Survey { crew, sight: game.shared_sight(crew), to_come: game.undrawn(), was, has_map, has_license };
            (has_map || has_license).then(survey)
        };
        game.board.crews(people).into_iter().filter_map(survey).collect()
    }

    fn remember_hints(&mut self, crew: Crew, finds: &Finds) {
        let Some(game) = &self.game else { return };
        let known = self.hints.entry(crew).or_default();
        for hint in finds.hints(crew, &game.shared_sight(crew), &self.dict) {
            if !known.iter().any(|h| h.tool == hint.tool && h.word == hint.word) {
                known.push(hint);
            }
        }
    }

    /// What `crew`'s tools pointed to for nothing. Making another word of the same letters counts as finding it.
    fn missed_hints(&self, game: &Game, crew: Crew) -> Vec<HintView> {
        let words = &game.board.words;
        let made: Vec<Counts> =
            words.ids().map(|id| &words[id]).filter(|w| game.board.crew_of(w.owner) == crew).map(|w| Counts::of(&w.text)).collect();
        let hints = self.hints.get(&crew).into_iter().flatten();
        hints
            .filter(|h| !made.contains(&Counts::of(&h.word)))
            .map(|h| HintView {
                crew,
                tool: h.tool,
                word: h.word.clone(),
                took: h.takes.iter().map(|&id| words[id].text.clone()).collect(),
            })
            .collect()
    }

    // ------------------------------------------------------------------ bots

    fn bot_idea(&mut self, id: PlayerId, version: u64, idea: Option<Idea>) {
        // Ideas about an older board are dropped: a fresh look is already on its way.
        let (Some(idea), true) = (idea, version == self.version) else { return };
        let now = self.play_goes_on_at();
        if let Some(b) = self.player(id).and_then(|p| p.bot.as_mut()) {
            b.idea = Some(Plan { word: idea.word, spotted_at: now + idea.spotted_in, call_at: now + idea.called_in });
        }
    }

    /// Now, or when a pause is over.
    fn play_goes_on_at(&self) -> u64 {
        let now = self.now();
        self.game.as_ref().map_or(now, |g| g.clock.goes_on_at(now))
    }

    /// The clock moved under the bots' plans.
    fn shift_bots(&mut self, ms: i64) {
        for b in self.players.iter_mut().filter_map(|p| p.bot.as_mut()) {
            if b.fish_at != NEVER {
                b.fish_at = b.fish_at.saturating_add_signed(ms);
            }
            if let Some(i) = &mut b.idea {
                i.spotted_at = i.spotted_at.saturating_add_signed(ms);
                i.call_at = i.call_at.saturating_add_signed(ms);
            }
        }
    }

    fn schedule_bot_fish(&mut self) {
        let now = self.play_goes_on_at();
        let current = self.game.as_ref().and_then(Game::current);
        for p in &mut self.players {
            if let Some(b) = &mut p.bot {
                if Some(p.id) != current {
                    b.fish_at = NEVER;
                } else if b.fish_at == NEVER {
                    b.fish_at = now + b.level.fish_delay(&mut self.rng);
                }
            }
        }
    }

    // ------------------------------------------------------------------ time

    fn next_wake(&self) -> u64 {
        if let Some(since) = self.empty_since {
            return since + EMPTY_ROOM_MS;
        }
        let mut wake = NEVER;
        if let Some(since) = self.host_away_since {
            wake = wake.min(since + HOST_GRACE_MS);
        }
        if self.holding() {
            return wake.min(self.coach.as_ref().and_then(|c| c.act_at).unwrap_or(NEVER));
        }
        if let Some(g) = self.game.as_ref().filter(|g| g.phase != Phase::Over) {
            wake = wake.min(self.turn_deadline(g)).min(g.clock.current_pause().map_or(NEVER, |p| p.until));
            for b in self.players.iter().filter(|p| !p.left).filter_map(|p| p.bot.as_ref()) {
                wake = wake.min(b.fish_at).min(b.idea.as_ref().map_or(NEVER, |i| i.call_at));
            }
        }
        wake
    }

    fn turn_deadline(&self, g: &Game) -> u64 {
        let absent = g.current().is_some_and(|c| self.players.iter().any(|p| p.id == c && !p.online()));
        let turn = g.config.fish_secs as u64 * 1000;
        if absent {
            g.clock.deadline() - turn + ABSENT_FISH_MS.min(turn)
        } else {
            g.clock.deadline()
        }
    }

    /// Do whatever is due. Returns false when the room should close.
    fn tick(&mut self) -> bool {
        let now = self.now();
        if let Some(since) = self.empty_since {
            return now < since + EMPTY_ROOM_MS;
        }
        if self.host_away_since.is_some_and(|t| now >= t + HOST_GRACE_MS) {
            self.pass_host();
            self.host_away_since = None;
        }
        if self.holding() {
            self.follow_script();
            return true;
        }
        self.end_finished_pause();
        // Bots first, so one that beats the clock by a hair isn't robbed by the tick.
        let due: Vec<(PlayerId, Option<String>, bool)> = self
            .players
            .iter_mut()
            .filter(|p| !p.left)
            .filter_map(|p| {
                let b = p.bot.as_mut()?;
                let word = b.idea.take_if(|i| i.call_at <= now).map(|i| i.word);
                let fish = b.fish_at <= now;
                (word.is_some() || fish).then_some((p.id, word, fish))
            })
            .collect();
        for (id, word, fish) in due {
            if let Some(word) = word {
                match self.claim(id, &word) {
                    Ok(()) => continue,
                    // Beaten to it. Look at the new board.
                    Err(_) => self.board_changed(),
                }
            }
            if fish {
                self.player(id).unwrap().bot.as_mut().unwrap().fish_at = NEVER;
                match self.game.as_mut().and_then(|g| g.fish(id, now)) {
                    Some(events) => self.game_events(events),
                    None => self.schedule_bot_fish(),
                }
            }
        }
        if let Some(g) = &self.game {
            if g.phase != Phase::Over && now >= self.turn_deadline(g) {
                let g = self.game.as_mut().unwrap();
                g.clock.end_turn(now);
                let events = g.tick(now);
                self.game_events(events);
            }
        }
        true
    }

    // ------------------------------------------------------------------ output

    fn publish(&mut self) {
        if !std::mem::take(&mut self.dirty) {
            return;
        }
        let pack = |state| Utf8Bytes::from(serde_json::to_string(&ServerMsg::State(Box::new(state))).unwrap());
        // In party mode everyone gets their own view, so secrets never leave the server.
        let secrets = self.game.as_ref().is_some_and(|g| g.party.is_some() && g.phase != Phase::Over);
        // So does whoever is choosing how to make a word.
        let secrets = secrets || self.pending_choice().is_some();
        let shared = (!secrets).then(|| pack(self.state(None)));
        let views: HashMap<PlayerId, Utf8Bytes> = self
            .players
            .iter()
            .filter(|p| p.conn.is_some())
            .map(|p| (p.id, shared.clone().unwrap_or_else(|| pack(self.state(Some(p.id))))))
            .collect();
        self.events.clear();
        let mut lost = false;
        for p in &mut self.players {
            // A connection that can't keep up is dropped. The browser reconnects on its own.
            if p.conn.as_ref().is_some_and(|(_, out)| out.try_send(views[&p.id].clone()).is_err()) {
                p.conn = None;
                lost = true;
            }
        }
        if lost {
            self.check_presence();
        }
    }

    /// The room as `viewer` may see it. Without a viewer, nothing personal is included.
    fn state(&self, viewer: Option<PlayerId>) -> State<'_> {
        let now = self.now();
        let fog = self.game.as_ref().zip(viewer).map_or(vec![], |(g, v)| g.fogged(v));
        let game = self.game.as_ref().map(|g| {
            let over = g.phase == Phase::Over;
            let secs = if g.phase == Phase::LastCall { g.config.last_call_secs } else { g.config.fish_secs };
            let mark = |&t: &TileId| Some((t, g.board.tiles[t].curse?));
            let ours = |w: &&Word| viewer.is_some_and(|v| g.board.crew_of(w.owner) == g.board.crew_of(v));
            let known = g.board.words_in_play().map(|(_, w)| w).filter(|w| over || ours(w)).flat_map(|w| &w.tiles);
            let loose = g.board.pot.iter().filter(|_| over);
            GameView {
                phase: g.phase,
                current: g.current(),
                ms_left: match over {
                    true => 0,
                    false if self.holding() => secs as u64 * 1000,
                    false => ms(g.clock.turn_left(now)),
                },
                ms_total: secs as u64 * 1000,
                tiles_left: g.tiles_left(),
                pot: g.board.pot.iter().map(|&t| TileView::new(t, &g.board)).collect(),
                words: g
                    .board
                    .words_in_play()
                    .map(|(id, w)| {
                        let hidden = fog.contains(&id);
                        let tiles = w.tiles.iter().map(|&t| if hidden { TileView::hidden(t) } else { TileView::new(t, &g.board) }).collect();
                        WordView { id, owner: w.owner, tiles, hidden }
                    })
                    .collect(),
                log: g.log[g.log.len().saturating_sub(LOG_ENTRIES)..].iter().map(|e| logged(e, g, &fog)).collect(),
                marks: known.chain(loose).filter_map(mark).collect(),
                curses: viewer.map_or(vec![], |v| curses(g, v)),
                tools: viewer.map_or(vec![], |v| self.tools(g, v)),
                queued: viewer.and_then(|v| queued(g, v)),
                holders: g
                    .turn_order()
                    .flat_map(|player| g.tools(player).iter().map(move |t| (player, t)))
                    .map(|(player, t)| HolderView { player, tool: t.tool, tiles: t.until - g.drawn() })
                    .collect(),
                pause: g.clock.current_pause().map(|p| PauseView { ms_left: ms(g.clock.paused_for(now)), why: pause_view(&p.why, g, viewer) }),
                aftermath: self.aftermath.as_ref().map(|a| {
                    let standings = g.standings();
                    AftermathView {
                        cast: &a.cast,
                        claims: g.board.words.ids().map(|id| ClaimView::new(id, &g.board)).collect(),
                        missed: &a.missed,
                        hints: standings.iter().flat_map(|s| self.missed_hints(g, s.crew)).collect(),
                        standings,
                    }
                }),
            }
        });
        let seen = |e: &RoomEvent| match e {
            RoomEvent::Game(e) => self.game.as_ref().map(|g| RoomEventView::Game(event_view(e, g))),
            &RoomEvent::People { kind, player } => Some(RoomEventView::People { kind, player }),
        };
        let stage = match &self.game {
            None => Stage::Lobby,
            Some(g) if g.phase == Phase::Over => Stage::Over,
            Some(_) => Stage::Playing,
        };
        State {
            coach: self.coach.as_ref().map(|c| self.coach_view(c)),
            host: self.host,
            stage,
            config: &self.config,
            added_words: (stage != Stage::Playing).then_some(&self.added_words),
            players: self
                .players
                .iter()
                .map(|p| PlayerView {
                    sailor: self.sailor(p),
                    bot: p.bot.as_ref().map(|b| b.level),
                    online: p.online(),
                    left: p.left,
                    boarding: self.is_boarding(p.id),
                    wins: p.wins,
                })
                .collect(),
            game,
            events: self.events.iter().filter_map(seen).collect(),
        }
    }

    fn sailor(&self, p: &Player) -> SailorView {
        SailorView {
            id: p.id,
            name: p.name.clone(),
            flag: p.flag,
            crew: p.crew(),
            crew_name: p.crew_name().map(str::to_string),
            score: self.game.as_ref().map_or(0, |g| g.board.score(p.id)),
        }
    }

    fn coach_view(&self, c: &Coach) -> CoachView {
        let step = match (c.note(), c.step()) {
            _ if !self.holding() => None,
            (Some(note), _) => {
                let (id, curse, tool) = match note {
                    Note::Event(id) => (id, None, None),
                    Note::Cursed(curse) => ("cursed", Some(curse), None),
                    Note::Equipped(tool) => ("equipped", None, Some(tool)),
                };
                Some(StepView { kind: StepKind::Card, id, curse, tool, word: None })
            }
            (_, Some(step)) => {
                let bots_turn = self.game.as_ref().and_then(Game::current) == Some(c.bot);
                let (kind, id, word) = match step {
                    Step::Card(id) => (StepKind::Card, id, None),
                    Step::Fish(_) if !bots_turn => (StepKind::Fish, "fish", None),
                    Step::Fish(_) | Step::Rob(_) => (StepKind::Watch, "watch", None),
                    Step::Call(id, word) => (StepKind::Call, id, Some(word)),
                };
                Some(StepView { kind, id, curse: None, tool: None, word })
            }
            _ => None,
        };
        CoachView { lesson: c.lesson, step }
    }

    /// The tools `player` can use, and what those show them.
    fn tools(&self, g: &Game, player: PlayerId) -> Vec<ToolView> {
        let crew = g.board.crew_of(player);
        let found = self.finds.get(&crew);
        let view = |t: &HeldTool| ToolView {
            tiles: t.until - g.drawn(),
            shows: match t.tool {
                Tool::Spyglass => Shows::Spyglass { next: g.next_tile() },
                Tool::BountyLicense => Shows::BountyLicense { bounties: found.map_or(vec![], |f| bounties(g, crew, &f.bounties)) },
                Tool::TreasureMap => Shows::TreasureMap {
                    left: t.treasures.unwrap_or(0),
                    map: found.and_then(|f| self.map(g, crew, &f.map)),
                },
            },
        };
        g.tools(player).iter().map(view).collect()
    }

    /// Mark the treasure on the map, if it can still be made.
    fn map(&self, g: &Game, crew: Crew, map: &Map) -> Option<MapView> {
        let word = map.treasure.as_deref()?;
        let sight = g.shared_sight(crew);
        let plan = sight.planner(crew, &self.dict).plan(word, &Counts::of(word)).ok()?;
        let mut need = plan.from_pot;
        let tiles = &g.board.tiles;
        let loose: Vec<TileId> = sight.pot().iter().filter(|&&t| need.take(tiles[t].letter)).copied().collect();
        // One tile for each letter that is given away. The last one always is.
        let mut unmarked: Vec<TileId> = loose.iter().chain(sight.taken(&plan).flat_map(|w| &w.tiles)).copied().collect();
        let mut mark = |letter: Letter| {
            let i = unmarked.iter().position(|&t| tiles[t].letter == letter)?;
            Some(TileView::new(unmarked.swap_remove(i), &g.board))
        };
        let end = mark(Letter::each_in(word).last()?)?;
        let opening = Letter::each_in(map.opening()).map(mark).collect::<Option<_>>()?;
        Some(MapView {
            length: word.len(),
            known: how_known(self.dict.get(word)?.frequency),
            tiles: loose,
            words: plan.steals,
            opening,
            end,
        })
    }
}

/// The curses `player` has, and what they do for now.
fn curses(g: &Game, player: PlayerId) -> Vec<CurseView> {
    let effect = |curse| {
        Some(match curse {
            Curse::Ballast => Effect::Ballast { min_len: g.ballast(player)? },
            Curse::Fog => Effect::Fog,
            Curse::Rum => Effect::Rum { full_sleep: g.full_sleep(player)?, asleep: g.asleep(player) },
        })
    };
    let held = Curse::ALL.into_iter().map(|curse| (curse, g.stacks(player, curse))).filter(|(_, stacks)| *stacks > 0);
    held.filter_map(|(curse, stacks)| Some(CurseView { stacks, effect: effect(curse)? })).collect()
}

/// The word `player` has waiting, and the letters it still needs.
fn queued(g: &Game, player: PlayerId) -> Option<QueuedView> {
    let q = g.queued(player)?;
    let letters = match q.waits_for {
        WaitsFor::Waking => vec![],
        WaitsFor::NextTile => g.next_tile().into_iter().collect(),
        WaitsFor::LettersFor(target) => g.board.letters_added(&q.word, target)?.letters().collect(),
    };
    Some(QueuedView { word: q.word.clone(), letters, tool: q.waits_for.tool() })
}

/// A name that people typed, without odd characters and cut to size, if there's anything left of it.
fn tidy_name(name: &str, longest: usize) -> Option<String> {
    let clean: String = name.chars().filter(|c| !c.is_control()).collect();
    let clean: String = clean.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(longest).collect();
    (!clean.is_empty()).then_some(clean)
}

/// The bounties that still hold: about a word this crew can see, and letters that may still turn up.
fn bounties(g: &Game, crew: Crew, found: &[Bounty]) -> Vec<BountyView> {
    let sight = g.shared_sight(crew);
    let to_come = g.undrawn();
    let view = |b: &Bounty| {
        Some(BountyView {
            word: b.word,
            letters: b.letters(&sight)?.letters().collect(),
            opening: b.opening().into(),
            ready: b.ready(&sight),
        })
    };
    found.iter().filter(|b| b.possible(&sight, &to_come)).filter_map(view).collect()
}

/// An event as it happens. A word is called out loud, so even whoever is in Fog gets it this once.
fn event_view(e: &Event, g: &Game) -> EventView {
    match e {
        &Event::Fish { player, tile, timed_out } => {
            EventView::Fish { player, tile: TileView::new(tile, &g.board), timed_out }
        }
        &Event::Claim(word) => EventView::Claim(ClaimView::new(word, &g.board)),
        &Event::Equipped { crew, tool } => EventView::Equipped { crew, tool },
        Event::LastCall => EventView::LastCall,
        Event::Over => EventView::Over,
    }
}

/// An event as the log tells it afterwards, without the words that are in the viewer's Fog by now.
fn logged(e: &Event, g: &Game, fog: &[WordId]) -> EventView {
    let mut e = event_view(e, g);
    if let EventView::Claim(ClaimView { word, .. }) = &mut e {
        hide(word, g, fog);
    }
    e
}

/// Blank out a word if it is one of those in the fog.
fn hide(word: &mut String, g: &Game, fog: &[WordId]) {
    if fog.iter().any(|&id| g.board.words[id].text == *word) {
        *word = "?".repeat(word.len());
    }
}

fn new_token() -> String {
    format!("{:032x}", rand::rngs::OsRng.gen::<u128>())
}

pub fn send(out: &Outbox, msg: &ServerMsg) {
    let _ = out.try_send(serde_json::to_string(msg).unwrap().into());
}

/// Why the game stands still, as far as `viewer` may know.
fn pause_view<'a>(why: &'a PauseReason, game: &Game, viewer: Option<PlayerId>) -> PauseWhy<'a> {
    match why {
        PauseReason::Award { crew, tool, ready } => PauseWhy::Award { crew: *crew, tool: *tool, ready },
        PauseReason::Choice(choice) => PauseWhy::Choice {
            player: choice.player,
            offer: (viewer == Some(choice.player)).then(|| offer_view(choice, game)),
        },
    }
}

fn offer_view<'a>(choice: &'a Choice, game: &Game) -> OfferView<'a> {
    let ways: Vec<Vec<WordId>> = choice.plans.iter().map(|plan| plan.steals.clone()).collect();
    let on_offer = |(id, _): &(WordId, &Word)| ways.iter().any(|way| way.contains(id));
    let offered = |(id, w): (WordId, &Word)| OfferedWord { id, letters: Counts::of(&w.text).letters().collect() };
    let words = game.board.words_in_play().filter(on_offer).map(offered).collect();
    OfferView { word: &choice.word, words, ways }
}

#[cfg(test)]
mod tests {
    use crate::tools::Tools;
    use super::*;

    fn test_room(tx: mpsc::Sender<Cmd>) -> Room {
        let words = Arc::new(WordList::embedded());
        let bait = Arc::new(Bait::new(words.entries().iter()));
        Room::new("TEST".into(), words, bait, tx, StdRng::seed_from_u64(1))
    }

    #[tokio::test]
    async fn added_words_count_in_the_next_game_and_leave_the_last_one_alone() {
        let (tx, _rx) = mpsc::channel(64);
        let mut room = test_room(tx);
        let (out, _states) = mpsc::channel(64);
        let ann = room.join("Ann", None, out.clone()).unwrap().player;
        let bob = room.join("Bob", None, out).unwrap().player;
        let add = |room: &mut Room, player, text: &str| room.message(player, ClientMsg::AddedWords { text: text.into() });
        add(&mut room, bob, "blorp");
        add(&mut room, ann, "yeet, yeety");
        room.start();
        room.game.as_mut().unwrap().put_in_pot("yeetyblorp");
        assert!(matches!(room.claim(bob, "blorp"), Err(Reject::NotAWord)), "only the host adds words");
        add(&mut room, ann, "blorp");
        assert!(room.claim(bob, "yeet").is_ok(), "the list can't change during a game");
        assert!(room.state(None).added_words.is_none());

        let now = room.now();
        room.game.as_mut().unwrap().finish(now);
        add(&mut room, ann, "blorp");
        assert!(room.dict.contains("yeet") && !room.dict.contains("blorp"), "the results are about the last game");
        room.start();
        assert!(!room.dict.contains("yeet") && room.dict.contains("blorp"));
    }

    /// Ann gets every tool, and Bob a curse.
    #[tokio::test]
    async fn tools_show_what_they_should_to_the_right_player() {
        let (tx, mut rx) = mpsc::channel(8);
        let mut room = test_room(tx);
        let (out, _states) = mpsc::channel(64);
        let ann = room.join("Ann", None, out.clone()).unwrap().player;
        let (out, mut to_bob) = mpsc::channel(64);
        let bob = room.join("Bob", None, out).unwrap().player;
        room.config.party = true;
        room.start();
        let g = room.game.as_mut().unwrap();
        g.lift_curses();
        g.put_in_pot("care");
        g.call(bob, "care", 0, &room.dict).unwrap();
        g.put_in_pot("sq");
        Tool::ALL.into_iter().for_each(|t| g.give_tool(ann, t, 36));
        let next = g.next_tile().unwrap();
        room.board_changed();
        let finds = rx.recv().await.unwrap();
        room.handle(finds);

        let view = |room: &Room, p| serde_json::to_value(room.state(Some(p)).game.unwrap()).unwrap();
        let tool = |v: &serde_json::Value, name: &str| {
            v["tools"].as_array().unwrap().iter().find(|t| t["tool"] == name).cloned().unwrap()
        };
        let seen = view(&room, ann);
        let care = room.game.as_ref().unwrap().board.in_play[0];
        assert_eq!(tool(&seen, "spyglass")["next"], next.to_string());
        assert_eq!(tool(&seen, "spyglass")["tiles"], 36);
        let bounty = &tool(&seen, "bounty_license")["bounties"][0];
        assert_eq!((&bounty["word"], &bounty["letters"], &bounty["ready"]), (&care.0.into(), &serde_json::json!(["s"]), &true.into()));
        let map = &tool(&seen, "treasure_map")["map"];
        assert_eq!((&map["length"], &map["words"]), (&5.into(), &serde_json::json!([care])), "{map}");
        let s = seen["pot"].as_array().unwrap().iter().find(|t| t["letter"] == "s").unwrap()["id"].clone();
        assert_eq!(map["tiles"], serde_json::json!([s]));
        // The path goes from one of the marked tiles to another: the word's first and last letter.
        let used: Vec<&serde_json::Value> = [&seen["pot"], &seen["words"][0]["tiles"]].iter().flat_map(|l| l.as_array().unwrap()).collect();
        let letter = |id: &serde_json::Value| &used.iter().find(|t| t["id"] == *id).unwrap()["letter"];
        assert_eq!((letter(&map["opening"][0]["id"]), letter(&map["end"]["id"])), (&map["opening"][0]["letter"], &map["end"]["letter"]), "{map}");
        assert_ne!(map["opening"][0], map["end"]);

        // Everyone knows which tools Ann has, but not what they show.
        let bobs = view(&room, bob);
        assert_eq!((&bobs["curses"], &bobs["tools"]), (&serde_json::json!([]), &serde_json::json!([])));
        assert_eq!(bobs["holders"].as_array().unwrap().len(), 3);
        assert_eq!(bobs["holders"], seen["holders"]);

        // A refusal doesn't spell out a word that is hidden in Fog.
        let g = room.game.as_mut().unwrap();
        g.put_in_pot("dog");
        g.call(ann, "dog", 0, &room.dict).unwrap();
        g.put_in_pot("foxs");
        g.call(bob, "fox", 0, &room.dict).unwrap();
        let fog = g.board.words_in_play().next().unwrap().1.tiles[0];
        g.board.tiles[fog].curse = Some(Curse::Fog);
        while to_bob.try_recv().is_ok() {}
        room.message(bob, ClientMsg::Claim { word: "dogs".into() });
        let refusal = to_bob.try_recv().unwrap();
        assert!(refusal.contains("blocked_form") && refusal.contains("???") && !refusal.contains("\"dog\""), "{refusal}");
    }

    /// A new tool stops the game until every person has read about it. Bots don't need to.
    #[tokio::test(start_paused = true)]
    async fn play_goes_on_once_everyone_is_ready() {
        let (tx, _rx) = mpsc::channel(4096);
        let mut room = test_room(tx);
        let join = |room: &mut Room, name| {
            let (out, states) = mpsc::channel(4096);
            (room.join(name, None, out).unwrap().player, states)
        };
        let (ann, _a) = join(&mut room, "Ann");
        let (bob, _b) = join(&mut room, "Bob");
        room.add_player("Bess", Some(Level::Easy));
        room.config = Config { party: true, curses: vec![], ..Config::default() };
        room.start();
        let g = room.game.as_mut().unwrap();
        g.put_in_pot("zebra");
        g.call(ann, "zebra", 0, &room.dict).unwrap();
        while room.game.as_ref().unwrap().drawn() < 36 {
            tokio::time::sleep(Duration::from_millis(500)).await;
            room.tick();
        }
        let pause = |room: &Room| serde_json::to_value(room.state(Some(bob)).game.unwrap().pause).unwrap();
        let turn_left = |room: &Room| room.state(None).game.unwrap().ms_left;
        assert_eq!((&pause(&room)["kind"], &pause(&room)["ms_left"]), (&"award".into(), &30_000.into()));
        let fish_at = room.players[2].bot.as_ref().unwrap().fish_at;
        assert!(fish_at == NEVER || fish_at > room.now() + 30_000, "bots wait too");
        tokio::time::sleep(Duration::from_secs(4)).await;
        assert_eq!(turn_left(&room), 10_000, "the clock stands still");
        room.ready(ann);
        room.ready(ann);
        assert_eq!((&pause(&room)["ms_left"], &pause(&room)["ready"]), (&26_000.into(), &serde_json::json!([ann])));
        room.ready(bob);
        assert!(pause(&room).is_null());
        let g = room.game.as_ref().unwrap();
        assert_eq!(g.clock.deadline(), room.now() + 10_000);
        let after = room.players[2].bot.as_ref().unwrap().fish_at;
        assert!(after == fish_at || after == fish_at - 26_000);
        room.ready(bob);
        assert_eq!(room.game.as_ref().unwrap().clock.deadline(), room.now() + 10_000, "only once");
    }

    /// Ann got a tool, and Bob is slow to read about it.
    struct Announcement {
        room: Room,
        bob: Seat,
        to_ann: mpsc::Receiver<Utf8Bytes>,
        _to_bob: mpsc::Receiver<Utf8Bytes>,
        _ideas: mpsc::Receiver<Cmd>,
    }

    impl Announcement {
        fn new() -> Self {
            let (tx, _ideas) = mpsc::channel(4096);
            let mut room = test_room(tx);
            let mut join = |name| {
                let (out, inbox) = mpsc::channel(4096);
                (room.join(name, None, out).unwrap(), inbox)
            };
            let ((ann, to_ann), (bob, _to_bob)) = (join("Ann"), join("Bob"));
            room.config = Config { party: true, curses: vec![], ..Config::default() };
            room.start();
            let now = room.now();
            let why = PauseReason::Award { crew: Crew::under(ann.player), tool: Tool::Spyglass, ready: vec![] };
            room.game.as_mut().unwrap().clock.pause(why, Duration::from_secs(30), now);
            room.ready(ann.player);
            Self { room, bob, to_ann, _to_bob, _ideas }
        }

        fn paused(&self) -> bool {
            self.room.state(None).game.unwrap().pause.is_some()
        }
    }

    #[tokio::test(start_paused = true)]
    async fn nobody_waits_for_a_reader_who_is_gone() {
        for leaves in [false, true] {
            let mut t = Announcement::new();
            assert!(t.paused());
            match leaves {
                true => t.room.message(t.bob.player, ClientMsg::Leave),
                false => t.room.handle(Cmd::Gone { seat: t.bob }),
            }
            assert!(!t.paused());
        }
    }

    #[tokio::test(start_paused = true)]
    async fn everyone_is_told_when_a_pause_runs_out() {
        let mut t = Announcement::new();
        t.room.publish();
        while t.to_ann.try_recv().is_ok() {}
        assert_eq!(t.room.next_wake(), t.room.now() + 30_000);
        tokio::time::sleep(Duration::from_secs(30)).await;
        t.room.tick();
        t.room.publish();
        let state: serde_json::Value = serde_json::from_str(&t.to_ann.try_recv().unwrap()).unwrap();
        assert!(state["game"]["pause"].is_null());
        assert_eq!((&state["game"]["ms_left"], &state["game"]["tiles_left"]), (&10_000.into(), &144.into()));
    }

    /// Ann has a Spyglass until the fifth tile, when the next tool is due. Bob fishes first.
    struct Lookout {
        room: Room,
        ann: PlayerId,
        bob: PlayerId,
        to_ann: mpsc::Receiver<Utf8Bytes>,
        to_bob: mpsc::Receiver<Utf8Bytes>,
        _ideas: mpsc::Receiver<Cmd>,
    }

    impl Lookout {
        fn new(tiles: &str, pot: &str) -> Self {
            let (tx, _ideas) = mpsc::channel(4096);
            let mut room = test_room(tx);
            let mut join = |name| {
                let (out, inbox) = mpsc::channel(4096);
                (room.join(name, None, out).unwrap().player, inbox)
            };
            let ((ann, to_ann), (bob, to_bob)) = (join("Ann"), join("Bob"));
            let config = Config { party: true, curses: vec![], ..Config::default() };
            let mut g = Game::stacked(config, &[bob, ann], &format!("{tiles:z<20}"), 1, 0);
            g.give_tool(ann, Tool::Spyglass, 5);
            g.put_in_pot(pot);
            room.game = Some(g);
            Self { room, ann, bob, to_ann, to_bob, _ideas }
        }

        fn game(&mut self) -> &mut Game {
            self.room.game.as_mut().unwrap()
        }

        fn fish(&mut self) {
            let g = self.game();
            let events = g.tick(g.clock.deadline());
            self.room.game_events(events);
        }

        /// Put Rum on the loose tile with the first letter of `word`.
        fn rum(&mut self, word: &str) {
            let g = self.game();
            let id = *g.board.pot.iter().find(|&&t| word.starts_with(char::from(g.board.tiles[t].letter))).unwrap();
            g.board.tiles[id].curse = Some(Curse::Rum);
        }

        fn queued(&self) -> Option<&str> {
            self.room.game.as_ref().unwrap().queued(self.ann).map(|q| &*q.word)
        }

        fn owner(&self, word: &str) -> Option<PlayerId> {
            self.room.game.as_ref().unwrap().board.words_in_play().find(|(_, w)| w.text == word).map(|(_, w)| w.owner)
        }

        /// The refusals that Ann and Bob have been sent since last time.
        fn refusals(&mut self) -> [Vec<String>; 2] {
            [&mut self.to_ann, &mut self.to_bob].map(|inbox| {
                let all = std::iter::from_fn(|| inbox.try_recv().ok()).map(|m| m.to_string());
                all.filter(|m| m.contains(r#""t":"reject""#)).collect()
            })
        }
    }

    #[tokio::test]
    async fn a_word_can_wait_for_the_tile_in_the_spyglass() {
        let mut t = Lookout::new("s", "care");
        let (ann, bob) = (t.ann, t.bob);
        t.room.claim(bob, "care").unwrap();
        // Only with a Spyglass, and only if the next tile will do.
        assert_eq!(t.room.claim(bob, "scare"), Err(Reject::MissingLetters));
        assert_eq!(t.room.claim(ann, "cream"), Err(Reject::MissingLetters));
        assert_eq!(t.room.claim(ann, "cares"), Err(Reject::BlockedForm { word: "care".into() }));
        assert_eq!(t.queued(), None);
        t.room.claim(ann, "scare").unwrap();
        assert_eq!((t.queued(), t.owner("scare")), (Some("scare"), None));
        t.room.message(ann, ClientMsg::Unqueue);
        assert_eq!(t.queued(), None);

        // The latest one counts, and a call that fails leaves it alone.
        t.room.claim(ann, "races").unwrap();
        t.room.claim(ann, "scare").unwrap();
        t.room.claim(ann, "cream").unwrap_err();
        // It's a secret.
        let sees = |t: &Lookout, p| serde_json::to_string(&t.room.state(Some(p))).unwrap().contains("scare");
        assert_eq!((sees(&t, ann), sees(&t, bob)), (true, false));

        // It's taken along with the tile, and Ann fishes next.
        t.room.events.clear();
        t.fish();
        assert_eq!((t.owner("scare"), t.queued()), (Some(ann), None));
        assert!(matches!(t.room.events[..], [RoomEvent::Game(Event::Fish { .. }), RoomEvent::Game(Event::Claim(_))]));
        assert_eq!(t.game().current(), Some(ann));
        assert_eq!(t.refusals(), [vec![], vec![]] as [Vec<String>; 2]);
    }

    /// Ann and Bob have TIE each, and Cat can make WHITE from either. Bess is a bot.
    struct Dilemma {
        room: Room,
        ann: PlayerId,
        bob: PlayerId,
        cat: Seat,
        _inboxes: Vec<mpsc::Receiver<Utf8Bytes>>,
        _ideas: mpsc::Receiver<Cmd>,
    }

    impl Dilemma {
        fn new(config: Config) -> Self {
            let (tx, _ideas) = mpsc::channel(4096);
            let mut room = test_room(tx);
            let mut join = |name| {
                let (out, inbox) = mpsc::channel(4096);
                (room.join(name, None, out).unwrap(), inbox)
            };
            let ((ann, a), (bob, b), (cat, c)) = (join("Ann"), join("Bob"), join("Cat"));
            room.add_player("Bess", Some(Level::Easy));
            room.config = config;
            room.start();
            let now = room.now();
            let g = room.game.as_mut().unwrap();
            g.lift_curses();
            g.put_in_pot("tie");
            g.call(ann.player, "tie", now, &room.dict).unwrap();
            // Bob is ahead, so he is the one to rob.
            g.put_in_pot("tiedog");
            g.call(bob.player, "tie", now, &room.dict).unwrap();
            g.call(bob.player, "dog", now, &room.dict).unwrap();
            g.put_in_pot("wh");
            Self { room, ann: ann.player, bob: bob.player, cat, _inboxes: vec![a, b, c], _ideas }
        }

        fn pause(&self, viewer: PlayerId) -> serde_json::Value {
            serde_json::to_value(self.room.state(Some(viewer)).game.unwrap().pause).unwrap()
        }

        fn claim(&mut self, word: &str) {
            self.room.message(self.cat.player, ClientMsg::Claim { word: word.into() });
        }

        fn choose(&mut self, player: PlayerId, way: usize) {
            self.room.message(player, ClientMsg::Choose { way });
        }

        /// The letters of Ann, Bob and Cat.
        fn scores(&self) -> [usize; 3] {
            [self.ann, self.bob, self.cat.player].map(|p| self.room.game.as_ref().unwrap().board.score(p))
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_caller_chooses_whom_to_rob() {
        for (way, scores) in [(0, [3, 3, 5]), (1, [0, 6, 5])] {
            let mut t = Dilemma::new(Config::default());
            t.claim("white");
            assert_eq!(t.scores(), [3, 6, 0], "nothing is taken yet");
            assert_eq!(t.pause(t.cat.player)["offer"]["ways"], serde_json::json!([[1], [0]]), "Bob's TIE, then Ann's");
            assert_eq!((&t.pause(t.ann)["player"], &t.pause(t.ann)["offer"]), (&t.cat.player.0.into(), &serde_json::Value::Null));

            // It's nobody else's choice, and nobody can get in between.
            t.choose(t.ann, way);
            t.choose(t.cat.player, 2);
            assert_eq!(t.room.claim(t.ann, "tie"), Err(Reject::Paused));
            assert_eq!(t.scores(), [3, 6, 0]);

            tokio::time::sleep(Duration::from_secs(4)).await;
            t.choose(t.cat.player, way);
            assert_eq!(t.scores(), scores);
            let g = t.room.game.as_ref().unwrap();
            assert_eq!((g.clock.is_paused(t.room.now()), g.clock.deadline()), (false, t.room.now() + 10_000));
            assert_eq!(g.current(), Some(t.cat.player));
            t.choose(t.cat.player, 0);
            assert_eq!(t.scores(), scores, "only once");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_best_way_is_taken_when_time_runs_out() {
        // Even if a late choice is the first thing to arrive after that.
        for late in [false, true] {
            let mut t = Dilemma::new(Config::default());
            t.claim("white");
            assert!(t.room.next_wake() <= t.room.now() + ms(CHOICE_PAUSE));
            tokio::time::sleep(CHOICE_PAUSE).await;
            match late {
                true => t.room.handle(Cmd::Msg { seat: t.cat, msg: ClientMsg::Choose { way: 1 } }),
                false => drop(t.room.tick()),
            }
            assert_eq!(t.scores(), [3, 3, 5]);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_choice_goes_with_whoever_leaves() {
        let mut t = Dilemma::new(Config::default());
        t.claim("white");
        t.room.message(t.cat.player, ClientMsg::Leave);
        assert!(t.pause(t.ann).is_null());
        assert_eq!(t.scores(), [3, 6, 0]);
    }

    #[tokio::test]
    async fn a_bot_never_stops_the_game_to_choose() {
        let mut t = Dilemma::new(Config::default());
        t.room.claim(t.room.players[3].id, "white").unwrap();
        assert!(t.pause(t.cat.player).is_null());
        assert_eq!(t.scores(), [3, 3, 0]);
    }

    #[tokio::test]
    async fn equal_words_of_one_player_are_a_choice_only_if_they_may_be_cursed() {
        // Bob has DOG twice, and Cat makes GODS from either.
        let two_dogs = |config| {
            let mut t = Dilemma::new(config);
            t.room.game.as_mut().unwrap().put_in_pot("dog");
            t.room.claim(t.bob, "dog").unwrap();
            t.room.game.as_mut().unwrap().put_in_pot("s");
            t.claim("gods");
            t
        };
        let t = two_dogs(Config::default());
        assert!(t.pause(t.cat.player).is_null());
        assert_eq!(t.scores(), [3, 6, 4]);
        let t = two_dogs(Config { party: true, ..Config::default() });
        assert_eq!(t.pause(t.cat.player)["kind"], "choice");
    }

    #[tokio::test]
    async fn leaving_words_alone_is_a_choice_too() {
        let mut t = Dilemma::new(Config::default());
        t.room.game.as_mut().unwrap().put_in_pot("dogs");
        t.claim("gods");
        assert_eq!(t.pause(t.cat.player)["kind"], "choice", "Bob's DOG, or only loose tiles");
    }

    #[tokio::test]
    async fn a_choice_tells_the_letters_of_words_in_the_fog() {
        let mut t = Dilemma::new(Config { party: true, ..Config::default() });
        let cat = t.cat.player;
        let g = t.room.game.as_mut().unwrap();
        g.put_in_pot("fox");
        g.call(cat, "fox", 0, &t.room.dict).unwrap();
        let tile = g.board.words_in_play().last().unwrap().1.tiles[0];
        g.board.tiles[tile].curse = Some(Curse::Fog);
        let hidden = g.fogged(cat);
        assert_eq!(hidden.len(), 1, "Ann's TIE, the oldest");
        t.claim("white");
        assert_eq!(t.pause(cat)["offer"]["words"][0], serde_json::json!({ "id": hidden[0], "letters": "eit" }));
        let game = serde_json::to_value(t.room.state(Some(cat)).game.unwrap()).unwrap();
        let word = game["words"].as_array().unwrap().iter().find(|w| w["id"] == hidden[0].0).unwrap();
        assert!(word["tiles"].as_array().unwrap().iter().all(|t| t["letter"] == "?"), "but it stays hidden on the board");
        assert!(t.pause(t.ann)["offer"].is_null());
    }

    #[tokio::test(start_paused = true)]
    async fn a_waiting_word_can_be_a_choice_too() {
        let mut t = Lookout::new("h", "tie");
        let (ann, bob) = (t.ann, t.bob);
        t.room.claim(bob, "tie").unwrap();
        t.game().put_in_pot("tiew");
        t.game().config.curses = vec![Curse::Ballast];
        t.room.claim(ann, "white").unwrap();
        assert_eq!(t.queued(), Some("white"));
        t.fish();
        assert_eq!(t.owner("white"), None);
        assert_eq!(t.room.pending_choice().unwrap().plans.len(), 2);
        t.room.message(ann, ClientMsg::Choose { way: 1 });
        assert_eq!((t.owner("white"), t.owner("tie")), (Some(ann), Some(bob)), "made from loose tiles");
    }

    #[tokio::test]
    async fn a_waiting_word_is_dropped_once_it_cant_be_made() {
        let mut t = Lookout::new("m", "tea");
        let (ann, bob) = (t.ann, t.bob);
        t.room.claim(ann, "team").unwrap();
        t.room.claim(bob, "tea").unwrap();
        assert_eq!(t.queued(), Some("team"), "it can be stolen from TEA instead");
        t.game().put_in_pot("r");
        t.room.claim(bob, "tear").unwrap();
        assert_eq!(t.queued(), None);
        let [told, others] = t.refusals();
        assert!(told.len() == 1 && told[0].contains("too_late") && told[0].contains(r#""queued":true"#), "{told:?}");
        assert!(others.is_empty());

        // Making the word some other way is no reason to complain.
        t.game().put_in_pot("ra");
        t.room.claim(ann, "ram").unwrap();
        assert_eq!(t.queued(), Some("ram"));
        t.game().put_in_pot("m");
        t.room.claim(ann, "ram").unwrap();
        assert_eq!((t.owner("ram"), t.queued()), (Some(ann), None));
        assert_eq!(t.refusals()[0].len(), 0);
    }

    #[tokio::test]
    async fn the_last_tile_in_the_spyglass_counts_too() {
        let mut t = Lookout::new("vvvvd", "zebrasog");
        let (ann, bob) = (t.ann, t.bob);
        t.room.claim(bob, "zebras").unwrap();
        (0..4).for_each(|_| t.fish());
        t.room.claim(ann, "dog").unwrap();
        t.fish();
        // The game has stopped to announce the next tool, and Ann no longer has a Spyglass.
        let now = t.room.now();
        assert!(t.game().clock.is_paused(now) && !t.game().has_tool(ann, Tool::Spyglass));
        assert_eq!((t.owner("dog"), t.queued()), (Some(ann), None));
        let deadline = t.game().clock.deadline();
        assert!(deadline > now + 35_000, "a full turn after the pause");
    }

    /// The tile in the Spyglass comes up while Ann sleeps off her Rum.
    #[tokio::test]
    async fn a_word_with_the_next_tile_sleeps_with_its_player() {
        let mut t = Lookout::new("mvv", "teahip");
        let ann = t.ann;
        t.room.claim(ann, "team").unwrap();
        t.rum("hip");
        t.room.claim(ann, "hip").unwrap();
        t.fish();
        t.fish();
        assert_eq!((t.queued(), t.owner("team")), (Some("team"), None));
        t.fish();
        assert_eq!((t.queued(), t.owner("team")), (None, Some(ann)));
        assert_eq!(t.refusals()[0].len(), 0);
    }

    /// Bob has HIP, which has rum on it, so he's asleep. He has no tools.
    fn bob_asleep(tiles: &str, pot: &str) -> Lookout {
        let mut t = Lookout::new(tiles, &format!("hip{pot}"));
        let bob = t.bob;
        t.rum("hip");
        t.room.claim(bob, "hip").unwrap();
        assert!(t.game().asleep(bob).is_some());
        t
    }

    fn waits_for_bob(t: &Lookout) -> Option<&str> {
        t.room.game.as_ref().unwrap().queued(t.bob).map(|q| &*q.word)
    }

    #[tokio::test]
    async fn a_word_called_asleep_is_taken_on_waking() {
        let mut t = bob_asleep("vsv", "careyurt");
        let bob = t.bob;
        t.room.claim(bob, "yurt").unwrap();
        t.room.claim(bob, "care").unwrap();
        assert_eq!((waits_for_bob(&t), t.owner("care")), (Some("care"), None), "the latest one counts");
        let sees = |t: &Lookout, p| serde_json::to_string(&t.room.state(Some(p))).unwrap().contains(r#""queued":{"word":"care","letters":[],"tool":null}"#);
        assert_eq!((sees(&t, bob), sees(&t, t.ann)), (true, false), "it's a secret");
        t.fish();
        assert_eq!(t.room.claim(bob, "scare"), Err(Reject::MissingLetters), "the S isn't there yet, and Bob can't see it coming");
        t.fish();
        t.room.claim(bob, "scare").unwrap();
        t.fish();
        assert_eq!((waits_for_bob(&t), t.owner("scare")), (None, Some(bob)));
        assert!(t.game().asleep(bob).is_some(), "and that puts him back to sleep");
        assert_eq!(t.refusals(), [vec![], vec![]] as [Vec<String>; 2]);
    }

    #[tokio::test]
    async fn someone_elses_word_wakes_whoever_has_one_waiting() {
        let mut t = bob_asleep("", "caredog");
        t.room.claim(t.bob, "care").unwrap();
        t.room.claim(t.ann, "dog").unwrap();
        assert_eq!(t.owner("care"), Some(t.bob));

        // But not if it used the letters.
        let mut t = bob_asleep("", "care");
        t.room.claim(t.bob, "care").unwrap();
        t.room.claim(t.ann, "race").unwrap();
        assert_eq!((waits_for_bob(&t), t.owner("race")), (None, Some(t.ann)));
        let told = &t.refusals()[1];
        assert!(told.len() == 1 && told[0].contains("too_late") && told[0].contains(r#""queued":true"#), "{told:?}");
    }

    #[tokio::test]
    async fn a_word_called_asleep_is_dropped_once_it_cant_be_made() {
        // Two stacks, so one word doesn't wake him.
        let mut t = bob_asleep("", "caredog");
        let bob = t.bob;
        let hip = t.game().board.in_play[0];
        t.game().curse(hip, Curse::Rum);
        t.room.claim(bob, "care").unwrap();
        t.room.claim(t.ann, "race").unwrap();
        assert!(t.game().asleep(bob).is_some());
        assert_eq!(waits_for_bob(&t), None);
        assert!(t.refusals()[1][0].contains("too_late"));
        // A word that can't be made is refused right away, for what's wrong with it.
        assert_eq!(t.room.claim(bob, "zebra"), Err(Reject::MissingLetters));
        assert_eq!(t.room.claim(bob, "races"), Err(Reject::MissingLetters));
        assert_eq!(t.room.claim(bob, "qqq"), Err(Reject::NotAWord));
        assert_eq!(t.room.claim(bob, "phi"), Err(Reject::OnlyRearranged { word: "hip".into() }));
        // Nothing is left waiting when the game is over.
        t.room.claim(bob, "dog").unwrap();
        let events = t.game().finish(1);
        t.room.game_events(events);
        assert_eq!((waits_for_bob(&t), t.owner("dog")), (None, None));
        assert_eq!(t.refusals()[1].len(), 0);
    }

    /// Ann has a Bounty License, and Bob has CARE with a bounty on it.
    fn bounty_on_care(tiles: &str, pot: &str) -> Lookout {
        let mut t = Lookout::new(tiles, &format!("care{pot}"));
        let (ann, bob) = (t.ann, t.bob);
        t.game().party.as_mut().unwrap().tools = Tools::for_lesson(ann, 0);
        t.game().give_tool(ann, Tool::BountyLicense, 5);
        t.room.claim(bob, "care").unwrap();
        let word = t.game().board.in_play[0];
        let bounty = Bounty::new(word, "scare");
        t.room.finds.insert(Crew::under(ann), Finds { bounties: vec![bounty], ..Finds::default() });
        t
    }

    #[tokio::test]
    async fn a_steal_can_wait_for_its_letters() {
        let mut t = bounty_on_care("vvs", "");
        let (ann, bob) = (t.ann, t.bob);
        assert_eq!(t.room.claim(bob, "scare"), Err(Reject::MissingLetters), "only with a license");
        assert_eq!(t.room.claim(ann, "cream"), Err(Reject::MissingLetters), "there's no bounty for that");
        t.room.claim(ann, "cares").unwrap_err();
        assert_eq!(t.queued(), None);
        t.room.claim(ann, "races").unwrap();
        let sees = |t: &Lookout, p| serde_json::to_string(&t.room.state(Some(p))).unwrap().contains(r#""queued":{"word":"races","letters":["s"],"tool":"bounty_license"}"#);
        assert_eq!((sees(&t, ann), sees(&t, bob)), (true, false), "it's a secret");
        t.fish();
        t.fish();
        assert_eq!((t.queued(), t.owner("care")), (Some("races"), Some(bob)), "still waiting");
        t.fish();
        assert_eq!((t.queued(), t.owner("races"), t.owner("care")), (None, Some(ann), None));
        assert_eq!(t.refusals()[0].len(), 0);
    }

    #[tokio::test]
    async fn a_waiting_steal_is_dropped_with_a_reason() {
        // Bob makes something else of it.
        let mut t = bounty_on_care("vvs", "t");
        t.room.claim(t.ann, "scare").unwrap();
        t.room.claim(t.bob, "trace").unwrap();
        assert_eq!(t.queued(), None);
        assert!(t.refusals()[0][0].contains("too_late"));
        // The license runs out.
        let mut t = bounty_on_care("vvvvvs", "");
        t.room.claim(t.ann, "scare").unwrap();
        (0..5).for_each(|_| t.fish());
        assert_eq!(t.queued(), None);
        assert!(t.refusals()[0][0].contains("license_expired"));
        // There is no S to come.
        let mut t = bounty_on_care("vvvvv", "");
        t.room.claim(t.ann, "scare").unwrap_err();
    }

    /// The letters come up while Ann sleeps off her Rum. She takes the word when she wakes.
    #[tokio::test]
    async fn a_waiting_steal_sleeps_with_its_player() {
        let mut t = bounty_on_care("svv", "hipdog");
        let ann = t.ann;
        t.room.claim(ann, "scare").unwrap();
        t.rum("hip");
        t.room.claim(ann, "hip").unwrap();
        t.fish();
        t.fish();
        assert!(t.game().asleep(ann).is_some());
        assert_eq!(t.queued(), Some("scare"));
        t.room.claim(t.bob, "dog").unwrap();
        assert_eq!(t.owner("scare"), Some(ann), "without waiting for another tile");
        assert!(t.game().asleep(ann).is_some(), "and that puts her back to sleep");
    }

    #[tokio::test]
    async fn a_bounty_gives_away_a_letter_when_a_rival_uses_its_letters() {
        let mut t = bounty_on_care("vvs", "dogsunsitbus");
        let (ann, bob) = (t.ann, t.bob);
        let shown = |t: &Lookout| t.room.finds[&Crew::under(ann)].bounties[0].opening().to_string();
        t.room.claim(bob, "dog").unwrap();
        assert_eq!(shown(&t), "", "the S is still there");
        t.room.claim(bob, "sun").unwrap();
        assert_eq!(shown(&t), "", "there's another S");
        t.room.claim(ann, "sit").unwrap();
        t.room.claim(ann, "bus").unwrap();
        assert_eq!(shown(&t), "", "not for Ann's own words");
        t.game().put_in_pot("pet");
        t.room.claim(bob, "pet").unwrap();
        assert_eq!(shown(&t), "", "it couldn't be used before either");
        for (word, opening) in [("sea", "s"), ("sip", "sc"), ("sky", "sc")] {
            t.game().put_in_pot(word);
            t.room.claim(bob, word).unwrap();
            assert_eq!(shown(&t), opening, "no more than half");
        }
    }

    #[tokio::test]
    async fn the_map_keeps_its_letters_when_it_moves() {
        let mut t = Lookout::new("vv", "staredogpigsunfoxd");
        let (ann, bob) = (t.ann, t.bob);
        t.game().give_tool(ann, Tool::TreasureMap, 5);
        let lead_to = |t: &mut Lookout, word: &str| t.room.finds.entry(Crew::under(ann)).or_default().map.treasure = Some(word.into());
        let shown = |t: &Lookout| {
            let tools = serde_json::to_value(t.room.state(Some(ann)).game.unwrap().tools).unwrap();
            let map = tools.as_array().unwrap().iter().find(|t| t["tool"] == "treasure_map").unwrap();
            let opening = map["map"]["opening"].as_array().unwrap();
            opening.iter().map(|t| t["letter"].as_str().unwrap()).collect::<String>()
        };
        lead_to(&mut t, "stared");
        assert_eq!(shown(&t), "s");
        t.room.claim(bob, "dog").unwrap();
        t.fish();
        assert_eq!(shown(&t), "st", "only for a word");
        t.room.claim(ann, "pig").unwrap();
        t.room.claim(bob, "fox").unwrap();
        assert_eq!(shown(&t), "sta", "no more than half");
        lead_to(&mut t, "tundras");
        assert_eq!(shown(&t), "tun");
        // Once it's dug up, the next one starts over.
        t.room.claim(ann, "tundras").unwrap();
        t.game().put_in_pot("roads");
        lead_to(&mut t, "roads");
        assert_eq!(shown(&t), "r");
    }

    /// Ann and Bob are in a crew, against Cat.
    #[tokio::test]
    async fn a_crew_shares_what_it_knows() {
        let (tx, mut ideas) = mpsc::channel(64);
        let mut room = test_room(tx);
        let mut inboxes = vec![];
        let [ann, bob, cat] = ["Ann", "Bob", "Cat"].map(|name| {
            let (out, inbox) = mpsc::channel(64);
            inboxes.push(inbox);
            room.join(name, None, out).unwrap().player
        });
        for p in [ann, bob] {
            room.message(p, ClientMsg::Enlist { player: p, crew: Crew::under(ann) });
        }
        room.config = Config { party: true, ..Config::default() };
        room.start();
        let g = room.game.as_mut().unwrap();
        g.lift_curses();
        g.put_in_pot("dogstare");
        g.call(ann, "dog", 0, &room.dict).unwrap();
        let dog = g.board.in_play[0];
        g.curse(dog, Curse::Ballast);
        g.give_tool(ann, Tool::TreasureMap, 36);
        room.board_changed();
        let Cmd::Finds { crew, version, finds } = ideas.recv().await.unwrap() else { panic!("no finds") };
        assert_eq!(crew, Crew::under(ann));
        room.handle(Cmd::Finds { crew, version, finds });

        let view = |room: &Room, p| serde_json::to_value(room.state(Some(p)).game.unwrap()).unwrap();
        let [anns, bobs, cats] = [ann, bob, cat].map(|p| view(&room, p));
        assert_eq!(anns["tools"], bobs["tools"]);
        assert!(!bobs["tools"][0]["map"].is_null());
        assert_eq!(anns["marks"], bobs["marks"]);
        assert_eq!((bobs["marks"].as_array().unwrap().len(), &bobs["curses"]), (1, &serde_json::json!([])), "but Bob isn't cursed");
        assert_eq!((&cats["tools"], &cats["marks"]), (&serde_json::json!([]), &serde_json::json!([])));
        assert_eq!(cats["holders"].as_array().unwrap().len(), 2);

        // Bob digs up the treasure for both of them.
        let word = room.finds[&crew].map.treasure.clone().unwrap();
        let missed = |room: &Room, crew| room.missed_hints(room.game.as_ref().unwrap(), crew);
        assert_eq!(missed(&room, crew).iter().map(|h| (h.tool, &h.word)).collect::<Vec<_>>(), [(Tool::TreasureMap, &word)]);
        room.claim(bob, &word).unwrap();
        assert!(missed(&room, crew).iter().all(|h| h.word != word), "they found it");
        assert!(missed(&room, Crew::under(cat)).is_empty(), "she never had a tool");
        assert_eq!(room.game.as_ref().unwrap().tools(ann)[0].treasures, Some(2));
        // A crew wins together.
        room.message(ann, ClientMsg::EndGame);
        assert_eq!(room.players.iter().map(|p| p.wins).collect::<Vec<_>>(), [1, 1, 0]);
    }

    /// Whoever makes the word on the map, or any other word of the same letters, has found it.
    #[tokio::test]
    async fn words_from_the_map_are_counted() {
        let (tx, _rx) = mpsc::channel(4096);
        let mut room = test_room(tx);
        let (out, _states) = mpsc::channel(64);
        let ann = room.join("Ann", None, out).unwrap().player;
        room.config.party = true;
        room.start();
        let g = room.game.as_mut().unwrap();
        g.lift_curses();
        g.give_tool(ann, Tool::TreasureMap, 36);
        g.put_in_pot("staredogsaint");
        room.finds.insert(Crew::under(ann), Finds { map: Map::default().moved_to(Some("rates".into())), ..Finds::default() });
        room.claim(ann, "dog").unwrap();
        let left = |room: &Room| room.game.as_ref().unwrap().tools(ann).first().and_then(|t| t.treasures);
        assert_eq!(left(&room), Some(3), "not on the map");
        room.claim(ann, "stare").unwrap();
        assert_eq!(left(&room), Some(2));
        for left_after in [Some(1), None] {
            room.finds.insert(Crew::under(ann), Finds { map: Map::default().moved_to(Some("saint".into())), ..Finds::default() });
            room.game.as_mut().unwrap().put_in_pot("saint");
            room.claim(ann, "stain").unwrap();
            assert_eq!(left(&room), left_after);
        }
    }

    /// A lesson, and a way to let time go by in it.
    struct Class {
        room: Room,
        me: PlayerId,
        // What Ann is sent goes unread.
        _states: mpsc::Receiver<Utf8Bytes>,
        // Bots' ideas go nowhere, so that only the script and the test make moves.
        _ideas: mpsc::Receiver<Cmd>,
    }

    impl Class {
        fn new(lesson: Lesson) -> Self {
            let (tx, _ideas) = mpsc::channel(4096);
            let mut room = test_room(tx);
            let (out, _states) = mpsc::channel(4096);
            let me = room.join("Ann", None, out).unwrap().player;
            room.learn(lesson, me);
            Self { room, me, _states, _ideas }
        }

        fn say(&mut self, msg: ClientMsg) {
            self.room.message(self.me, msg);
            self.room.tick();
        }

        fn call(&mut self, word: &str) {
            let before = self.game().board.words.len();
            self.say(ClientMsg::Claim { word: word.into() });
            assert_eq!(self.game().board.words.len(), before + 1, "{word}");
        }

        /// The seconds go by, and whatever is due happens.
        async fn wait(&mut self, secs: u64) {
            for _ in 0..secs * 4 {
                tokio::time::sleep(Duration::from_millis(250)).await;
                self.room.tick();
            }
        }

        fn game(&self) -> &Game {
            self.room.game.as_ref().unwrap()
        }

        /// What's on screen: the kind of step, and which.
        fn step(&self) -> Option<(StepKind, &'static str)> {
            self.room.state(Some(self.me)).coach.unwrap().step.map(|s| (s.kind, s.id))
        }

        fn read(&mut self, id: &str) {
            assert_eq!(self.step(), Some((StepKind::Card, self.step().unwrap().1)));
            assert_eq!(self.step().unwrap().1, id);
            self.say(ClientMsg::Next);
        }

        fn put(&mut self, letters: &str) {
            self.room.game.as_mut().unwrap().put_in_pot(letters);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_first_lesson_takes_one_step_at_a_time() {
        use StepKind::*;
        let mut c = Class::new(Lesson::Basics);
        // Nothing happens until the card is read, however long that takes.
        c.wait(100).await;
        assert_eq!((c.step(), c.game().drawn()), (Some((Card, "welcome")), 0));
        c.say(ClientMsg::Fish);
        assert_eq!(c.game().drawn(), 0);
        c.read("welcome");
        c.wait(100).await;
        assert_eq!((c.step(), c.game().drawn()), (Some((Fish, "fish")), 0));
        c.say(ClientMsg::Fish);
        assert_eq!(c.step(), Some((Watch, "watch")));
        c.wait(3).await;
        assert_eq!((c.step(), c.game().drawn()), (Some((Fish, "fish")), 2));
        c.say(ClientMsg::Fish);
        c.wait(100).await;
        assert_eq!((c.step(), c.game().drawn()), (Some((Call, "first")), 3));
        assert!(c.room.state(None).game.unwrap().ms_left == 15_000, "the clock stands still");

        c.call("cat");
        for _ in 0..2 {
            c.say(ClientMsg::Fish);
            c.wait(4).await;
        }
        // The bot fished in between, and then took TEN.
        assert_eq!((c.step(), c.game().drawn()), (Some((Call, "steal")), 7));
        assert!(c.game().board.words_in_play().any(|(_, w)| w.text == "ten" && w.owner != c.me));
        c.call("newt");
        c.read("rules");
        c.say(ClientMsg::Fish);
        assert_eq!(c.step(), Some((Call, "build")));
        c.call("chat");
        // Gus helps himself to two words, and the player joins them.
        while c.step() != Some((Call, "fuse")) {
            c.say(ClientMsg::Fish);
            c.wait(2).await;
        }
        assert_eq!((c.game().drawn(), c.game().board.pot.len(), c.game().board.in_play.len()), (15, 0, 4));
        c.call("pirates");
        c.read("go");
        assert_eq!(c.step(), None);
        assert_eq!((c.game().drawn(), c.game().board.pot.len(), c.game().board.in_play.len()), (15, 0, 3));

        // From here on the clock runs.
        c.wait(14).await;
        assert_eq!(c.game().drawn(), 15);
        c.wait(2).await;
        assert_eq!(c.game().drawn(), 16);
    }

    #[tokio::test(start_paused = true)]
    async fn a_lesson_explains_things_when_they_come_up() {
        let mut c = Class::new(Lesson::Basics);
        c.room.coach.as_mut().unwrap().skip_script();
        c.room.carry_on();
        let bot = c.room.coach.as_ref().unwrap().bot;
        c.put("tea");
        c.call("tea");
        c.put("m");
        c.room.claim(bot, "team").unwrap();
        let drawn = c.game().drawn();
        c.wait(100).await;
        assert_eq!(c.game().drawn(), drawn, "held until it's read");
        c.read("robbed");
        c.put("s");
        c.call("steam");
        c.put("r");
        c.room.claim(bot, "stream").unwrap();
        assert_eq!(c.step(), None, "only once");
        let mut seen = vec![];
        while c.game().phase == Phase::Fishing {
            c.wait(1).await;
            if let Some((StepKind::Card, id)) = c.step() {
                seen.push(id);
                c.wait(100).await;
                c.say(ClientMsg::Next);
            }
        }
        assert_eq!(seen, ["last_call"]);
        c.wait(19).await;
        assert_eq!(c.game().phase, Phase::LastCall);
        c.wait(2).await;
        assert_eq!(c.game().phase, Phase::Over);
        assert!(!c.room.holding());

        // On to the other lesson, in the same room.
        c.say(ClientMsg::Learn { name: String::new(), lesson: Lesson::Party });
        assert_eq!(c.step(), Some((StepKind::Card, "party_welcome")));
        assert_eq!(c.room.players.len(), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn the_party_lesson_has_every_curse_and_tool() {
        let mut c = Class::new(Lesson::Party);
        c.read("party_welcome");
        c.say(ClientMsg::Fish);
        c.wait(3).await;
        c.say(ClientMsg::Fish);
        c.call("dog");
        assert_eq!((c.game().stacks(c.me, Curse::Rum), c.game().asleep(c.me).unwrap().words), (1, 1));
        c.read("curse");
        c.wait(1).await;
        c.say(ClientMsg::Fish);
        c.wait(3).await;
        let bot = c.room.coach.as_ref().unwrap().bot;
        assert_eq!((c.game().stacks(c.me, Curse::Rum), c.game().stacks(bot, Curse::Rum)), (0, 1), "GOLD took it along");
        c.read("party_go");

        let mut seen = vec![];
        let words = ["zebra", "quick", "jumpy"];
        let mut said = 0;
        while c.game().phase == Phase::Fishing {
            if let Some((StepKind::Card, id)) = c.step() {
                let note = c.room.coach.as_ref().unwrap().note().unwrap();
                match note {
                    Note::Cursed(_) => assert_eq!(id, "cursed"),
                    // Whoever is behind, tools are for the player.
                    Note::Equipped(tool) => assert!(id == "equipped" && c.game().has_tool(c.me, tool)),
                    Note::Event(_) => panic!("{note:?}"),
                }
                seen.push(note);
                c.wait(50).await;
                c.say(ClientMsg::Next);
            }
            if c.game().drawn() >= [10, 28, 99][said] && c.game().asleep(c.me).is_none() && c.step().is_none() {
                c.put(words[said]);
                c.call(words[said]);
                said += 1;
            }
            c.wait(1).await;
        }
        use Note::*;
        let all = [
            Cursed(Curse::Fog),
            Equipped(Tool::Spyglass),
            Cursed(Curse::Ballast),
            Equipped(Tool::BountyLicense),
            Equipped(Tool::TreasureMap),
        ];
        assert_eq!(seen, all);
    }

    #[tokio::test]
    async fn a_lesson_is_for_one() {
        let mut c = Class::new(Lesson::Basics);
        let (out, _states) = mpsc::channel(64);
        assert_eq!(c.room.join("Bob", None, out).unwrap_err(), ErrorKind::RoomFull);
        for msg in [ClientMsg::AddBot { level: Level::Hard }, ClientMsg::Config { config: Config::default() }] {
            c.say(msg);
        }
        assert_eq!((c.room.players.len(), c.game().config.tiles), (2, 60));
        for lesson in [Lesson::Basics, Lesson::Party] {
            assert_eq!(lesson.tiles().len(), 60);
            assert!(lesson.tiles().chars().all(|c| c.is_ascii_lowercase()));
        }
    }
}
