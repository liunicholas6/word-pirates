//! Rooms from a player's point of view. Time is simulated, so whole games take moments.

use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};
use tokio::sync::{mpsc, oneshot};
use word_pirates::board::{PlayerId, WordId};
use word_pirates::bot::Level;
use word_pirates::config::Config;
use word_pirates::crew::Crew;
use word_pirates::dict::Dictionary;
use word_pirates::letters::Counts;
use word_pirates::protocol::{ClientMsg, ErrorKind};
use word_pirates::room::*;

fn harbor() -> Arc<Harbor> {
    seeded_harbor(1)
}

/// The same seed always leads to the same games.
fn seeded_harbor(seed: u64) -> Arc<Harbor> {
    static D: OnceLock<Arc<Dictionary>> = OnceLock::new();
    Harbor::seeded(D.get_or_init(|| Arc::new(Dictionary::embedded())).clone(), seed)
}

struct Client {
    room: RoomHandle,
    seat: Seat,
    rx: mpsc::Receiver<axum::extract::ws::Utf8Bytes>,
    token: String,
    state: Value,
}

impl Client {
    async fn try_join(room: &RoomHandle, name: &str, token: Option<String>) -> Result<Client, ErrorKind> {
        let (out, mut rx) = mpsc::channel(64);
        let (reply, answer) = oneshot::channel();
        room.tx.send(Cmd::Join { name: name.into(), token, lesson: None, out, reply }).await.ok().unwrap();
        let seat = answer.await.unwrap()?;
        let hello: Value = serde_json::from_str(&rx.recv().await.unwrap()).unwrap();
        assert_eq!(hello["t"], "welcome");
        let mut c = Client { room: room.clone(), seat, rx, token: hello["token"].as_str().unwrap().into(), state: Value::Null };
        c.next_state().await;
        Ok(c)
    }

    async fn join(room: &RoomHandle, name: &str) -> Client {
        Self::try_join(room, name, None).await.unwrap()
    }

    /// As the browser gets it.
    fn id(&self) -> u32 {
        self.seat.player.0
    }

    /// Returns once the room has dealt with it, including any thinking it does on another thread. Simulated
    /// time stands still until then, so a moment of sleep is enough, however busy the computer is.
    async fn say(&self, msg: ClientMsg) {
        self.room.tx.send(Cmd::Msg { seat: self.seat, msg }).await.ok().unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(1)).await;
    }

    async fn next(&mut self) -> Value {
        let v: Value = serde_json::from_str(&self.rx.recv().await.expect("still connected")).unwrap();
        if v["t"] == "state" {
            self.state = v.clone();
        }
        v
    }

    async fn next_state(&mut self) -> Value {
        loop {
            let v = self.next().await;
            if v["t"] == "state" {
                return v;
            }
        }
    }

    async fn until(&mut self, what: &str, f: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..5000 {
            if f(&self.state) {
                return self.state.clone();
            }
            self.next().await;
        }
        panic!("never happened: {what}. Last state: {}", self.state);
    }

    fn me(&self) -> &Value {
        self.player(self.id())
    }

    fn player(&self, id: u32) -> &Value {
        self.state["players"].as_array().unwrap().iter().find(|p| p["id"] == id).unwrap()
    }
}

#[tokio::test(start_paused = true)]
async fn lobby_settings_and_host_powers() {
    let room = harbor().open(None).unwrap();
    let mut ann = Client::join(&room, "  Ann  ").await;
    let mut bob = Client::join(&room, "ann").await;
    assert_eq!(bob.me()["name"], "ann 2", "names are unique");
    assert_eq!(bob.state["host"], ann.id());

    bob.say(ClientMsg::Config { config: Config { tiles: 30, ..Config::default() } }).await;
    bob.say(ClientMsg::Start).await;
    ann.say(ClientMsg::Config { config: Config { tiles: 50, fish_secs: 0, ..Config::default() } }).await;
    let s = ann.until("settings change", |s| s["config"]["tiles"] == 50).await;
    assert_eq!(s["config"]["fish_secs"], 2);
    assert_eq!(s["stage"], "lobby", "only the host can start");

    ann.say(ClientMsg::Remove { player: PlayerId(bob.id()) }).await;
    loop {
        let v = bob.next().await;
        if v["t"] == "error" {
            assert_eq!(v["error"], "removed");
            break;
        }
    }
    let back = Client::try_join(&room, "Bob", Some(bob.token.clone())).await.unwrap();
    assert_ne!(back.id(), bob.id(), "a removed player's old pass no longer works");
}

