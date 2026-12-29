// How many there are of each letter, as in src/letters.rs.
import type { Counts } from "./protocol";

const ALPHABET = [..."abcdefghijklmnopqrstuvwxyz"];

export const NO_LETTERS = ALPHABET.map(() => 0) as Counts;

export const total = (counts: Counts) => counts.reduce((sum, n) => sum + n, 0);
export const sameCounts = (a: Counts, b: Counts) => a.every((n, i) => n === b[i]);

/** Each letter from a to z, and how many there are of it. */
export const countsByLetter = (counts: Counts) => ALPHABET.map((letter, i): [string, number] => [letter, counts[i]]);

/** The same, but with `n` of this letter. */
export const withCount = (counts: Counts, letter: string, n: number) =>
  countsByLetter(counts).map(([l, old]) => (l === letter ? n : old)) as Counts;
