//! One task per room. It owns the game, so calls are judged strictly in the order they arrive.

use crate::advice::{self, Poster};
use crate::bot::{self, Idea, Level, Play};
use crate::dict::{counts, letters, Dictionary};
use crate::game::{Claim, Config, Event, Game, Phase, PlayerId, Reject, Tile, WordId};
use crate::hindsight::{self, Steal};
use crate::lesson::{Coach, Lesson, Step};
use crate::party::{how_known, Hex};
use crate::protocol::*;
use axum::extract::ws::Utf8Bytes;
use rand::{rngs::StdRng, seq::SliceRandom, Rng, SeedableRng};
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

pub const MAX_PLAYERS: usize = 8;
const MAX_ROOMS: usize = 200;
/// A disconnected player's turn is flipped for them after this long.
const ABSENT_FLIP_MS: u64 = 2000;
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
    Finds { player: PlayerId, version: u64, finds: Finds },
}

/// What a player's blessings have found for them.
#[derive(Clone, Default)]
pub struct Finds {
    /// The word the Treasure Map leads to.
    map: Option<String>,
    posters: Vec<Poster>,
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

pub struct Harbor {
    dict: Arc<Dictionary>,
    rooms: Mutex<HashMap<String, RoomHandle>>,
}

impl Harbor {
    pub fn new(dict: Arc<Dictionary>) -> Arc<Self> {
        Arc::new(Self { dict, rooms: Mutex::default() })
    }

    pub fn find(&self, code: &str) -> Option<RoomHandle> {
        self.rooms.lock().unwrap().get(&code.trim().to_ascii_uppercase()).cloned()
    }

    pub fn open(self: &Arc<Self>) -> Result<RoomHandle, ErrorKind> {
        // Consonants only, so codes never spell anything.
        const LETTERS: &[u8] = b"BCDFGHJKLMNPQRSTVWXZ";
        let mut rooms = self.rooms.lock().unwrap();
        if rooms.len() >= MAX_ROOMS {
            return Err(ErrorKind::TooManyRooms);
        }
        let mut rng = rand::thread_rng();
        let code = loop {
            let code: String = (0..4).map(|_| *LETTERS.choose(&mut rng).unwrap() as char).collect();
            if !rooms.contains_key(&code) {
                break code;
            }
        };
        let (tx, rx) = mpsc::channel(256);
        let handle = RoomHandle { code: code.clone(), tx: tx.clone() };
        rooms.insert(code.clone(), handle.clone());
        let harbor = self.clone();
        let room = Room::new(code.clone(), self.dict.clone(), tx);
        tokio::spawn(async move {
            // Run inside its own task so that even a panic removes the room from the list.
            let _ = tokio::spawn(room.run(rx)).await;
            harbor.rooms.lock().unwrap().remove(&code);
        });
        Ok(handle)
    }
}

// ---------------------------------------------------------------------------- the room

struct Player {
    id: PlayerId,
    name: String,
    token: String,
    flag: u8,
    conn: Option<(u64, Outbox)>,
    bot: Option<Bot>,
    left: bool,
    wins: u32,
}

struct Bot {
    level: Level,
    idea: Option<Plan>,
    flip_at: u64,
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
}

struct Room {
    code: String,
    dict: Arc<Dictionary>,
    tx: mpsc::Sender<Cmd>,
    started: Instant,
    rng: StdRng,
    config: Config,
    players: Vec<Player>,
    host: PlayerId,
    host_away_since: Option<u64>,
    empty_since: Option<u64>,
    game: Option<Game>,
    missed: Vec<Play>,
    /// Answers to "how could this have been stolen?", worked out once each.
    steals: HashMap<WordId, Vec<Steal>>,
    finds: HashMap<PlayerId, Finds>,
    /// Who is done reading about the latest blessing.
    ready: Vec<PlayerId>,
    /// This room is a lesson.
    coach: Option<Coach>,
    next_id: u64,
    /// Goes up whenever tiles move, so stale bot ideas can be told apart.
    version: u64,
    events: Vec<RoomEvent>,
    dirty: bool,
}

impl Room {
    fn new(code: String, dict: Arc<Dictionary>, tx: mpsc::Sender<Cmd>) -> Self {
        Self {
            code,
            dict,
            tx,
            started: Instant::now(),
            rng: StdRng::from_entropy(),
            config: Config::default(),
            players: vec![],
            host: 0,
            host_away_since: None,
            empty_since: Some(0),
            game: None,
            missed: vec![],
            steals: HashMap::new(),
            finds: HashMap::new(),
            ready: vec![],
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
        let id = self.fresh_id() as PlayerId;
        let token = new_token();
        let bot = bot.map(|level| Bot { level, idea: None, flip_at: NEVER });
        self.players.push(Player { id, name, token, flag, conn: None, bot, left: false, wins: 0 });
        if let Some(g) = self.game.as_mut().filter(|g| g.phase != Phase::Over) {
            g.add_player(id);
        }
        Some(id)
    }

    fn unique_name(&self, name: &str) -> String {
        let clean: String = name.chars().filter(|c| !c.is_control()).collect();
        let clean: String = clean.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(16).collect();
        let base = if clean.is_empty() { "Sailor".to_string() } else { clean };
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
                    g.add_player(id);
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
        if self.host == 0 || self.player(self.host).is_none() {
            self.host = id;
        }
        if self.host == id {
            self.host_away_since = None;
        }
        // The clock stood still while nobody was here.
        if let (Some(since), Some(g)) = (self.empty_since.take(), &mut self.game) {
            g.extend(now - since);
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
            Some(g) if g.turn_order().any(|p| p == id) => {
                g.remove_player(id, now);
                if let Some(p) = self.player(id) {
                    p.left = true;
                    p.conn = None;
                }
            }
            _ => self.players.retain(|p| p.id != id),
        }
        self.events.push(RoomEvent::People { kind: PeopleKind::Left, player: id });
        self.dirty = true;
        self.schedule_bot_flip();
        self.check_presence();
        if self.host == id {
            self.pass_host();
        }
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
                }
            }
            Cmd::Msg { seat, msg } if self.is_live(seat) => self.message(seat.player, msg),
            Cmd::Msg { .. } => {}
            Cmd::BotIdea { player, version, idea } => self.bot_idea(player, version, idea),
            Cmd::Finds { player, version, finds } => {
                if version == self.version {
                    self.finds.insert(player, finds);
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
            ClientMsg::Hint => self.hint(id),
            ClientMsg::Learn { lesson, .. } if self.coach.is_some() && !playing => self.learn(lesson, id),
            // First things first.
            ClientMsg::Flip if step.is_some_and(|s| !matches!(s, Some(Step::Flip(_)))) => {}
            ClientMsg::Claim { word } if step.is_some_and(|s| !matches!(s, Some(Step::Call(_)))) => {
                self.refuse(id, &word, Reject::Paused);
            }
            ClientMsg::Config { .. } | ClientMsg::AddBot { .. } | ClientMsg::Remove { .. } | ClientMsg::ToLobby
                if self.coach.is_some() => {}
            ClientMsg::Flip => {
                if let Some(events) = self.game.as_mut().and_then(|g| g.flip(id, now)) {
                    self.game_events(events);
                }
            }
            ClientMsg::Claim { word } => {
                if let Err(reason) = self.claim(id, &word) {
                    self.refuse(id, &word, reason);
                }
            }
            ClientMsg::Ready => self.ready(id),
            ClientMsg::Leave => self.vacate(id),
            ClientMsg::Steals { word } => self.explain(id, word),
            ClientMsg::Start if is_host && !playing => self.start(),
            ClientMsg::Config { config } if is_host && !playing => {
                self.config = config.clamped();
                self.dirty = true;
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
                        self.board_changed();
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
            ClientMsg::ToLobby if is_host && self.game.is_some() && !playing => {
                self.game = None;
                self.players.retain(|p| !p.left);
                self.dirty = true;
            }
            _ => {}
        }
    }

    fn start(&mut self) {
        let now = self.now();
        self.players.retain(|p| !p.left);
        let ids: Vec<PlayerId> = self.players.iter().map(|p| p.id).collect();
        self.game = Some(match &mut self.coach {
            Some(c) => {
                *c = Coach::new(c.lesson, c.player, c.bot);
                Game::lesson(c.lesson, c.player, c.bot, self.rng.gen(), now)
            }
            None => Game::new(self.config.clone(), &ids, self.rng.gen(), now),
        });
        self.missed.clear();
        self.steals.clear();
        self.finds.clear();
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
            (b.idea, b.flip_at) = (None, NEVER);
        }
        self.board_changed();
    }