#[tokio::test(start_paused = true)]
async fn rooms_hold_eight() {
    let room = harbor().open(None).unwrap();
    let mut all = vec![];
    for i in 0..8 {
        all.push(Client::join(&room, &format!("P{i}")).await);
    }
    assert!(matches!(Client::try_join(&room, "P9", None).await, Err(ErrorKind::RoomFull)));
    let last = all.last().unwrap();
    let mut flags: Vec<_> = last.state["players"].as_array().unwrap().iter().map(|p| p["flag"].as_u64().unwrap()).collect();
    flags.sort_unstable();
    assert_eq!(flags, (0..8).collect::<Vec<_>>());
}

#[tokio::test(start_paused = true)]
async fn rejoining_keeps_the_seat_and_absent_turns_are_quick() {
    let room = harbor().open(None).unwrap();
    let mut ann = Client::join(&room, "Ann").await;
    let bob = Client::join(&room, "Bob").await;
    ann.say(ClientMsg::Start).await;
    ann.until("start", |s| s["stage"] == "playing").await;
    room.tx.send(Cmd::Gone { seat: bob.seat }).await.ok().unwrap();
    let bid = bob.id();
    ann.until("bob offline", |s| s["players"][1]["online"] == false).await;

    ann.until("bob's turn", |s| s["game"]["current"] == bid).await;
    let t = tokio::time::Instant::now();
    ann.until("bob's turn is skipped", |s| s["game"]["current"] != bid).await;
    assert!(t.elapsed().as_millis() <= 2100, "{:?}", t.elapsed());

    let bob2 = Client::try_join(&room, "whatever", Some(bob.token.clone())).await.unwrap();
    assert_eq!((bob2.id(), bob2.me()["name"].as_str()), (bid, Some("Bob")));
    assert_eq!(bob2.state["stage"], "playing");
}

#[tokio::test(start_paused = true)]
async fn the_game_waits_while_everyone_is_gone() {
    let room = harbor().open(None).unwrap();
    let mut ann = Client::join(&room, "Ann").await;
    ann.say(ClientMsg::Start).await;
    ann.until("start", |s| s["stage"] == "playing").await;
    room.tx.send(Cmd::Gone { seat: ann.seat }).await.ok().unwrap();
    tokio::time::sleep(std::time::Duration::from_secs(300)).await;
    let ann2 = Client::try_join(&room, "Ann", Some(ann.token.clone())).await.unwrap();
    let g = &ann2.state["game"];
    assert_eq!(g["tiles_left"], 144);
    assert!(g["ms_left"].as_u64().unwrap() > 9_000);
}

#[tokio::test(start_paused = true)]
async fn one_address_cannot_take_every_room() {
    let h = harbor();
    let [greedy, other] = [1, 2].map(|n| Some(Address([203, 0, 113, n].into())));
    while h.open(greedy).is_ok() {}
    assert_eq!(h.open(greedy).err(), Some(ErrorKind::TooManyRoomsFromAddress));
    assert!(h.open(other).is_ok());
    // On a home network, where nobody's address is known, only the total counts.
    for _ in 0..50 {
        assert!(h.open(None).is_ok());
    }
    tokio::time::sleep(std::time::Duration::from_secs(16 * 60)).await;
    assert!(h.open(greedy).is_ok(), "closed rooms don't count");
}

#[tokio::test(start_paused = true)]
async fn empty_rooms_close() {
    let h = harbor();
    let room = h.open(None).unwrap();
    let ann = Client::join(&room, "Ann").await;
    room.tx.send(Cmd::Gone { seat: ann.seat }).await.ok().unwrap();
    tokio::time::sleep(std::time::Duration::from_secs(14 * 60)).await;
    assert!(h.find(&room.code.to_lowercase()).is_some());
    tokio::time::sleep(std::time::Duration::from_secs(120)).await;
    assert!(h.find(&room.code).is_none());
}

#[tokio::test(start_paused = true)]
async fn the_host_role_moves_on() {
    let room = harbor().open(None).unwrap();
    let ann = Client::join(&room, "Ann").await;
    let mut bob = Client::join(&room, "Bob").await;
    let bid = bob.id();
    room.tx.send(Cmd::Gone { seat: ann.seat }).await.ok().unwrap();
    let t = tokio::time::Instant::now();
    bob.until("bob hosts", |s| s["host"] == bid).await;
    assert!((19..=21).contains(&t.elapsed().as_secs()));
    bob.say(ClientMsg::Leave).await;
}

