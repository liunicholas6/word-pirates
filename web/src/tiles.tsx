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

/** A dotted line along the bottom of a tile: from a dot, straight through, or to an X. */
export const TrailMark = ({ at }: { at: Trail }) => (
  <svg class="trail" viewBox="0 0 24 24" aria-hidden="true">
    {[3, 9, 15, 21]
      .filter((x) => (at === "start" ? x > 9 : at === "end" ? x < 12 : true))
      .map((x) => <circle key={x} cx={x} cy={x % 12 === 3 ? 18.9 : 20.1} r="1.35" />)}
    {at === "start" && <circle cx="6" cy="18.8" r="3.3" />}
    {at === "end" && <path d="m14.6 15 6.6 6.6M21.2 15l-6.6 6.6" />}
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
