// The International Code of Signals: one flag per letter. Players each fly one, and room codes
// are spelled out in them.
import type { ComponentChildren } from "preact";

const R = "#e2392e";
const B = "#1f5fbf";
const Y = "#ffc72c";
const W = "#ffffff";
const K = "#12262b";

const box = (x: number, y: number, w: number, h: number, fill: string) => (
  <rect x={x} y={y} width={w} height={h} fill={fill} />
);
/** Vertical bars from the pole outward. */
const bars = (...c: string[]) => c.map((f, i) => box((i * 24) / c.length, 0, 24 / c.length + 0.1, 24, f));
/** Horizontal stripes from the top down. */
const stripes = (...c: string[]) => c.map((f, i) => box(0, (i * 24) / c.length, 24, 24 / c.length + 0.1, f));
const quarters = (a: string, b: string, c: string, d: string) => [
  box(0, 0, 12, 12, a), box(12, 0, 12, 12, b), box(0, 12, 12, 12, c), box(12, 12, 12, 12, d),
];
const saltire = (field: string, cross: string) => [
  box(0, 0, 24, 24, field), <path d="M0 0L24 24M24 0L0 24" stroke={cross} stroke-width="5" />,
];
const cross = (field: string, c: string) => [box(0, 0, 24, 24, field), box(9, 0, 6, 24, c), box(0, 9, 24, 6, c)];
const notch = "M0 0H24L17 12L24 24H0Z";

const FLAGS: Record<string, ComponentChildren> = {
  A: [<path d={notch} fill={B} />, box(0, 0, 11, 24, W)],
  B: <path d={notch} fill={R} />,
  C: stripes(B, W, R, W, B),
  D: [box(0, 0, 24, 24, Y), box(0, 6, 24, 12, B)],
  E: stripes(B, R),
  F: [box(0, 0, 24, 24, W), <path d="M12 0L24 12L12 24L0 12Z" fill={R} />],
  G: bars(Y, B, Y, B, Y, B),
  H: bars(W, R),
  I: [box(0, 0, 24, 24, Y), <circle cx="12" cy="12" r="6" fill={K} />],
  J: stripes(B, W, B),
  K: bars(Y, B),
  L: quarters(Y, K, K, Y),
  M: saltire(B, W),
  N: [0, 1, 2, 3].flatMap((y) => [0, 1, 2, 3].map((x) => box(x * 6, y * 6, 6.1, 6.1, (x + y) % 2 ? W : B))),
  O: [box(0, 0, 24, 24, Y), <path d="M0 0H24V24Z" fill={R} />],
  P: [box(0, 0, 24, 24, B), box(7, 7, 10, 10, W)],
  Q: box(0, 0, 24, 24, Y),
  R: cross(R, Y),
  S: [box(0, 0, 24, 24, W), box(7, 7, 10, 10, B)],
  T: bars(R, W, B),
  U: quarters(R, W, W, R),
  V: saltire(W, R),
  W: [box(0, 0, 24, 24, B), box(4.5, 4.5, 15, 15, W), box(9, 9, 6, 6, R)],
  X: cross(W, B),
  Y: [
    box(0, 0, 24, 24, Y),
    <path d="M-2 10L10 -2M-2 20L20 -2M4 26L26 4M14 26L26 14" stroke={R} stroke-width="3.6" />,
  ],
  Z: [
    <path d="M0 0H24L12 12Z" fill={Y} />, <path d="M24 0V24L12 12Z" fill={B} />,
    <path d="M24 24H0L12 12Z" fill={R} />, <path d="M0 24V0L12 12Z" fill={K} />,
  ],
};

export function Flag({ letter, size }: { letter: string; size?: number }) {
  return (
    <svg class="flag" viewBox="0 0 24 24" width={size} height={size} aria-hidden="true">
      {FLAGS[letter]}
    </svg>
  );
}

/** The eight that are easiest to tell apart at a glance. */
const PLAYER_FLAGS = "VKHNYPLC";
export const PlayerFlag = ({ flag, size }: { flag: number; size?: number }) => (
  <Flag letter={PLAYER_FLAGS[flag % 8]} size={size} />
);

/** Words spelled in flags along a line. */
export const Bunting = ({ text }: { text: string }) => (
  <div class="bunting" aria-hidden="true">
    {[...text].map((c, i) => (c === " " ? <i key={i} /> : <Flag key={i} letter={c} />))}
  </div>
);
