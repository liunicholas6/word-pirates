// Mirrors src/protocol.rs.

/** "tutor" only plays in lessons. */
export type Level = "easy" | "medium" | "hard" | "tutor";
export type Lesson = "basics" | "party";

/** Which words are too close to a word to steal it. Roughly strictest first. */
export type FormRule = "root" | "inflections" | "s_hook" | "unrestricted";

export interface Config {
  /** The tiles in the bag before anything is fished. */
  full_bag: Counts;
  replacement: boolean;
  tiles: number;
  fish_secs: number;
  last_call_secs: number;
  min_len: number;
  form_rule: FormRule;
  party: boolean;
  party_amount: "few" | "some" | "many";
  curses: Curse[];
  tools: Tool[];
}

/** How many there are of each letter, from a to z. letters.ts has what can be done with it. */
export type Counts = number[] & { readonly kind: "counts" };

/** Words that the host adds for a match. */
export interface AddedWords {
  words: string[];
  /** What was pasted but can't be a word in this game. */
  left_out: string[];
}

/** A crew goes by the id of its captain (see `crewUnder`). */
export type Crew = number & { readonly kind: "crew" };

export type Curse = "ballast" | "fog" | "rum";
export type Tool = "spyglass" | "bounty_license" | "treasure_map";

/** Words that others must take, or tiles that anybody must fish. */
export interface Sleep {
  words: number;
  tiles: number;
}

export type HeldCurse = {
  /** Tiles of this curse. More make it stronger. */
  stacks: number;
} & (
  | { curse: "ballast"; /** The shortest word I may call. */ min_len: number }
  | { curse: "fog" }
  | { curse: "rum"; /** What it takes to wake me up after I take a word. */ full_sleep: Sleep; /** What it still takes, if I'm asleep now. */ asleep: Sleep | null }
);

export type HeldTool = {
  /** How many tiles until it's gone. */
  tiles: number;
} & (
  | { tool: "spyglass"; /** The next tile. */ next: string | null }
  | { tool: "bounty_license"; bounties: Bounty[] }
  | { tool: "treasure_map"; /** How many treasures it's still good for. */ left: number; map: TreasureMap | null }
);

/** A word I've called that I can't take yet. */
export interface Queued {
  word: string;
  /** The letters it's waiting for. */
  letters: string[];
  /** The tool that lets it wait for those. Without one, it only waits for me to wake up. */
  tool: Tool | null;
}

export interface TreasureMap {
  length: number;
  /** How common the word is, 0 (rare) to 100 (everyday). */
  known: number;
  tiles: number[];
  words: number[];
  /** The tiles for its first letters, as many as have been given away, and for its last. They're loose or in one of those words. */
  opening: Tile[];
  end: Tile;
}

/** A word worth taking, and the letters that would do it. */
export interface Bounty {
  word: number;
  letters: string[];
  /** How the word they would make begins, as far as that has been given away. */
  opening: string;
  /** All of the letters are in the middle right now. */
  ready: boolean;
}

export interface Steal {
  word: string;
  letters: string;
  with: string[];
  secs: number;
}

export type LogEntry =
  | ({ kind: "claim" } & Claim)
  | { kind: "equipped"; crew: Crew; tool: Tool };

export interface Tile {
  id: number;
  letter: string;
}

/** Who somebody is, and how they're doing. */
export interface Sailor {
  id: number;
  name: string;
  flag: number;
  /** Everyone is in one. Those who play for themselves are its captain and only member. */
  crew: Crew;
  /** What they named the crew they're the captain of. */
  crew_name: string | null;
  score: number;
}

/** Somebody in the room. */
export interface Player extends Sailor {
  bot: Level | null;
  online: boolean;
  left: boolean;
  /** They joined during the game and still have to pick a crew. */
  boarding: boolean;
  wins: number;
}

export interface Word {
  id: number;
  owner: number;
  tiles: Tile[];
  /** Lost in Fog. The letters are question marks. */
  hidden: boolean;
}

export interface PastWord {
  word: string;
  owner: number;
  /** The ids of its tiles, letter by letter. */
  tiles: number[];
}

export interface Claim {
  player: number;
  word_id: number;
  /** In the log, question marks if it's lost in Fog by now. As it happens, everyone can read it. */
  word: string;
  /** The ids of its tiles, letter by letter. The ones that aren't in `took` were loose. */
  tiles: number[];
  took: PastWord[];
  from_pot: number;
}

export interface Standing {
  crew: Crew;
  score: number;
  longest: string;
  words: number;
  rank: number;
}

/** Nobody can fish or call until this is over. */
export type Pause = {
  /** Until play goes on by itself. */
  ms_left: number;
} & (Award | Choice);

