# Rules

How to play Word Pirates. [README.md](README.md) says why.

## The game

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
The tiles can be those of Bananagrams (144) or Scrabble without the blanks (98), or 144 with each letter as
common as it is in English. Or build your own bag: say how many tiles there are of each letter, from 0 to 99. It
starts from the bag that was picked before, and needs at least 10 tiles. A game can't be longer than 300 tiles, so
it leaves some of a bigger bag unfished.

The word-form rule sets what a steal can't be:

| Steals not allowed | BAKES | BAKED | BAKER |
| --- | --- | --- | --- |
| Any word with the same root (the default) | No | No | No |
| A plural, tense or comparison | No | No | Yes |
| The same word plus an S | No | Yes | Yes |
| None, anything goes | Yes | Yes | Yes |

"The same word plus an S" goes by spelling alone, so it also stops PRINCES from becoming PRINCESS. BOX can
still become BOXES.

The host can also paste a list of words, which are added to the dictionary for that match. Everyone can read the
list before the game and call the words on it. Bots and pirate tools treat them as everyday words. The word-form rule
covers them too: a word that the dictionary doesn't know counts as a form of another if it's that word with a common
ending, such as YEETED or YEETER after YEET.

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
| Rum: after taking a word, how many tiles have to be fished before you can take another, no matter by whom. Each word that someone else takes counts as three. You can call one word in your sleep: it waits, and is yours the moment you wake up, if it can still be made. The number on the icon is how many tiles you sleep for each time, and the word box counts down. Last call wakes everyone | 3 tiles | 6 | 9 | 3 for each |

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
| Treasure Map | The tiles and words that hide the longest well-known word. Letters taken from rivals don't make it worth more. If several words are as long, it's the one that's hardest to steal afterwards. A dotted line runs through them, from an anchor on its first letter to an X on its last, both numbered with their places in the word. Each time anybody takes a word, one more letter is numbered, up to half of the word. If the map moves to another word, it shows as many letters of that one. After a treasure is dug up, that starts over. It's used up after three of those |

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
| Esc | Clear the word. If there is none, forget the one that's waiting |
| Up arrow | Bring back your last word |

On a phone, tap the word box to bring up your keyboard. Its space bar fishes a tile and its Go key
calls the word. The buttons beside the loose tiles open the log, shuffle, and show or hide your curses
and pirate tools. Phones suit two players best; for more, use laptops.

You can also tap loose tiles to add their letters.

## Lessons for new players

The home page has two lessons of about 10 minutes each, against a bot that's easy to rob. To send
someone straight to one, add this to the game's address:

- `/?learn=basics` for the normal game
- `/?learn=party` for party mode, once they know the basics

The first few tiles are guided, with the clock stopped. After that it's a real game.
The tiles always come in the same order, so nobody's first game is short of vowels.
