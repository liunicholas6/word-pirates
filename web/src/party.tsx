// Names and descriptions for party mode. The rules live in src/curses.rs and src/tools.rs.
import type { ComponentChildren } from "preact";
import { useEffect, useRef, useState } from "preact/hooks";
import { CurseIcon, ToolIcon } from "./icons";
import { useFit } from "./layout";
import { local } from "./net";
import type { Curse, Game, HeldCurse, HeldTool, Player, Tool } from "./protocol";
import { play } from "./sound";
import { Letters } from "./tiles";

interface CurseText {
  name: string;
  /** For the lobby. */
  about: string;
  /** While I have it. */
  now(c: HeldCurse): string;
}

interface ToolText<T extends Tool> {
  name: string;
  /** For the lobby. */
  about: string;
  /** While I have it. */
  now(t: Extract<HeldTool, { tool: T }>): string;
  /** When it's announced: what I get, and what someone else gets. */
  mine: string;
  theirs: string;
}

const FOG = [["¼", "a quarter"], ["½", "half"], ["¾", "three quarters"], ["All", "all"]];
const fog = (c: HeldCurse) => FOG[Math.min(c.stacks, 4) - 1];

export const CURSES: Record<Curse, CurseText> = {
  ballast: {
    name: "Ballast",
    about: "Short words won't do. Every word you call must have at least 4 letters, then 5, then 6.",
    now: (c) => `Short words won't do! You may not call any word with fewer than ${c.min_len} letters, not even to steal.`,
  },
  fog: {
    name: "Fog",
    about: "Fog hides a quarter of your opponents' words, oldest first. Then half, then three quarters, then everything.",
    now: (c) => `Fog rolls in and hides ${fog(c)[1]} of your opponents' words${c.stacks < 4 ? ", oldest first" : ""}. If you remember what's in there, you may still steal it.`,
  },
  rum: {
    name: "Rum",
    about: "After taking a word, fall asleep until a tile is flipped. Then 2 tiles, then 3, and so on. You won't see those tiles until you wake up.",
    now: (c) => `After taking a word, fall asleep until ${c.stacks === 1 ? "a tile is" : `${c.stacks} tiles are`} flipped. While you are asleep, you may not call any words, and new tiles stay face down.`,
  },
};

export const TOOLS: { [T in Tool]: ToolText<T> } = {
  spyglass: {
    name: "Spyglass",
    about: "Tile ahoy! See the next tile before anyone else does.",
    now: (t) => (t.next ? `Tile ahoy! The next one is ${t.next.toUpperCase()}. Have a word ready.` : "The bag is empty. Nothing left to see."),
    mine: "Tile ahoy! You can see the next tile before anyone else does. Look for it next to the spyglass.",
    theirs: "They can see the next tile before anyone else does.",
  },
  bounty_license: {
    name: "Bounty License",
    about: "Know what to hunt for. See which 1 or 2 letters would take the three best words on the table, your own included.",
    now: (t) =>
      t.bounties.length
        ? "Know what to hunt for! Add these letters to the word they're pinned to and you can take it with a word you know. They light up when they're all in the middle. If the word is yours, make it longer before somebody steals it."
        : "Know what to hunt for! There's no bounty on any word right now.",
    mine: "Know what to hunt for! Up to three words show the letters you need to steal them, or to make them longer if they're yours. They light up when those are all in the middle.",
    theirs: "They can see which letters to wait for to steal the best words, or to protect their own.",
  },
  treasure_map: {
    name: "Treasure Map",
    about: "X marks the spot. See which tiles and words hide something valuable, and dig it up yourself. Good for three treasures.",
    now: (t) =>
      t.map
        ? `X marks the spot! There's a word with ${t.map.length} letters in the marked tiles, starting with ${t.map.first.toUpperCase()}. Use all of them. The map is good for ${t.left === 1 ? "this last one" : `${t.left} more`}.`
        : "X marks the spot! But there's no treasure on the table right now.",
    mine: "X marks the spot! The yellow tiles and words hide something valuable. Use all of them to dig it up. The map is good for three treasures.",
    theirs: "They can see which tiles hide a valuable word, three times.",
  },
};

/** Something I hold: a curse or a tool. */
type Held = HeldCurse | HeldTool;
type Id = Curse | Tool;
export const idOf = (h: Held): Id => ("curse" in h ? h.curse : h.tool);