/// Which crew each player is in, by its captain.
fn captains(s: &Value) -> Vec<u32> {
    s["players"].as_array().unwrap().iter().map(|p| p["crew"].as_u64().unwrap() as u32).collect()
}

#[tokio::test(start_paused = true)]
async fn crews_are_made_in_the_lobby() {
    let room = harbor().open(None).unwrap();
    let mut ann = Client::join(&room, "Ann").await;
    let bob = Client::join(&room, "Bob").await;
    let (a, b) = (ann.id(), bob.id());
    let enlist = |player, captain| ClientMsg::Enlist { player: PlayerId(player), crew: Crew::under(PlayerId(captain)) };
    let s = ann.until("bob joins", |s| s["players"].as_array().unwrap().len() == 2).await;
    assert_eq!(captains(&s), [a, b], "everyone starts as a captain");
    // Only the host can sign up someone else, such as a bot.
    bob.say(enlist(a, b)).await;
    bob.say(ClientMsg::NameCrew { name: "  Bob's   Bandits ".into() }).await;
    let s = ann.until("a name", |s| s["players"][1]["crew_name"] == "Bob's Bandits").await;
    assert_eq!(captains(&s), [a, b]);
    ann.say(ClientMsg::AddBot { level: Level::Easy }).await;
    let s = ann.until("a bot", |s| s["players"].as_array().unwrap().len() == 3).await;
    let bot = s["players"][2]["id"].as_u64().unwrap() as u32;
    ann.say(enlist(bot, b)).await;
    ann.until("the bot signs up", |s| captains(s) == [a, b, b]).await;
    // A lackey has no crew to join.
    ann.say(enlist(a, bot)).await;
    // Nobody changes crews during a game, and they stay together for the next one.
    ann.say(ClientMsg::Start).await;
    bob.say(enlist(b, a)).await;
    ann.say(ClientMsg::EndGame).await;
    let s = ann.until("over", |s| s["stage"] == "over").await;
    assert_eq!(captains(&s), [a, b, b]);
    assert_eq!(s["game"]["standings"].as_array().unwrap().len(), 2);
    ann.say(ClientMsg::ToLobby).await;
    ann.say(enlist(bot, bot)).await;
    ann.until("the bot is its own captain again", |s| captains(s) == [a, b, bot]).await;
}

#[tokio::test(start_paused = true)]
async fn a_lackey_takes_over_when_the_captain_goes() {
    let room = harbor().open(None).unwrap();
    let mut ann = Client::join(&room, "Ann").await;
    let bob = Client::join(&room, "Bob").await;
    let cat = Client::join(&room, "Cat").await;
    let dan = Client::join(&room, "Dan").await;
    let (a, b, c, d) = (ann.id(), bob.id(), cat.id(), dan.id());
    let enlist = |player, captain| ClientMsg::Enlist { player: PlayerId(player), crew: Crew::under(PlayerId(captain)) };
    bob.say(ClientMsg::NameCrew { name: "Bandits".into() }).await;
    cat.say(enlist(c, b)).await;
    dan.say(enlist(d, b)).await;
    ann.until("a crew of three", |s| captains(s) == [a, b, b, b]).await;
    // The captain joins another crew.
    bob.say(enlist(b, a)).await;
    let s = ann.until("cat takes over", |s| captains(s) == [a, a, c, c]).await;
    assert_eq!(s["players"][2]["crew_name"], "Bandits");
    // The captain leaves during a game. The crew stays as it is until that's over.
    ann.say(ClientMsg::Start).await;
    cat.say(ClientMsg::Leave).await;
    let s = ann.until("cat left", |s| s["players"][2]["left"] == true).await;
    assert_eq!((captains(&s), &s["players"][2]["crew_name"]), (vec![a, a, c, c], &json!("Bandits")));
    ann.say(ClientMsg::EndGame).await;
    ann.say(ClientMsg::ToLobby).await;
    let s = ann.until("dan takes over", |s| captains(s) == [a, a, d]).await;
    assert_eq!(s["players"][2]["crew_name"], "Bandits");
}

