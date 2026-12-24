// Names and descriptions for party mode. The rules live in src/party.rs.
import { useEffect, useRef, useState } from "preact/hooks";
import { HexIcon } from "./icons";
import { useFit } from "./layout";
import { local } from "./net";
import type { Effect, Game, Hex, Player } from "./protocol";
import { play } from "./sound";
import { Letters } from "./tiles";

interface Text {
  name: string;
  blessing?: true;
  /** For the lobby. */
  about: string;
  /** While it's working on me. */
  now(e: Effect): string;
  /** When a blessing is announced: what I get, and what someone else gets. */
  mine?: string;
  theirs?: string;
}

const FOG = [["¼", "a quarter"], ["½", "half"], ["¾", "three quarters"], ["All", "all"]];
const fog = (e: Effect) => FOG[Math.min(e.stacks, 4) - 1];

export const HEXES: Record<Hex, Text> = {
  ballast: {
    name: "Ballast",
    about: "Short words won't do. Every word you call must have at least 4 letters, then 5, then 6.",
    now: (e) => `Short words won't do! You may not call any word with fewer than ${e.count} letters, not even to steal.`,
  },
  fog: {
    name: "Fog",
    about: "Fog hides a quarter of your opponents' words, oldest first. Then half, then three quarters, then everything.",
    now: (e) => `Fog rolls in and hides ${fog(e)[1]} of your opponents' words${e.stacks < 4 ? ", oldest first" : ""}. If you remember what's in there, you may still steal it.`,
  },
  rum: {
    name: "Rum",
    about: "After taking a word, fall asleep until a tile is flipped. Then 2 tiles, then 3, and so on. You won't see those tiles until you wake up.",
    now: (e) => `After taking a word, fall asleep until ${e.stacks === 1 ? "a tile is" : `${e.stacks} tiles are`} flipped. While you are asleep, you may not call any words, and new tiles stay face down.`,
  },
  spyglass: {
    name: "Spyglass",
    blessing: true,
    about: "Tile ahoy! See the next tile before anyone else does.",
    now: (e) => (e.next ? `Tile ahoy! The next one is ${e.next.toUpperCase()}. Have a word ready.` : "The bag is empty. Nothing left to see."),
    mine: "Tile ahoy! You can see the next tile before anyone else does. Look for it next to the spyglass.",
    theirs: "They can see the next tile before anyone else does.",
  },
  wanted_poster: {
    name: "Wanted Poster",
    blessing: true,
    about: "Know what to wait for. See which 1 or 2 letters would steal your opponents' three best words.",
    now: (e) =>
      e.posters.length
        ? "Know what to wait for! Add these letters to the word they're pinned to and you can steal it with a word you know. They light up when they're all in the middle."
        : "Know what to wait for! No word is worth a poster right now.",
    mine: "Know what to wait for! Up to three of your opponents' words show the letters you need to steal them. They light up when those are all in the middle.",
    theirs: "They can see which letters to wait for to steal the best words.",
  },
  treasure_map: {
    name: "Treasure Map",
    blessing: true,
    about: "X marks the spot. See which tiles and words hide something valuable, and dig it up yourself. Good for three treasures.",
    now: (e) =>
      e.map
        ? `X marks the spot! There's a word with ${e.map.length} letters in the marked tiles, starting with ${e.map.first.toUpperCase()}. Use all of them. The map is good for ${e.count === 1 ? "this last one" : `${e.count} more`}.`
        : "X marks the spot! But there's no treasure on the table right now.",
    mine: "X marks the spot! The yellow tiles and words hide something valuable. Use all of them to dig it up. The map is good for three treasures.",
    theirs: "They can see which tiles hide a valuable word, three times.",
  },
};

