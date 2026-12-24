// Mirrors src/protocol.rs.

/** "tutor" only plays in lessons. */
export type Level = "easy" | "medium" | "hard" | "tutor";
export type Lesson = "basics" | "party";

export interface Config {
  tile_set: "bananagrams" | "scrabble";
  replacement: boolean;
  tiles: number;
  flip_secs: number;
  last_call_secs: number;
  min_len: number;
  form_rule: "root" | "inflections";
  party: boolean;
  party_amount: "few" | "some" | "many";
  hexes: Curse[];
  blessings: Blessing[];
}

export type Curse = "ballast" | "fog" | "rum";
export type Blessing = "spyglass" | "wanted_poster" | "treasure_map";
export type Hex = Curse | Blessing;

export interface Effect {
  hex: Hex;
  /** Active tiles of a curse. More make it stronger, and none means it does nothing for now. */
  stacks: number;
  /** Tiles whose curse I lifted by building on them. */
  dormant: number;
  /** The next tile (Spyglass). */
  next: string | null;
  /** The shortest word I may call (Ballast), or how many treasures are left (Treasure Map). */
  count: number | null;
  /** How many tiles until I wake up (Rum), or until a blessing wears off. */
  tiles: number | null;
  map: TreasureMap | null;
  posters: Poster[];
}

export interface TreasureMap {
  first: string;
  length: number;
  /** How common the word is, 0 (rare) to 100 (everyday). */
  known: number;
  tiles: number[];
  words: number[];
}

export interface Poster {
  word: number;
  letters: string[];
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
  | { kind: "blessed"; player: number; hex: Blessing };

export const BAG_SIZE = { bananagrams: 144, scrabble: 98 };

export interface Tile {
  id: number;
  letter: string;
}

export interface Player {
  id: number;
  name: string;
  flag: number;
  bot: Level | null;
  online: boolean;
  left: boolean;
  score: number;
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
}

export interface Claim {
  player: number;
  word_id: number;
  word: string;
  took: PastWord[];
  from_pot: number;
}

export interface Standing {
  player: number;
  score: number;
  longest: string;
  words: number;
  rank: number;
}

export interface Game {
  phase: "flipping" | "last_call" | "over";
  current: number | null;
  ms_left: number;
  ms_total: number;
  paused: boolean;
  tiles_left: number;
  /** Tiles flipped while I was asleep have a question mark for a letter. */
  pot: Tile[];
  words: Word[];
  log: LogEntry[];
  claims: Claim[];
  /** Cursed tiles I know about, and whether they're active. */
  marks: [number, Curse, boolean][];
  effects: Effect[];
  /** What everybody has. The rest is in `effects`, for my own. */
  blessings: { player: number; hex: Blessing; tiles: number }[];
  /** The game has stopped to announce this. */
  award: { player: number; hex: Blessing; ms_left: number; ready: number[] } | null;
  standings: Standing[] | null;
  missed: { word: string; swing: number; took: string[] }[];
}

export type RoomEvent =
  | { kind: "flip"; player: number; tile: Tile; timed_out: boolean }
  | LogEntry
  | { kind: "last_call" }
  | { kind: "over" }
  | { kind: "joined" | "returned" | "left" | "start"; player: number };

export interface State {
  host: number;
  stage: "lobby" | "playing" | "over";
  config: Config;
  players: Player[];
  game: Game | null;
  coach: Coach | null;
  events: RoomEvent[];
}

/** Where a lesson is. */
export interface Coach {
  lesson: Lesson;
  /** What the clock is waiting for, if it stands still. */
  step: { kind: "card" | "flip" | "watch" | "call"; id: string; hex: Hex | null } | null;
  /** Help with finding a word. The more I ask, the more there is. */
  hint: { tiles: number[]; words: number[]; length: number; first: string | null; word: string | null } | null;
  /** There's something to find, and I haven't found anything for a while. */
  nudge: boolean;
}

export type Reason =
  | { why: "not_playing" | "not_a_word" | "missing_letters" }
  | { why: "too_short"; min: number }
  | { why: "too_late"; by: number }
  | { why: "only_rearranged" | "same_root"; word: string }
  | { why: "asleep"; tiles: number }
  | { why: "ballast"; min: number }
  | { why: "paused" };

export type ErrorKind = "no_such_room" | "room_full" | "too_many_rooms" | "bad_message" | "removed" | "replaced";

export type ServerMsg =
  | { t: "welcome"; you: number; code: string; token: string }
  | ({ t: "state" } & State)
  | { t: "reject"; word: string; reason: Reason }
  | { t: "steals"; word: number; steals: Steal[] }
  | { t: "error"; error: ErrorKind };

export type ClientMsg =
  | { t: "ready" }
  | { t: "next" | "hint" }
  | { t: "create"; name: string }
  | { t: "learn"; name: string; lesson: Lesson }
  | { t: "join"; code: string; name: string; token?: string }
  | { t: "flip" | "leave" | "start" | "end_game" | "to_lobby" }
  | { t: "claim"; word: string }
  | { t: "steals"; word: number }
  | { t: "config"; config: Config }
  | { t: "add_bot"; level: Level }
  | { t: "remove"; player: number };

/** What can open a connection. */
export type Hello = ClientMsg & { t: "create" | "join" | "learn" };