/** One of my tools, if I have it. */
export const toolIn = <T extends Tool>(game: Game, tool: T) =>
  game.tools.find((t): t is Extract<HeldTool, { tool: T }> => t.tool === tool);

/** Things I got a moment ago, so they can draw attention to themselves. */
export function useFresh(game: Game) {
  const held = new Map<string | number, Id>([
    ...game.marks.map(([id, curse]) => [id, curse] as const),
    ...game.tools.map((t) => [t.tool, t.tool] as const),
  ]);
  const before = useRef<typeof held | null>(null);
  const [fresh, setFresh] = useState<Id[]>([]);
  useEffect(() => {
    const was = before.current;
    before.current = held;
    // Nothing is new when the page has just been reloaded.
    if (!was) return;
    const found = [...held].filter(([id]) => !was.has(id)).map(([, what]) => what);
    if (!found.length) return;
    if (found.some((id) => id in CURSES)) play("curse");
    setFresh(found);
  }, [[...held.keys()].join()]);
  useEffect(() => {
    if (!fresh.length) return;
    const t = setTimeout(() => setFresh([]), 2500);
    return () => clearTimeout(t);
  }, [fresh]);
  return fresh;
}

/** The game stops, and everyone is told who got which tool. It goes on when they're all ready. */
export function Award({ award, you, players, left, done }: {
  award: NonNullable<Game["award"]>;
  you: number;
  players: Player[];
  /** How long until it goes on anyway, in milliseconds. */
  left: number;
  done(): void;
}) {
  const total = useRef(left).current;
  const { name, mine, theirs } = TOOLS[award.tool];
  const forMe = award.player === you;
  const who = (id: number) => players.find((p) => p.id === id)?.name ?? "Someone";
  const waiting = players.filter((p) => !p.bot && p.online && !award.ready.includes(p.id)).map((p) => p.name);
  return (
    <div class="award" role="alertdialog" aria-label="New pirate tool">
      <div class="scroll">
        <span class="prize"><ToolIcon tool={award.tool} /></span>
        <div>
          <p class="who">{forMe ? "You" : who(award.player)} got a pirate tool!</p>
          <h2>{name}</h2>
          <p>{forMe ? mine : theirs}</p>
          {award.ready.includes(you)
            ? <p class="waiting">Waiting for {waiting.join(", ")}</p>
            : <button class="button main" onClick={done}>Got it</button>}
        </div>
        <i class="sand" key={award.player + award.tool} style={{ animationDuration: `${total}ms` }} />
      </div>
    </div>
  );
}

/** Curses and tools whose description has been opened on this device. The rest are marked as new. */
export function useLearned() {
  const [learned, setLearned] = useState(() => local.get<Id[]>("read") ?? []);
  const learn = (id: Id) => {
    if (learned.includes(id)) return;
    local.set("read", [...learned, id]);
    setLearned([...learned, id]);
  };
  return { learned, learn };
}

/** A curse or tool as an icon, and what there is to read about it. */
interface Item {
  id: Id;
  kind: "curse" | "tool";
  name: string;
  icon: ComponentChildren;
  /** The number that matters most, small enough for the corner of the icon. */
  corner?: string | number | null;
  /** What a tool shows, next to its icon. */
  peek?: ComponentChildren;
  now: string;
  /** More about what it's doing now. */
  more?: ComponentChildren;
  /** True of every curse or every tool, so it's said once and not in each description. */
  about: ComponentChildren;
}

const curseItem = (c: HeldCurse): Item => ({
  id: c.curse,
  kind: "curse",
  name: CURSES[c.curse].name,
  icon: <CurseIcon curse={c.curse} />,
  corner: { ballast: c.min_len, fog: fog(c)[0], rum: c.asleep }[c.curse],
  now: CURSES[c.curse].now(c),
  about: (
    <>
      <em>Curses</em> are attached to a tile. Don't let anyone else know! If you're lucky, your cursed word may be stolen.
      The more you hold, the worse it gets.
    </>
  ),
});