#[tokio::test(start_paused = true)]
async fn latecomers_pick_a_crew_once() {
    let room = harbor().open(None).unwrap();
    let mut ann = Client::join(&room, "Ann").await;
    let bob = Client::join(&room, "Bob").await;
    let (a, b) = (ann.id(), bob.id());
    ann.say(ClientMsg::Start).await;
    bob.say(ClientMsg::Leave).await;
    ann.until("bob left", |s| s["players"][1]["left"] == true).await;
    let cat = Client::join(&room, "Cat").await;
    let dan = Client::join(&room, "Dan").await;
    let (c, d) = (cat.id(), dan.id());
    let enlist = |player, captain| ClientMsg::Enlist { player: PlayerId(player), crew: Crew::under(PlayerId(captain)) };
    let boarding = |s: &Value| s["players"].as_array().unwrap().iter().map(|p| p["boarding"] == true).collect::<Vec<_>>();
    let s = ann.until("two latecomers", |s| s["players"].as_array().unwrap().len() == 4).await;
    assert_eq!(boarding(&s), [false, false, true, true]);
    // Nobody is left in Bob's crew, Dan has none yet, and Ann has no say, though she's the host.
    cat.say(enlist(c, b)).await;
    cat.say(enlist(c, d)).await;
    ann.say(enlist(d, a)).await;
    // They pick only once.
    cat.say(enlist(c, a)).await;
    cat.say(enlist(c, c)).await;
    let s = ann.until("cat joins ann", |s| boarding(s) == [false, false, false, true]).await;
    assert_eq!(captains(&s), [a, b, a, d]);
    // Dan never picks, so he isn't in the standings, but he's in the next game.
    ann.say(ClientMsg::EndGame).await;
    let s = ann.until("over", |s| s["stage"] == "over").await;
    assert_eq!(s["game"]["standings"].as_array().unwrap().len(), 2);
    ann.say(ClientMsg::Start).await;
    let s = ann.until("another game", |s| s["stage"] == "playing").await;
    assert_eq!((captains(&s), boarding(&s)), (vec![a, a, d], vec![false; 3]));
}

#[tokio::test(start_paused = true)]
async fn leaving_mid_game_keeps_words_in_play() {
    let room = harbor().open(None).unwrap();
    let mut ann = Client::join(&room, "Ann").await;
    let bob = Client::join(&room, "Bob").await;
    ann.say(ClientMsg::Start).await;
    bob.say(ClientMsg::Leave).await;
    ann.until("bob left", |s| s["players"].as_array().unwrap().iter().any(|p| p["left"] == true)).await;
    let cat = Client::join(&room, "Cat").await;
    assert_eq!(cat.state["stage"], "playing", "newcomers can drop in");
    cat.say(ClientMsg::Enlist { player: PlayerId(cat.id()), crew: Crew::under(PlayerId(cat.id())) }).await;
    ann.say(ClientMsg::EndGame).await;
    let s = ann.until("over", |s| s["stage"] == "over").await;
    assert_eq!(s["game"]["standings"].as_array().unwrap().len(), 3);
    ann.say(ClientMsg::ToLobby).await;
    let s = ann.until("lobby", |s| s["stage"] == "lobby").await;
    assert_eq!(s["players"].as_array().unwrap().len(), 2);
}

/// How much of a player's Rum has worn off since they last took a word.
#[derive(Default)]
struct Nap {
    worn_off: u64,
    /// Tiles that others have fished since the last one did.
    tiles: u64,
}

impl Nap {
    fn wear_off(&mut self) {
        *self = Self { worn_off: self.worn_off + 1, tiles: 0 };
    }
}

/// What the two players must and must not know, worked out from where the tiles went. Fed every
/// state that one of them received during a game, in order.
struct Secrets {
    me: u32,
    /// The curse on every tile, as revealed at the end.
    curses: HashMap<u64, String>,
    /// The letters of every word, whoever holds it.
    texts: HashMap<u64, String>,
    /// The letter on every tile, and how many had been drawn when I last took a word.
    letters: HashMap<u64, String>,
    took_at: u64,
    nap: Nap,
    last_word: Option<u64>,
    seen: HashMap<&'static str, usize>,
}

fn list(v: &Value) -> &[Value] {
    v.as_array().unwrap()
}

fn num(v: &Value) -> u64 {
    v.as_u64().unwrap()
}

fn ids(word: &Value) -> impl Iterator<Item = u64> + '_ {
    list(&word["tiles"]).iter().map(|t| num(&t["id"]))
}

fn spelled(word: &Value) -> String {
    list(&word["tiles"]).iter().map(|t| t["letter"].as_str().unwrap()).collect()
}

impl Secrets {
    fn note(&mut self, what: &'static str, n: usize) {
        *self.seen.entry(what).or_default() += n;
    }

