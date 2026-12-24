//! Rooms from a player's point of view. Time is simulated, so whole games take moments.

use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};
use tokio::sync::{mpsc, oneshot};
use word_pirates::bot::Level;
use word_pirates::dict::{counts, fits, Dictionary};
use word_pirates::game::{Config, PlayerId};
use word_pirates::protocol::{ClientMsg, ErrorKind};
use word_pirates::room::*;

fn harbor() -> Arc<Harbor> {
    static D: OnceLock<Arc<Dictionary>> = OnceLock::new();
    Harbor::new(D.get_or_init(|| Arc::new(Dictionary::embedded())).clone())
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

    fn id(&self) -> PlayerId {
        self.seat.player
    }

    async fn say(&self, msg: ClientMsg) {
        self.room.tx.send(Cmd::Msg { seat: self.seat, msg }).await.ok().unwrap();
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

    fn player(&self, id: PlayerId) -> &Value {
        self.state["players"].as_array().unwrap().iter().find(|p| p["id"] == id).unwrap()
    }
}

#[tokio::test(start_paused = true)]
async fn lobby_settings_and_host_powers() {
    let room = harbor().open().unwrap();
    let mut ann = Client::join(&room, "  Ann  ").await;
    let mut bob = Client::join(&room, "ann").await;
    assert_eq!(bob.me()["name"], "ann 2", "names are unique");
    assert_eq!(bob.state["host"], ann.id());

    bob.say(ClientMsg::Config { config: Config { tiles: 30, ..Config::default() } }).await;
    bob.say(ClientMsg::Start).await;
    ann.say(ClientMsg::Config { config: Config { tiles: 50, flip_secs: 0, ..Config::default() } }).await;
    let s = ann.until("settings change", |s| s["config"]["tiles"] == 50).await;
    assert_eq!(s["config"]["flip_secs"], 2);
    assert_eq!(s["stage"], "lobby", "only the host can start");

    ann.say(ClientMsg::Remove { player: bob.id() }).await;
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
    let room = harbor().open().unwrap();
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
    let room = harbor().open().unwrap();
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
    let room = harbor().open().unwrap();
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
async fn empty_rooms_close() {
    let h = harbor();
    let room = h.open().unwrap();
    let ann = Client::join(&room, "Ann").await;
    room.tx.send(Cmd::Gone { seat: ann.seat }).await.ok().unwrap();
    tokio::time::sleep(std::time::Duration::from_secs(14 * 60)).await;
    assert!(h.find(&room.code.to_lowercase()).is_some());
    tokio::time::sleep(std::time::Duration::from_secs(120)).await;
    assert!(h.find(&room.code).is_none());
}

#[tokio::test(start_paused = true)]
async fn the_host_role_moves_on() {
    let room = harbor().open().unwrap();
    let ann = Client::join(&room, "Ann").await;
    let mut bob = Client::join(&room, "Bob").await;
    let bid = bob.id();
    room.tx.send(Cmd::Gone { seat: ann.seat }).await.ok().unwrap();
    let t = tokio::time::Instant::now();
    bob.until("bob hosts", |s| s["host"] == bid).await;
    assert!((19..=21).contains(&t.elapsed().as_secs()));
    bob.say(ClientMsg::Leave).await;
}

#[tokio::test(start_paused = true)]
async fn leaving_mid_game_keeps_words_in_play() {
    let room = harbor().open().unwrap();
    let mut ann = Client::join(&room, "Ann").await;
    let bob = Client::join(&room, "Bob").await;
    ann.say(ClientMsg::Start).await;
    bob.say(ClientMsg::Leave).await;
    ann.until("bob left", |s| s["players"].as_array().unwrap().iter().any(|p| p["left"] == true)).await;
    let cat = Client::join(&room, "Cat").await;
    assert_eq!(cat.state["stage"], "playing", "newcomers can drop in");
    ann.say(ClientMsg::EndGame).await;
    let s = ann.until("over", |s| s["stage"] == "over").await;
    assert_eq!(s["game"]["standings"].as_array().unwrap().len(), 3);
    ann.say(ClientMsg::ToLobby).await;
    let s = ann.until("lobby", |s| s["stage"] == "lobby").await;
    assert_eq!(s["players"].as_array().unwrap().len(), 2);
}

/// What the two players must and must not know, worked out from where the tiles went. Fed every
/// state that one of them received during a game, in order.
struct Secrets {
    me: PlayerId,
    /// The curse on every tile, as revealed at the end.
    curses: HashMap<u64, String>,
    /// The letters of every word, whoever holds it.
    texts: HashMap<u64, String>,
    /// The word and player each tile was last with.
    places: HashMap<u64, (u64, u64)>,
    dormant: HashSet<u64>,
    /// The letter on every tile, and how many had been drawn when I last took a word.
    letters: HashMap<u64, String>,
    took_at: u64,
    last_word: u64,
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

    /// Follow the tiles to know which curses are dormant.
    fn follow(&mut self, words: &[Value]) {
        let mut places = HashMap::new();
        for w in words {
            let (id, owner) = (num(&w["id"]), num(&w["owner"]));
            for t in ids(w) {
                match self.places.get(&t) {
                    Some((before, _)) if *before == id => {}
                    Some((_, before)) if *before == owner => drop(self.dormant.insert(t)),
                    _ => drop(self.dormant.remove(&t)),
                }
                places.insert(t, (id, owner));
            }
        }
        self.places = places;
    }

    fn check(&mut self, state: &Value) {
        let g = &state["game"];
        let me = self.me as u64;
        self.follow(list(&g["words"]));
        let words: Vec<&Value> = list(&g["words"]).iter().collect();
        let (mine, others): (Vec<&Value>, Vec<&Value>) = words.into_iter().partition(|w| num(&w["owner"]) == me);

        // Exactly my own cursed tiles are marked.
        let marks: HashSet<(u64, String, bool)> = list(&g["marks"])
            .iter()
            .map(|m| (num(&m[0]), m[1].as_str().unwrap().to_string(), m[2].as_bool().unwrap()))
            .collect();
        let want: HashSet<_> = mine
            .iter()
            .flat_map(|w| ids(w))
            .filter_map(|t| Some((t, self.curses.get(&t)?.clone(), !self.dormant.contains(&t))))
            .collect();
        assert_eq!(marks, want);

        // The effects say what those tiles add up to, and nothing else.
        let drawn = 90 - num(&g["tiles_left"]);
        let newest = mine.iter().map(|w| num(&w["id"])).max().unwrap_or(0);
        if newest > self.last_word {
            (self.last_word, self.took_at) = (newest, drawn);
        }
        let count = |hex: &str, active: bool| want.iter().filter(|m| m.1 == hex && m.2 == active).count();
        let rum = count("rum", true) as u64;
        let asleep = if g["phase"] == "last_call" { 0 } else { (self.took_at + rum).saturating_sub(drawn) };
        let effects: HashMap<&str, &Value> =
            list(&g["effects"]).iter().map(|e| (e["hex"].as_str().unwrap(), e)).collect();
        assert_eq!(effects.len(), list(&g["effects"]).len(), "one entry for each curse");
        for hex in ["ballast", "fog", "rum"] {
            let (stacks, dormant) = (count(hex, true), count(hex, false));
            let Some(e) = effects.get(hex) else {
                assert_eq!(stacks + dormant, 0, "{hex} is missing");
                continue;
            };
            assert!(stacks + dormant > 0, "{hex} from nowhere");
            assert_eq!((&e["stacks"], &e["dormant"]), (&json!(stacks), &json!(dormant)), "{hex}");
            let min = [None, Some(4), Some(5), Some(6)][stacks.min(3)].filter(|_| hex == "ballast");
            assert_eq!(e["count"], json!(min));
            assert_eq!(e["tiles"], json!((hex == "rum" && asleep > 0).then_some(asleep)));
            assert!(e["next"].is_null());
            assert!(e["map"].is_null() && list(&e["posters"]).is_empty());
        }

        // Tiles flipped while I'm asleep have no letter, wherever they are mentioned.
        let mut down = HashSet::new();
        let events: Vec<&Value> = list(&state["events"]).iter().filter(|e| e["kind"] == "flip").map(|e| &e["tile"]).collect();
        for t in list(&g["pot"]).iter().chain(events) {
            let id = num(&t["id"]);
            let hidden = asleep > 0 && id >= self.took_at;
            assert_eq!(t["letter"], if hidden { "?" } else { &self.letters[&id] });
            down.extend(hidden.then_some(id));
        }

        // Everyone is told which blessings there are. What they show is for their owner alone.
        let blessings: Vec<&Value> = list(&g["blessings"]).iter().collect();
        assert!(blessings.len() <= 1);
        for hex in ["spyglass", "wanted_poster", "treasure_map"] {
            let mine = blessings.iter().any(|b| b["hex"] == hex && num(&b["player"]) == me);
            assert_eq!(effects.contains_key(hex), mine, "{hex}");
        }
        assert!(effects.len() <= 6);
        if let Some(next) = effects.get("spyglass").and_then(|e| e["next"].as_str()) {
            assert_eq!(next, self.letters[&drawn]);
            self.note("spied", 1);
        }
        let visible = |id: &Value| others.iter().any(|w| w["id"] == *id && w["hidden"] == false);
        for p in effects.get("wanted_poster").map_or(&[][..], |e| list(&e["posters"])) {
            assert!(visible(&p["word"]) && (1..=2).contains(&list(&p["letters"]).len()));
            self.note("poster", 1);
        }
        if let Some(m) = effects.get("treasure_map").map(|e| &e["map"]).filter(|m| !m.is_null()) {
            assert!((1..=3).contains(&num(&effects["treasure_map"]["count"])));
            assert!(list(&m["tiles"]).iter().all(|t| !down.contains(&num(t))));
            assert!(list(&m["words"]).iter().all(|w| visible(w) || mine.iter().any(|x| x["id"] == *w)));
            self.note("map", 1);
        }
        self.note("face down", down.len());

        // Everyone sees the same announcement.
        if let Some(a) = Some(&g["award"]).filter(|a| !a.is_null()) {
            assert!(blessings.iter().any(|b| b["hex"] == a["hex"] && b["player"] == a["player"]));
            assert!((1..=10_000).contains(&num(&a["ms_left"])));
            self.note("announced", 1);
        }

        // Fog hides my share of the others' oldest words, everywhere they are mentioned.
        let fog = (others.len() * count("fog", true).min(4)).div_ceil(4);
        let mut by_age = others.clone();
        by_age.sort_by_key(|w| num(&w["id"]));
        for (i, w) in by_age.iter().enumerate() {
            let text = &self.texts[&num(&w["id"])];
            assert_eq!(w["hidden"], i < fog);
            assert_eq!(spelled(w), if i < fog { "?".repeat(text.len()) } else { text.clone() });
        }
        assert!(mine.iter().all(|w| w["hidden"] == false && !spelled(w).contains('?')));
        let hidden: HashSet<u64> = by_age[..fog].iter().map(|w| num(&w["id"])).collect();
        for e in list(&g["log"]).iter().chain(list(&state["events"])).filter(|e| e["kind"] == "claim") {
            if hidden.contains(&num(&e["word_id"])) {
                assert!(e["word"].as_str().unwrap().chars().all(|c| c == '?'), "{e}");
            }
        }
        assert!(list(&g["log"]).len() <= 40 && list(&g["claims"]).is_empty());

        // Nothing about curses anywhere else.
        let mut rest = state.clone();
        rest["config"].take();
        rest["game"]["marks"].take();
        rest["game"]["effects"].take();
        rest["game"]["pot"].take();
        rest["events"].take();
        assert!(fog > 0 || !rest.to_string().contains('?'), "nothing is hidden without Fog");
        // Somebody may well call FOG or MAP.
        rest["game"]["log"].take();
        let rest = rest.to_string();
        for secret in ["ballast", "fog", "rum", "dormant", "stacks", "posters", "map"] {
            assert!(!rest.contains(&format!("\"{secret}")), "{secret} in {rest}");
        }

        self.note("fogged", fog);
        self.note("active", want.iter().filter(|m| m.2).count());
        self.note("dormant", want.iter().filter(|m| !m.2).count());
        self.note("stacked", effects.values().filter(|e| num(&e["stacks"]) > 1).count());
        self.note("long log", (list(&g["log"]).len() > 8) as usize);
    }
}

/// Two people play very cursed games. At every step, each must know exactly their own secrets.
/// Tiles are drawn at random, so they play on until everything worth checking has come up.
#[tokio::test(start_paused = true)]
async fn party_secrets_stay_with_their_holder() {
    use word_pirates::party::Amount;
    let dict = Dictionary::embedded();
    let common: Vec<_> = dict.entries().iter().filter(|e| e.frequency >= 40 && e.text.len() <= 7).collect();
    let room = harbor().open().unwrap();
    let mut ann = Client::join(&room, "Ann").await;
    let mut bob = Client::join(&room, "Bob").await;
    let config = Config { party: true, party_amount: Amount::Many, tiles: 90, flip_secs: 2, ..Config::default() };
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
                        if let Some(hex) = [("ballast", "ballast"), ("asleep", "rum")]
                            .iter()
                            .find_map(|(w, hex)| (*w == why).then_some(*hex))
                        {
                            let effects = list(&c.state["game"]["effects"]);
                            assert!(effects.iter().any(|e| e["hex"] == hex && num(&e["stacks"]) > 0), "{v}");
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
                    let have = counts(&format!("{pot}{own}").replace('?', ""));
                    let need = counts(&own);
                    let best = common
                        .iter()
                        .filter(|e| e.text.len() > own.len() && fits(&need, &e.counts) && fits(&e.counts, &have))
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
        assert!(list(&end["effects"]).is_empty());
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
                places: HashMap::new(),
                dormant: HashSet::new(),
                letters: letters.clone(),
                took_at: 0,
                last_word: 0,
                seen: HashMap::new(),
            };
            history.iter().for_each(|s| secrets.check(s));
            secrets.seen.iter().for_each(|(what, n)| *seen.entry(what).or_default() += n);
            secrets.follow(list(&end["words"]));
            for m in list(&end["marks"]) {
                assert_eq!(m[2], !secrets.dormant.contains(&num(&m[0])) || !secrets.places.contains_key(&num(&m[0])));
            }
        }
        println!("after game {round}: {seen:?}");
        let all = ["fogged", "active", "dormant", "stacked", "long log", "refused", "face down", "spied", "poster", "map", "announced"];
        if all.iter().all(|what| seen.get(what).is_some_and(|n| *n > 0)) {
            break;
        }
        assert!(round < 60, "some things never happened: {seen:?}");
    }

    // The results screen can ask about any word.
    let word = ann.state["game"]["words"][0]["id"].as_u64().unwrap() as u32;
    ann.say(ClientMsg::Steals { word }).await;
    loop {
        let v = ann.next().await;
        if v["t"] == "steals" {
            assert_eq!(v["word"], word);
            assert!(v["steals"].as_array().unwrap().len() <= 3);
            break;
        }
    }
}

/// Full games between bots of each level. Prints the results with `--nocapture`.
#[tokio::test(start_paused = true)]
async fn bots_play_whole_games_and_better_bots_win() {
    let room = harbor().open().unwrap();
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