/** True of every curse or every blessing, so it's said once and not in each description. */
const About = ({ e }: { e: Effect }) =>
  HEXES[e.hex].blessing ? (
    <p class="about">
      <em>Blessings</em> go to whoever is last, and everyone can see who has one.{" "}
      {e.tiles ? `This one wears off in ${e.tiles} ${e.tiles === 1 ? "tile" : "tiles"}.` : "This one lasts until the end."}
    </p>
  ) : (
    <p class="about">
      <em>Curses</em> are attached to a tile. Don't let anyone else know! If you're lucky, your cursed word may be stolen.
      You can also lift the curse by building on the word yourself. {e.dormant > 0 && e.stacks > 0 && `You've lifted ${e.dormant} of these already. `}
      The more you hold, the worse it gets.
    </p>
  );

const LIFTED = "You built on this word, so its curse does nothing to you. Whoever steals it won't be so lucky.";

export const markClass = (active?: boolean) => (active === undefined ? "" : active ? "cursed" : "cursed lifted");

/** Hexes I got a moment ago, so they can draw attention to themselves. */
export function useFreshHexes(game: Game) {
  const held = new Map<string | number, Hex>([
    ...game.marks.map(([id, hex]) => [id, hex] as const),
    ...game.effects.filter((e) => HEXES[e.hex].blessing).map((e) => [e.hex, e.hex] as const),
  ]);
  const before = useRef<typeof held | null>(null);
  const [fresh, setFresh] = useState<Hex[]>([]);
  useEffect(() => {
    const was = before.current;
    before.current = held;
    // Nothing is new when the page has just been reloaded.
    if (!was) return;
    const found = [...held].filter(([id]) => !was.has(id)).map(([, hex]) => hex);
    if (!found.length) return;
    if (found.some((h) => !HEXES[h].blessing)) play("curse");
    setFresh(found);
  }, [[...held.keys()].join()]);
  useEffect(() => {
    if (!fresh.length) return;
    const t = setTimeout(() => setFresh([]), 2500);
    return () => clearTimeout(t);
  }, [fresh]);
  return fresh;
}

/** The game stops, and everyone is told who got which blessing. It goes on when they're all ready. */
export function Award({ award, you, players, left, done }: {
  award: NonNullable<Game["award"]>;
  you: number;
  players: Player[];
  /** How long until it goes on anyway, in milliseconds. */
  left: number;
  done(): void;
}) {
  const total = useRef(left).current;
  const { name, mine, theirs } = HEXES[award.hex];
  const forMe = award.player === you;
  const who = (id: number) => players.find((p) => p.id === id)?.name ?? "Someone";
  const waiting = players.filter((p) => !p.bot && p.online && !award.ready.includes(p.id)).map((p) => p.name);
  return (
    <div class="award" role="alertdialog" aria-label="Blessing">
      <div class="scroll">
        <span class="prize"><HexIcon hex={award.hex} blessing /></span>
        <div>
          <p class="who">{forMe ? "You are blessed!" : `${who(award.player)} is blessed!`}</p>
          <h2>{name}</h2>
          <p>{forMe ? mine : theirs}</p>
          {award.ready.includes(you)
            ? <p class="waiting">Waiting for {waiting.join(", ")}</p>
            : <button class="button main" onClick={done}>Got it</button>}
        </div>
        <i class="sand" key={award.player + award.hex} style={{ animationDuration: `${total}ms` }} />
      </div>
    </div>
  );
}

/** Hexes whose description has been opened on this device. The rest are marked as new. */
export function useLearned() {
  const [learned, setLearned] = useState(() => local.get<Hex[]>("read") ?? []);
  const learn = (hex: Hex) => {
    if (learned.includes(hex)) return;
    local.set("read", [...learned, hex]);
    setLearned([...learned, hex]);
  };
  return { learned, learn };
}

/** The number or letter that matters most about an effect, small enough for the corner of its icon. */
function badge(e: Effect) {
  if (!e.stacks) return;
  switch (e.hex) {
    case "ballast": return e.count;
    case "fog": return fog(e)[0];
    case "rum": return e.tiles;
    case "treasure_map": return e.count;
  }
}

