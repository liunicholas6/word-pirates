// Names and descriptions for party mode. The rules live in src/curses.rs and src/tools.rs.
import type { ComponentChildren } from "preact";
import { useEffect, useRef, useState } from "preact/hooks";
import { useSeconds } from "./clock";
import { callCrew, isIn, membersOf } from "./crew";
import { CurseIcon, ToolIcon } from "./icons";
import { useFit } from "./layout";
import { local } from "./net";
import type { Award, Curse, Game, HeldCurse, HeldTool, Player, Tool } from "./protocol";
import { play } from "./sound";
import { Ghosts, Letters, placesIn, type Trail, TrailTile } from "./tiles";
import { SpiedTile } from "./water";

interface CurseText<C extends Curse> {
  name: string;
  /** For the lobby. */
  about: string;
  /** While I have it. */
  now(c: Extract<HeldCurse, { curse: C }>): string;
  /** The number that says how strong it is. */
  strength(c: Extract<HeldCurse, { curse: C }>): string | number;
}

interface ToolText<T extends Tool> {
  name: string;
  /** For the lobby. */
  about: string;
  /** While I have it, in paragraphs. */
  now(t: Extract<HeldTool, { tool: T }>): ComponentChildren;
  /** When it's announced: what I get, in paragraphs, and what someone else gets. */
  mine: ComponentChildren;
  theirs: string;
}

const FOG = [["¼", "a quarter"], ["½", "half"], ["¾", "three quarters"], ["All", "all"]];
const fog = (c: { stacks: number }) => FOG[Math.min(c.stacks, 4) - 1];

export const CURSES: { [C in Curse]: CurseText<C> } = {
  ballast: {
    name: "Ballast",
    about: "Short words won't do. Every word you call must be at least a certain length.",
    now: (c) => `Short words won't do! You may not call any word with fewer than ${c.min_len} letters.`,
    strength: (c) => c.min_len,
  },
  fog: {
    name: "Fog",
    about: "Fog obscures your opponent's words.",
    now: (c) => `Fog rolls in and hides ${fog(c)[1]} of your opponents' words${c.stacks < 4 ? ", oldest first" : ""}. If you remember what's in there, you may still steal it.`,
    strength: (c) => fog(c)[0],
  },
  rum: {
    name: "Rum",
    about: "After taking a word, fall asleep until someone else takes a word or three tiles are fished. You can call one word in your sleep, and take it when you wake up.",
    now: (c) => `After taking a word, fall asleep until ${c.full_sleep.tiles} tiles are fished. Each word that someone else takes counts as three. You can call one word while you are asleep, and it's yours the moment you wake up, if its letters are still there.`,
    strength: (c) => c.full_sleep.tiles,
  },
};

/** What there is to say about a curse I have. */
export const textOf = (c: HeldCurse) => {
  const { now, strength } = CURSES[c.curse] as { now(c: HeldCurse): string; strength(c: HeldCurse): string | number };
  return { now: now(c), strength: strength(c) };
};

/** Tiles in the middle of a sentence, to show what it's about. They stay on one line. */
const Sample = ({ children }: { children: ComponentChildren }) => <span class="sample">{children}</span>;

/** A tile that a Treasure Map leads through. */
const onTrail = (letter: string, mark: Trail["mark"], place: number | null) => <TrailTile letter={letter} trail={{ mark, place }} />;

/** The S that turns TEAR into STARE. */
const bountyS = (ready: boolean, opening: "" | "s") => {
  const bounty = { letters: ["s"], opening, ready };
  return <Ghosts bounty={bounty} places={placesIn([], bounty).added} />;
};

const SPYGLASS = (
  <p>
    The spyglass shows the letter on the next tile <Sample><SpiedTile letter="g" /></Sample> while it's still under water.
    Your opponents can't see it! If it completes a word or a steal, call that now, and you'll take it the moment the
    tile comes up.
  </p>
);

const LICENSE = (
  <>
    <p>
      The bounty license shows which letters would steal a word, in dashed boxes next to it. Rearrange the word and the
      letters into a new word: <Sample><Letters text="tear" />{bountyS(true, "")}</Sample> makes{" "}
      <Sample><Letters text="stare" /></Sample>. If the letters aren't gold yet <Sample>{bountyS(false, "")}</Sample>,
      call it early, and you'll take it once they're all in the middle!
    </p>
    <p>If a rival uses up those letters, a number <Sample>{bountyS(false, "s")}</Sample> shows one letter's position in the new word.</p>
  </>
);

const MAP = (
  <p>
    The treasure map traces the path to the longest acquirable common word, starting at the anchor
    tile <Sample>{onTrail("s", "anchor", 1)}</Sample>, through the dotted-line
    tiles <Sample>{onTrail("r", "dots", null)}{onTrail("t", "dots", null)}{onTrail("a", "dots", null)}</Sample> (in some
    order), and ending at the X <Sample>{onTrail("e", "x", 5)}</Sample>. A number on a
    tile <Sample>{onTrail("t", "dots", 2)}</Sample> shows the position in the word. Every time someone takes a word,
    another number gets revealed!
  </p>
);

