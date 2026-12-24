import type { Tile } from "./protocol";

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

export const TileFace = ({ tile, state, title }: { tile: Tile; state?: string; title?: string }) => (
  <span class={`tile ${state ?? ""}`} data-tile={tile.id} title={title}>
    {tile.letter}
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
