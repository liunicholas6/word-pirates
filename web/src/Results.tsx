import { useState } from "preact/hooks";
import { PlayerFlag } from "./flags";
import { LESSONS } from "./lesson";
import type { Table } from "./main";
import { HEXES, markClass } from "./party";
import type { Claim, Curse, Steal } from "./protocol";
import { Letters, TileFace } from "./tiles";

export function Results({ you, state, steals, send, leave }: Table) {
  const game = state.game!;
  const [asked, setAsked] = useState<number | null>(null);
  const who = (id: number) => state.players.find((p) => p.id === id);
  const name = (id: number) => (id === you ? "You" : (who(id)?.name ?? "Someone"));
  const standings = game.standings ?? [];
  const winners = standings.filter((s) => s.rank === 1 && s.score > 0);
  const host = state.host === you;
  const marks = new Map(game.marks.map(([id, hex]) => [id, hex]));

  const stolen = (c: Claim) => c.took.filter((t) => t.owner !== c.player).reduce((n, t) => n + t.word.length, 0);
  const heist = game.claims.reduce<Claim | null>((best, c) => (stolen(c) > (best ? stolen(best) : 0) ? c : best), null);
  const thefts = (id: number) => game.claims.filter((c) => c.player === id && stolen(c) > 0).length;
  const thief = [...standings].sort((a, b) => thefts(b.player) - thefts(a.player))[0];

  const ask = (id: number) => {
    setAsked(asked === id ? null : id);
    if (!steals[id]) send({ t: "steals", word: id });
  };

  const title = !winners.length
    ? "Nobody called a word"
    : winners.length > 1
      ? "It's a tie"
      : winners[0].player === you
        ? "You win"
        : `${name(winners[0].player)} wins`;

  return (
    <main class="results">
      <header>
        <div class="flags">{winners.map((w) => <PlayerFlag key={w.player} flag={who(w.player)?.flag ?? 0} size={72} />)}</div>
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
          {standings.map((s) => {
            const words = game.words.filter((w) => w.owner === s.player);
            const held = [...new Set(words.flatMap((w) => w.tiles.map((t) => marks.get(t.id)).filter(Boolean) as Curse[]))];
            const open = words.find((w) => w.id === asked);
            return (
              <li key={s.player}>
                <div class="row">
                  <PlayerFlag flag={who(s.player)?.flag ?? 0} size={30} />
                  <span class="name">{who(s.player)?.name}{s.player === you && " (you)"}</span>
                  <span class="score">{s.score}</span>
                </div>
                {held.length > 0 && (
                  <p class="held">
                    {held.map((h) => <span key={h} class="curse" title={HEXES[h].about}>{HEXES[h].name}</span>)}
                  </p>
                )}
                <div class="words">
                  {words.map((w) => (
                    <button class={`word ${asked === w.id ? "asked" : ""}`} key={w.id} aria-expanded={asked === w.id} onClick={() => ask(w.id)}>
                      {w.tiles.map((t) => {
                        const hex = marks.get(t.id);
                        return <TileFace key={t.id} tile={t} state={markClass(hex && true)} title={hex && HEXES[hex].name} />;
                      })}
                    </button>
                  ))}
                </div>
                {open && <HowToSteal word={open.tiles.map((t) => t.letter).join("")} steals={steals[open.id]} />}
              </li>
            );
          })}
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
        {thief && thefts(thief.player) > 0 && (
          <div>
            <h2>Most steals</h2>
            <p>{name(thief.player)}, with {thefts(thief.player)}.</p>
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
