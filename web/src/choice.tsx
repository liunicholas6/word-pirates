// A word that can be made in several ways. Whoever called it clicks the words to steal, while the
// game stands still.
import { useEffect, useState } from "preact/hooks";
import { useSeconds } from "./clock";
import { touch } from "./layout";
import type { Offer } from "./protocol";

/** A steal that is being put together. */
export interface Picking {
  /** What it's for. */
  word: string;
  /** Words that at least one way takes. */
  offered: Set<number>;
  picked: Set<number>;
  /** Pick a word, or put it back. */
  toggle(id: number): void;
  /** The mouse is over this word, or over none. */
  point(id: number | null): void;
  /** The letters of the picked words, and of those that a click would add. */
  covered: string;
  /** Take just the picked words, if that will do. */
  take: (() => void) | null;
}

/** The ways that take all of these words. */
const waysWith = (ways: number[][], words: number[]) => ways.filter((way) => words.every((id) => way.includes(id)));

/** These words, and any others that can't be left out along with them. */
const withNeeded = (ways: number[][], words: number[]) => {
  const [first, ...others] = waysWith(ways, words);
  return first.filter((id) => others.every((way) => way.includes(id)));
};

/** What I've picked so far, if I'm the one to choose. */
export function usePicking(offer: Offer | null, choose: (way: number) => void): Picking | null {
  const [clicked, setClicked] = useState<number[]>([]);
  const [pointed, setPointed] = useState<number | null>(null);
  useEffect(() => (setClicked([]), setPointed(null)), [!offer]);
  if (!offer) return null;

  const { word, words, ways } = offer;
  const picked = withNeeded(ways, clicked);
  const exact = ways.findIndex((way) => way.length === picked.length && picked.every((id) => way.includes(id)));
  // A word that doesn't go with the others replaces them.
  const adding = (id: number) => (waysWith(ways, [...clicked, id]).length ? [...clicked, id] : [id]);
  const toggle = (id: number) => {
    if (picked.includes(id)) return setClicked(clicked.filter((other) => other !== id));
    const added = adding(id);
    const left = waysWith(ways, added);
    // Nothing more to choose.
    if (left.length === 1) choose(ways.indexOf(left[0]));
    else setClicked(added);
  };
  const previewed = pointed === null ? picked : withNeeded(ways, adding(pointed));
  return {
    word,
    offered: new Set(words.map((w) => w.id)),
    picked: new Set(picked),
    toggle,
    point: setPointed,
    covered: words.filter((w) => previewed.includes(w.id)).map((w) => w.letters).join(""),
    take: exact < 0 ? null : () => choose(exact),
  };
}

/** The called word as outlined letters. Those that come from stolen words are filled in. */
function Outlines({ word, covered }: { word: string; covered: string }) {
  const letters = [...covered];
  const filled = [...word].map((letter) => {
    const at = letters.indexOf(letter);
    if (at >= 0) letters.splice(at, 1);
    return at >= 0;
  });
  return (
    <span class="outlines" role="img" aria-label={word} style={{ "--letters": word.length }}>
      {[...word].map((letter, i) => <span key={i} class={`tile ${filled[i] ? "" : "empty"}`}>{letter}</span>)}
    </span>
  );
}

/** What's going on, over the loose tiles. The choosing itself happens on the words. */
export function ChoicePrompt({ by, picking, ends }: {
  by: string;
  picking: Picking | null;
  /** When the best way is taken. */
  ends: number;
}) {
  const secs = <span class="secs">{useSeconds(ends, !!picking)}</span>;
  if (!picking) return <div class="choosing"><p role="status">{by} is choosing what to steal {secs}</p></div>;
  const { word, picked, covered, take } = picking;
  return (
    <div class="choosing">
      <section aria-label={`Choose what to steal for ${word}`}>
        <h2>{touch ? "Tap" : "Click"} what to steal</h2>
        <Outlines word={word} covered={covered} />
        {take && <button class="button main" onClick={take}>{picked.size ? "Steal only these" : "Use loose tiles only"}</button>}
        <p>The game picks in {secs}</p>
      </section>
    </div>
  );
}
