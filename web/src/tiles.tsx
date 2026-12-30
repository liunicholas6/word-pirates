import { ToolStencil } from "./icons";
import type { Bounty, Tile, TreasureMap } from "./protocol";

/** Moves tiles smoothly from where they were to where they are now. */
const before = new Map<string, DOMRect>();

export function rememberTiles() {
  before.clear();
  document.querySelectorAll<HTMLElement>("[data-tile]").forEach((el) => {
    before.set(el.dataset.tile!, el.getBoundingClientRect());
  });
}

export const reducedMotion = () => matchMedia("(prefers-reduced-motion: reduce)").matches;

/** Where a tile was before the latest change. The next one may have come straight out of the water. */
export const tileWas = (id: number | string) => before.get(`${id}`) ?? before.get(`sunk${id}`);

export function moveTiles() {
  if (!before.size || reducedMotion()) return before.clear();
  document.querySelectorAll<HTMLElement>("[data-tile]").forEach((el) => {
    const id = el.dataset.tile!;
    // A word called through a Spyglass takes its tile straight out of the water.
    const a = before.get(id) ?? (el.closest(".word") ? before.get(`sunk${id}`) : undefined);
    if (!a) return;
    const b = el.getBoundingClientRect();
    const [dx, dy] = [a.left - b.left, a.top - b.top];
    if (Math.abs(dx) + Math.abs(dy) < 2 || !b.width) return;
    const far = Math.hypot(dx, dy) > 60;
    el.animate(
      [
        { transform: `translate(${dx}px, ${dy}px) scale(${a.width / b.width})`, zIndex: 5 },
        { transform: "none", zIndex: 5 },
      ],
      { duration: far ? 420 : 200, easing: "cubic-bezier(.3,.9,.3,1)" },
    );
  });
  before.clear();
}

/** What to draw on a tile that's on the path to a treasure. */
export interface Trail {
  mark: "anchor" | "dots" | "x";
  /** Its place in the word, if that's known. */
  place: number | null;
}
export const trailAt = (map: TreasureMap, tile: number): Trail => {
  if (tile === map.end.id) return { mark: "x", place: map.length };
  const at = map.opening.findIndex((t) => t.id === tile);
  return { mark: at === 0 ? "anchor" : "dots", place: at < 0 ? null : at + 1 };
};

/** What a bounty asks for, whichever word it is on. */
type Price = Omit<Bounty, "word">;

/**
 * Where the letters that a bounty has given away are: the place in the new word of each of the word's
 * own `tiles`, and of each letter to add, or null if it isn't known. If there are several of a letter, any will do.
 */
export function placesIn(tiles: Tile[], bounty: Price) {
  const all = [...tiles.map((t) => t.letter), ...bounty.letters];
  const places = all.map((): number | null => null);
  [...bounty.opening].forEach((c, i) => {
    const at = all.findIndex((l, j) => l === c && !places[j]);
    if (at >= 0) places[at] = i + 1;
  });
  return { own: places.slice(0, tiles.length), added: places.slice(tiles.length) };
}

/** A dotted line behind a tile's letter: from an anchor, straight through, or to an X. */
export const TrailMark = ({ trail: { mark, place } }: { trail: Trail }) => (<>
  <svg class="trail" viewBox="0 0 24 24" aria-hidden="true">
    {[3, 9, 15, 21]
      .filter((x) => (mark === "anchor" ? x > 20 : mark === "x" ? x < 4 : true))
      .map((x) => <circle key={x} cx={x} cy={x % 12 === 3 ? 10.6 : 11.8} r="1.5" />)}
    {/* Both ends are 16 wide and high with their line widths, so they leave the same margins. */}
    {mark === "anchor" && (
      <g class="anchor">
        <path d="m4.9 4.6 11.27 11.27M10.44 4.6 4.9 10.14M8.2 16.92a6.6 6.6 0 0 0 9.02-9.02" />
        <path class="fluke" d="M19.03 6.85 15.62 5.13 15.4 8.95ZM7.15 18.73 5.43 15.32 9.25 15.1Z" />
      </g>
    )}
    {mark === "x" && <path d="m6.5 5.2 12 12M18.5 5.2l-12 12" />}
  </svg>
  {place && <b class="place" aria-label={`, letter ${place}`}>{place}</b>}
</>);

export const TileFace = ({ tile, state, title, trail, place }: { tile: Tile; state?: string; title?: string; trail?: Trail; /** In the word a bounty is for. */ place?: number | null }) => (
  <span class={`tile ${state ?? ""}`} data-tile={tile.id} title={title}>
    {tile.letter}
    {trail && <TrailMark trail={trail} />}
    {place && <b class="place bounty" aria-hidden="true">{place}</b>}
  </span>
);

/** The letters that would take a word with a bounty on it, as tiles that aren't there yet, and the tool that shows them. */
export const Ghosts = ({ bounty, places }: { bounty: Price; places: (number | null)[] }) => (
  <span class={`ghosts ${bounty.ready ? "ready" : ""}`} role="img" aria-label={`, bounty: ${bounty.letters.join(" and ")}${bounty.opening && `, for a word that starts with ${bounty.opening.toUpperCase()}`}${bounty.ready ? ", ready" : ""}`}>
    <span class="plus">+<ToolStencil tool="bounty_license" /></span>
    {bounty.letters.map((c, i) => <span class="tile" key={i}>{c}{places[i] && <b class="place bounty">{places[i]}</b>}</span>)}
  </span>
);

/** A tile on the path to a treasure, not tied to anything in play. */
export const TrailTile = ({ letter, trail }: { letter: string; trail: Trail }) => (
  <span class="tile treasure" aria-hidden="true">{letter}<TrailMark trail={trail} /></span>
);

/** Plain letters drawn as tiles, not tied to anything in play. */
export const Letters = ({ text }: { text: string }) => (
  <span class="letters" aria-label={text.toUpperCase()}>
    {[...text].map((c, i) => (
      <span class="tile" key={i} aria-hidden="true">{c}</span>
    ))}
  </span>
);