const toolItem = (t: HeldTool): Item => ({
  id: t.tool,
  kind: "tool",
  name: TOOLS[t.tool].name,
  icon: <ToolIcon tool={t.tool} />,
  corner: t.tool === "treasure_map" ? t.left : null,
  peek: <Peek t={t} />,
  now: (TOOLS[t.tool].now as (t: HeldTool) => string)(t),
  more: t.tool === "treasure_map" && t.map && <p class="known" style={hue(t.map.known)}>{familiarity(t.map.known)}</p>,
  about: (
    <>
      <em>Pirate tools</em> go to whoever is last, and everyone can see who has one.{" "}
      {t.tiles ? `This one is yours for ${t.tiles} more ${t.tiles === 1 ? "tile" : "tiles"}.` : "This one is yours until the end."}
    </>
  ),
});

function Peek({ t }: { t: HeldTool }) {
  if (t.tool === "spyglass" && t.next) {
    return <span class="peek"><Letters text={t.next} /><span class="sr"> is next</span></span>;
  }
  if (t.tool === "treasure_map" && t.map) {
    return <span class="peek" style={hue(t.map.known)} aria-label={`${t.map.first} and ${t.map.length - 1} more letters`}>{t.map.first}{"_".repeat(t.map.length - 1)}</span>;
  }
  return null;
}

/** Everything I hold, as icons. One at a time can be read: tap it, or point at it with a mouse. */
export function Holdings({ curses, tools, fresh, learned, learn }: {
  curses: HeldCurse[];
  tools: HeldTool[];
  fresh: Id[];
} & ReturnType<typeof useLearned>) {
  const [pinned, setPinned] = useState<Id | null>(null);
  const [pointed, setPointed] = useState<Id | null>(null);
  const items = [...curses.map(curseItem), ...tools.map(toolItem)];
  const reading = items.find((x) => x.id === pointed) ?? items.find((x) => x.id === pinned);
  useEffect(() => {
    if (reading) learn(reading.id);
  }, [reading?.id]);

  const text = useRef<HTMLDivElement>(null);
  useFit(text, (el) => {
    // On a phone it may cover words while it's being read, but never the loose tiles.
    const side = el.closest(".side");
    const end = side ? side.getBoundingClientRect().bottom : el.closest(".game")!.querySelector(".table")!.getBoundingClientRect().top;
    el.style.maxHeight = `${end - el.getBoundingClientRect().top}px`;
  }, [reading?.id]);

  return (
    <div class="holdings">
      <ul aria-label="Your curses and pirate tools">
        {items.map((x) => {
          const isNew = !learned.includes(x.id);
          return (
            <li key={x.id} class={`${x.kind} ${x.id} ${fresh.includes(x.id) ? "fresh" : ""}`}>
              <button
                aria-expanded={reading === x}
                // A finger also "enters" what it taps, and would open the description before the click closes it.
                onPointerEnter={(ev) => ev.pointerType === "mouse" && setPointed(x.id)}
                onPointerLeave={() => setPointed(null)}
                onFocus={(ev) => ev.currentTarget.matches(":focus-visible") && setPointed(x.id)}
                onBlur={() => setPointed(null)}
                onClick={(ev) => {
                  // Clicked with a mouse or finger. Give the space bar back to flipping.
                  if (ev.detail) ev.currentTarget.blur();
                  setPointed(null);
                  setPinned(pinned === x.id ? null : x.id);
                }}
              >
                <span class="face">
                  {x.icon}
                  {x.corner && <b class="badge">{x.corner}</b>}
                  {isNew && <i class="new" />}
                </span>
                <span class="name">{x.name}<span class="sr">{isNew && ", new"}</span></span>
                {x.peek}
              </button>
            </li>
          );
        })}
      </ul>
      {items.some((x) => !learned.includes(x.id)) && <p class="howto"><span>Tap one to read it</span></p>}
      {reading && (
        <div ref={text} class={`reading ${reading.kind}`} role="status">
          <h3>{reading.name}</h3>
          <p>{reading.now}</p>
          {reading.more}
          <p class="about">{reading.about}</p>
        </div>
      )}
    </div>
  );
}

/** Purple for rare words, through blue, to green for ones everybody knows. */
const hue = (known: number) => ({ "--hue": 285 - 1.45 * known });
const familiarity = (known: number) =>
  known >= 70 ? "It's an everyday word." : known >= 45 ? "It's a common word." : known >= 20 ? "It's a less common word." : "It's a rare word.";
