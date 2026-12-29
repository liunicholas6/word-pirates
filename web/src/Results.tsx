import { useState } from "preact/hooks";
import { crewColor, crewName, membersOf, standsOut, together, winLine } from "./crew";
import { PlayerFlag } from "./flags";
import { CurseIcon } from "./icons";
import { LESSONS } from "./lesson";
import { Invitation, Roster, Settings } from "./Lobby";
import type { Table } from "./main";
import { CURSES } from "./party";
import type { Claim, Curse, Sailor, Steal } from "./protocol";
import { Letters, TileFace } from "./tiles";

/** How the last game went, and what the next one will be like. */
export function Results({ you, code, state, steals, send, leave }: Table) {
  const game = state.game!;
  const [asked, setAsked] = useState<number | null>(null);
  const cast = game.cast;
  const name = (id: number) => (id === you ? "You" : (cast.find((p) => p.id === id)?.name ?? "Someone"));
  const standings = game.standings ?? [];
  const winners = standings.filter((s) => s.rank === 1 && s.score > 0);
  const host = state.players.find((p) => p.id === state.host);
  const marks = new Map(game.marks);

  const stolen = (c: Claim) => c.took.filter((t) => !together(cast, t.owner, c.player)).reduce((n, t) => n + t.word.length, 0);
  const heist = game.claims.reduce<Claim | null>((best, c) => (stolen(c) > (best ? stolen(best) : 0) ? c : best), null);
  const thefts = (id: number) => game.claims.filter((c) => c.player === id && stolen(c) > 0).length;
  const [thief] = [...cast].sort((a, b) => thefts(b.id) - thefts(a.id));

  const ask = (id: number) => {
    setAsked(asked === id ? null : id);
    if (!steals[id]) send({ t: "steals", word: id });
  };

  /** What a player ended up with. */
  const hand = (p: Sailor) => {
    const words = game.words.filter((w) => w.owner === p.id);
    const curses = words.flatMap((w) => w.tiles.map((t) => marks.get(t.id)));
    const stacks = (curse: Curse) => curses.filter((c) => c === curse).length;
    const held = (Object.keys(CURSES) as Curse[]).filter(stacks);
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
            {held.map((h) => <span key={h} title={CURSES[h].about}><CurseIcon curse={h} />{CURSES[h].name} <b>×{stacks(h)}</b></span>)}
          </p>
        )}
        <div class="words">
          {words.map((w) => (
            <button class={`word ${asked === w.id ? "asked" : ""}`} key={w.id} aria-expanded={asked === w.id} onClick={() => ask(w.id)}>
              {w.tiles.map((t) => {
                const curse = marks.get(t.id);
                return (
                  <span class="bared" key={t.id}>
                    <TileFace tile={t} state={curse && "cursed"} title={curse && CURSES[curse].name} />
                    {curse && <CurseIcon curse={curse} />}
                  </span>
                );
              })}
            </button>
          ))}
        </div>
        {open && <HowToSteal word={open.tiles.map((t) => t.letter).join("")} steals={steals[open.id]} />}
      </div>
    );
  };

  const [winner] = winners;
  const title = !winners.length
    ? "Nobody called a word"
    : winners.length > 1
      ? "It's a tie"
      : winLine(winner.crew, you, cast);

  /** At the top, and again below the setup, which is long. */
  const again = host?.id === you
    ? <button class="button main" onClick={() => send({ t: "start" })}>Play again</button>
    : <p>{host?.name} can start another game.</p>;

  return (
    <main class={`results ${state.coach ? "" : "ready"}`}>
      <header>
        <div class="flags">{winners.flatMap((w) => membersOf(w.crew, cast)).map((p) => <PlayerFlag key={p.id} flag={p.flag} size={72} />)}</div>
        <h1>{title}</h1>
        <div class="actions">
          {state.coach ? (
            <>
              {state.coach.lesson === "basics" && <button class="button main" onClick={() => send({ t: "learn", name: "", lesson: "party" })}>{LESSONS.party.name}</button>}
              <button class={`button ${state.coach.lesson === "party" ? "main" : ""}`} onClick={() => send({ t: "start" })}>Take this lesson again</button>
            </>
          ) : again}
          {!state.coach && <a class="button" href="#next">Set up the next game</a>}
          <button class="button" onClick={leave}>{state.coach ? "Finish" : "Leave room"}</button>
        </div>
      </header>

      <section class="hands">
        {game.words.length > 0 && <p class="tip">{matchMedia("(pointer: coarse)").matches ? "Tap" : "Click"} a word to see how it could have been stolen.</p>}
        <ol class="standings">
          {standings.map((s) => (
            <li key={s.crew}>
              {standsOut(s.crew, cast) && (
                <div class={`row crewrow ${crewColor(s.crew, cast)}`}>
                  <span class="name">{crewName(s.crew, cast)}</span>
                  <span class="score">{s.score}</span>
                </div>
              )}
              {membersOf(s.crew, cast).map(hand)}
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

      {!state.coach && (
        <section class="next" id="next">
          <h2>Next game</h2>
          <Roster you={you} state={state} send={send} />
          <Settings config={state.config} editable={host?.id === you} change={(config) => send({ t: "config", config })} />
          <Invitation code={code} />
          {again}
        </section>
      )}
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
