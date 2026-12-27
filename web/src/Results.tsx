import { useState } from "preact/hooks";
import { CREWS, isOn, sideName, together } from "./crew";
import { PlayerFlag } from "./flags";
import { LESSONS } from "./lesson";
import type { Table } from "./main";
import { CURSES } from "./party";
import type { Claim, Curse, Player, Side, Steal } from "./protocol";
import { Letters, TileFace } from "./tiles";

export function Results({ you, state, steals, send, leave }: Table) {
  const game = state.game!;
  const [asked, setAsked] = useState<number | null>(null);
  const who = (id: number) => state.players.find((p) => p.id === id);
  const name = (id: number) => (id === you ? "You" : (who(id)?.name ?? "Someone"));
  const standings = game.standings ?? [];
  const members = (side: Side) => state.players.filter((p) => isOn(p, side));
  const winners = standings.filter((s) => s.rank === 1 && s.score > 0);
  const host = state.host === you;
  const marks = new Map(game.marks);

  const stolen = (c: Claim) => c.took.filter((t) => !together(state.players, t.owner, c.player)).reduce((n, t) => n + t.word.length, 0);
  const heist = game.claims.reduce<Claim | null>((best, c) => (stolen(c) > (best ? stolen(best) : 0) ? c : best), null);
  const thefts = (id: number) => game.claims.filter((c) => c.player === id && stolen(c) > 0).length;
  const [thief] = standings.flatMap((s) => members(s.side)).sort((a, b) => thefts(b.id) - thefts(a.id));

  const ask = (id: number) => {
    setAsked(asked === id ? null : id);
    if (!steals[id]) send({ t: "steals", word: id });
  };

  /** What a player ended up with. */
  const hand = (p: Player) => {
    const words = game.words.filter((w) => w.owner === p.id);
    const held = [...new Set(words.flatMap((w) => w.tiles.map((t) => marks.get(t.id)).filter(Boolean) as Curse[]))];
    const open = words.find((w) => w.id === asked);
    return (
      <div class="hand" key={p.id}>
        <div class="row">
          <PlayerFlag flag={p.flag} size={30} />
          <span class="name">{p.name}{p.id === you && " (you)"}</span>
          <span class="score">{p.score}</span>
        </div>
        {held.length > 0 && (
          <p class="held">
            {held.map((h) => <span key={h} class="curse" title={CURSES[h].about}>{CURSES[h].name}</span>)}
          </p>
        )}
        <div class="words">
          {words.map((w) => (
            <button class={`word ${asked === w.id ? "asked" : ""}`} key={w.id} aria-expanded={asked === w.id} onClick={() => ask(w.id)}>
              {w.tiles.map((t) => {
                const curse = marks.get(t.id);
                return <TileFace key={t.id} tile={t} state={curse && "cursed"} title={curse && CURSES[curse].name} />;
              })}
            </button>
          ))}
        </div>
        {open && <HowToSteal word={open.tiles.map((t) => t.letter).join("")} steals={steals[open.id]} />}
      </div>
    );
  };

  // You win, your crew wins, the Krakens win, Bess wins.
  const [winner] = winners;
  const verb = winner && members(winner.side).some((p) => p.id === you) === "crew" in winner.side ? "wins" : "win";
  const title = !winners.length
    ? "Nobody called a word"
    : winners.length > 1
      ? "It's a tie"
      : `${sideName(winner.side, you, state.players)} ${verb}`;

  return (
    <main class="results">
      <header>
        <div class="flags">{winners.flatMap((w) => members(w.side)).map((p) => <PlayerFlag key={p.id} flag={p.flag} size={72} />)}</div>
        <h1>{title}</h1>
        <div class="actions">
          {state.coach ? (
            <>
              {state.coach.lesson === "basics" && <button class="button main" onClick={() => send({ t: "learn", name: "", lesson: "party" })}>{LESSONS.party.name}</button>}
              <button class={`button ${state.coach.lesson === "party" ? "main" : ""}`} onClick={() => send({ t: "start" })}>Take this lesson again</button>
            </>
          ) : host ? (
            <>
              <button class="button main" onClick={() => send({ t: "start" })}>Play again</button>
              <button class="button" onClick={() => send({ t: "to_lobby" })}>Change settings</button>
            </>
          ) : (
            <p>{who(state.host)?.name} can start another game.</p>
          )}
          <button class="button" onClick={leave}>{state.coach ? "Finish" : "Leave room"}</button>
        </div>
      </header>

      <section>
        {game.words.length > 0 && <p class="tip">{matchMedia("(pointer: coarse)").matches ? "Tap" : "Click"} a word to see how it could have been stolen.</p>}
        <ol class="standings">
          {standings.map((s) => (
            <li key={JSON.stringify(s.side)}>
              {"crew" in s.side && (
                <div class={`row crewrow ${s.side.crew}`}>
                  <span class="name">{CREWS[s.side.crew]}</span>
                  <span class="score">{s.score}</span>
                </div>
              )}
              {members(s.side).map(hand)}
            </li>
          ))}
        </ol>
      </section>

      <section class="story">
        {heist && (
          <div>
            <h2>Biggest heist</h2>
            <p>
              {name(heist.player)} took{" "}
              {heist.took.map((t) => `${t.word.toUpperCase()} from ${t.owner === heist.player ? "their own pile" : name(t.owner).replace("You", "you")}`).join(" and ")}
              {" "}to make:
            </p>
            <Letters text={heist.word} />
          </div>
        )}
        {thief && thefts(thief.id) > 0 && (
          <div>
            <h2>Most steals</h2>
            <p>{name(thief.id)}, with {thefts(thief.id)}.</p>
          </div>
        )}
        {game.missed.length > 0 && (
          <div>
            <h2>Still on the table</h2>
            <p>Nobody spotted these at the end:</p>
            {game.missed.map((m) => (
              <p class="missed" key={m.word}>
                <Letters text={m.word} />
                <span>
                  from{" "}
                  {[
                    ...m.took.map((w) => w.toUpperCase()),
                    m.took.join("").length < m.word.length && "loose tiles",
                  ].filter(Boolean).join(" + ")}
                </span>
              </p>
            ))}
          </div>
        )}
      </section>
    </main>
  );
}

function HowToSteal({ word, steals }: { word: string; steals?: Steal[] }) {
  const time = (s: number) => (s < 60 ? `${s} ${s === 1 ? "second" : "seconds"}` : `${Math.floor(s / 60)} min ${s % 60} s`);
  return (
    <div class="how" role="status">
      {!steals ? (
        <p>Looking...</p>
      ) : !steals.length ? (
        <p>Nobody could have stolen {word.toUpperCase()}. The right letters never came up.</p>
      ) : (
        steals.map((s) => (
          <p key={s.word}>
            <Letters text={s.word} />
            <span>
              {[word, ...s.with, ...s.letters].map((x) => x.toUpperCase()).join(" + ")}, possible for {time(s.secs)}
            </span>
          </p>
        ))
      )}
    </div>
  );
}
