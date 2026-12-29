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

const sizeOf = (bag: number[]) => bag.reduce((sum, n) => sum + n, 0);

/** The most tiles a game can have with these settings. */
export const longestGame = (config: Config) => (config.replacement ? 300 : sizeOf(config.full_bag));

/** Which tiles the game is played with. */
export function BagChoice({ config, set }: { config: Config; set(part: Partial<Config>): void }) {
  const name = NAMES.find((n) => BAGS[n].join() === config.full_bag.join());
  const swap = (full_bag: number[]) => set({ full_bag, tiles: config.replacement ? config.tiles : sizeOf(full_bag) });
  return (
    <label class="choice">
      <span>Tiles</span>
      <select value={name} onChange={(e) => swap(BAGS[e.currentTarget.value as BagName])}>
        {NAMES.map((n) => <option key={n} value={n}>{n} ({sizeOf(BAGS[n])})</option>)}
      </select>
    </label>
  );
}
