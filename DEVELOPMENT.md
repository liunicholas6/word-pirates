# Building and running Word Pirates

How to run the game, put it online, and change it. [RULES.md](RULES.md) says how to play.

## Run it on your laptop

```
./play.sh
```

You need [Rust](https://rustup.rs) 1.80 or newer. The first run takes a minute or two to build.
Then open http://localhost:1717, start a room, and have people scan the QR code or type the link.

- **macOS may ask** whether to accept incoming connections. Click Allow, or nobody else can join.
- **Everyone must be on the same Wi-Fi.** Guest networks often stop devices from seeing each other.
- **If the Wi-Fi link has the wrong address**, set it: `./play.sh --lan-ip 192.168.1.20`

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
| `src/added_words.rs` | The words that the host adds for a match |
| `src/crew.rs` | Pirate crews: who wins or loses with whom |
| `src/party.rs` | Party mode: what a player gets to see |
| `src/curses.rs` | The curses |
| `src/tools.rs` | The pirate tools, and who gets them |
| `src/queue.rs` | Words that are called before they can be taken |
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
| `web/src/bags.json` | The ready-made bags, for both the page and the server |
| `tests/` | Rules, rooms, and full bot games |

[STYLE.md](STYLE.md) says how the code is written, and why.

Run the tests with `cargo test`. Whatever is left to chance in them comes from a fixed seed, so a test that fails will
fail again. After changing what players get to see, also try
`cargo test --release --test rooms many_games -- --ignored`, which checks hundreds of party games in a
minute or two. To see how the bots play after changing `src/bot.rs`, run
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