    /// Help the player find a word, or tell them more about the one they're looking for.
    fn hint(&mut self, id: PlayerId) {
        let (Some(coach), Some(game)) = (&self.coach, &self.game) else { return };
        if game.phase == Phase::Over || game.asleep_for(id) > 0 {
            return;
        }
        let known = coach.hint.clone().filter(|(word, _)| self.map(game, id, word).is_some());
        let hint = match known {
            Some((word, level)) => Some((word, (level + 1).min(3))),
            None => advice::hint(&self.dict, &game.sight(id), id).map(|word| (word, 1)),
        };
        let coach = self.coach.as_mut().unwrap();
        (coach.hint, coach.nudge) = (hint, false);
        self.dirty = true;
    }

    /// Do the bot's part of the script, and move on to the next step once this one is done.
    fn follow_script(&mut self) {
        let now = self.now();
        let (Some(coach), Some(game)) = (&mut self.coach, &mut self.game) else { return };
        let bot = coach.bot;
        let bots_move = match coach.step() {
            Some(Step::Flip(n)) if game.drawn >= n => {
                coach.advance();
                self.dirty = true;
                return self.follow_script();
            }
            Some(Step::Flip(_)) => game.current() == Some(bot),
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
                        let events = game.flip(bot, now).unwrap_or_default();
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
                Event::Claim(c) if c.player == me => {
                    (coach.idle, coach.nudge, coach.hint) = (0, false, None);
                    if let Some(&(from, hex)) = coach.lesson.curses().get(coach.cursed) {
                        if game.drawn >= from {
                            coach.cursed += 1;
                            game.curse(c.word_id, hex);
                            coach.explain_hex("cursed", hex);
                        }
                    }
                    if matches!(coach.step(), Some(Step::Call(_))) {
                        coach.advance();
                    }
                }
                Event::Claim(c) if c.took.iter().any(|w| w.owner == me) => {
                    let held = game.curses(me).filter(|(.., active)| *active).count();
                    coach.explain(if held < coach.held { "curse_taken" } else { "robbed" });
                }
                Event::Flip { .. } => {
                    coach.idle += 1;
                    if coach.lesson == Lesson::Basics && game.drawn >= 28 {
                        coach.explain("merge");
                    }
                }
                Event::Blessed { hex, .. } => coach.explain_hex("blessed", *hex),
                Event::LastCall => coach.explain("last_call"),
                _ => {}
            }
        }
        coach.held = game.curses(me).filter(|(.., active)| *active).count();
        coach.nudge = !coach.scripted()
            && coach.idle >= Coach::IDLE
            && coach.hint.is_none()
            && game.asleep_for(me) == 0
            && advice::hint(&self.dict, &game.sight(me), me).is_some();
    }

