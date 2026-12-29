# Word Pirates

A real-time word game for 2 to 8 players, based on Merriam-Webster's Pilfer. Fish tiles, call
words, steal everyone else's. Runs on your laptop, or online; everyone else joins from a browser.

## Play

```
./play.sh
```

You need [Rust](https://rustup.rs) 1.80 or newer. The first run takes a minute or two to build.
Then open http://localhost:1717, start a room, and have people scan the QR code or type the link.

- **macOS may ask** whether to accept incoming connections. Click Allow, or nobody else can join.
- **Everyone must be on the same Wi-Fi.** Guest networks often stop devices from seeing each other.
- **If the Wi-Fi link has the wrong address**, set it: `./play.sh --lan-ip 192.168.1.20`

### Lessons for new players

The home page has two lessons of about 10 minutes each, against a bot that's easy to rob. To send
someone straight to one, add this to the game's address:

- `/?learn=basics` for the normal game
- `/?learn=party` for party mode, once they know the basics

The first few tiles are guided, with the clock stopped. After that it's a real game.
The tiles always come in the same order, so nobody's first game is short of vowels.

### Friends who aren't on your Wi-Fi

```
brew install cloudflared
./play.sh --tunnel
```

This opens a temporary public link that ends in `trycloudflare.com`. You don't need a Cloudflare account,
and nothing on your router changes. The link and QR code in the room switch to it by themselves.

- **The link changes every time you restart**, and stops working when you stop the game.
- **Keep the lid open.** The Mac won't fall asleep by itself while the game runs, but closing the lid
  stops the game.
- **Only people with the room code can get into a room.** Anyone with the link can open a room of their
  own, so don't post it in public.

### Online, without your laptop

[Render](https://render.com) can run the game from this repository. `render.yaml` tells it how.

1. Sign up at Render with your GitHub account, and let it see this repository.
2. Choose New, then Blueprint, pick the repository, and deploy it. The first build takes a few minutes.
3. Open the address that ends in `onrender.com`. To use a domain of your own, add it under the service's
   settings, and Render shows what to enter where you bought it.

- **On the free plan it falls asleep** after 15 quiet minutes, and takes about a minute to wake up. To keep it
  awake, change `plan` in `render.yaml`.
- **Every deploy ends the games being played**, because rooms live in the server's memory. A change on `main`
  deploys by itself, unless it only touches things the server doesn't use.
- **There's room for 200 rooms at once**, and 20 for any one internet address. Those numbers are at the top of
  `src/room.rs`.

### Other options

```
./play.sh --port 8080           use another port
./play.sh --words mywords.txt   use another word list, one word per line
```

## Rules

- Players take turns fishing a tile. If you don't fish in 10 seconds, the game does it for you.
- Anyone can call a word at any time. Whoever takes a word fishes next, and play goes on from them.
- A steal uses **every** letter of one or more words, plus loose tiles. Taking a single word needs
  at least one loose tile. Joining two or more needs none: TEA + RING makes GRANITE.
- You can extend and join your own words too.
- A steal can't be another form of a word it takes. CARE can become SCARE, but not CARES or CAREFUL.
- Every new word is shown to everyone as it's made: its tiles lift off the board, spell it, and land with
  its new owner. The game goes on meanwhile.
- If a word can be made in several ways, whoever called it clicks the words to steal, and the game stands
  still until they have. Words that every way needs are picked already. After 10 seconds it takes the
  most letters it can from opponents. It doesn't ask if the only difference is which of two equal words
  the same player loses, unless there are curses about.
- When the bag is empty, a 10-second last call starts. Every new word restarts it.
- Most letters wins. Ties go to the longest word, then to whoever made theirs first.

The host can change the tiles, game length, timers, shortest word and word-form rule before a game.
The word-form rule sets what a steal can't be:

| Steals not allowed | BAKES | BAKED | BAKER |
| --- | --- | --- | --- |
| Any word with the same root (the default) | No | No | No |
| A plural, tense or comparison | No | No | Yes |
| The same word plus an S | No | Yes | Yes |
| None, anything goes | Yes | Yes | Yes |

"The same word plus an S" goes by spelling alone, so it also stops PRINCES from becoming PRINCESS. BOX can
still become BOXES.

When the game ends, the results and the setup of the next game are on one screen. Whatever changes there,
from settings to crews, leaves the results as they are. Click any word to see the best known words that could
have stolen it, and for how long each was possible.

If you lose your connection, reopen the page to get your seat back. Your words can be stolen while
you're away. People can also join a game that has already started.

## Pirate crews

Everyone is in a crew, and starts as the captain of a crew of one. Between games you can name
your crew, or give it up and become somebody else's lackey. The host can choose for anyone, bots too. Crews can
be of any size. If a captain leaves, their first lackey takes over. Somebody who joins during a game picks a crew
on their way in, or starts their own, and keeps to it until the game is over. It's a way for somebody who
would never win by themselves to be a sidekick to somebody who might.

- A crew wins or loses on its combined score.
- Everyone keeps their own words. You can build on a crewmate's word as you can on your own, with the same
  word-form rule. That's worth only the letters you add, so nobody takes a crewmate's word if there's another way.
- Curses stay with whoever holds the cursed word. Crewmates see each other's cursed tiles, and can take a
  curse off somebody by building on that word. Fog doesn't hide a crewmate's words.
- Pirate tools go to the crew with the lowest score, and everyone in it can use them. The
  Bounty License and Treasure Map go by what the crew sees and may call between them, and the map's three
  treasures are for the whole crew.

## Party mode

Turn it on in the room's settings to shake things up. Some tiles are cursed, and the crew in last
place gets some help.

### Curses

Some tiles secretly carry a curse. Whoever holds a word with that tile is cursed, and nobody else is
told. The more tiles of one curse you hold, the worse it gets:

| Curse | 1 tile | 2 | 3 | 4 or more |
| --- | --- | --- | --- | --- |
| Ballast: the shortest word you can call, steals included | 4 letters | 5 | 6 | 6 |
| Fog: how much of your opponents' words is hidden, oldest first. You can still steal them, and you still see each word while it's being taken | A quarter | Half | Three quarters | All |
| Rum: after taking a word, how much has to happen before you can call another. Either someone else takes a word, or the others fish three tiles between them. Your own tiles don't count. New tiles stay face down until you wake up. Last call wakes everyone | Once | Twice | 3 times | Once for each |

There is one way to get rid of a curse: somebody steals your word, and the curse goes with it.

When the game is over, everyone sees which curse was on which tile, and how many of each everybody had.

Out of 144 tiles, 6 are cursed on "A few", 10 on "Some" and 16 on "Lots".

### Pirate tools

The second, third and fourth quarters of the game each start with a pirate tool for the crew in last place. It
lasts until the quarter is over, and everyone can see who has it. If nobody is at least 5 letters behind
the leader, the tool waits until somebody is.

The game stops to announce a tool, and the clock with it. It goes on once everyone has tapped "Got it", or
after 30 seconds if somebody walked away.

| Tool | What it shows |
| --- | --- |
| Spyglass | The letter on the next tile. Everyone can see that tile under the water, but not its letter. You can call a word that needs it right away: it waits, and is yours the moment the tile comes up. A new one takes its place |
| Bounty License | The 1 or 2 letters that would steal each of the three best words on the table, or extend it if it's yours, for a word most people know. Words that need only 1 letter come first, then the longest. The letters are in the middle or still to be fished, and turn gold when they're all in the middle. You can call that word early: it waits, and is yours the moment the letters are there. If they were all there and a rival uses them up, one more letter is numbered with its place in the new word, from the first on and up to half of it |
| Treasure Map | The tiles and words that hide a valuable, well-known word. A dotted line runs through them, from an anchor on its first letter to an X on its last. Each time anybody takes a word, one more letter is numbered, up to half of the word. If the map moves to another word, it shows as many letters of that one. After a treasure is dug up, that starts over. It's used up after three of those |

When the game is over, everyone sees the words that a crew's Treasure Map and Bounty License pointed to and that
the crew never made.

Each tool turns up once a game, in any order. A bot with a tool plays like the next level up.

On your own screen, cursed tiles are black and red. An icon for each thing you hold sits above the words
on a phone, or in the sidebar on a laptop. Tap it or point at it to read what it does. If you're playing
in one room, mind who can see your screen.

The host can choose how many tiles are cursed, and which curses and tools can turn up. To change the
numbers, edit the top of `src/curses.rs` and `src/tools.rs`, and the matching text in `web/src/party.tsx`.

### Keys

| Key | Does |
| --- | --- |
| Letters | Spell a word |
| Enter | Call it |
| Space | Fish a tile, on your turn |
| Esc | Clear the word. If there is none, forget the one waiting for the next tile |
| Up arrow | Bring back your last word |

On a phone, tap the word box to bring up your keyboard. Its space bar fishes a tile and its Go key
calls the word. The buttons beside the loose tiles open the log, shuffle, and show or hide your curses
and pirate tools. Phones suit two players best; for more, use laptops.

You can also tap loose tiles to add their letters.

## Fixing a word-form ruling

Which words count as forms of each other is worked out ahead of time, from three language
databases plus hand-checked corrections. It won't always match your group's opinion. To change a
ruling, edit that word's line in `data/words.tsv` and run `./play.sh` again. The columns are the
word, how common it is, its inflections, and its other relatives:

```
baker	42		bake
```

Deleting `bake` there would let BAKER steal BAKE. For lasting corrections, add a line to
`tools/exceptions.txt` and rebuild the file; `tools/build_word_forms.py` explains how.

## The code

| Where | What |
| --- | --- |
| `src/game.rs` | The rules. The caller says what time it is, and there's no networking, so it's easy to test |
| `src/config.rs` | The settings of a game |
| `src/board.rs` | What's on the table: loose tiles, words and players |
| `src/plan.rs` | How a word can be made from that |
| `src/bag.rs` | The tiles that are still to be fished |
| `src/letters.rs` | Letters, and how many there are of each |
| `src/dict.rs` | Word list and word forms |
| `src/crew.rs` | Pirate crews: who wins or loses with whom |
| `src/party.rs` | Party mode: what a player gets to see |
| `src/curses.rs` | The curses |
| `src/tools.rs` | The pirate tools, and who gets them |
| `src/clock.rs` | When the turn ends, and what the game can stand still for |
| `src/choice.rs` | Letting players choose what to steal |
| `src/advice.rs` | What the Treasure Map and the Bounty License show |
| `src/lesson.rs` | The lessons: their steps and tiles. The words are in `web/src/lesson.tsx` |
| `src/hindsight.rs` | How a word could have been stolen, for the results screen |
| `src/bot.rs` | Bots, and the words nobody spotted |
| `src/room.rs` | One task per room: players, turns, timers |
| `src/protocol.rs` | Messages between browser and server |
| `src/web.rs`, `src/main.rs` | Web server and start-up |
| `render.yaml` | How Render runs the game online |
| `web/src/` | The page, in TypeScript with Preact |
| `tests/` | Rules, rooms, and full bot games |

[STYLE.md](STYLE.md) says how the code is written, and why.

Run the tests with `cargo test`. To see how the bots play after changing `src/bot.rs`, run
`cargo test --release --test bot_lab -- --ignored --nocapture`. It also measures how much party mode
evens things out. The built page is included in `web/dist`, so you only need Node if
you change something under `web/`. `./play.sh` then rebuilds the page for you. Commit `web/dist` and
`web/dist.sum` along with your change. For live reloading, run the server, then `npm run dev` in `web/`.

## Credits

The dictionary is [YAWL](https://github.com/elasticdog/yawl), a public domain word list for word
games. It includes many British words that North American Scrabble doesn't. To use another list, run
`./play.sh --words <file>`. Word forms come from [MorphyNet](https://github.com/kbatsuren/MorphyNet) (CC BY-SA),
[WordNet](https://wordnet.princeton.edu) and [LemmInflect](https://github.com/bjascob/LemmInflect).
Word frequencies come from [wordfreq](https://github.com/rspeer/wordfreq) (CC BY-SA). Fonts are Big
Shoulders Stencil and Bricolage Grotesque (OFL).
