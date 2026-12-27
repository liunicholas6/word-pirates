// Pirate crews: players who win or lose together. The rules live in src/crew.rs.
import type { Crew, Player, Side } from "./protocol";

export const CREWS: Record<Crew, string> = {
  kraken: "Krakens",
  siren: "Sirens",
  tempest: "Tempests",
  marlin: "Marlins",
};

export const sideOf = (p: Player): Side => (p.crew ? { crew: p.crew } : { alone: p.id });
const same = (a: Side, b: Side) => ("crew" in a ? "crew" in b && a.crew === b.crew : "alone" in b && a.alone === b.alone);
export const isOn = (p: Player, side: Side) => same(sideOf(p), side);

/** Whether these two win or lose together. Everyone is on their own side. */
export function together(players: Player[], a: number, b: number) {
  const [first, second] = [a, b].map((id) => players.find((p) => p.id === id));
  return !!first && !!second && isOn(first, sideOf(second));
}

/** What to call a side at the start of a sentence, as `you` would hear it. */
export function sideName(side: Side, you: number, players: Player[]) {
  const mine = players.some((p) => p.id === you && isOn(p, side));
  if ("crew" in side) return mine ? "Your crew" : `The ${CREWS[side.crew]}`;
  return mine ? "You" : (players.find((p) => p.id === side.alone)?.name ?? "Someone");
}

/** The same players, with everyone's crewmates right behind them. */
export function byCrew(players: Player[]) {
  const sides = players.map(sideOf);
  const first = (p: Player) => sides.findIndex((side) => isOn(p, side));
  return [...players].sort((a, b) => first(a) - first(b));
}

/** The crew somebody is in, and the score that counts for it. */
export function CrewTag({ crew, players }: { crew: Crew; players: Player[] }) {
  const score = players.filter((p) => p.crew === crew).reduce((sum, p) => sum + p.score, 0);
  return (
    <span class={`crewtag ${crew}`} role="img" aria-label={`${CREWS[crew]}: ${score} letters together`} title="Their score together. This is what wins.">
      <span>{CREWS[crew]}</span><b>{score}</b>
    </span>
  );
}
