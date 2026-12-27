// Where somebody who joins during a game picks their crew.
import { crewColor, crewName, crewScore, crewsOf, crewUnder, membersOf } from "./crew";
import { PlayerFlag } from "./flags";
import type { Table } from "./main";
import type { Crew } from "./protocol";

export function Boarding({ you, state, send, leave }: Table) {
  const aboard = state.players.filter((p) => !p.boarding);
  // Nobody is left to play with in a crew that everyone has left.
  const crews = crewsOf(aboard.filter((p) => !p.left));
  const join = (crew: Crew) => send({ t: "enlist", player: you, crew });
  return (
    <main class="boarding">
      <h1>Pick a crew</h1>
      <p>The game has already started. You can't switch until the next one.</p>
      <ul>
        {crews.map((crew) => (
          <li key={crew}>
            <button class={`berth ${crewColor(crew, aboard)}`} onClick={() => join(crew)}>
              <span class="name">{crewName(crew, aboard)}</span>
              <span class="score" aria-label={`${crewScore(crew, aboard)} letters`}>{crewScore(crew, aboard)}</span>
              <span class="members">{membersOf(crew, aboard).map((p) => <span key={p.id}><PlayerFlag flag={p.flag} size={22} />{p.name}</span>)}</span>
            </button>
          </li>
        ))}
      </ul>
      <div class="actions">
        <button class="button main" onClick={() => join(crewUnder(you))}>Start my own crew</button>
        <button class="button" onClick={leave}>Leave room</button>
      </div>
    </main>
  );
}
