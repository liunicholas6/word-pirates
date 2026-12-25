# Text index

Every place the game shows words to a player, with a link to the line in source. The links are relative, so they work on GitHub and in an editor, and they open the files on the branch you are reading this on.

- 🆕 was reworded when flipping became fishing, or when the spyglass learned to queue a word.
- `{curly}` parts are filled in by the game. ` / ` separates the versions of one text.

The wording here is a copy from when the index was made, so it does not follow your edits. Line numbers shift once a file gains or loses a line.

## Before you edit

- **Numbers are typed into the text.** The 10 seconds in "How to play" are the default in [game.rs](src/game.rs), and the host can change them. The fog amounts follow [curses.rs](src/curses.rs). "Three treasures" and "a quarter of the game" follow [tools.rs](src/tools.rs). The 20 seconds in the last call lesson follow [lesson.rs](src/lesson.rs). Rewording is safe, but a new number has to change there too.
- **The lesson hints depend on the scripted tiles.** TEN, W, H, PAR, TIES and "starts with P" match the letters dealt by [lesson.rs](src/lesson.rs).
- **Some text shows in several places.** The `about` of a curse or tool is in the lobby and in tooltips, and `now` is in the game and the lessons. Each is written once, in [party.tsx](web/src/party.tsx).
- **Rebuild the page afterwards:** `cd web && npm install && npm run build`. The server ships `web/dist`, so edits to `web/` do not show until then.

## Instructions and descriptions

### Home page