    fn check(&mut self, state: &Value) {
        let g = &state["game"];
        let me = self.me as u64;
        let words: Vec<&Value> = list(&g["words"]).iter().collect();
        let (mine, others): (Vec<&Value>, Vec<&Value>) = words.into_iter().partition(|w| num(&w["owner"]) == me);

        // Exactly my own cursed tiles are marked.
        let marks: HashSet<(u64, String)> = list(&g["marks"])
            .iter()
            .map(|m| (num(&m[0]), m[1].as_str().unwrap().to_string()))
            .collect();
        let want: HashSet<_> = mine
            .iter()
            .flat_map(|w| ids(w))
            .filter_map(|t| Some((t, self.curses.get(&t)?.clone())))
            .collect();
        assert_eq!(marks, want);

        // The list of curses says what those tiles add up to, and nothing else.
        let drawn = 90 - num(&g["tiles_left"]);
        let newest = mine.iter().map(|w| num(&w["id"])).max();
        if newest > self.last_word {
            (self.last_word, self.took_at) = (newest, drawn);
        }
        let count = |curse: &str| want.iter().filter(|m| m.1 == curse).count();
        let rum = count("rum") as u64;
        // Every rum tile wears off with a word someone else takes, or three tiles they fish.
        for e in list(&state["events"]) {
            match e["kind"].as_str().unwrap() {
                "claim" if num(&e["player"]) == me => self.nap = Nap::default(),
                "claim" => self.nap.wear_off(),
                "fish" if num(&e["player"]) != me => self.nap.tiles += 1,
                _ => {}
            }
            if self.nap.tiles == 3 {
                self.nap.wear_off();
            }
        }
        let asleep = if g["phase"] == "last_call" { 0 } else { rum.saturating_sub(self.nap.worn_off) };
        let by_name = |key: &str, name: &str| -> HashMap<String, &Value> {
            let found: HashMap<_, _> = list(&g[key]).iter().map(|x| (x[name].as_str().unwrap().to_string(), x)).collect();
            assert_eq!(found.len(), list(&g[key]).len(), "one entry for each of the {key}");
            found
        };
        let (curses, tools) = (by_name("curses", "curse"), by_name("tools", "tool"));
        assert!(curses.len() <= 3 && tools.len() <= 3);
        for curse in ["ballast", "fog", "rum"] {
            let stacks = count(curse);
            let Some(c) = curses.get(curse) else {
                assert_eq!(stacks, 0, "{curse} is missing");
                continue;
            };
            assert!(stacks > 0, "{curse} from nowhere");
            assert_eq!(c["stacks"], json!(stacks), "{curse}");
            let min = [None, Some(4), Some(5), Some(6)][stacks.min(3)].filter(|_| curse == "ballast");
            assert_eq!(c["min_len"], json!(min));
            assert_eq!(c["asleep"], json!((curse == "rum" && asleep > 0).then(|| json!({ "words": asleep, "tiles": asleep * 3 - self.nap.tiles }))));
        }

        // Loose tiles fished while I'm asleep have no letter, wherever they are mentioned. One that a waiting
        // word took as it came up isn't loose any more: everyone is shown that word.
        let loose: HashSet<u64> = list(&g["pot"]).iter().map(|t| num(&t["id"])).collect();
        let mut down = HashSet::new();
        let events: Vec<&Value> = list(&state["events"]).iter().filter(|e| e["kind"] == "fish").map(|e| &e["tile"]).collect();
        for t in list(&g["pot"]).iter().chain(events) {
            let id = num(&t["id"]);
            let hidden = asleep > 0 && id >= self.took_at && loose.contains(&id);
            assert_eq!(t["letter"], if hidden { "?" } else { &self.letters[&id] });
            down.extend(hidden.then_some(id));
        }

        // Everyone is told who has which tools. What they show is for their owner alone.
        let holders = list(&g["holders"]);
        assert!(holders.len() <= 1);
        for tool in ["spyglass", "bounty_license", "treasure_map"] {
            let mine = holders.iter().any(|h| h["tool"] == tool && num(&h["player"]) == me);
            assert_eq!(tools.contains_key(tool), mine, "{tool}");
        }
        if let Some(next) = tools.get("spyglass").and_then(|t| t["next"].as_str()) {
            assert_eq!(next, self.letters[&drawn]);
            self.note("spied", 1);
        }
        let visible = |id: &Value| others.iter().any(|w| w["id"] == *id && w["hidden"] == false);
        let seen = |id: &Value| visible(id) || mine.iter().any(|w| w["id"] == *id);
        for b in tools.get("bounty_license").map_or(&[][..], |t| list(&t["bounties"])) {
            assert!(seen(&b["word"]) && (1..=2).contains(&list(&b["letters"]).len()));
            self.note("bounty", 1);
            self.note("own bounty", !visible(&b["word"]) as usize);
        }
        if let Some(m) = tools.get("treasure_map").map(|t| &t["map"]).filter(|m| !m.is_null()) {
            assert!((1..=3).contains(&num(&tools["treasure_map"]["left"])));
            assert!(list(&m["tiles"]).iter().all(|t| !down.contains(&num(t))));
            assert!(list(&m["words"]).iter().all(seen));
            // The path starts and ends on two of the marked tiles.
            let taken = others.iter().chain(&mine).filter(|w| list(&m["words"]).contains(&w["id"])).flat_map(|w| list(&w["tiles"]));
            let used: HashSet<u64> = taken.map(|t| num(&t["id"])).chain(list(&m["tiles"]).iter().map(num)).collect();
            let opening = list(&m["opening"]);
            let (start, end) = (num(&opening[0]["id"]), num(&m["end"]["id"]));
            assert_eq!(used.len() as u64, num(&m["length"]));
            assert!(start != end && used.contains(&end));
            let marked: HashSet<u64> = opening.iter().map(|t| num(&t["id"])).collect();
            assert!(marked.len() == opening.len() && marked.is_subset(&used) && !marked.contains(&end));
            assert!(opening.iter().chain([&m["end"]]).all(|t| t["letter"] == json!(self.letters[&num(&t["id"])])));
            self.note("map", 1);
        }
        self.note("face down", down.len());

        // Everyone sees the same announcement.
        if let Some(a) = Some(&g["pause"]).filter(|a| a["kind"] == "award") {
            assert!(holders.iter().any(|h| h["tool"] == a["tool"] && h["player"] == a["crew"]));
            assert!((1..=30_000).contains(&num(&a["ms_left"])));
            self.note("announced", 1);
        }

        // Fog hides my share of the others' oldest words, everywhere they are mentioned.
        let fog = (others.len() * count("fog").min(4)).div_ceil(4);
        let mut by_age = others.clone();
        by_age.sort_by_key(|w| num(&w["id"]));
        for (i, w) in by_age.iter().enumerate() {
            let text = &self.texts[&num(&w["id"])];
            assert_eq!(w["hidden"], i < fog);
            assert_eq!(spelled(w), if i < fog { "?".repeat(text.len()) } else { text.clone() });
        }
        assert!(mine.iter().all(|w| w["hidden"] == false && !spelled(w).contains('?')));
        let hidden: HashSet<u64> = by_age[..fog].iter().map(|w| num(&w["id"])).collect();
        let claims = |events: &Value| list(events).iter().filter(|e| e["kind"] == "claim").cloned().collect::<Vec<_>>();
        for e in claims(&g["log"]) {
            if hidden.contains(&num(&e["word_id"])) {
                assert!(e["word"].as_str().unwrap().chars().all(|c| c == '?'), "{e}");
            }
        }
        // Except while it's being taken: everyone gets to see that.
        for e in claims(&state["events"]) {
            assert!(!e["word"].as_str().unwrap().contains('?'), "{e}");
            self.note("taken in fog", hidden.contains(&num(&e["word_id"])) as usize);
        }
        assert!(list(&g["log"]).len() <= 40 && list(&g["claims"]).is_empty());

        // Nothing about curses anywhere else.
        let mut rest = state.clone();
        rest["config"].take();
        rest["game"]["marks"].take();
        rest["game"]["curses"].take();
        rest["game"]["tools"].take();
        rest["game"]["pot"].take();
        rest["events"].take();
        assert!(fog > 0 || !rest.to_string().contains('?'), "nothing is hidden without Fog");
        // Somebody may well call FOG or MAP.
        rest["game"]["log"].take();
        let rest = rest.to_string();
        for secret in ["ballast", "fog", "rum", "stacks", "bounties", "map"] {
            assert!(!rest.contains(&format!("\"{secret}")), "{secret} in {rest}");
        }

        self.note("fogged", fog);
        self.note("active", want.len());
        self.note("stacked", curses.values().filter(|c| num(&c["stacks"]) > 1).count());
        self.note("long log", (list(&g["log"]).len() > 8) as usize);
    }
}

