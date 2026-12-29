import { useState } from "preact/hooks";
import bags from "./bags.json";
import { countsByLetter, NO_LETTERS, sameCounts, total, withCount } from "./letters";
import type { Config, Counts } from "./protocol";

/** The bags to choose from. The server reads the same list, and new rooms start with the first. English has each letter
    as often as it comes up in books (norvig.com/mayzner.html), but at least one of each. */
const READY_MADE = bags as { name: string; letters: Counts }[];

/** The page lets a bag have this many of one letter. */
const MOST_OF_A_LETTER = 99;

/** How long a game can be, in tiles, as in src/config.rs. A bag needs enough for the shortest. */
export const SHORTEST_GAME = 10;
const LONGEST_GAME = 300;
export const longestGame = (config: Config) => (config.replacement ? LONGEST_GAME : Math.min(total(config.full_bag), LONGEST_GAME));

/** Swap the bag. A game that went on until the bag was empty still does, and a shorter one stays as it was if it can. */
function withBag(config: Config, full_bag: Counts): Config {
  const longest = longestGame({ ...config, full_bag });
  return { ...config, full_bag, tiles: config.tiles === longestGame(config) ? longest : Math.min(config.tiles, longest) };
}

/** Which tiles the game is played with: one of the ready-made bags, or the host's own. */
export function BagChoice({ config, editable, change }: { config: Config; editable: boolean; change(c: Config): void }) {
  // Only the host's page has a draft. It can have too few tiles to play with, and then the room doesn't get it yet.
  const [draft, setDraft] = useState<Counts | null>(null);
  const building = editable ? draft : null;
  const bag = building ?? config.full_bag;
  const readyMade = building ? undefined : READY_MADE.find((b) => sameCounts(b.letters, bag));

  const build = (own: Counts) => {
    setDraft(own);
    if (total(own) >= SHORTEST_GAME) change(withBag(config, own));
  };
  const pick = (name: string) => {
    const picked = READY_MADE.find((b) => b.name === name);
    setDraft(picked ? null : bag);
    if (picked) change(withBag(config, picked.letters));
  };

  return (
    <>
      <label class="choice">
        <span>Tiles</span>
        <select value={readyMade?.name ?? "own"} onChange={(e) => pick(e.currentTarget.value)}>
          {READY_MADE.map((b) => <option key={b.name} value={b.name}>{b.name} ({total(b.letters)})</option>)}
          <option value="own">Build your own{!readyMade && ` (${total(bag)})`}</option>
        </select>
      </label>
      {!readyMade && <BagBuilder bag={bag} build={build} />}
    </>
  );
}

/** How many tiles there are of each letter, to look at or to change. */
function BagBuilder({ bag, build }: { bag: Counts; build(bag: Counts): void }) {
  const size = total(bag);
  return (
    <div class="builder">
      <ul>
        {countsByLetter(bag).map(([letter, n]) => (
          <li key={letter}>
            <label>
              <span class="tile">{letter}</span>
              <input
                type="number" inputMode="numeric" min={0} max={MOST_OF_A_LETTER} value={n}
                aria-label={`${letter.toUpperCase()} tiles`}
                onFocus={(e) => e.currentTarget.select()}
                // Not onChange: the room's answer to the last change would wipe out a number that's half typed.
                onInput={(e) => build(withCount(bag, letter, Math.min(MOST_OF_A_LETTER, Math.max(0, Math.round(+e.currentTarget.value)))))}
              />
            </label>
          </li>
        ))}
      </ul>
      <p>
        <span>{size} {size === 1 ? "tile" : "tiles"} in the bag</span>
        <button type="button" class="button small" onClick={() => build(NO_LETTERS)}>Empty the bag</button>
      </p>
      {size < SHORTEST_GAME && <p class="problem">A bag needs at least {SHORTEST_GAME} tiles. Until it has them, the game keeps the last bag that did.</p>}
    </div>
  );
}
