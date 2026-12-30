import type { ComponentChildren } from "preact";
import { useEffect, useState } from "preact/hooks";
import { CurseIcon } from "./icons";
import { touch } from "./layout";
import { CURSES, Explained, textOf, TOOLS, ToolScreen } from "./party";
import type { Coach, Game, Lesson, Player } from "./protocol";
import { Letters } from "./tiles";

/** What the tutorials say. `src/lesson.rs` decides when. */

export const LESSONS: Record<Lesson, { name: string; about: string }> = {
  basics: { name: "Learn to play", about: "Never played? Start here. About 10 minutes, against a bot that's easy to rob." },
  party: { name: "Learn party mode", about: "The same game with curses and pirate tools. About 10 minutes, once you know the basics." },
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
        <p>Fish for letter tiles, call out words, and steal from everyone else. Most letters at the end wins.</p>
        <p>You're up against {rival}, who can't resist a short word. We'll take the first few tiles slowly. Nothing happens until you're ready.</p>
      </>
    ),
    button: "Let's go",
  },
  rules: {
    title: "Stolen!",
    text: () => (
      <>
        <p>That's the heart of the game. To steal a word, use all of its letters and add at least one more. Scramble them however you like.</p>
        <p>The catch: it has to be a new word, not the old one with an ending stuck on.</p>
        <Sum parts={["care", "s"]} make="scare" />
        <Sum parts={["care", "s"]} make="cares" no />
      </>
    ),
  },
  go: {
    title: "Two in one bite!",
    text: ({ rival, left }) => (
      <>
        <p>One word can swallow as many others as you like, yours included. That's everything you need. {left} tiles to go, and now it's a real game.</p>
        <ul>
          <li>See a word? Call it. It doesn't have to be your turn.</li>
          <li>Whoever calls a word fishes next. Dawdle, and a tile gets fished for you.</li>
          <li>Short words are easy to steal. Help yourself to {rival}'s, and make yours longer.</li>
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
          <p>{p.rival} turned your {old} into {now}. Nothing on the table is ever safe.</p>
          <p>So steal it back! The longer you make it, the harder it is to steal again.</p>
        </>
      );
    },
  },
  last_call: {
    title: "Last call!",
    text: () => <p>The bag is empty. You have 20 seconds to find one more word, and every new word buys another 20.</p>,
    button: "Go",
  },
  party_welcome: {
    title: "Party mode",
    text: ({ rival }) => (
      <>
        <p>Same game, but some tiles are cursed, and whoever falls behind gets a pirate tool. In this lesson, you'll meet every one of them.</p>
        <p>Never played before? Take the first lesson, then come back. {rival} will wait.</p>
      </>
    ),
    button: "Let's go",
  },
  curse: {
    title: "Your word is cursed!",
    text: () => (
      <>
        <p>See the black tile? That's {CURSES.rum.name}. After taking a word, you fall asleep until someone else takes a word or three tiles are fished. Call your next word while you sleep, and you'll take it when you wake.</p>
        <p>There's no shaking off a curse. But it's attached to the tile, so if somebody steals the word, the curse is theirs. Don't let anyone else know!</p>
      </>
    ),
  },
  party_go: {
    title: "Good riddance",
    text: (p) => {
      const { old, now } = loss(p);
      return (
        <>
          <p>{p.rival} turned your {old} into {now}, and took the {CURSES.rum.name} along with it. Some words, you're glad to lose.</p>
          <p>The more tiles of one curse you hold, the worse it gets. Tap a curse's icon to read what it does.</p>
          <p>Now it's a real game. {p.left} tiles to go.</p>
        </>
      );
    },
    button: "Play",
  },
  curse_taken: {
    title: "Stolen, curse and all",
    text: (p) => {
      const { old, now } = loss(p);
      return <p>{p.rival} turned your cursed {old} into {now}. The curse is {p.rival}'s problem now. Don't tell!</p>;
    },
  },
};

const KEEP_QUIET = "Keep it to yourself, and hope that somebody steals the word.";

/** Everything stops while there's something to read. */
export function CoachCard({ coach, next, ...place }: Place & { coach: Coach; next(): void }) {
  const step = coach.step;
  if (step?.kind !== "card") return null;
  const { curse, tool } = step;
  if (tool) {
    return (
      <ToolScreen tool={tool} who="You">
        <Explained text={TOOLS[tool].mine} />
        <p class="aside">Pirate tools last for a quarter of the game. Normally they go to the crew in last place. In this lesson they're all yours.</p>
        <button class="button main" onClick={next}>Got it</button>
      </ToolScreen>
    );
  }
  let title: string, text: ComponentChildren, button = "Got it";
  if (curse) {
    const held = place.game.curses.find((c) => c.curse === curse);
    title = CURSES[curse].name;
    text = <><p>{held ? textOf(held).now : CURSES[curse].about}</p><p class="aside">{KEEP_QUIET}</p></>;
  } else {
    const card = CARDS[step.id];
    title = card.title;
    text = card.text(place);
    button = card.button ?? button;
  }
  return (
    <div class="overlay coach" role="alertdialog" aria-label={title}>
      <div class={`scroll ${curse ? "of-curse" : ""}`}>
        {curse && <span class="prize"><CurseIcon curse={curse} /></span>}
        <div>
          {curse && <p class="who">You are cursed!</p>}
          <h2>{title}</h2>
          {text}
          <button class="button main" onClick={next}>{button}</button>
        </div>
      </div>
    </div>
  );
}

/** Whoever hasn't found the word after this long is told. */
const STUCK_MS = 20_000;

/** One line on what to do now, for as long as it takes. */
export function CoachLine({ coach, you, players, game }: { coach: Coach; you: number; players: Player[]; game: Game }) {
  const rival = players.find((p) => p.id !== you)?.name ?? "The bot";
  const step = coach.step;
  const [stuck, setStuck] = useState(false);
  useEffect(() => {
    setStuck(false);
    const t = setTimeout(() => setStuck(true), STUCK_MS);
    return () => clearTimeout(t);
  }, [step?.kind, step?.id]);
  if (!step) return null;
  const mine = game.words.filter((w) => w.owner === you).map((w) => w.tiles.map((t) => t.letter).join("").toUpperCase());
  const how = touch ? "Type it and press Call it." : "Type it and press Enter.";
  const say = (): ComponentChildren => {
    switch (step.kind) {
      case "fish":
        return !game.pot.length && !game.words.length
          ? <>Your turn. {touch ? "Tap Fish" : "Press the space bar"} to fish up a tile.</>
          : <>Your turn again. Fish a tile.</>;
      case "watch":
        return game.current === you ? <>Watch {rival}...</> : <>{rival}'s turn.</>;
      case "call":
        switch (step.id) {
          case "first":
          case "party_first":
            return <>Spot a word? {how} You never have to wait for your turn.</>;
          case "steal":
            return <>{rival} took TEN, but now there's a W. Mix all four letters into a new word, and TEN is yours!</>;
          case "build":
            return <>Your own words can grow too. Add the H to your {mine.find((w) => w.length === 3) ?? "short word"} before {rival} does.</>;
          case "fuse":
            return <>{rival} has PAR and TIES. One word can take both at once! It starts with P, and this game is full of them.</>;
        }
    }
    return null;
  };
  return (
    <p class="coachline" role="status">
      {say()} {stuck && step.kind === "call" && step.word && <>Stuck? Try <b>{step.word.toUpperCase()}</b>.</>}
    </p>
  );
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