export const TOOLS: { [T in Tool]: ToolText<T> } = {
  spyglass: {
    name: "Spyglass",
    about: "Tile ahoy! See the next tile before anyone else does, and call a word with it before it's even there.",
    now: (t) => (t.next ? SPYGLASS : <p>The bag is empty, so there's no next tile to see.</p>),
    mine: SPYGLASS,
    theirs: "They can see the next tile before anyone else does, and take a word the moment it comes up.",
  },
  bounty_license: {
    name: "Bounty License",
    about: "Know what to hunt for. See which 1 or 2 letters would steal each of the three best words on the table, your own included, and call the new word before they're even there.",
    now: (t) => (t.bounties.length ? LICENSE : <p>There's no bounty on any word right now.</p>),
    mine: LICENSE,
    theirs: "They can see which 1 or 2 letters would steal each of the best words, and call the steal before those come up.",
  },
  treasure_map: {
    name: "Treasure Map",
    about: "X marks the spot. See which tiles and words make up a valuable new word, and work out what it is. Good for three treasures.",
    now: (t) => (
      <>
        {t.map ? MAP : <p>There's no treasure on the table right now.</p>}
        <p>The treasure map is good for {t.left === 1 ? "one more word" : `${t.left} more words`}.</p>
      </>
    ),
    mine: <>{MAP}<p>The treasure map is good for three words.</p></>,
    theirs: "They can see which tiles make up a valuable word, but still have to work out what it is. It's good for three words.",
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
export function useFresh(game: Game, you: number) {
  // I also know about my crewmates' curses, but those aren't mine.
  const mine = new Set(game.words.filter((w) => w.owner === you).flatMap((w) => w.tiles.map((t) => t.id)));
  const held = new Map<string | number, Id>([
    ...game.marks.filter(([id]) => mine.has(id)).map(([id, curse]) => [id, curse] as const),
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

/** A new tool, on a screen of its own: with the board out of sight, there's no rush to get back to it. */
export function ToolScreen({ tool, who, children }: { tool: Tool; who: string; children: ComponentChildren }) {
  return (
    <div class="overlay solid" role="alertdialog" aria-label="New pirate tool">
      <div class="announcement">
        <span class="prize"><ToolIcon tool={tool} /></span>
        <div>
          <p class="who">{who} got a pirate tool!</p>
          <h2>{TOOLS[tool].name}</h2>
          {children}
        </div>
      </div>
    </div>
  );
}

/** Seconds before play goes on by itself when slow readers are told. */
const HURRY = 10;

/** Everyone is told who got which tool. Play goes on when they're all ready. */
export function AwardScreen({ award, you, players, ends, done }: {
  award: Award;
  you: number;
  players: Player[];
  /** When play goes on anyway. */
  ends: number;
  done(): void;
}) {
  const secs = useSeconds(ends);
  const { mine, theirs } = TOOLS[award.tool];
  const forMe = isIn(you, award.crew, players);
  const waiting = players.filter((p) => !p.bot && p.online && !award.ready.includes(p.id)).map((p) => p.name);
  return (
    <ToolScreen tool={award.tool} who={callCrew(award.crew, you, players)}>
      {forMe ? mine : <p>{theirs}</p>}
      {forMe && membersOf(award.crew, players).length > 1 && <p>Everyone in your crew has it.</p>}
      {award.ready.includes(you)
        ? <p class="waiting">Waiting for {waiting.join(", ")}</p>
        : <button class="button main" onClick={done}>Got it</button>}
      <p class="aside">{secs <= HURRY ? `The game goes on in ${secs}` : "The game is paused until everyone's ready."}</p>
    </ToolScreen>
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
  now: ComponentChildren;
  /** More about what it's doing now. */
  more?: ComponentChildren;
  /** True of every curse or every tool, so it's said once and not in each description. */
  about: ComponentChildren;
}

const curseItem = (c: HeldCurse, crewed: boolean): Item => ({
  id: c.curse,
  kind: "curse",
  name: CURSES[c.curse].name,
  icon: <CurseIcon curse={c.curse} />,
  corner: textOf(c).strength,
  now: <p>{textOf(c).now}</p>,
  about: (
    <>
      <em>Curses</em> are attached to a tile. Don't let anyone else know! If you're lucky, your cursed word may be stolen.
      The more you hold, the worse it gets.
      {crewed && " Only you suffer from yours, and a crewmate can take one off you by building on its word."}
    </>
  ),
});

const toolItem = (t: HeldTool, crewed: boolean): Item => ({
  id: t.tool,
  kind: "tool",
  name: TOOLS[t.tool].name,
  icon: <ToolIcon tool={t.tool} />,
  corner: t.tool === "treasure_map" ? t.left : null,
  now: (TOOLS[t.tool].now as (t: HeldTool) => ComponentChildren)(t),
  more: t.tool === "treasure_map" && t.map && <p class="known" style={hue(t.map.known)}>{familiarity(t.map.known)}</p>,
  about: (
    <>
      <em>Pirate tools</em> go to the crew in last place, and everyone can see who has one.{" "}
      This one is {crewed ? "your crew's" : "yours"} {t.tiles ? `for ${t.tiles} more ${t.tiles === 1 ? "tile" : "tiles"}` : "until the end"}.
    </>
  ),
});

/** Everything I hold, as icons. One at a time can be read: tap it, or point at it with a mouse. */
export function Holdings({ curses, tools, crewed, fresh, learned, learn }: {
  curses: HeldCurse[];
  tools: HeldTool[];
  /** I have crewmates, who share the tools. */
  crewed: boolean;
  fresh: Id[];
} & ReturnType<typeof useLearned>) {
  const [pinned, setPinned] = useState<Id | null>(null);
  const [pointed, setPointed] = useState<Id | null>(null);
  const items = [...curses.map((c) => curseItem(c, crewed)), ...tools.map((t) => toolItem(t, crewed))];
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
                  // Clicked with a mouse or finger. Give the space bar back to fishing.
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
              </button>
            </li>
          );
        })}
      </ul>
      {items.some((x) => !learned.includes(x.id)) && <p class="howto"><span>Tap one to read it</span></p>}
      {reading && (
        <div ref={text} class={`reading ${reading.kind}`} role="status">
          <h3>{reading.name}</h3>
          {reading.now}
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