    fn claim(&mut self, id: PlayerId, word: &str) -> Result<(), Reject> {
        let now = self.now();
        let bot = self.player(id).is_some_and(|p| p.bot.is_some());
        let game = self.game.as_mut().ok_or(Reject::NotPlaying)?;
        let events = game.call(id, word, now, &self.dict)?;
        // Any word made of the marked letters will do. Bots don't look at the map, so all of theirs
        // count.
        let map = self.finds.get(&id).and_then(|f| f.map.as_ref());
        if bot || map.is_some_and(|m| counts(m) == counts(&word.to_ascii_lowercase())) {
            game.found_treasure(id);
        }
        self.game_events(events);
        Ok(())
    }

    /// Go on with the game as soon as everyone has read about the blessing.
    fn ready(&mut self, id: PlayerId) {
        let now = self.now();
        let Some(game) = self.game.as_mut().filter(|g| g.paused_for(now) > 0) else { return };
        if !self.ready.contains(&id) {
            self.ready.push(id);
        }
        self.dirty = true;
        if self.players.iter().filter(|p| p.conn.is_some()).all(|p| self.ready.contains(&p.id)) {
            let rest = game.resume(now);
            self.shift_bots(-(rest as i64));
        }
    }

    fn refuse(&mut self, id: PlayerId, word: &str, mut reason: Reject) {
        // A refusal names the word it is about, which may be one this player can't see.
        if let (Some(g), Reject::SameRoot { word } | Reject::OnlyRearranged { word }) = (&self.game, &mut reason) {
            hide(word, g, &g.fogged(id));
        }
        let word: String = word.chars().take(20).collect();
        if let Some((_, out)) = self.player(id).and_then(|p| p.conn.as_ref()) {
            send(out, &ServerMsg::Reject { word: &word, reason });
        }
    }

    fn explain(&mut self, id: PlayerId, word: WordId) {
        let Some(game) = self.game.as_ref().filter(|g| g.phase == Phase::Over) else { return };
        let dict = &self.dict;
        let steals = self.steals.entry(word).or_insert_with(|| hindsight::steals(game, dict, word, 3));
        if let Some((_, out)) = self.players.iter().find(|p| p.id == id).and_then(|p| p.conn.as_ref()) {
            send(out, &ServerMsg::Steals { word, steals });
        }
    }

    fn game_events(&mut self, events: Vec<Event>) {
        if events.is_empty() {
            return;
        }
        let over = events.contains(&Event::Over);
        let pause = self.game.as_ref().map_or(0, |g| g.paused_for(self.now()));
        if pause > 0 && events.iter().any(|e| matches!(e, Event::Blessed { .. })) {
            self.ready.clear();
            self.shift_bots(pause as i64);
        }
        self.teach(&events);
        self.events.extend(events.into_iter().map(RoomEvent::Game));
        if over {
            let game = self.game.as_ref().unwrap();
            self.missed = bot::missed(&self.dict, &game.board, &game.config);
            let winners: Vec<PlayerId> =
                game.standings().iter().filter(|s| s.rank == 1 && s.score > 0).map(|s| s.player).collect();
            self.players.iter_mut().filter(|p| winners.contains(&p.id)).for_each(|p| p.wins += 1);
        }
        self.board_changed();
    }