- [Home.tsx:126](web/src/Home.tsx#L126) *How to play:* Take turns fishing up letter tiles with the spacebar, or wait 10 seconds to fish up a tile automatically.
- [Home.tsx:129](web/src/Home.tsx#L129) Take letter tiles by calling words. You can call a word by anagramming tiles in the middle.
- [Home.tsx:132](web/src/Home.tsx#L132) Additionally, you can steal a word on the board by using all of its letters and adding at least one more from the middle:
- [Home.tsx:135](web/src/Home.tsx#L135) *Example:* care + s = scare
- [Home.tsx:137](web/src/Home.tsx#L137) You can also join whole words together:
- [Home.tsx:139](web/src/Home.tsx#L139) *Example:* tea + ring = granite
- [Home.tsx:142](web/src/Home.tsx#L142-L143) A steal has to make a different word, not another form of the same one. CARE can become SCARE, but not CARES or CAREFUL.
- [Home.tsx:146](web/src/Home.tsx#L146) When the bag is empty, everyone gets a last call. Each new word restarts it. Whoever has the most tiles at the end wins.
- [lesson.tsx:12](web/src/lesson.tsx#L12) *Learn to play button:* Never played? Start here. About 10 minutes, against a bot that's easy to rob.
- [lesson.tsx:13](web/src/lesson.tsx#L13) *Learn party mode button:* The same game with curses and pirate tools. About 10 minutes, once you know the basics.

### Lobby

- [Lobby.tsx:196](web/src/Lobby.tsx#L196-L197) Party mode. / Some tiles are secretly cursed. The more curses you hold, the more restrictions you have on the plays you can make. Every quarter of the game, whoever is last gets a pirate tool to help them catch up.
- [Lobby.tsx:167](web/src/Lobby.tsx#L167) *Same root rule:* BAKE can't become BAKED, BAKES or BAKER.
- [Lobby.tsx:168](web/src/Lobby.tsx#L168) *Inflections rule:* BAKE can't become BAKED or BAKES, but it can become BAKER.

### Curses

- [party.tsx:35](web/src/party.tsx#L35) *Ballast, in the lobby:* Short words won't do. Every word you call must be at least a certain length.
- [party.tsx:36](web/src/party.tsx#L36) *Ballast, while you have it:* Short words won't do! You may not call any word with fewer than {number} letters.
- [party.tsx:40](web/src/party.tsx#L40) *Fog, in the lobby:* Fog obscures your opponent's words.
- [party.tsx:41](web/src/party.tsx#L41) *Fog, while you have it:* Fog rolls in and hides {a quarter} of your opponents' words{, oldest first}. If you remember what's in there, you may still steal it.
- [party.tsx:29](web/src/party.tsx#L29) *Fog amounts, with the icon's ¼, ½, ¾, All:* a quarter / half / three quarters / all
- [party.tsx:45](web/src/party.tsx#L45) *Rum, in the lobby:* After taking a word, fall asleep until a number of tiles are fished up. You can't call words or see those tiles until you wake up.
- [party.tsx:46](web/src/party.tsx#L46) 🆕 *Rum, while you have it:* After taking a word, fall asleep until {a tile is} fished up. While you are asleep, you may not call any words, and new tiles stay face down.
- [party.tsx:182](web/src/party.tsx#L182-L183) *Under every curse:* Curses / are attached to a tile. Don't let anyone else know! If you're lucky, your cursed word may be stolen. The more you hold, the worse it gets.

### Pirate tools

- [party.tsx:53](web/src/party.tsx#L53) 🆕 *Spyglass, in the lobby:* Tile ahoy! See the next tile before anyone else does, and call a word with it before it's even there.
- [party.tsx:54](web/src/party.tsx#L54) 🆕 *Spyglass, while you have it:* Tile ahoy! The next one is {letter}. Call a word with it right away, and it's yours the moment that tile comes up. / The bag is empty. Nothing left to see.
- [party.tsx:55](web/src/party.tsx#L55) 🆕 *Spyglass, when you get it:* Tile ahoy! You can see which letter is on the next tile while it's still under water. Call a word with it right away, and you'll take it the moment the tile comes up.
- [party.tsx:56](web/src/party.tsx#L56) 🆕 *Spyglass, when someone else gets it:* They can see the next tile before anyone else does, and take a word the moment it comes up.
- [party.tsx:60](web/src/party.tsx#L60) *Bounty License, in the lobby:* Know what to hunt for. See which 1 or 2 letters would take the three best words on the table, your own included.
- [party.tsx:63](web/src/party.tsx#L63) *Bounty License, while you have it:* Know what to hunt for! Add these letters to the word they're pinned to and you can take it with a word you know. They light up when they're all in the middle. If the word is yours, make it longer before somebody steals it.
- [party.tsx:64](web/src/party.tsx#L64) *Bounty License, with nothing to show:* Know what to hunt for! There's no bounty on any word right now.
- [party.tsx:65](web/src/party.tsx#L65) *Bounty License, when you get it:* Know what to hunt for! Up to three words show the letters you need to steal them, or to make them longer if they're yours. They light up when those are all in the middle.
- [party.tsx:66](web/src/party.tsx#L66) *Bounty License, when someone else gets it:* They can see which letters to wait for to steal the best words, or to protect their own.
- [party.tsx:70](web/src/party.tsx#L70) *Treasure Map, in the lobby:* X marks the spot. See which tiles and words hide something valuable, and dig it up yourself. Good for three treasures.
- [party.tsx:73](web/src/party.tsx#L73) *Treasure Map, while you have it:* X marks the spot! There's a word with {number} letters in the marked tiles. It starts with the {letter} at the anchor and ends with the {letter} at the X. Use all of them. The map is good for {this last one}.
- [party.tsx:74](web/src/party.tsx#L74) *Treasure Map, with nothing to show:* X marks the spot! But there's no treasure on the table right now.
- [party.tsx:75](web/src/party.tsx#L75) *Treasure Map, when you get it:* X marks the spot! The yellow tiles and words hide something valuable. Its first letter has an anchor and its last an X. Use all of them to dig it up. The map is good for three treasures.
- [party.tsx:76](web/src/party.tsx#L76) *Treasure Map, when someone else gets it:* They can see which tiles hide a valuable word, three times.
- [party.tsx:274](web/src/party.tsx#L274) *Treasure Map, how well known the word is:* It's an everyday word. / It's a common word. / It's a less common word. / It's a rare word.
- [party.tsx:198](web/src/party.tsx#L198) *Under every tool:* Pirate tools / go to whoever is last, and everyone can see who has one.
- [party.tsx:199](web/src/party.tsx#L199) This one is yours for {number} more {tiles}. / This one is yours until the end.
- [party.tsx:134](web/src/party.tsx#L134) *Announcement:* {You} got a pirate tool!

### Lesson cards

Titles and texts are next to each other, so each link goes to the whole card.

- [lesson.tsx:48](web/src/lesson.tsx#L48-L57) 🆕 **Ahoy!** Fish for letter tiles, call out words, and steal from everyone else. Most letters at the end wins. You're up against {rival}, who can't resist a short word. We'll take the first few tiles slowly. Nothing happens until you're ready. Button: *Let's go*
- [lesson.tsx:58](web/src/lesson.tsx#L58-L68) **Stolen!** That's the heart of the game. To steal a word, use all of its letters and add at least one more. Scramble them however you like. The catch: it has to be a new word, not the old one with an ending stuck on.
- [lesson.tsx:69](web/src/lesson.tsx#L69-L82) 🆕 **Two in one bite!** One word can swallow as many others as you like, yours included. That's everything you need. {number} tiles to go, and now it's a real game. See a word? Call it. It doesn't have to be your turn. Whoever calls a word fishes next. Dawdle, and a tile gets fished for you. Short words are easy to steal. Help yourself to {rival}'s, and make yours longer. Button: *Play*
- [lesson.tsx:83](web/src/lesson.tsx#L83-L94) **You've been robbed!** {rival} turned your {word} into {word}. Nothing on the table is ever safe. So steal it back! The longer you make it, the harder it is to steal again.
- [lesson.tsx:95](web/src/lesson.tsx#L95-L99) **Last call!** The bag is empty. You have 20 seconds to find one more word, and every new word buys another 20. Button: *Go*
- [lesson.tsx:100](web/src/lesson.tsx#L100-L109) **Party mode** Same game, but some tiles are cursed, and whoever falls behind gets a pirate tool. In this lesson, you'll meet every one of them. Never played before? Take the first lesson, then come back. {rival} will wait. Button: *Let's go*
- [lesson.tsx:110](web/src/lesson.tsx#L110-L118) 🆕 **Your word is cursed!** See the black tile? That's {Rum}. After taking a word, you fall asleep until a tile is fished up. There's no shaking off a curse. But it's attached to the tile, so if somebody steals the word, the curse is theirs. Don't let anyone else know!
- [lesson.tsx:119](web/src/lesson.tsx#L119-L132) **Good riddance** {rival} turned your {word} into {word}, and took the {Rum} along with it. Some words, you're glad to lose. The more tiles of one curse you hold, the worse it gets. Tap a curse's icon to read what it does. Now it's a real game. {number} tiles to go. Button: *Play*
- [lesson.tsx:133](web/src/lesson.tsx#L133-L139) **Stolen, curse and all** {rival} turned your cursed {word} into {word}. The curse is {rival}'s problem now. Don't tell!
- [lesson.tsx:142](web/src/lesson.tsx#L142) *Under each new curse:* Keep it to yourself, and hope that somebody steals the word.
- [lesson.tsx:155](web/src/lesson.tsx#L155) *Under each new tool:* Pirate tools last for a quarter of the game. Normally they go to whoever is last. In this lesson they're all yours.
- [lesson.tsx:173](web/src/lesson.tsx#L173) *Above the title:* You are cursed! / You got a pirate tool!
- [lesson.tsx:44](web/src/lesson.tsx#L44) *Stand-ins for the two words:* your word / a longer one
- [lesson.tsx:149](web/src/lesson.tsx#L149) *Button when a card has none of its own:* Got it

### Lesson hints, above the loose tiles

- [lesson.tsx:198](web/src/lesson.tsx#L198) *Used in the first hint, on touch and with a keyboard:* Type it and press Call it. / Type it and press Enter.
- [lesson.tsx:203](web/src/lesson.tsx#L203) 🆕 Your turn. {Tap Fish} to fish up a tile.
- [lesson.tsx:203](web/src/lesson.tsx#L203) 🆕 *On touch and with a keyboard:* Tap Fish / Press the space bar
- [lesson.tsx:204](web/src/lesson.tsx#L204) 🆕 Your turn again. Fish a tile.
- [lesson.tsx:206](web/src/lesson.tsx#L206) Watch {rival}... / {rival}'s turn.
- [lesson.tsx:211](web/src/lesson.tsx#L211) Spot a word? {how} You never have to wait for your turn.
- [lesson.tsx:213](web/src/lesson.tsx#L213) {rival} took TEN, but now there's a W. Mix all four letters into a new word, and TEN is yours!
- [lesson.tsx:215](web/src/lesson.tsx#L215) Your own words can grow too. Add the H to your {short word} before {rival} does.
- [lesson.tsx:217](web/src/lesson.tsx#L217) {rival} has PAR and TIES. One word can take both at once! It starts with P, and this game is full of them.
- [lesson.tsx:224](web/src/lesson.tsx#L224) Stuck? Try {word}.

## Messages

### When a call is refused

- [Game.tsx:531](web/src/Game.tsx#L531) The game is over.
- [Game.tsx:532](web/src/Game.tsx#L532) Words need at least {number} letters.
- [Game.tsx:533](web/src/Game.tsx#L533) {word} isn't in the dictionary.
- [Game.tsx:534](web/src/Game.tsx#L534) The letters for {word} aren't all in play.
- [Game.tsx:535](web/src/Game.tsx#L535) {name} got there first.
- [Game.tsx:536](web/src/Game.tsx#L536) {word} only rearranges {word}. Add a tile or another word.
- [Game.tsx:537](web/src/Game.tsx#L537) 🆕 You're asleep until {number} more {tiles are} fished up.
- [Game.tsx:538](web/src/Game.tsx#L538) Ballast: you need at least {number} letters.
- [Game.tsx:539](web/src/Game.tsx#L539) Not yet. First do what it says up there. / Hold on, everyone's reading.
- [Game.tsx:540](web/src/Game.tsx#L540) {word} is a form of {word}, so it can't steal it.
- [Game.tsx:542](web/src/Game.tsx#L542) 🆕 *In front of any of these, when the word was queued with the spyglass:* {word} is off.

### Problems on the home page

- [main.tsx:16](web/src/main.tsx#L16) That room isn't open. Check the code with whoever started it.
- [main.tsx:17](web/src/main.tsx#L17) That room already has 8 players.
- [main.tsx:18](web/src/main.tsx#L18) The server is hosting as many rooms as it can. Try again in a while.
- [main.tsx:19](web/src/main.tsx#L19) The host removed you from the room.
- [main.tsx:20](web/src/main.tsx#L20) You're playing in another tab or on another device.
- [main.tsx:118](web/src/main.tsx#L118) That room has closed, because the game was restarted.
- [main.tsx:160](web/src/main.tsx#L160) *Bar over any screen:* Connection lost. Reconnecting...
- [Home.tsx:32](web/src/Home.tsx#L32) Type your name first.
- [Home.tsx:38](web/src/Home.tsx#L38) Room codes have 4 letters.

### Turn and last call

- [Game.tsx:156](web/src/Game.tsx#L156) *Phone:* The bag is empty. Every new word restarts the clock.
- [Game.tsx:484](web/src/Game.tsx#L484) *Laptop:* Last call. / The bag is empty. {seconds}s left, and every new word restarts the clock.
- [Game.tsx:485](web/src/Game.tsx#L485) *Phone:* Last call / {seconds}s left
- [Game.tsx:490](web/src/Game.tsx#L490) 🆕 *Button, on laptop and phone, and its key:* Fish a tile / Fish / Space
- [Game.tsx:495](web/src/Game.tsx#L495) 🆕 *Laptop:* {name} fishes next
- [Game.tsx:496](web/src/Game.tsx#L496) 🆕 *Phone:* fishes next / fishes in {seconds}
- [Game.tsx:381](web/src/Game.tsx#L381) *Empty word box:* Asleep for {number} more {tiles} / Tap here to type / Type a word

### Log

- [Game.tsx:500](web/src/Game.tsx#L500) *Whose word:* your own / their own / your / {name}'s
- [Game.tsx:504](web/src/Game.tsx#L504) {name} called {word}
- [Game.tsx:505](web/src/Game.tsx#L505) {name} turned {their own} {word} and {your} {word} into {word}
- [Game.tsx:507](web/src/Game.tsx#L507) {name} got a {tool}

## Labels and buttons

### Home page

- [Home.tsx:55](web/src/Home.tsx#L55) *Title:* Word Pirates
- [Home.tsx:54](web/src/Home.tsx#L54) *Spelled in flags:* WORD PIRATES
- [Home.tsx:68](web/src/Home.tsx#L68) Go back to room {code} as {name}
- [Home.tsx:72](web/src/Home.tsx#L72) Your name
- [Home.tsx:85](web/src/Home.tsx#L85) *After a link to a lesson:* I want a normal game
- [Home.tsx:90](web/src/Home.tsx#L90) Room code
- [Home.tsx:106](web/src/Home.tsx#L106) Join room
- [Home.tsx:110](web/src/Home.tsx#L110) Start a new room
- [Home.tsx:124](web/src/Home.tsx#L124) How to play
- [lesson.tsx:12](web/src/lesson.tsx#L12) Learn to play
- [lesson.tsx:13](web/src/lesson.tsx#L13) Learn party mode

### Lobby

- [Lobby.tsx:56](web/src/Lobby.tsx#L56) Anyone with this link can join: / Join from any device on the same Wi-Fi:
- [Lobby.tsx:65](web/src/Lobby.tsx#L65) Link copied / Copy link
- [Lobby.tsx:73](web/src/Lobby.tsx#L73) Players
- [Lobby.tsx:81](web/src/Lobby.tsx#L81) you
- [Lobby.tsx:82](web/src/Lobby.tsx#L82) host
- [Lobby.tsx:83](web/src/Lobby.tsx#L83) {easy} bot
- [Lobby.tsx:84](web/src/Lobby.tsx#L84) reconnecting
- [Lobby.tsx:85](web/src/Lobby.tsx#L85) win / wins
- [Lobby.tsx:90](web/src/Lobby.tsx#L90) Remove
- [Lobby.tsx:98](web/src/Lobby.tsx#L98) Add a bot
- [Lobby.tsx:8](web/src/Lobby.tsx#L8) *Bot levels:* Easy / Medium / Hard / Tutor
- [Lobby.tsx:108](web/src/Lobby.tsx#L108) Start the game
- [Lobby.tsx:110](web/src/Lobby.tsx#L110) {host} will start the game.
- [Lobby.tsx:112](web/src/Lobby.tsx#L112) Leave room

### Settings

- [Lobby.tsx:153](web/src/Lobby.tsx#L153) Settings
- [Lobby.tsx:154](web/src/Lobby.tsx#L154) Tiles / Bananagrams (144) / Scrabble, no blanks (98)
- [Lobby.tsx:157](web/src/Lobby.tsx#L157) After a tile is drawn / It stays out of the bag / It goes back in the bag
- [Lobby.tsx:160](web/src/Lobby.tsx#L160) Game length / tiles
- [Lobby.tsx:161](web/src/Lobby.tsx#L161) 🆕 Time to fish / seconds
- [Lobby.tsx:162](web/src/Lobby.tsx#L162) Last call / seconds
- [Lobby.tsx:163](web/src/Lobby.tsx#L163) Shortest word / letters
- [Lobby.tsx:164](web/src/Lobby.tsx#L164) A steal can't be / Any word with the same root / A plural, tense or comparison
- [Lobby.tsx:170](web/src/Lobby.tsx#L170) Cursed tiles / A few / Some / Lots
- [Lobby.tsx:204](web/src/Lobby.tsx#L204) What can turn up ({number} of {number})
- [Lobby.tsx:205](web/src/Lobby.tsx#L205) Curses
- [Lobby.tsx:206](web/src/Lobby.tsx#L206) Pirate tools

### Names

- [party.tsx:34](web/src/party.tsx#L34) Ballast
- [party.tsx:39](web/src/party.tsx#L39) Fog
- [party.tsx:44](web/src/party.tsx#L44) Rum
- [party.tsx:52](web/src/party.tsx#L52) Spyglass
- [party.tsx:59](web/src/party.tsx#L59) Bounty License
- [party.tsx:69](web/src/party.tsx#L69) Treasure Map
- [room.rs:444](src/room.rs#L444-L445) *Bots:* Barnacle Bess / Gunner Gus / Salty Quill / Cutlass Kate / Bilge Boris / Anchor Ann / Rusty Hook / Mizzen Max
- [room.rs:448](src/room.rs#L448) *A bot once those run out:* Deckhand
- [room.rs:271](src/room.rs#L271) *A player with no name:* Sailor
- [room.rs:504](src/room.rs#L504) *The bot in the lessons:* Gunner Gus

### Game

- [Game.tsx:155](web/src/Game.tsx#L155) *Top left:* Room {code}
- [Game.tsx:560](web/src/Game.tsx#L560) *Laptop and phone, top bar:* {number} {tiles} left
- [Game.tsx:218](web/src/Game.tsx#L218) *Phone, by the loose tiles:* {number} left
- [Game.tsx:194](web/src/Game.tsx#L194) No loose tiles
- [Game.tsx:199](web/src/Game.tsx#L199) Shuffle
- [Game.tsx:200](web/src/Game.tsx#L200) Hide log / Show log
- [Game.tsx:259](web/src/Game.tsx#L259) Log
- [Game.tsx:260](web/src/Game.tsx#L260) Close
- [Game.tsx:236](web/src/Game.tsx#L236) Call it
- [Game.tsx:245](web/src/Game.tsx#L245) Curses and pirate tools {number}
- [Game.tsx:402](web/src/Game.tsx#L402) *By a player's name:* left / reconnecting
- [Game.tsx:46](web/src/Game.tsx#L46) *You, and a player who is gone:* You / Someone
- [Game.tsx:224](web/src/Game.tsx#L224) *If the rival has no name:* The bot
- [lesson.tsx:188](web/src/lesson.tsx#L188) The bot
- [party.tsx:127](web/src/party.tsx#L127) Someone
- [Game.tsx:563](web/src/Game.tsx#L563) Menu
- [Game.tsx:566](web/src/Game.tsx#L566) Turn sound on / Turn sound off
- [Game.tsx:567](web/src/Game.tsx#L567) End the game now
- [Game.tsx:568](web/src/Game.tsx#L568) Leave the game
- [Game.tsx:569](web/src/Game.tsx#L569) Keep playing
- [party.tsx:258](web/src/party.tsx#L258) *Under curses and tools not opened yet:* Tap one to read it
- [party.tsx:138](web/src/party.tsx#L138) Waiting for {names}
- [party.tsx:139](web/src/party.tsx#L139) Got it

### Results

- [Results.tsx:30](web/src/Results.tsx#L30) Nobody called a word
- [Results.tsx:32](web/src/Results.tsx#L32) It's a tie
- [Results.tsx:34](web/src/Results.tsx#L34) You win
- [Results.tsx:35](web/src/Results.tsx#L35) {name} wins
- [Results.tsx:46](web/src/Results.tsx#L46) Take this lesson again
- [Results.tsx:50](web/src/Results.tsx#L50) Play again
- [Results.tsx:51](web/src/Results.tsx#L51) Change settings
- [Results.tsx:54](web/src/Results.tsx#L54) {host} can start another game.
- [Results.tsx:56](web/src/Results.tsx#L56) Finish / Leave room
- [Results.tsx:61](web/src/Results.tsx#L61) {Tap} a word to see how it could have been stolen.
- [Results.tsx:71](web/src/Results.tsx#L71) (you)
- [Results.tsx:99](web/src/Results.tsx#L99) Biggest heist
- [Results.tsx:101](web/src/Results.tsx#L101) {name} took
- [Results.tsx:102](web/src/Results.tsx#L102) {word} from {their own pile}
- [Results.tsx:103](web/src/Results.tsx#L103) to make:
- [Results.tsx:110](web/src/Results.tsx#L110) Most steals
- [Results.tsx:111](web/src/Results.tsx#L111) {name}, with {number}.
- [Results.tsx:116](web/src/Results.tsx#L116) Still on the table
- [Results.tsx:117](web/src/Results.tsx#L117) Nobody spotted these at the end:
- [Results.tsx:122](web/src/Results.tsx#L122) from
- [Results.tsx:125](web/src/Results.tsx#L125) loose tiles
- [Results.tsx:142](web/src/Results.tsx#L142) Looking...
- [Results.tsx:144](web/src/Results.tsx#L144) Nobody could have stolen {word}. The right letters never came up.
- [Results.tsx:150](web/src/Results.tsx#L150) possible for {time}
- [Results.tsx:138](web/src/Results.tsx#L138) second / seconds / min
- [Results.tsx:13](web/src/Results.tsx#L13) You / Someone

### Browser tab and link previews

- [index.html:9](web/index.html#L9) Word Pirates
- [index.html:7](web/index.html#L7) Call words. Steal words. Most letters wins.

## Read aloud by screen readers, or shown on hover

- [Lobby.tsx:50](web/src/Lobby.tsx#L50) Room code {letters}
- [Lobby.tsx:54](web/src/Lobby.tsx#L54) QR code that opens this room
- [Lobby.tsx:89](web/src/Lobby.tsx#L89) Remove {name}
- [Game.tsx:172](web/src/Game.tsx#L172) Loose tiles
- [Game.tsx:177](web/src/Game.tsx#L177) Face down until you wake up
- [Game.tsx:207](web/src/Game.tsx#L207) Curses and pirate tools: {number}
- [Game.tsx:216](web/src/Game.tsx#L216) Log
- [Game.tsx:217](web/src/Game.tsx#L217) Shuffle
- [Game.tsx:257](web/src/Game.tsx#L257) Log
- [Game.tsx:278](web/src/Game.tsx#L278) Your word
- [Game.tsx:401](web/src/Game.tsx#L401) Has a {tool}
- [Game.tsx:403](web/src/Game.tsx#L403) {number} letters
- [Game.tsx:371](web/src/Game.tsx#L371) 🆕 {word} is waiting for the next tile
- [Game.tsx:374](web/src/Game.tsx#L374) 🆕 Don't take {word} / Don't take it
- [Game.tsx:415](web/src/Game.tsx#L415) , bounty: {letters}, ready
- [party.tsx:130](web/src/party.tsx#L130) New pirate tool
- [party.tsx:228](web/src/party.tsx#L228) Your curses and pirate tools
- [party.tsx:252](web/src/party.tsx#L252) , new
- [water.tsx:65](web/src/water.tsx#L65) Next tile: {letter} / The next tile, still under water

## For whoever runs the game

### Terminal

- [main.rs:10](src/main.rs#L10) *Start of the --help text:* Word Pirates: a word-stealing game for 2 to 8 players
- [main.rs:34](src/main.rs#L34) --port needs a number
- [main.rs:35](src/main.rs#L35) {port} is not a valid port
- [main.rs:37](src/main.rs#L37) --words needs a file
- [main.rs:39](src/main.rs#L39) --lan-ip needs an address
- [main.rs:40](src/main.rs#L40) {address} is not an IPv4 address
- [main.rs:47](src/main.rs#L47) Unknown option {option}
- [main.rs:87](src/main.rs#L87) Can't read {file}: {error}
- [main.rs:90](src/main.rs#L90) {file} has no usable words. Put one word on each line.
- [main.rs:96](src/main.rs#L96) Port {port} is already in use. Is the game running in another window? If not, try --port {port}.
- [main.rs:98](src/main.rs#L98) Can't listen on port {port}: {error}
- [main.rs:102](src/main.rs#L102) Word Pirates is running with {number} words.
- [main.rs:103](src/main.rs#L103) On this computer:
- [main.rs:106](src/main.rs#L106) On the same Wi-Fi:
- [main.rs:109](src/main.rs#L109) No network found, so only this computer can play.
- [main.rs:116](src/main.rs#L116) Press Ctrl+C to stop.
- [main.rs:121](src/main.rs#L121) Goodbye.
- [main.rs:140](src/main.rs#L140) No public link: cloudflared isn't installed. On a Mac, run: brew install cloudflared
- [main.rs:144](src/main.rs#L144) Opening a public link...
- [main.rs:149](src/main.rs#L149) Public link, for friends anywhere:
- [main.rs:156](src/main.rs#L156) The public link has closed. Players on your Wi-Fi aren't affected. / cloudflared said:
- [play.sh:8](play.sh#L8) Word Pirates needs Rust. Install it from https://rustup.rs, then run this again.
- [play.sh:13](play.sh#L13) Word Pirates needs Rust 1.80 or newer, and you have {version}.
- [play.sh:14](play.sh#L14) Run this, then try again: / rustup update stable
- [play.sh:18](play.sh#L18) Building the game. The first time takes a minute or two.
- [play.sh:31](play.sh#L31) The public link needs a small program from Cloudflare. No account needed.
- [play.sh:32](play.sh#L32) Install it with this, then run ./play.sh --tunnel again:
- [play.sh:34](play.sh#L34) brew install cloudflared
- [web.rs:60](src/web.rs#L60) *A wrong address in the browser:* Not found

### README

- [README.md:6](README.md?plain=1#L6) Play
- [README.md:19](README.md?plain=1#L19) Lessons for new players
- [README.md:30](README.md?plain=1#L30) Friends who aren't on your Wi-Fi
- [README.md:46](README.md?plain=1#L46) Other options
- [README.md:53](README.md?plain=1#L53) Rules
- [README.md:73](README.md?plain=1#L73) Party mode
- [README.md:78](README.md?plain=1#L78) Curses
- [README.md:93](README.md?plain=1#L93) Pirate tools
- [README.md:116](README.md?plain=1#L116) Keys
- [README.md:132](README.md?plain=1#L132) Fixing a word-form ruling
- [README.md:146](README.md?plain=1#L146) The code
- [README.md:171](README.md?plain=1#L171) Credits