/** What a blessing shows, next to its icon. */
function Peek({ e }: { e: Effect }) {
  if (e.hex === "spyglass" && e.next) {
    return <span class="peek"><Letters text={e.next} /><span class="sr"> is next</span></span>;
  }
  if (e.map) {
    return <span class="peek" style={hue(e.map.known)} aria-label={`${e.map.first} and ${e.map.length - 1} more letters`}>{e.map.first}{"_".repeat(e.map.length - 1)}</span>;
  }
  return null;
}

/** Everything I hold, as icons. One at a time can be read: tap it, or point at it with a mouse. */
export function Hexes({ effects, fresh, learned, learn }: {
  effects: Effect[];
  fresh: Hex[];
} & ReturnType<typeof useLearned>) {
  const [pinned, setPinned] = useState<Hex | null>(null);
  const [pointed, setPointed] = useState<Hex | null>(null);
  const reading = effects.find((e) => e.hex === pointed) ?? effects.find((e) => e.hex === pinned);
  useEffect(() => {
    if (reading) learn(reading.hex);
  }, [reading?.hex]);

  const text = useRef<HTMLDivElement>(null);
  useFit(text, (el) => {
    // On a phone it may cover words while it's being read, but never the loose tiles.
    const side = el.closest(".side");
    const end = side ? side.getBoundingClientRect().bottom : el.closest(".game")!.querySelector(".table")!.getBoundingClientRect().top;
    el.style.maxHeight = `${end - el.getBoundingClientRect().top}px`;
  }, [reading?.hex]);

  return (
    <div class="hexes">
      <ul aria-label="Your curses and blessings">
        {effects.map((e) => {
          const { name, blessing } = HEXES[e.hex];
          const corner = badge(e);
          const isNew = !learned.includes(e.hex);
          return (
            <li key={e.hex} class={`${blessing ? "blessing" : "curse"} ${e.hex} ${e.stacks ? "" : "off"} ${fresh.includes(e.hex) ? "fresh" : ""}`}>
              <button
                aria-expanded={reading === e}
                // A finger also "enters" what it taps, and would open the description before the click closes it.
                onPointerEnter={(ev) => ev.pointerType === "mouse" && setPointed(e.hex)}
                onPointerLeave={() => setPointed(null)}
                onFocus={(ev) => ev.currentTarget.matches(":focus-visible") && setPointed(e.hex)}
                onBlur={() => setPointed(null)}
                onClick={(ev) => {
                  // Clicked with a mouse or finger. Give the space bar back to flipping.
                  if (ev.detail) ev.currentTarget.blur();
                  setPointed(null);
                  setPinned(pinned === e.hex ? null : e.hex);
                }}
              >
                <span class="face">
                  <HexIcon hex={e.hex} blessing={blessing} />
                  {corner && <b class="badge">{corner}</b>}
                  {isNew && <i class="new" />}
                </span>
                <span class="name">{name}<span class="sr">{isNew && ", new"}{!e.stacks && ", lifted"}</span></span>
                <Peek e={e} />
              </button>
            </li>
          );
        })}
      </ul>
      {effects.some((e) => !learned.includes(e.hex)) && <p class="howto"><span>Tap one to read it</span></p>}
      {reading && (
        <div ref={text} class={`reading ${HEXES[reading.hex].blessing ? "blessing" : "curse"}`} role="status">
          <h3>{HEXES[reading.hex].name}</h3>
          <p>{reading.stacks ? HEXES[reading.hex].now(reading) : LIFTED}</p>
          {reading.map && <p class="known" style={hue(reading.map.known)}>{familiarity(reading.map.known)}</p>}
          <About e={reading} />
        </div>
      )}
    </div>
  );
}

/** Purple for rare words, through blue, to green for ones everybody knows. */
const hue = (known: number) => ({ "--hue": 285 - 1.45 * known });
const familiarity = (known: number) =>
  known >= 70 ? "It's an everyday word." : known >= 45 ? "It's a common word." : known >= 20 ? "It's a less common word." : "It's a rare word.";
