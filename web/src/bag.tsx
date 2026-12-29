import { useState } from "preact/hooks";
import type { Config } from "./protocol";

/** The bags to choose from, with how many tiles they have of each letter. The first is also the default in src/config.rs. */
const BAGS = {
  //                            A   B   C   D   E   F   G   H   I   J   K   L   M   N   O   P   Q   R   S   T   U   V   W   X   Y   Z
  "Bananagrams":              [13,  3,  3,  6, 18,  3,  4,  3, 12,  2,  2,  5,  3,  8, 11,  3,  2,  9,  6,  9,  6,  3,  3,  2,  3,  2],
  "Scrabble, no blanks":      [ 9,  2,  2,  4, 12,  2,  3,  2,  9,  1,  1,  4,  2,  6,  8,  2,  1,  6,  4,  6,  4,  2,  2,  1,  2,  1],
  // As often as each comes up in books (norvig.com/mayzner.html), in as many tiles as Bananagrams, but at least one of each.
  "English letter frequency": [11,  2,  5,  5, 18,  3,  3,  7, 11,  1,  1,  6,  4, 10, 11,  3,  1,  9,  9, 13,  4,  1,  2,  1,  2,  1],
};
type BagName = keyof typeof BAGS;
const NAMES = Object.keys(BAGS) as BagName[];

/** The page lets a bag have this many of one letter. */
const MOST_OF_A_LETTER = 99;

const sizeOf = (bag: number[]) => bag.reduce((sum, n) => sum + n, 0);

/** How long a game can be, in tiles, as in src/config.rs. A bag needs enough for the shortest. */
export const SHORTEST_GAME = 10;
const LONGEST_GAME = 300;
export const longestGame = (config: Config) => (config.replacement ? LONGEST_GAME : Math.min(sizeOf(config.full_bag), LONGEST_GAME));

/** Swap the bag. A game that went on until the bag was empty still does, and a shorter one stays as it was if it can. */
function withBag(config: Config, full_bag: number[]): Config {
  const longest = longestGame({ ...config, full_bag });
  return { ...config, full_bag, tiles: config.tiles === longestGame(config) ? longest : Math.min(config.tiles, longest) };
}

/** Which tiles the game is played with: one of the ready-made bags, or the host's own. */
export function BagChoice({ config, editable, change }: { config: Config; editable: boolean; change(c: Config): void }) {
  // Only the host's page has a draft. It can have too few tiles to play with, and then the room doesn't get it yet.
  const [draft, setDraft] = useState<number[] | null>(null);
  const building = editable ? draft : null;
  const bag = building ?? config.full_bag;
  const readyMade = building ? undefined : NAMES.find((n) => BAGS[n].join() === bag.join());

  const build = (own: number[]) => {
    setDraft(own);
    if (sizeOf(own) >= SHORTEST_GAME) change(withBag(config, own));
  };
  const pick = (name: BagName | "own") => {
    if (name === "own") return setDraft(bag);
    setDraft(null);
    change(withBag(config, BAGS[name]));
  };

  return (
    <>
      <label class="choice">
        <span>Tiles</span>
        <select value={readyMade ?? "own"} onChange={(e) => pick(e.currentTarget.value as BagName | "own")}>
          {NAMES.map((n) => <option key={n} value={n}>{n} ({sizeOf(BAGS[n])})</option>)}
          <option value="own">Build your own{!readyMade && ` (${sizeOf(bag)})`}</option>
        </select>
      </label>
      {!readyMade && <BagBuilder bag={bag} build={build} />}
    </>
  );
}

/** How many tiles there are of each letter, to look at or to change. */
function BagBuilder({ bag, build }: { bag: number[]; build(bag: number[]): void }) {
  const size = sizeOf(bag);
  return (
    <div class="builder">
      <ul>
        {bag.map((n, i) => {
          const letter = String.fromCharCode(97 + i);
          return (
            <li key={letter}>
              <label>
                <span class="tile">{letter}</span>
                <input
                  type="number" inputMode="numeric" min={0} max={MOST_OF_A_LETTER} value={n}
                  aria-label={`${letter.toUpperCase()} tiles`}
                  onFocus={(e) => e.currentTarget.select()}
                  // Not onChange: the room's answer to the last change would wipe out a number that's half typed.
                  onInput={(e) => {
                    const wanted = Math.min(MOST_OF_A_LETTER, Math.max(0, Math.round(+e.currentTarget.value)));
                    build(bag.map((old, j) => (j === i ? wanted : old)));
                  }}
                />
              </label>
            </li>
          );
        })}
      </ul>
      <p>
        <span>{size} {size === 1 ? "tile" : "tiles"} in the bag</span>
        <button type="button" class="button small" onClick={() => build(bag.map(() => 0))}>Empty the bag</button>
      </p>
      {size < SHORTEST_GAME && <p class="problem">A bag needs at least {SHORTEST_GAME} tiles. Until it has them, the game keeps the last bag that did.</p>}
    </div>
  );
}
