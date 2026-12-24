import type { ComponentChildren } from "preact";
import { HexIcon, HintIcon } from "./icons";
import { touch } from "./layout";
import { HEXES } from "./party";
import type { Coach, Game, Lesson, Player } from "./protocol";
import { Letters } from "./tiles";

/** What the tutorials say. `src/lesson.rs` decides when. */

export const LESSONS: Record<Lesson, { name: string; about: string }> = {
  basics: { name: "Learn to play", about: "Never played? Start here. About 10 minutes, against a bot that's easy to rob." },
  party: { name: "Learn party mode", about: "The same game with curses and blessings. About 10 minutes, once you know the basics." },
};

interface Card {
  title: string;
  text(p: Place): ComponentChildren;
  button?: string;
}

interface Place {
  you: number;
  rival: string;
  game: Game;
  left: number;
}

const Sum = ({ parts, make, no }: { parts: string[]; make: string; no?: boolean }) => (
  <span class={`sum ${no ? "no" : ""}`}>
    {parts.map((p, i) => <>{i > 0 && <b>+</b>}<Letters text={p} /></>)}
    <b>{no ? "≠" : "="}</b><Letters text={make} />
  </span>
);

/** The latest word somebody took from me. */
const loss = ({ game, you }: Place) => {
  for (const e of [...game.log].reverse()) {
    if (e.kind === "claim" && e.player !== you) {
      const mine = e.took.find((t) => t.owner === you);
      if (mine) return { old: mine.word.toUpperCase(), now: e.word.toUpperCase() };
    }
  }
  return { old: "your word", now: "a longer one" };
};

const CARDS: Record<string, Card> = {
  welcome: {
    title: "Ahoy!",
    text: ({ rival }) => (
      <>
        <p>Flip letter tiles, call out words, and steal everyone else's. Whoever has the most letters at the end wins.</p>
        <p>You're up against {rival}, who loves short words. We'll take the first few tiles together, and nothing happens until you're ready.</p>
      </>
    ),
    button: "Let's go",
  },
  rules: {
    title: "Stolen!",
    text: () => (
      <>
        <p>That's the heart of the game. A steal uses every letter of the old word, plus at least one more. You can mix them all up.</p>
        <p>One catch: it has to become a different word. Adding an ending isn't enough.</p>
        <Sum parts={["care", "s"]} make="scare" />
        <Sum parts={["care", "s"]} make="cares" no />
      </>
    ),
  },
  go: {
    title: "You're ready",
    text: ({ rival, left }) => (
      <>
        <p>From here on it's a real game. {left} tiles to go.</p>
        <ul>
          <li>Call a word whenever you see one, even if it isn't your turn to flip.</li>
          <li>Whoever calls a word flips next. Wait too long, and the tile flips itself.</li>
          <li>Steal {rival}'s short words. Stuck? Tap the <HintIcon /> button.</li>
        </ul>
      </>
    ),
    button: "Play",
  },
  robbed: {
    title: "You've been robbed!",
    text: (p) => {
      const { old, now } = loss(p);
      return (
        <>
          <p>{p.rival} turned your {old} into {now}. Everything on the table is up for grabs, all the time.</p>
          <p>Add a letter and steal it back. And remember: long words are harder to steal than short ones.</p>
        </>
      );
    },
  },
  merge: {
    title: "Take two at once",
    text: () => (
      <>
        <p>One new word can swallow several old ones, yours and your opponents'. You don't even need a loose tile for that.</p>
        <Sum parts={["not", "ice"]} make="notice" />
      </>
    ),
  },
  last_call: {
    title: "Last call!",
    text: () => <p>The bag is empty. You have 20 seconds to find one more word, and every new word starts the 20 seconds again. Then it's over.</p>,
    button: "Go",
  },
  party_welcome: {
    title: "Party mode",
    text: ({ rival }) => (
      <>
        <p>This is the normal game, plus curses that slow you down and blessings that help you catch up. In this lesson you'll get every one of them.</p>
        <p>Never played before? Take the first lesson, then come back. {rival} will wait.</p>
      </>
    ),
    button: "Let's go",
  },
  curse: {
    title: "Your word is cursed!",
    text: () => (
      <>
        <p>See the black tile? It carries a curse, and only you know. This one is {HEXES.ballast.name}: you may not call any word with fewer than 4 letters.</p>
        <p>There are two ways out. Hope that somebody steals the word, because the curse goes with it. Or build on the word yourself, and the curse is lifted.</p>
      </>
    ),
  },
  party_go: {
    title: "Curse lifted",
    text: ({ rival, left }) => (
      <>
        <p>The tile has gone dull, so it does nothing to you. If {rival} takes that word, the curse wakes up again.</p>
        <p>The more active tiles of one curse you hold, the worse it gets. You can always tap a curse's icon to read what it does.</p>
        <p>Now it's a real game. {left} tiles to go. Stuck? Tap the <HintIcon /> button.</p>
      </>
    ),
    button: "Play",
  },
  curse_taken: {
    title: "Good riddance",
    text: (p) => {
      const { old, now } = loss(p);
      return <p>{p.rival} turned your cursed {old} into {now}, and took the curse along with it. Now it's their problem. Don't tell them!</p>;
    },
  },
};

