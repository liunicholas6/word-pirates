// The next tile, still under water, and what water does to its colour.
import { useLayoutEffect, useRef } from "preact/hooks";
import type { Clock } from "./clock";

/**
 * How fast red, green and blue light fade with depth, per metre: the downwelling diffuse attenuation
 * Kd of Jerlov water type III, the greenest open ocean water, at 610, 550 and 465 nm. From the table in
 * N. G. Jerlov, Marine Optics (1976), interpolated between its 25 nm steps.
 */
const KD = [0.327, 0.12, 0.124];
/** What there is to see when nothing is in the way: --deep in styles.css. */
const SEA = [0x0e, 0x4a, 0x52];
/** A tile's own colour: --bone. */
const TILE = [0xff, 0xf6, 0xdf];

/** Metres under water when the clock starts, and when the tile is about to come up by itself. */
const DEEPEST = 9;
const SHALLOWEST = 1.5;

const linear = (c: number) => ((c /= 255) <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
const srgb = (l: number) => 255 * (l <= 0.0031308 ? 12.92 * l : 1.055 * l ** (1 / 2.4) - 0.055);

/** A tile this deep, seen from above. Light crosses the water twice, and the sea's own colour fills in for what's lost. */
export function submerged(metres: number) {
  const seen = KD.map((kd, i) => {
    const left = Math.exp(-2 * kd * metres);
    return Math.round(srgb(linear(TILE[i]) * left + linear(SEA[i]) * (1 - left)));
  });
  return `rgb(${seen.join(" ")})`;
}

/** The next tile as a Spyglass shows it, halfway up and not tied to anything in play. */
export const SpiedTile = ({ letter }: { letter: string }) => (
  <span class="sunk" aria-hidden="true">
    <i class="body" style={{ background: submerged((DEEPEST + SHALLOWEST) / 2) }} />
    <b>{letter}</b>
  </span>
);

/** From the deepest to the shallowest, in steps small enough to blend evenly. */
const RISE: Keyframe[] = Array.from({ length: 9 }, (_, i) => {
  const metres = DEEPEST + ((SHALLOWEST - DEEPEST) * i) / 8;
  return { backgroundColor: submerged(metres), transform: `scale(${1 - metres / 50})`, filter: `blur(${metres / 8}px)` };
});

/**
 * The tile that comes up next. It rises as the clock runs down. Everyone sees that it's there, but the
 * server tells only whoever has a Spyglass which letter it is.
 */
export function NextTile({ id, letter, clock: { ends, total, stopped } }: {
  id: number;
  letter: string | null;
  clock: Clock;
}) {
  const body = useRef<HTMLElement>(null);
  const rise = useRef<Animation | null>(null);
  useLayoutEffect(() => {
    const el = body.current!;
    const { backgroundColor, transform, filter } = getComputedStyle(el);
    const from = rise.current ? { backgroundColor, transform, filter } : { opacity: 0 };
    rise.current?.cancel();
    rise.current = el.animate(RISE, { duration: total, delay: (stopped ?? ends - performance.now()) - total, fill: "both" });
    if (stopped !== null) {
      rise.current.pause();
      rise.current.currentTime = 0;
    }
    // Sink back gently when the clock starts over.
    el.animate([{ ...from, offset: 0 }], { duration: 600, easing: "ease-out" });
    // While it stands still, `ends` means nothing.
  }, [stopped === null && ends, total, stopped]);
  return (
    <span class="sunk" data-tile={`sunk${id}`} role="img" aria-label={letter ? `Next tile: ${letter.toUpperCase()}` : "The next tile, still under water"}>
      <i class="body" ref={body} />
      {letter && <b>{letter}</b>}
      <i class="bubble" /><i class="bubble" /><i class="bubble" />
    </span>
  );
}
