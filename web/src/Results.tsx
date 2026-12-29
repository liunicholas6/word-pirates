import { useState } from "preact/hooks";
import { callCrew, crewColor, crewName, isIn, membersOf, standsOut, together, winLine } from "./crew";
import { PlayerFlag } from "./flags";
import { CurseIcon, ToolIcon } from "./icons";
import { LESSONS } from "./lesson";
import { Invitation, Roster, Settings } from "./Lobby";
import type { Table } from "./main";
import { CURSES, TOOLS } from "./party";
import type { Claim, Curse, Hint, Making, Sailor, Steal, Tool } from "./protocol";
import { Letters, TileFace } from "./tiles";

/** How the last game went, and what the next one will be like. */
export function Results({ you, code, state, steals, send, leave }: Table) {
  const game = state.game!;
  const [asked, setAsked] = useState<number | null>(null);
  const { cast, standings, claims, missed, hints } = game.aftermath!;
  const name = (id: number) => (id === you ? "You" : (cast.find((p) => p.id === id)?.name ?? "Someone"));
  const winners = standings.filter((s) => s.rank === 1 && s.score > 0);
  const host = state.players.find((p) => p.id === state.host);
  const marks = new Map(game.marks);

  const stolen = (c: Claim) => c.took.filter((t) => !together(cast, t.owner, c.player)).reduce((n, t) => n + t.word.length, 0);
  const heist = claims.reduce<Claim | null>((best, c) => (stolen(c) > (best ? stolen(best) : 0) ? c : best), null);
  const thefts = (id: number) => claims.filter((c) => c.player === id && stolen(c) > 0).length;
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
        {missed.length > 0 && (
          <div>
            <h2>Still on the table</h2>
            <p>Nobody spotted these at the end:</p>
            {missed.map((m) => <HowToMake key={m.word} {...m} />)}
          </div>
        )}
        {standings.map((s) => {
          const told = hints.filter((h) => h.crew === s.crew);
          return told.length > 0 && <MissedHints key={s.crew} hints={told} who={callCrew(s.crew, you, cast)} mine={isIn(you, s.crew, cast)} />;
        })}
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

const HowToMake = ({ word, took }: Making) => (
  <p class="missed">
    <Letters text={word} />
    <span>
      from{" "}
      {[
        ...took.map((w) => w.toUpperCase()),
        took.join("").length < word.length && "loose tiles",
      ].filter(Boolean).join(" + ")}
    </span>
  </p>
);

/** The words that a crew's tools pointed to and that they never made, tool by tool. There can be many, so only my crew's start out open. */
function MissedHints({ hints, who, mine }: { hints: Hint[]; who: string; mine: boolean }) {
  const tools = [...new Set(hints.map((h) => h.tool))];
  const from = (tool: Tool) => hints.filter((h) => h.tool === tool);
  return (
    <div class="hints">
      <h2>{who} had help, but missed</h2>
      {tools.map((tool) => (
        <details key={tool} open={mine}>
          <summary><ToolIcon tool={tool} /> {TOOLS[tool].name} ({from(tool).length})</summary>
          {from(tool).map((h) => <HowToMake key={h.word} {...h} />)}
        </details>
      ))}
    </div>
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