/// Two people play very cursed games. At every step, each must know exactly their own secrets.
/// Tiles are drawn at random, so they play on until everything worth checking has come up.
#[tokio::test(start_paused = true)]
async fn party_secrets_stay_with_their_holder() {
    play_cursed_games(1).await;
}

/// The same with many more games. Names the seeds that went wrong, which bring the same games back.
#[test]
#[ignore = "slow"]
fn party_secrets_stay_with_their_holder_in_many_games() {
    let seeds = std::sync::Mutex::new(1..=300);
    let play = |seed: &u64| {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().start_paused(true).build().unwrap();
        std::panic::catch_unwind(|| runtime.block_on(play_cursed_games(*seed))).is_ok()
    };
    let next = || seeds.lock().unwrap().next();
    let failed_on_one_core = || std::iter::from_fn(next).filter(|seed| !play(seed)).collect::<Vec<_>>();
    let failed: Vec<u64> = std::thread::scope(|s| {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let threads: Vec<_> = (0..cores).map(|_| s.spawn(failed_on_one_core)).collect();
        threads.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    assert!(failed.is_empty(), "went wrong with these seeds: {failed:?}");
}

async fn play_cursed_games(seed: u64) {
    use word_pirates::curses::Amount;
    let dict = Dictionary::embedded();
    let common: Vec<_> = dict.entries().iter().filter(|e| e.frequency >= 40 && e.text.len() <= 7).collect();
    let room = seeded_harbor(seed).open(None).unwrap();
    let mut ann = Client::join(&room, "Ann").await;
    let mut bob = Client::join(&room, "Bob").await;
    let config = Config { party: true, party_amount: Amount::Many, tiles: 90, fish_secs: 2, ..Config::default() };
    ann.say(ClientMsg::Config { config }).await;
    let mut seen: HashMap<&'static str, usize> = HashMap::new();
    for round in 1.. {
        ann.say(ClientMsg::Start).await;
        let playing = |s: &Value| s["stage"] == "playing";
        let mut history = [ann.until("a new game", playing).await, bob.until("a new game", playing).await].map(|s| vec![s]);
        while ann.state["stage"] != "over" || bob.state["stage"] != "over" {
            for (c, history) in [&mut ann, &mut bob].into_iter().zip(&mut history) {
                while let Ok(m) = c.rx.try_recv() {
                    let v: Value = serde_json::from_str(&m).unwrap();
                    if v["t"] == "state" {
                        c.state = v.clone();
                        if v["stage"] == "playing" {
                            history.push(v);
                        }
                    } else if v["t"] == "reject" {
                        // Only whoever has a curse is ever refused because of it.
                        let why = v["reason"]["why"].as_str().unwrap();
                        if let Some(curse) = [("ballast", "ballast"), ("asleep", "rum")]
                            .iter()
                            .find_map(|(w, curse)| (*w == why).then_some(*curse))
                        {
                            let curses = list(&c.state["game"]["curses"]);
                            assert!(curses.iter().any(|c| c["curse"] == curse && num(&c["stacks"]) > 0), "{v}");
                            *seen.entry("refused").or_default() += 1;
                        }
                    }
                }
            }
            // Whoever has fewer letters calls the longest common words they can see, so that both of
            // them hold words. They try to build on their own words first.
            let letters = |c: &Client| num(&c.me()["score"]);
            let c = if letters(&ann) <= letters(&bob) { &ann } else { &bob };
            if c.state["stage"] == "playing" {
                let g = &c.state["game"];
                let pot: String = list(&g["pot"]).iter().map(|t| t["letter"].as_str().unwrap()).collect();
                let mine = list(&g["words"]).iter().filter(|w| w["owner"] == c.id()).map(spelled);
                for own in mine.chain([String::new()]) {
                    let have = Counts::of(&format!("{pot}{own}"));
                    let need = Counts::of(&own);
                    let best = common
                        .iter()
                        .filter(|e| e.text.len() > own.len() && need.fits_in(&e.counts) && e.counts.fits_in(&have))
                        .max_by_key(|e| e.text.len());
                    if let Some(e) = best {
                        c.say(ClientMsg::Claim { word: e.text.to_string() }).await;
                    }
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(700)).await;
        }

        // The end reveals everything, which is what each player's states are checked against.
        let end = &ann.state["game"];
        let curses: HashMap<u64, String> =
            list(&end["marks"]).iter().map(|m| (num(&m[0]), m[1].as_str().unwrap().to_string())).collect();
        assert_eq!(curses.len(), 10, "every cursed tile is revealed, even the loose ones");
        assert_eq!(end["marks"], bob.state["game"]["marks"]);
        assert!(list(&end["curses"]).is_empty() && list(&end["tools"]).is_empty());
        let placed = list(&end["words"]).iter().flat_map(|w| list(&w["tiles"]));
        let letters: HashMap<u64, String> = placed
            .chain(list(&end["pot"]))
            .map(|t| (num(&t["id"]), t["letter"].as_str().unwrap().to_string()))
            .collect();
        assert_eq!(letters.len(), 90);
        let texts: HashMap<u64, String> =
            list(&end["claims"]).iter().map(|c| (num(&c["word_id"]), c["word"].as_str().unwrap().into())).collect();
        for (c, history) in [&ann, &bob].into_iter().zip(&history) {
            let mut secrets = Secrets {
                me: c.id(),
                curses: curses.clone(),
                texts: texts.clone(),
                letters: letters.clone(),
                took_at: 0,
                nap: Nap::default(),
                last_word: None,
                seen: HashMap::new(),
            };
            history.iter().for_each(|s| secrets.check(s));
            secrets.seen.iter().for_each(|(what, n)| *seen.entry(what).or_default() += n);
        }
        println!("after game {round}: {seen:?}");
        let all = ["fogged", "taken in fog", "active", "stacked", "long log", "refused", "face down", "spied", "bounty", "own bounty", "map", "announced"];
        if all.iter().all(|what| seen.get(what).is_some_and(|n| *n > 0)) {
            break;
        }
        assert!(round < 60, "some things never happened: {seen:?}");
    }

    // The results screen can ask about any word.
    let word = ann.state["game"]["words"][0]["id"].as_u64().unwrap() as u32;
    ann.say(ClientMsg::Steals { word: WordId(word) }).await;
    loop {
        let v = ann.next().await;
        if v["t"] == "steals" {
            assert_eq!(v["word"], word);
            assert!(v["steals"].as_array().unwrap().len() <= 3);
            break;
        }
    }
}

/// Everything Ann is told while bots play a whole party game around her.
async fn watch_bots(seed: u64) -> Vec<Value> {
    let room = seeded_harbor(seed).open(None).unwrap();
    let mut ann = Client::join(&room, "Ann").await;
    ann.say(ClientMsg::Config { config: Config { party: true, ..Config::default() } }).await;
    for level in [Level::Easy, Level::Medium, Level::Hard] {
        ann.say(ClientMsg::AddBot { level }).await;
    }
    ann.say(ClientMsg::Start).await;
    let mut told = vec![];
    while ann.state["stage"] != "over" {
        told.push(ann.next().await);
    }
    told
}

#[tokio::test(start_paused = true)]
async fn the_same_seed_brings_the_same_game() {
    let first = watch_bots(1).await;
    assert!(first == watch_bots(1).await);
    assert!(first != watch_bots(2).await);
}

/// Full games between bots of each level. Prints the results with `--nocapture`.
#[tokio::test(start_paused = true)]
async fn bots_play_whole_games_and_better_bots_win() {
    let room = harbor().open(None).unwrap();
    let mut ann = Client::join(&room, "Ann").await;
    for level in [Level::Easy, Level::Medium, Level::Hard] {
        ann.say(ClientMsg::AddBot { level }).await;
    }
    let mut totals = [0u64; 3];
    for round in 0..4 {
        let t = tokio::time::Instant::now();
        ann.say(ClientMsg::Start).await;
        ann.until("start", |s| s["stage"] == "playing").await;
        let s = ann.until("the end", |s| s["stage"] == "over").await;
        let score = |lvl: &str| {
            s["players"].as_array().unwrap().iter().find(|p| p["bot"] == lvl).unwrap()["score"].as_u64().unwrap()
        };
        let row = [score("easy"), score("medium"), score("hard")];
        totals.iter_mut().zip(row).for_each(|(t, r)| *t += r);
        let claims = s["game"]["claims"].as_array().unwrap();
        let steals = claims.iter().filter(|c| !c["took"].as_array().unwrap().is_empty()).count();
        println!(
            "round {round}: easy/medium/hard {row:?}, {} plays, {steals} steals, {} tiles unused, {} s, missed {}",
            claims.len(), s["game"]["pot"].as_array().unwrap().len(), t.elapsed().as_secs(), s["game"]["missed"]
        );
        assert!(claims.len() > 10 && steals > 0);
        ann.say(ClientMsg::ToLobby).await;
        ann.until("lobby", |s| s["stage"] == "lobby").await;
    }
    assert!(totals[2] > totals[1] && totals[1] > totals[0], "{totals:?}");
}