    /// Tiles moved: tell everyone and let the bots take another look.
    fn board_changed(&mut self) {
        let now = self.now();
        self.version += 1;
        self.dirty = true;
        self.schedule_bot_flip();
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
                if playing && !holding && b.idea.is_none() && game.asleep_for(p.id) == 0 {
                    thinkers.push((p.id, b.level.with_help(game.blessings(p.id)), game.sight(p.id)));
                }
            }
        }
        let mut watchers = vec![];
        self.finds.retain(|p, _| playing && !game.blessings(*p).is_empty());
        for p in self.players.iter().filter(|p| playing && !p.left && p.bot.is_none()) {
            let (map, poster) = (game.blessed(p.id, Hex::TreasureMap), game.blessed(p.id, Hex::WantedPoster));
            if map || poster {
                // What was found before stays up until the new finds are in.
                let was = self.finds.get(&p.id).cloned().unwrap_or_default();
                watchers.push((p.id, game.sight(p.id), game.to_come(p.id), was, map, poster));
            }
        }
        if thinkers.is_empty() && watchers.is_empty() {
            return;
        }
        let dict = self.dict.clone();
        let (tx, version) = (self.tx.clone(), self.version);
        tokio::task::spawn_blocking(move || {
            for (player, sight, to_come, was, map, poster) in watchers {
                let finds = Finds {
                    map: map.then(|| advice::treasure(&dict, &sight, player, was.map.as_deref())).flatten(),
                    posters: if poster { advice::wanted(&dict, &sight, &to_come, player, &was.posters) } else { vec![] },
                };
                let _ = tx.blocking_send(Cmd::Finds { player, version, finds });
            }
            for (player, level, sight) in thinkers {
                let idea = bot::look(&dict, &sight, player, level, &mut rand::thread_rng());
                let _ = tx.blocking_send(Cmd::BotIdea { player, version, idea });
            }
        });
    }

    // ------------------------------------------------------------------ bots

    fn bot_idea(&mut self, id: PlayerId, version: u64, idea: Option<Idea>) {
        // Ideas about an older board are dropped: a fresh look is already on its way.
        let (Some(idea), true) = (idea, version == self.version) else { return };
        let now = self.clock();
        if let Some(b) = self.player(id).and_then(|p| p.bot.as_mut()) {
            b.idea = Some(Plan { word: idea.word, spotted_at: now + idea.spotted_in, call_at: now + idea.called_in });
        }
    }

    /// Now, or when a pause is over.
    fn clock(&self) -> u64 {
        let now = self.now();
        now + self.game.as_ref().map_or(0, |g| g.paused_for(now))
    }

    /// The clock moved under the bots' plans.
    fn shift_bots(&mut self, ms: i64) {
        for b in self.players.iter_mut().filter_map(|p| p.bot.as_mut()) {
            if b.flip_at != NEVER {
                b.flip_at = b.flip_at.saturating_add_signed(ms);
            }
            if let Some(i) = &mut b.idea {
                i.spotted_at = i.spotted_at.saturating_add_signed(ms);
                i.call_at = i.call_at.saturating_add_signed(ms);
            }
        }
    }

    fn schedule_bot_flip(&mut self) {
        let now = self.clock();
        let current = self.game.as_ref().and_then(Game::current);
        for p in &mut self.players {
            if let Some(b) = &mut p.bot {
                if Some(p.id) != current {
                    b.flip_at = NEVER;
                } else if b.flip_at == NEVER {
                    b.flip_at = now + b.level.flip_delay(&mut self.rng);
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
            wake = wake.min(self.turn_deadline(g));
            for b in self.players.iter().filter(|p| !p.left).filter_map(|p| p.bot.as_ref()) {
                wake = wake.min(b.flip_at).min(b.idea.as_ref().map_or(NEVER, |i| i.call_at));
            }
        }
        wake
    }

    fn turn_deadline(&self, g: &Game) -> u64 {
        let absent = g.current().is_some_and(|c| self.players.iter().any(|p| p.id == c && !p.online()));
        let turn = g.config.flip_secs as u64 * 1000;
        if absent {
            g.deadline - turn + ABSENT_FLIP_MS.min(turn)
        } else {
            g.deadline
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
        // Bots first, so one that beats the clock by a hair isn't robbed by the tick.
        let due: Vec<(PlayerId, Option<String>, bool)> = self
            .players
            .iter_mut()
            .filter(|p| !p.left)
            .filter_map(|p| {
                let b = p.bot.as_mut()?;
                let word = b.idea.take_if(|i| i.call_at <= now).map(|i| i.word);
                let flip = b.flip_at <= now;
                (word.is_some() || flip).then_some((p.id, word, flip))
            })
            .collect();
        for (id, word, flip) in due {
            if let Some(word) = word {
                match self.claim(id, &word) {
                    Ok(()) => continue,
                    // Beaten to it. Look at the new board.
                    Err(_) => self.board_changed(),
                }
            }
            if flip {
                self.player(id).unwrap().bot.as_mut().unwrap().flip_at = NEVER;
                match self.game.as_mut().and_then(|g| g.flip(id, now)) {
                    Some(events) => self.game_events(events),
                    None => self.schedule_bot_flip(),
                }
            }
        }
        if let Some(g) = &self.game {
            if g.phase != Phase::Over && now >= self.turn_deadline(g) {
                let g = self.game.as_mut().unwrap();
                g.deadline = now;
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
        let down = self.game.as_ref().zip(viewer).map_or(vec![], |(g, v)| g.face_down(v));
        let game = self.game.as_ref().map(|g| {
            let over = g.phase == Phase::Over;
            let secs = if g.phase == Phase::LastCall { g.config.last_call_secs } else { g.config.flip_secs };
            let mark = |t: &Tile| g.party.as_ref()?.curse(t.id).map(|(hex, active)| (t.id, hex, active));
            let known = g.board.words.iter().filter(|w| over || Some(w.owner) == viewer).flat_map(|w| &w.tiles);
            let loose = g.board.pot.iter().filter(|_| over);
            GameView {
                phase: g.phase,
                current: g.current(),
                ms_left: match over {
                    true => 0,
                    false if self.holding() => secs as u64 * 1000,
                    false => g.deadline.saturating_sub(now),
                },
                ms_total: secs as u64 * 1000,
                paused: self.empty_since.is_some(),
                tiles_left: g.tiles_left(),
                pot: if down.is_empty() {
                    Cow::Borrowed(&g.board.pot[..])
                } else {
                    let turn = |t: &Tile| if down.contains(&t.id) { Tile { letter: '?', ..*t } } else { *t };
                    Cow::Owned(g.board.pot.iter().map(turn).collect())
                },
                words: g
                    .board
                    .words
                    .iter()
                    .map(|w| {
                        let hidden = fog.contains(&w.id);
                        let blank = |t: &Tile| Tile { letter: '?', ..*t };
                        let tiles = if hidden { Cow::Owned(w.tiles.iter().map(blank).collect()) } else { Cow::Borrowed(&w.tiles[..]) };
                        WordView { id: w.id, owner: w.owner, tiles, hidden }
                    })
                    .collect(),
                log: g.log[g.log.len().saturating_sub(LOG_ENTRIES)..].iter().map(|e| masked(e, g, &fog, &down)).collect(),
                claims: if over { &g.claims } else { &[] },
                marks: known.chain(loose).filter_map(mark).collect(),
                effects: viewer.map_or(vec![], |v| self.effects(g, v)),
                blessings: g
                    .turn_order()
                    .flat_map(|player| g.blessings(player).iter().map(move |b| (player, b)))
                    .map(|(player, b)| BlessingView { player, hex: b.hex, tiles: b.until - g.drawn })
                    .collect(),
                award: g.log.iter().rev().find_map(|e| match e {
                    Event::Blessed { player, hex } if g.paused_for(now) > 0 => {
                        Some(AwardView { player: *player, hex: *hex, ms_left: g.paused_for(now), ready: &self.ready })
                    }
                    _ => None,
                }),
                standings: over.then(|| g.standings()),
                missed: &self.missed,
            }
        });
        let events = match (&self.game, viewer) {
            (Some(g), Some(_)) => Cow::Owned(
                self.events
                    .iter()
                    .map(|e| match e {
                        RoomEvent::Game(e) => RoomEvent::Game(masked(e, g, &fog, &down)),
                        other => other.clone(),
                    })
                    .collect(),
            ),
            _ => Cow::Borrowed(&self.events[..]),
        };
        State {
            coach: self.coach.as_ref().map(|c| self.coach_view(c)),
            host: self.host,
            stage: match &self.game {
                None => Stage::Lobby,
                Some(g) if g.phase == Phase::Over => Stage::Over,
                Some(_) => Stage::Playing,
            },
            config: &self.config,
            players: self
                .players
                .iter()
                .map(|p| PlayerView {
                    id: p.id,
                    name: &p.name,
                    flag: p.flag,
                    bot: p.bot.as_ref().map(|b| b.level),
                    online: p.online(),
                    left: p.left,
                    score: self.game.as_ref().map_or(0, |g| g.board.score(p.id)),
                    wins: p.wins,
                })
                .collect(),
            game,
            events,
        }
    }

    fn coach_view(&self, c: &Coach) -> CoachView {
        let step = match (c.note(), c.step()) {
            _ if !self.holding() => None,
            (Some(n), _) => Some(StepView { kind: StepKind::Card, id: n.id, hex: n.hex }),
            (_, Some(step)) => {
                let bots_turn = self.game.as_ref().and_then(Game::current) == Some(c.bot);
                let (kind, id) = match step {
                    Step::Card(id) => (StepKind::Card, id),
                    Step::Flip(_) if !bots_turn => (StepKind::Flip, "flip"),
                    Step::Flip(_) | Step::Rob(_) => (StepKind::Watch, "watch"),
                    Step::Call(id) => (StepKind::Call, id),
                };
                Some(StepView { kind, id, hex: None })
            }
            _ => None,
        };
        let hint = c.hint.as_ref().zip(self.game.as_ref()).and_then(|((word, level), g)| {
            let map = self.map(g, c.player, word)?;
            Some(HintView {
                tiles: map.tiles,
                words: map.words,
                length: map.length,
                first: (*level >= 2).then_some(map.first),
                word: (*level >= 3).then(|| word.clone()),
            })
        });
        CoachView { lesson: c.lesson, step, hint, nudge: c.nudge }
    }

    /// What `player` holds, and what their blessings show them.
    fn effects(&self, g: &Game, player: PlayerId) -> Vec<EffectView> {
        let curses = Hex::CURSES.into_iter().filter_map(|hex| {
            let (stacks, dormant) = (g.stacks(player, hex), g.dormant(player, hex));
            (stacks + dormant > 0).then(|| EffectView {
                stacks,
                dormant,
                count: g.ballast(player).filter(|_| hex == Hex::Ballast),
                tiles: Some(g.asleep_for(player)).filter(|&n| hex == Hex::Rum && n > 0),
                ..EffectView::of(hex)
            })
        });
        let found = self.finds.get(&player);
        let blessings = g.blessings(player).iter().map(|b| {
            let view = EffectView { stacks: 1, tiles: Some(b.until - g.drawn), count: b.treasures, ..EffectView::of(b.hex) };
            match (b.hex, found) {
                (Hex::Spyglass, _) => EffectView { next: g.next_tile(), ..view },
                (Hex::TreasureMap, Some(f)) => EffectView { map: f.map.as_ref().and_then(|w| self.map(g, player, w)), ..view },
                (Hex::WantedPoster, Some(f)) => EffectView { posters: posters(g, player, &f.posters), ..view },
                _ => view,
            }
        });
        curses.chain(blessings).collect()
    }

    /// Mark a word on the map, if it can still be made.
    fn map(&self, g: &Game, player: PlayerId, word: &str) -> Option<MapView> {
        let sight = g.sight(player);
        let plan = sight.board.plan(word, player, &self.dict, sight.forms).ok()?;
        let mut need = plan.from_pot;
        let needed = |t: &&Tile| {
            let n = &mut need[(t.letter as u8 - b'a') as usize];
            let take = *n > 0;
            *n -= take as u8;
            take
        };
        Some(MapView {
            first: word.chars().next()?,
            length: word.len(),
            known: how_known(self.dict.get(word)?.frequency),
            tiles: sight.board.pot.iter().filter(needed).map(|t| t.id).collect(),
            words: plan.steals.iter().map(|&i| sight.board.words[i].id).collect(),
        })
    }
}

/// The posters that still hold: about a word this player can see and doesn't own, and letters that
/// may still turn up.
fn posters(g: &Game, player: PlayerId, found: &[Poster]) -> Vec<PosterView> {
    let board = g.sight(player).board;
    let (pot, to_come) = (board.pot_counts(), g.to_come(player));
    let there = |p: &&Poster| board.words.iter().any(|w| w.id == p.word && w.owner != player);
    found
        .iter()
        .filter(there)
        .filter(|p| p.possible(&pot, &to_come))
        .map(|p| PosterView { word: p.word, letters: letters(&p.letters).collect(), ready: p.ready(&pot) })
        .collect()
}

/// An event with nothing in it that the viewer's own curses should be hiding.
fn masked(e: &Event, g: &Game, fog: &[WordId], down: &[u16]) -> Event {
    let mut e = e.clone();
    match &mut e {
        Event::Claim(Claim { word, .. }) => hide(word, g, fog),
        Event::Flip { tile, .. } if down.contains(&tile.id) => tile.letter = '?',
        _ => {}
    }
    e
}

/// Blank out a word if it is one of those in the fog.
fn hide(word: &mut String, g: &Game, fog: &[WordId]) {
    if g.board.words.iter().any(|w| fog.contains(&w.id) && w.text == *word) {
        *word = "?".repeat(word.len());
    }
}

fn new_token() -> String {
    format!("{:032x}", rand::rngs::OsRng.gen::<u128>())
}

pub fn send(out: &Outbox, msg: &ServerMsg) {
    let _ = out.try_send(serde_json::to_string(msg).unwrap().into());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ann gets every blessing, and Bob a curse.
    #[tokio::test]
    async fn blessings_show_what_they_should_to_the_right_player() {
        let (tx, mut rx) = mpsc::channel(8);
        let mut room = Room::new("TEST".into(), Arc::new(Dictionary::embedded()), tx);
        let (out, _states) = mpsc::channel(64);
        let ann = room.join("Ann", None, out.clone()).unwrap().player;
        let (out, mut to_bob) = mpsc::channel(64);
        let bob = room.join("Bob", None, out).unwrap().player;
        room.config.party = true;
        room.start();
        let g = room.game.as_mut().unwrap();
        g.party.as_mut().unwrap().tiles.clear();
        g.put_in_pot("care");
        g.call(bob, "care", 0, &room.dict).unwrap();
        g.put_in_pot("sq");
        Hex::BLESSINGS.into_iter().for_each(|h| g.bless(ann, h, 36));
        let next = g.next_tile().unwrap();
        room.board_changed();
        let finds = rx.recv().await.unwrap();
        room.handle(finds);

        let view = |room: &Room, p| serde_json::to_value(room.state(Some(p)).game.unwrap()).unwrap();
        let effect = |v: &serde_json::Value, hex: &str| {
            v["effects"].as_array().unwrap().iter().find(|e| e["hex"] == hex).cloned().unwrap()
        };
        let seen = view(&room, ann);
        let care = room.game.as_ref().unwrap().board.words[0].id;
        assert_eq!(effect(&seen, "spyglass")["next"], next.to_string());
        assert_eq!(effect(&seen, "spyglass")["tiles"], 36);
        let poster = &effect(&seen, "wanted_poster")["posters"][0];
        assert_eq!((&poster["word"], &poster["letters"], &poster["ready"]), (&care.into(), &serde_json::json!(["s"]), &true.into()));
        let map = &effect(&seen, "treasure_map")["map"];
        assert_eq!((&map["length"], &map["words"]), (&5.into(), &serde_json::json!([care])), "{map}");
        let s = seen["pot"].as_array().unwrap().iter().find(|t| t["letter"] == "s").unwrap()["id"].clone();
        assert_eq!(map["tiles"], serde_json::json!([s]));

        // Everyone knows which blessings Ann has, but not what they show.
        let bobs = view(&room, bob);
        assert_eq!(bobs["effects"], serde_json::json!([]));
        assert_eq!(bobs["blessings"].as_array().unwrap().len(), 3);
        assert_eq!(bobs["blessings"], seen["blessings"]);

        // A refusal doesn't spell out a word that is hidden in Fog.
        let g = room.game.as_mut().unwrap();
        g.put_in_pot("dog");
        g.call(ann, "dog", 0, &room.dict).unwrap();
        g.put_in_pot("foxs");
        g.call(bob, "fox", 0, &room.dict).unwrap();
        let fog = g.board.words[0].tiles[0].id;
        g.party.as_mut().unwrap().tiles.insert(fog, Hex::Fog);
        while to_bob.try_recv().is_ok() {}
        room.message(bob, ClientMsg::Claim { word: "dogs".into() });
        let refusal = to_bob.try_recv().unwrap();
        assert!(refusal.contains("same_root") && refusal.contains("???") && !refusal.contains("\"dog\""), "{refusal}");
    }

    /// A blessing stops the game until every person has read about it. Bots don't need to.
    #[tokio::test(start_paused = true)]
    async fn play_goes_on_once_everyone_is_ready() {
        let (tx, _rx) = mpsc::channel(4096);
        let mut room = Room::new("TEST".into(), Arc::new(Dictionary::embedded()), tx);
        let join = |room: &mut Room, name| {
            let (out, states) = mpsc::channel(4096);
            (room.join(name, None, out).unwrap().player, states)
        };
        let (ann, _a) = join(&mut room, "Ann");
        let (bob, _b) = join(&mut room, "Bob");
        room.add_player("Bess", Some(Level::Easy));
        room.config = Config { party: true, hexes: vec![], ..Config::default() };
        room.start();
        let g = room.game.as_mut().unwrap();
        g.put_in_pot("zebra");
        g.call(ann, "zebra", 0, &room.dict).unwrap();
        while room.game.as_ref().unwrap().drawn < 36 {
            tokio::time::sleep(Duration::from_millis(500)).await;
            room.tick();
        }
        let award = |room: &Room| serde_json::to_value(room.state(Some(bob)).game.unwrap().award).unwrap();
        assert_eq!(award(&room)["ms_left"], 10_000);
        let flip_at = room.players[2].bot.as_ref().unwrap().flip_at;
        assert!(flip_at == NEVER || flip_at > room.now() + 10_000, "bots wait too");
        tokio::time::sleep(Duration::from_secs(4)).await;
        room.ready(ann);
        room.ready(ann);
        assert_eq!((&award(&room)["ms_left"], &award(&room)["ready"]), (&6000.into(), &serde_json::json!([ann])));
        room.ready(bob);
        assert!(award(&room).is_null());
        let g = room.game.as_ref().unwrap();
        assert_eq!(g.deadline, room.now() + 10_000);
        let after = room.players[2].bot.as_ref().unwrap().flip_at;
        assert!(after == flip_at || after == flip_at - 6000);
        room.ready(bob);
        assert_eq!(room.game.as_ref().unwrap().deadline, room.now() + 10_000, "only once");
    }

    /// Whoever makes the word on the map, or any other word of the same letters, has found it.
    #[tokio::test]
    async fn words_from_the_map_are_counted() {
        let (tx, _rx) = mpsc::channel(4096);
        let mut room = Room::new("TEST".into(), Arc::new(Dictionary::embedded()), tx);
        let (out, _states) = mpsc::channel(64);
        let ann = room.join("Ann", None, out).unwrap().player;
        room.config.party = true;
        room.start();
        let g = room.game.as_mut().unwrap();
        g.party.as_mut().unwrap().tiles.clear();
        g.bless(ann, Hex::TreasureMap, 36);
        g.put_in_pot("staredogsaint");
        room.finds.insert(ann, Finds { map: Some("rates".into()), posters: vec![] });
        room.claim(ann, "dog").unwrap();
        let left = |room: &Room| room.game.as_ref().unwrap().blessings(ann).first().and_then(|b| b.treasures);
        assert_eq!(left(&room), Some(3), "not on the map");
        room.claim(ann, "stare").unwrap();
        assert_eq!(left(&room), Some(2));
        for left_after in [Some(1), None] {
            room.finds.insert(ann, Finds { map: Some("saint".into()), posters: vec![] });
            room.game.as_mut().unwrap().put_in_pot("saint");
            room.claim(ann, "stain").unwrap();
            assert_eq!(left(&room), left_after);
        }
    }

    /// A lesson, and a way to let time go by in it.
    struct Class {
        room: Room,
        me: PlayerId,
        states: mpsc::Receiver<Utf8Bytes>,
        // Bots' ideas go nowhere, so that only the script and the test make moves.
        _ideas: mpsc::Receiver<Cmd>,
    }

    impl Class {
        fn new(lesson: Lesson) -> Self {
            let (tx, _ideas) = mpsc::channel(4096);
            let mut room = Room::new("TEST".into(), Arc::new(Dictionary::embedded()), tx);
            let (out, states) = mpsc::channel(4096);
            let me = room.join("Ann", None, out).unwrap().player;
            room.learn(lesson, me);
            Self { room, me, states, _ideas }
        }

        fn say(&mut self, msg: ClientMsg) {
            self.room.message(self.me, msg);
            self.room.tick();
        }

        fn call(&mut self, word: &str) {
            let before = self.game().claims.len();
            self.say(ClientMsg::Claim { word: word.into() });
            assert_eq!(self.game().claims.len(), before + 1, "{word}");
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
        assert_eq!((c.step(), c.game().drawn), (Some((Card, "welcome")), 0));
        c.say(ClientMsg::Flip);
        assert_eq!(c.game().drawn, 0);
        c.read("welcome");
        c.wait(100).await;
        assert_eq!((c.step(), c.game().drawn), (Some((Flip, "flip")), 0));
        c.say(ClientMsg::Flip);
        assert_eq!(c.step(), Some((Watch, "watch")));
        c.wait(3).await;
        assert_eq!((c.step(), c.game().drawn), (Some((Flip, "flip")), 2));
        c.say(ClientMsg::Flip);
        c.wait(100).await;
        assert_eq!((c.step(), c.game().drawn), (Some((Call, "first")), 3));
        assert!(c.room.state(None).game.unwrap().ms_left == 15_000, "the clock stands still");

        c.call("cat");
        for _ in 0..2 {
            c.say(ClientMsg::Flip);
            c.wait(4).await;
        }
        // The bot flipped in between, and then took TEN.
        assert_eq!((c.step(), c.game().drawn), (Some((Call, "steal")), 7));
        assert!(c.game().board.words.iter().any(|w| w.text == "ten" && w.owner != c.me));
        c.call("newt");
        c.read("rules");
        c.say(ClientMsg::Flip);
        assert_eq!(c.step(), Some((Call, "build")));
        c.call("chat");
        c.read("go");
        assert_eq!(c.step(), None);
        assert_eq!((c.game().drawn, c.game().board.pot.len(), c.game().board.words.len()), (8, 0, 2));

        // From here on the clock runs.
        c.wait(14).await;
        assert_eq!(c.game().drawn, 8);
        c.wait(2).await;
        assert_eq!(c.game().drawn, 9);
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
        let drawn = c.game().drawn;
        c.wait(100).await;
        assert_eq!(c.game().drawn, drawn, "held until it's read");
        c.read("robbed");
        c.put("s");
        c.call("steam");
        c.put("r");
        c.room.claim(bot, "stream").unwrap();
        assert_eq!(c.step(), None, "only once");
        let mut seen = vec![];
        while c.game().phase == Phase::Flipping {
            c.wait(1).await;
            if let Some((StepKind::Card, id)) = c.step() {
                assert_eq!(c.game().drawn, [28, 60][seen.len()]);
                seen.push(id);
                c.wait(100).await;
                c.say(ClientMsg::Next);
            }
        }
        assert_eq!(seen, ["merge", "last_call"]);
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
    async fn the_party_lesson_has_every_curse_and_blessing() {
        let mut c = Class::new(Lesson::Party);
        c.read("party_welcome");
        c.say(ClientMsg::Flip);
        c.wait(3).await;
        c.say(ClientMsg::Flip);
        c.call("dog");
        assert_eq!(c.game().ballast(c.me), Some(4));
        c.read("curse");
        c.wait(1).await;
        c.say(ClientMsg::Flip);
        c.call("gold");
        assert_eq!((c.game().ballast(c.me), c.game().dormant(c.me, Hex::Ballast)), (None, 1));
        c.read("party_go");

        let mut seen: Vec<Hex> = vec![];
        let words = ["zebra", "quick", "jumpy", "vixen"];
        let mut said = 0;
        while c.game().phase == Phase::Flipping {
            if let Some((StepKind::Card, id)) = c.step() {
                let hex = c.room.coach.as_ref().unwrap().note().unwrap().hex;
                assert!(["cursed", "blessed"].contains(&id));
                seen.push(hex.unwrap());
                // Whoever is behind, blessings are for the player.
                assert!(id == "cursed" || c.game().blessed(c.me, hex.unwrap()));
                c.wait(50).await;
                c.say(ClientMsg::Next);
            }
            if c.game().drawn >= [10, 21, 36, 99][said] && c.game().asleep_for(c.me) == 0 && c.step().is_none() {
                c.put(words[said]);
                c.call(words[said]);
                said += 1;
            }
            c.wait(1).await;
        }
        use Hex::*;
        assert_eq!(seen, [Fog, Spyglass, Rum, WantedPoster, Ballast, TreasureMap]);
    }

    #[tokio::test(start_paused = true)]
    async fn hints_tell_a_little_more_each_time() {
        let mut c = Class::new(Lesson::Basics);
        c.room.coach.as_mut().unwrap().skip_script();
        c.room.carry_on();
        let bot = c.room.coach.as_ref().unwrap().bot;
        let hint = |c: &Class| c.room.state(Some(c.me)).coach.unwrap().hint;
        c.say(ClientMsg::Hint);
        assert!(hint(&c).is_none(), "there's nothing to find");
        c.put("ten");
        c.room.claim(bot, "ten").unwrap();
        c.put("w");
        c.say(ClientMsg::Hint);
        let h = hint(&c).unwrap();
        assert_eq!((h.tiles.len(), h.words.len(), h.length, h.first, h.word), (1, 1, 4, None, None));
        c.say(ClientMsg::Hint);
        assert_eq!(hint(&c).unwrap().first, Some('w'));
        for _ in 0..2 {
            c.say(ClientMsg::Hint);
            assert_eq!(hint(&c).unwrap().word.as_deref(), Some("went"));
        }
        c.call("went");
        assert!(hint(&c).is_none());

        // Offered to whoever hasn't found anything for a while.
        c.put("dog");
        let nudge = |c: &Class| c.room.coach.as_ref().unwrap().nudge;
        assert!(!nudge(&c));
        let from = c.game().drawn;
        while c.game().drawn < from + Coach::IDLE {
            assert!(!nudge(&c));
            c.wait(1).await;
        }
        assert!(nudge(&c));
        c.say(ClientMsg::Hint);
        assert!(!nudge(&c) && hint(&c).is_some());
        while let Ok(s) = c.states.try_recv() {
            assert!(s.contains("welcome") || s.contains("coach"));
        }
    }

    #[tokio::test]
    async fn a_lesson_is_for_one() {
        let mut c = Class::new(Lesson::Basics);
        let (out, _states) = mpsc::channel(64);
        assert_eq!(c.room.join("Bob", None, out).unwrap_err(), ErrorKind::RoomFull);
        for msg in [ClientMsg::AddBot { level: Level::Hard }, ClientMsg::ToLobby, ClientMsg::Config { config: Config::default() }] {
            c.say(msg);
        }
        assert_eq!((c.room.players.len(), c.game().config.tiles), (2, 60));
        // The bot's opening words are really there to be called.
        for lesson in [Lesson::Basics, Lesson::Party] {
            assert_eq!(lesson.tiles().len(), 60);
            assert!(lesson.tiles().chars().all(|c| c.is_ascii_lowercase()));
        }
    }
}
