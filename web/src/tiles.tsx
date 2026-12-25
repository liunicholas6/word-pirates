import type { Tile, TreasureMap } from "./protocol";

/** Moves tiles smoothly from where they were to where they are now. */
const before = new Map<string, DOMRect>();

export function rememberTiles() {
  before.clear();
  document.querySelectorAll<HTMLElement>("[data-tile]").forEach((el) => {
    before.set(el.dataset.tile!, el.getBoundingClientRect());
  });
}

export function moveTiles() {
  if (!before.size || matchMedia("(prefers-reduced-motion: reduce)").matches) return before.clear();
  document.querySelectorAll<HTMLElement>("[data-tile]").forEach((el) => {
    const a = before.get(el.dataset.tile!);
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

/** Where a tile is on the path to a treasure. The tiles in between are all alike. */
export type Trail = "start" | "middle" | "end";
export const trailAt = (map: TreasureMap, tile: number): Trail => (tile === map.start ? "start" : tile === map.end ? "end" : "middle");

/** A dotted line behind a tile's letter: from an anchor, straight through, or to an X. */
export const TrailMark = ({ at }: { at: Trail }) => (
  <svg class="trail" viewBox="0 0 24 24" aria-hidden="true">
    {[3, 9, 15, 21]
      .filter((x) => at === "middle" || (at === "start" ? x > 20 : x < 4))
      .map((x) => <circle key={x} cx={x} cy={x % 12 === 3 ? 10.6 : 11.8} r="1.5" />)}
    {at === "start" && (
      <g class="anchor">
        <circle cx="11.3" cy="5" r="1.5" />
        <path d="M10.6 6.4h1.4l.5 10h-2.4zM7.5 7.6h7.6v1.3H7.5z" />
        <path d="M4.3 10.4l3 3.4-1.5.3c.9 1.7 3 2.7 5.5 2.7s4.6-1 5.5-2.7l-1.5-.3 3-3.4.9 4.5-1.2-.3c-1.2 2.7-3.6 4-6.7 4.3-3.1-.3-5.5-1.6-6.7-4.3l-1.2.3z" />
      </g>
    )}
    {at === "end" && <path d="m6.5 5.2 12 12M18.5 5.2l-12 12" />}
  </svg>
);

export const TileFace = ({ tile, state, title, trail }: { tile: Tile; state?: string; title?: string; trail?: Trail }) => (
  <span class={`tile ${state ?? ""}`} data-tile={tile.id} title={title}>
    {tile.letter}
    {trail && <TrailMark at={trail} />}
  </span>
);

/** Plain letters drawn as tiles, not tied to anything in play. */
export const Letters = ({ text }: { text: string }) => (
  <span class="letters" aria-label={text.toUpperCase()}>
    {[...text].map((c, i) => (
      <span class="tile" key={i} aria-hidden="true">{c}</span>
    ))}
  </span>
);