/** Everyone is told that `crew` got a tool, and `ready` lists who is done reading. */
export interface Award {
  kind: "award";
  crew: Crew;
  tool: Tool;
  ready: number[];
}

/** `player` is choosing how to make a word. Only they are told more. */
export interface Choice {
  kind: "choice";
  player: number;
  offer: Offer | null;
}

export interface Offer {
  word: string;
  /** Every word that can be stolen for it. */
  words: OfferedWord[];
  /** Which of those each way takes. Best first: that one is taken if time runs out. */
  ways: number[][];
}

export interface OfferedWord {
  id: number;
  /** In alphabetical order. Also known if the word is lost in Fog. */
  letters: string;
}

export interface Game {
  phase: "fishing" | "last_call" | "over";
  current: number | null;
  /** How long the turn lasts, counted from when play goes on if it's standing still. */
  ms_left: number;
  ms_total: number;
  tiles_left: number;
  pot: Tile[];
  words: Word[];
  log: LogEntry[];
  /** Cursed tiles I know about: mine and my crewmates', or all of them once the game is over. */
  marks: [number, Curse][];
  /** The curses I have. */
  curses: HeldCurse[];
  /** The tools that my crew has, and what they show. */
  tools: HeldTool[];
  /** The word I'll take as soon as I can. */
  queued: Queued | null;
  /** Who can use which tools. A crew's are listed for each of its members. */
  holders: { player: number; tool: Tool; tiles: number }[];
  /** What the game is standing still for. */
  pause: Pause | null;
  /** Once the game is over. */
  aftermath: Aftermath | null;
}

/** How a game went. */
export interface Aftermath {
  /** Everyone who played, as they were when it ended. */
  cast: Sailor[];
  standings: Standing[];
  /** Every play. */
  claims: Claim[];
  /** Words that nobody spotted. */
  missed: Making[];
  /** Words that a crew's tools pointed to, and that the crew never made. */
  hints: Hint[];
}

/** A word that could have been made, and the words it would have taken. */
export interface Making {
  word: string;
  took: string[];
}

export interface Hint extends Making {
  crew: Crew;
  tool: Tool;
}

export type RoomEvent =
  | { kind: "fish"; player: number; tile: Tile; timed_out: boolean }
  | LogEntry
  | { kind: "last_call" }
  | { kind: "over" }
  | { kind: "joined" | "returned" | "left" | "start"; player: number };

export interface State {
  host: number;
  stage: "lobby" | "playing" | "over";
  config: Config;
  /** For the next game. Null while one is being played. */
  added_words: AddedWords | null;
  players: Player[];
  game: Game | null;
  coach: Coach | null;
  events: RoomEvent[];
}

/** Where a lesson is. */
export interface Coach {
  lesson: Lesson;
  /** What the clock is waiting for, if it stands still. `word` is one that would do. */
  step: { kind: "card" | "fish" | "watch" | "call"; id: string; curse: Curse | null; tool: Tool | null; word: string | null } | null;
}

export type Reason =
  | { why: "not_playing" | "not_a_word" | "missing_letters" | "license_expired" }
  | { why: "too_short"; min: number }
  | { why: "too_late"; by: number }
  | { why: "only_rearranged" | "blocked_form"; word: string }
  | ({ why: "asleep" } & Sleep)
  | { why: "ballast"; min: number }
  | { why: "paused" };

export type ErrorKind = "no_such_room" | "room_full" | "too_many_rooms" | "too_many_rooms_from_address" | "bad_message" | "removed" | "replaced";

export type ServerMsg =
  | { t: "welcome"; you: number; code: string; token: string }
  | ({ t: "state" } & State)
  | { t: "reject"; word: string; reason: Reason; /** The word had been waiting. */ queued: boolean }
  | { t: "steals"; word: number; steals: Steal[] }
  | { t: "error"; error: ErrorKind };

export type ClientMsg =
  | { t: "ready" }
  | { t: "unqueue" }
  | { t: "next" }
  | { t: "create"; name: string }
  | { t: "learn"; name: string; lesson: Lesson }
  | { t: "join"; code: string; name: string; token?: string }
  | { t: "fish" | "leave" | "start" | "end_game" }
  | { t: "claim"; word: string }
  | { t: "choose"; way: number }
  | { t: "steals"; word: number }
  | { t: "config"; config: Config }
  | { t: "added_words"; text: string }
  | { t: "add_bot"; level: Level }
  | { t: "remove"; player: number }
  | { t: "enlist"; player: number; crew: Crew }
  | { t: "name_crew"; name: string };

/** What can open a connection. */
export type Hello = ClientMsg & { t: "create" | "join" | "learn" };