const LIFT = "Build on that word to lift the curse, or hope that somebody steals it.";

/** Everything stops while there's something to read. */
export function CoachCard({ coach, next, ...place }: Place & { coach: Coach; next(): void }) {
  const step = coach.step;
  if (step?.kind !== "card") return null;
  const hex = step.hex;
  const effect = hex && place.game.effects.find((e) => e.hex === hex);
  let title: string, text: ComponentChildren, button = "Got it";
  if (hex && step.id === "blessed") {
    title = HEXES[hex].name;
    text = (
      <>
        <p>{HEXES[hex].mine}</p>
        <p class="aside">Blessings last for a quarter of the game. Normally they go to whoever is last. In this lesson they're all yours.</p>
      </>
    );
  } else if (hex) {
    title = HEXES[hex].name;
    text = <><p>{effect ? HEXES[hex].now(effect) : HEXES[hex].about}</p><p class="aside">{LIFT}</p></>;
  } else {
    const card = CARDS[step.id];
    title = card.title;
    text = card.text(place);
    button = card.button ?? button;
  }
  const kind = !hex ? "" : HEXES[hex].blessing ? "blessed" : "hexed";
  return (
    <div class="award coach" role="alertdialog" aria-label={title}>
      <div class={`scroll ${kind}`}>
        {hex && <span class="prize"><HexIcon hex={hex} blessing={HEXES[hex].blessing} /></span>}
        <div>
          {hex && <p class="who">{HEXES[hex].blessing ? "You are blessed!" : "You are cursed!"}</p>}
          <h2>{title}</h2>
          {text}
          <button class="button main" onClick={next}>{button}</button>
        </div>
      </div>
    </div>
  );
}

/** One line on what to do now, for as long as it takes. */
export function CoachLine({ coach, you, players, game }: { coach: Coach; you: number; players: Player[]; game: Game }) {
  const rival = players.find((p) => p.id !== you)?.name ?? "The bot";
  const { step, hint } = coach;
  const letter = game.pot.reduce((a, t) => (t.id > a.id ? t : a), { id: -1, letter: "" }).letter.toUpperCase();
  const mine = game.words.filter((w) => w.owner === you).map((w) => w.tiles.map((t) => t.letter).join("").toUpperCase());
  const call = touch ? "Type it and press Call it." : "Type it and press Enter.";
  const say = (): ComponentChildren => {
    if (hint?.word) return <>It's <b>{hint.word.toUpperCase()}</b>. {call}</>;
    if (hint?.first) return <>It has {hint.length} letters and starts with <b>{hint.first.toUpperCase()}</b>. Use all the yellow tiles.</>;
    if (hint) return <>The yellow tiles spell a word with {hint.length} letters. Use all of them.</>;
    if (!step) return coach.nudge ? <>There's a word to find. Want a hint?</> : null;
    switch (step.kind) {
      case "flip":
        return !game.pot.length && !game.words.length
          ? <>It's your turn. {touch ? "Tap Flip" : "Press the space bar"} to turn over a tile.</>
          : <>Your turn again. Flip a tile.</>;
      case "watch":
        return game.current === you ? <>Watch {rival}...</> : <>{rival}'s turn.</>;
      case "call":
        switch (step.id) {
          case "first":
          case "party_first":
            return <>Do these tiles spell a word? {call} You never have to wait for your turn.</>;
          case "steal":
            return <>{rival} has TEN, and there's a W. Mix all four letters into a new word, and TEN is yours!</>;
          case "build":
            return <>Your own words can grow too. Add the H to your {mine.find((w) => w.length === 3) ?? "short word"}, so it's harder to steal.</>;
          case "lift":
            return <>Add the {letter} to your {mine[0]} to lift the curse.</>;
        }
    }
    return null;
  };
  const text = say();
  return text ? <p class={`coachline ${hint || !step ? "hinting" : ""}`} role="status">{text}</p> : null;
}

/** On the home page. Opens with ?learn=basics or ?learn=party. */
export function Lessons({ busy, learn }: { busy: boolean; learn(lesson: Lesson): void }) {
  return (
    <section class="lessons">
      {(Object.keys(LESSONS) as Lesson[]).map((l) => (
        <button key={l} type="button" class="button lesson" disabled={busy} onClick={() => learn(l)}>
          <b>{LESSONS[l].name}</b>
          <span>{LESSONS[l].about}</span>
        </button>
      ))}
    </section>
  );
}
