// Pirate crews: players who win or lose together. The rules live in src/crew.rs.
import { useState } from "preact/hooks";
import type { Crew, Sailor } from "./protocol";

/** The crew that this player is or would be the captain of. */
export const crewUnder = (captain: number) => captain as Crew;
const isCaptain = (p: Sailor) => p.crew === crewUnder(p.id);

const captainOf = (crew: Crew, players: Sailor[]) => players.find((p) => crewUnder(p.id) === crew);
export const membersOf = <S extends Sailor>(crew: Crew, players: S[]) => players.filter((p) => p.crew === crew);

/** Whether this player is in this crew. */
export const isIn = (id: number, crew: Crew, players: Sailor[]) => membersOf(crew, players).some((p) => p.id === id);

/** Whether these two win or lose together. */
export const together = (players: Sailor[], a: number, b: number) =>
  players.some((p) => p.id === a && isIn(b, p.crew, players));

/** What it's called until its captain comes up with something. */
const plainName = (crew: Crew, players: Sailor[]) => `${captainOf(crew, players)?.name ?? "Someone"}'s crew`;
export const crewName = (crew: Crew, players: Sailor[]) => captainOf(crew, players)?.crew_name ?? plainName(crew, players);

/** Whether to show it as a crew, with its name and color. A crew of one without a name looks like just its captain. */
export const standsOut = (crew: Crew, players: Sailor[]) =>
  membersOf(crew, players).length > 1 || !!captainOf(crew, players)?.crew_name;

/** What to call a crew at the start of a sentence, as `you` would hear it. */
export function callCrew(crew: Crew, you: number, players: Sailor[]) {
  const mine = isIn(you, crew, players);
  if (standsOut(crew, players)) return mine ? "Your crew" : crewName(crew, players);
  return mine ? "You" : (captainOf(crew, players)?.name ?? "Someone");
}

/** The news that a crew has won. */
export const winLine = (crew: Crew, you: number, players: Sailor[]) =>
  `${callCrew(crew, you, players)} ${isIn(you, crew, players) && !standsOut(crew, players) ? "win" : "wins"}`;

/** All crews, in the order of their first players. */
export const crewsOf = (players: Sailor[]) => [...new Set(players.map((p) => p.crew))];

/** The class that gives a crew its color, which goes with its captain's flag. */
export const crewColor = (crew: Crew, players: Sailor[]) => `crew${captainOf(crew, players)?.flag ?? 0}`;

/** Their score together. This is what wins. */
export const crewScore = (crew: Crew, players: Sailor[]) => membersOf(crew, players).reduce((sum, p) => sum + p.score, 0);

/** The crew somebody is in, and the score that counts for it. */
export function CrewTag({ crew, players }: { crew: Crew; players: Sailor[] }) {
  const name = crewName(crew, players);
  const score = crewScore(crew, players);
  return (
    <span class={`crewtag ${crewColor(crew, players)}`} role="img" aria-label={`${name}: ${score} letters together`} title={`${name}. Their score together is what wins.`}>
      <span>{name}</span><b>{score}</b>
    </span>
  );
}

/** Where a captain names their crew. */
export function CrewNamer({ crew, players, rename }: { crew: Crew; players: Sailor[]; rename(name: string): void }) {
  // Until they're done typing. Other people's changes to the room shouldn't get in the way.
  const [draft, setDraft] = useState<string | null>(null);
  return (
    <input
      class="crewname" aria-label="Name of your crew" placeholder="Name your crew" maxLength={20} spellcheck={false}
      value={draft ?? captainOf(crew, players)?.crew_name ?? ""}
      onInput={(e) => setDraft(e.currentTarget.value)}
      onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
      onChange={(e) => (rename(e.currentTarget.value), setDraft(null))}
    />
  );
}

/** Whether a player is the captain of their own crew, or whose lackey they are. */
export function RolePicker({ player, players, enlist }: { player: Sailor; players: Sailor[]; enlist(crew: Crew): void }) {
  const captains = players.filter((p) => isCaptain(p) && p.id !== player.id);
  if (!captains.length) return null;
  return (
    <select aria-label={`What ${player.name} is`} value={player.crew} onChange={(e) => enlist(crewUnder(+e.currentTarget.value))}>
      <option value={player.id}>Captain</option>
      {captains.map((c) => <option key={c.id} value={c.id}>Lackey of {c.name}</option>)}
    </select>
  );
}
