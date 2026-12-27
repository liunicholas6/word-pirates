import type { ComponentChildren, RefObject } from "preact";
import { useEffect, useMemo, useRef, useState } from "preact/hooks";
import { ChoicePrompt, type Picking, usePicking } from "./choice";
import { HeistShow, useHeists } from "./claim";
import { type Clock, useSeconds } from "./clock";
import { byCrew, CrewTag, sideName, together } from "./crew";
import { PlayerFlag } from "./flags";
import { LogIcon, PartyIcon, ShuffleIcon, ToolIcon } from "./icons";
import { touch, useLayout, usePotSize, useSmallerIfFull } from "./layout";
import { CoachCard, CoachLine, LESSONS } from "./lesson";
import type { Refusal, Table } from "./main";
import { AwardScreen, CURSES, Holdings, idOf, TOOLS, toolIn, toWake, useFresh, useLearned } from "./party";
import type { Bounty, Curse, FormRule, LogEntry, Player, Queued, Sleep, Tile, Tool, TreasureMap, Word } from "./protocol";
import { local } from "./net";
import { isMuted, setMuted } from "./sound";
import { TileFace, trailAt, TrailMark } from "./tiles";
import { NextTile } from "./water";

export function Game({ you, code, state, deadline, received, refusal, send, leave }: Table) {
  const game = state.game!;
  const [draft, setDraft] = useState("");
  const last = useRef("");
  const { wide, small, keyboard } = useLayout();
  const [log, setLog] = useState(local.get<boolean>("log") ?? true);
  // On a phone the log covers the game, so it never opens by itself.
  const [reading, setReading] = useState(false);
  const [holdingsOpen, setHoldingsOpen] = useState(local.get<boolean>("holdings") ?? true);
  // Tiles are numbered in the order they come up.
  const sunk = game.phase === "fishing" && game.tiles_left > 0 ? state.config.tiles - game.tiles_left : null;
  const [slots, shuffle] = useSlots(game.pot, sunk);
  const myTurn = game.current === you;
  const marks = new Map(game.marks);
  const asleep = game.curses.find((c) => c.curse === "rum")?.asleep ?? null;
  const bounties = new Map(toolIn(game, "bounty_license")?.bounties.map((b) => [b.word, b]));
  const coach = state.coach;
  const step = coach?.step;
  /** Where the Treasure Map leads. */
  const mark = toolIn(game, "treasure_map")?.map;
  /** What my Spyglass shows. */
  const spied = toolIn(game, "spyglass")?.next ?? null;
  /** The tool through which I've called a word that can't be made yet. */
  const ahead = game.tools.find((t) => t.tool !== "treasure_map" && t.queued);
  const queued = ahead && "queued" in ahead ? ahead.queued : null;
  const fresh = useFresh(game, you);
  const memory = useLearned();
  const taps = useTaps();
  const holdings = [...game.curses, ...game.tools];
  const held = holdings.length;
  const side = wide && (log || held > 0);
  const name = (id: number) => (id === you ? "You" : (state.players.find((p) => p.id === id)?.name ?? "Someone"));

  const pause = game.pause;
  const pausedAt = useRef(0);
  useEffect(() => void (pausedAt.current = performance.now()), [!pause]);
  const clock: Clock = { ends: deadline, total: game.ms_total, stopped: step || pause ? game.ms_left : null };
  const done = () => send({ t: "ready" });
  const choice = pause?.kind === "choice" ? pause : null;
  const picking = usePicking(choice?.offer ?? null, (way) => send({ t: "choose", way }));
  const [waiting, shown] = useHeists(state);
  // They would cover the words to pick from, so they're shown after that.
  const heists = picking ? [] : waiting;
  /** Words that are still on their way to their owner's hand. */
  const landing = new Set(heists.map((h) => h.claim.word_id));
  useEffect(() => {
    // Called a moment after the game stopped. Keep it for when play goes on.
    if (refusal?.reason.why === "paused") setDraft((d) => d || refusal.word);
  }, [refusal]);

  const add = (letters: string) => setDraft((d) => (d + letters).slice(0, 15));
  const call = () => {
    if (!draft || pause || step?.kind === "card") return;
    send({ t: "claim", word: draft });
    last.current = draft;
    setDraft("");
  };
  const unqueue = () => send({ t: "unqueue" });
  const mayFish = !pause && (!step || step.kind === "fish");
  const fish = () => myTurn && mayFish && send({ t: "fish" });
  const next = () => send({ t: "next" });
  // What there is to read is often about the word that was just taken, so it waits until that has been shown.
  const card = step?.kind === "card" && !heists.length;
  const cardAt = useRef(0);
  useEffect(() => void (cardAt.current = performance.now()), [card, step?.id, step?.curse, step?.tool]);

  const keys = useRef<(e: KeyboardEvent) => void>(() => {});
  keys.current = (e) => {
    if (e.ctrlKey || e.metaKey || e.altKey || document.querySelector("dialog[open]")) return;
    // Holding a key down shouldn't fish tile after tile.
    if (e.repeat && e.key !== "Backspace") return e.preventDefault();
    // The on-screen keyboard types into a real text box, which looks after its own letters.
    const inBox = e.target instanceof HTMLInputElement;
    if (inBox && (/^[a-z]$/i.test(e.key) || e.key === "Backspace")) return;
    const onButton = e.target instanceof HTMLButtonElement;
    // Typing does nothing, but the words and the button can be reached with Tab.
    if (choice) return onButton ? undefined : e.preventDefault();
    if (pause?.kind === "award" && (e.key === "Enter" || e.key === " ")) {
      // Not at once: whoever was busy typing would miss it.
      if (performance.now() - pausedAt.current > 2500) done();
      return e.preventDefault();
    }
    if (card) {
      if (e.key !== "Enter" && e.key !== " ") return;
      // The Enter that called a word shouldn't also close what comes up because of it.
      if (performance.now() - cardAt.current > 700) next();
      return e.preventDefault();
    }
    if (/^[a-z]$/i.test(e.key)) add(e.key.toLowerCase());
    else if (e.key === "Backspace") setDraft((d) => d.slice(0, -1));
    else if (e.key === "Escape") {
      if (!draft && !reading && queued) unqueue();
      setDraft("");
      setReading(false);
    }
    else if (e.key === "ArrowUp") setDraft(last.current);
    else if (e.key === "Enter" && !(onButton && !draft)) call();
    else if (e.key === " " && !onButton) fish();
    else return;
    e.preventDefault();
  };
  useEffect(() => {
    const f = (e: KeyboardEvent) => keys.current(e);
    window.addEventListener("keydown", f);
    return () => window.removeEventListener("keydown", f);
  }, []);

  /** Loose tiles that the letters typed so far would use. */
  const used = useMemo(() => {
    const need = [...draft];
    const ids = new Set<number>();
    for (const t of game.pot) {
      const i = need.indexOf(t.letter);
      if (i >= 0) {
        need.splice(i, 1);
        ids.add(t.id);
      }
    }
    return ids;
  }, [draft, game.pot]);

  // Everyone else, in the order they'll play after me, except that crews stay together. Mine comes first.
  const at = state.players.findIndex((p) => p.id === you);
  const [me, ...others] = byCrew([...state.players.slice(at), ...state.players.slice(0, at)]);
  const deck = (p: Player) => ({
    player: p,
    players: state.players,
    words: game.words.filter((w) => w.owner === p.id),
    turn: game.current === p.id,
    tools: game.holders.filter((h) => h.player === p.id).map((h) => h.tool),
    map: mark,
    bounties,
    picking,
    landing,
    marks: together(state.players, p.id, you) ? marks : undefined,
  });
  const newest = game.pot.reduce((n, t) => Math.max(n, t.id), -1);
  const decks = useRef<HTMLDivElement>(null);
  const mine = useRef<HTMLElement>(null);
  const pot = useRef<HTMLDivElement>(null);
  useSmallerIfFull(decks, small, [state, wide, small, keyboard, log]);
  useSmallerIfFull(mine, small, [state, wide, small, keyboard, log]);
  usePotSize(pot, slots.length, wide, keyboard);

  const toggleHoldings = () => (setHoldingsOpen(!holdingsOpen), local.set("holdings", !holdingsOpen));
  const unread = holdings.some((h) => !memory.learned.includes(idOf(h)));
  const panel = held > 0 && holdingsOpen && <Holdings curses={game.curses} tools={game.tools} crewed={!!me.crew} fresh={fresh} {...memory} />;
  const turn = <Turn myTurn={myTurn} game={game} clock={clock} name={name} fish={fish} full={wide} mayFish={mayFish} />;

  return (
    <main
      class={`game ${choice ? "deciding" : ""} ${wide ? "wide" : "narrow"} ${small ? "small" : ""} ${keyboard ? "keyboard" : ""} ${side ? "sided" : ""} ${coach ? "learning" : ""}`}
      style={{ "--others": Math.min(others.length ** 0.7, 2.5) }}
      onMouseDown={keepKeyboard}
      {...taps}
    >
      <TopBar title={coach ? LESSONS[coach.lesson].name : `Room ${code}`} left={game.tiles_left} total={state.config.tiles} host={state.host === you} send={send} leave={leave}>
        {!wide && game.phase === "last_call" && "The bag is empty. Every new word restarts the clock."}
      </TopBar>

      <div class="far">
        {!wide && panel}
        <div class="decks" ref={decks}>
          {others.map((p) => (
            <Deck key={p.id} {...deck(p)} />
          ))}
        </div>
      </div>

      <section class="table">
        <Fuse clock={clock} urgent={myTurn || game.phase === "last_call"} />
        {coach && step?.kind !== "card" && <CoachLine coach={coach} you={you} players={state.players} game={game} />}
        <div class="pot" ref={pot}>
          <div aria-label="Loose tiles">
          {slots.map((t, i) =>
            t && t.id === sunk ? (
              <NextTile key={`sunk${t.id}`} id={t.id} letter={spied} clock={clock} />
            ) : t?.letter === "?" ? (
              <span key={t.id} class="tile down" data-tile={t.id} role="img" aria-label="Face down until you wake up" />
            ) : t ? (
              <button
                key={t.id}
                tabIndex={-1}
                class={`tile ${used.has(t.id) ? "used" : ""} ${t.id === newest ? "newest" : ""} ${mark?.tiles.includes(t.id) ? "treasure" : ""}`}
                data-tile={t.id}
                onClick={(e) => (e.currentTarget.blur(), add(t.letter))}
              >
                {t.letter}
                {mark?.tiles.includes(t.id) && <TrailMark at={trailAt(mark, t.id)} />}
              </button>
            ) : (
              <i key={`gap${i}`} />
            ),
          )}
          </div>
          {!slots.length && <p>No loose tiles</p>}
        </div>
        {choice && <ChoicePrompt by={name(choice.player)} picking={picking} words={game.words} ends={received + choice.ms_left} />}
        {wide ? (
          <div class="turnline">
            {turn}
            <button class="button small" onClick={(e) => (e.currentTarget.blur(), shuffle())} disabled={game.pot.length < 2}>Shuffle</button>
            <button class="button small" onClick={(e) => (e.currentTarget.blur(), setLog(!log), local.set("log", !log))}>{log ? "Hide log" : "Show log"}</button>
          </div>
        ) : (
          <div class="buttons">
            {state.config.party && (
              <button
                class={`button ${fresh.length ? "fresh" : ""}`}
                aria-label={`Curses and pirate tools: ${held}`}
                aria-expanded={!!panel}
                disabled={!held}
                onClick={(e) => (e.currentTarget.blur(), toggleHoldings())}
              >
                <PartyIcon /><b>{held}</b>
                {unread && !panel && <i class="new" />}
              </button>
            )}
            {!(coach && state.config.party) && <button class="button" aria-label="Log" aria-expanded={reading} onClick={(e) => (e.currentTarget.blur(), setReading(!reading))}><LogIcon /></button>}
            <button class="button" aria-label="Shuffle" onClick={(e) => (e.currentTarget.blur(), shuffle())} disabled={game.pot.length < 2}><ShuffleIcon /></button>
            <p class="left"><b>{game.tiles_left}</b> left</p>
          </div>
        )}
      </section>

      <Deck el={mine} {...deck(me)} mine />
      {coach && card && <CoachCard coach={coach} you={you} rival={others[0]?.name ?? "The bot"} game={game} left={game.tiles_left} next={next} />}
      {pause?.kind === "award" && !heists.length && <AwardScreen award={pause} you={you} players={state.players} ends={received + pause.ms_left} done={done} />}

      {heists[0] && <HeistShow key={heists[0].claim.word_id} heist={heists[0]} you={you} players={state.players} hurry={heists.length > 1} done={shown} />}

      <section class="call">
        {!wide && turn}
        <div class="draft" style={{ "--letters": draft.length }} onClick={() => !touch && setDraft("")}>
          {draft ? [...draft].map((c, i) => <span class="tile" key={i} aria-hidden="true">{c}</span>) : (
            !queued && <Prompt asleep={asleep} />
          )}
          {queued && <Waiting {...queued} tool={ahead!.tool} cancel={unqueue} />}
          {touch && <TypingBox draft={draft} setDraft={setDraft} fish={fish} />}
        </div>
        <button class="button main" disabled={!draft} onClick={(e) => (e.currentTarget.blur(), call())}>Call it</button>
        <Notice refusal={refusal} rule={state.config.form_rule} name={name} typing={!!draft} lesson={!!coach} />
      </section>

      {side && (
        <aside class="side">
          {held > 0 && (
            <section>
              <button class={`fold ${fresh.length ? "fresh" : ""}`} aria-expanded={!!panel} onClick={(e) => (e.detail && e.currentTarget.blur(), toggleHoldings())}>
                Curses and pirate tools <b>{held}</b>
                {unread && !panel && <i class="new" />}
              </button>
              {panel}
            </section>
          )}
          {log && <Feed log={game.log} you={you} players={state.players} name={name} />}
        </aside>
      )}

      {!wide && reading && (
        <div class="logveil" onClick={(e) => e.target === e.currentTarget && setReading(false)}>
          <section aria-label="Log">
            <header>
              <h2>Log</h2>
              <button class="button small" onClick={(e) => (e.currentTarget.blur(), setReading(false))}>Close</button>
            </header>
            <Feed log={game.log} you={you} players={state.players} name={name} />
          </section>
        </div>
      )}
    </main>
  );
}

/** An invisible text box over the word, so phones bring up the keyboard their owner is used to. */
function TypingBox({ draft, setDraft, fish }: { draft: string; setDraft(d: string): void; fish(): void }) {
  const toEnd = (e: { currentTarget: HTMLInputElement }) => {
    const box = e.currentTarget;
    box.setSelectionRange(box.value.length, box.value.length);
  };
  return (
    <input
      aria-label="Your word"
      value={draft}
      type="text"
      autocomplete="off"
      autocapitalize="none"
      spellcheck={false}
      enterkeyhint="go"
      {...{ autocorrect: "off" }}
      onFocus={toEnd}
      onClick={toEnd}
      onInput={(e) => {
        const typed = e.currentTarget.value;
        // Space fishes a tile, as it does on a real keyboard.
        if (/\s/.test(typed)) fish();
        const clean = typed.toLowerCase().replace(/[^a-z]/g, "").slice(0, 15);
        if (clean !== typed) e.currentTarget.value = clean;
        setDraft(clean);
      }}
    />
  );
}

/** The on-screen keyboard is up, and `el` isn't something that should close it. */
const typingBeside = (el: Element) =>
  document.activeElement instanceof HTMLInputElement && !(el instanceof HTMLInputElement) && !el.closest("dialog");

/** Pressing a tile or button would take the focus from the word box, and close the on-screen keyboard. */
function keepKeyboard(e: MouseEvent) {
  if (typingBeside(e.target as Element)) e.preventDefault();
}

/**
 * Phones don't agree on what a tap does to the focus, least of all on buttons that are disabled, or
 * that change or go away. So while the keyboard is up, end the tap here and press the button ourselves.
 */
function useTaps() {
  const from = useRef<[number, number] | null>(null);
  return {
    onTouchStart: (e: TouchEvent) => {
      const { clientX, clientY } = e.touches[0];
      from.current = e.touches.length === 1 ? [clientX, clientY] : null;
    },
    onTouchEnd: (e: TouchEvent) => {
      const el = e.target as Element;
      const [start, end] = [from.current, e.changedTouches[0]];
      from.current = null;
      if (!start || !typingBeside(el)) return;
      // That was a scroll.
      if (Math.hypot(end.clientX - start[0], end.clientY - start[1]) > 12) return;
      e.preventDefault();
      el.closest("button")?.click();
    },
  };
}

/**
 * Keep each loose tile in one spot. New tiles fill the gaps, so the table doesn't reshuffle as you read it.
 * The next tile has a spot too, and stays there when it comes up.
 */
function useSlots(loose: Tile[], sunk: number | null): [(Tile | null)[], () => void] {
  const kept = useRef<(Tile | null)[]>([]);
  const [, redraw] = useState(0);
  const pot = sunk === null ? loose : [...loose, { id: sunk, letter: "" }];
  const here = new Map(pot.map((t) => [t.id, t]));
  const next = kept.current.map((t) => (t && here.get(t.id)) || null);
  const placed = new Set(next.map((t) => t?.id));
  for (const t of pot) {
    if (placed.has(t.id)) continue;
    const gap = next.indexOf(null);
    if (gap >= 0) next[gap] = t;
    else next.push(t);
  }
  while (next.length && !next[next.length - 1]) next.pop();
  kept.current = next;
  const shuffle = () => {
    const tiles = kept.current.filter(Boolean);
    for (let i = tiles.length - 1; i > 0; i--) {
      const j = Math.floor(Math.random() * (i + 1));
      [tiles[i], tiles[j]] = [tiles[j], tiles[i]];
    }
    kept.current = tiles;
    redraw((n) => n + 1);
  };
  return [next, shuffle];
}

/** The word that will be taken once its letters are there. Makes way for a word being typed where there's no room for both. */
function Waiting({ word, letters, tool, cancel }: Queued & { tool: Tool; cancel(): void }) {
  // Where the letters it's waiting for go. If the word has more of those, any will do.
  const awaited = new Set<number>();
  for (const c of letters) {
    let at = word.lastIndexOf(c);
    while (awaited.has(at)) at = word.lastIndexOf(c, at - 1);
    awaited.add(at);
  }
  const waitsFor = tool === "spyglass" ? "the next tile" : letters.join(" and ").toUpperCase();
  return (
    <div class="queued" style={{ "--letters": word.length }}>
      <ToolIcon tool={tool} />
      <span class="letters" role="status" aria-label={`${word.toUpperCase()} is waiting for ${waitsFor}`}>
        {[...word].map((c, i) => <span class={`tile ${awaited.has(i) ? "awaited" : ""}`} key={i} aria-hidden="true">{c}</span>)}
      </span>
      <button aria-label={`Don't take ${word.toUpperCase()}`} title="Don't take it" onClick={(e) => (e.stopPropagation(), e.currentTarget.blur(), cancel())}>×</button>
    </div>
  );
}

/** What the word box says while it's empty. */
function Prompt({ asleep }: { asleep: Sleep | null }) {
  return <span class="prompt">{asleep ? `Asleep until others ${toWake(asleep)}` : touch ? "Tap here to type" : "Type a word"}</span>;
}

function Deck({ player, players, words, turn, tools, map, bounties, picking, landing, marks, mine, el }: {
  player: Player;
  players: Player[];
  words: Word[];
  turn: boolean;
  tools: Tool[];
  map?: TreasureMap | null;
  /** What the Bounty License says about these words. */
  bounties?: Map<number, Bounty>;
  /** The steal I'm putting together. */
  picking: Picking | null;
  /** Words that are still being shown on their way here. They keep their place. */
  landing: Set<number>;
  /** Cursed tiles, if I may know about them. */
  marks?: Map<number, Curse>;
  mine?: boolean;
  el?: RefObject<HTMLElement | null>;
}) {
  return (
    <section ref={el} class={`deck ${words.length ? "" : "bare"} ${mine ? "mine" : ""} ${turn ? "turn" : ""} ${player.online ? "" : "away"}`}>
      <header>
        <PlayerFlag flag={player.flag} size={26} />
        <h2>{player.name}</h2>
        {tools.map((t) => <span key={t} class="carried" role="img" aria-label={`Has a ${TOOLS[t].name}`} title={`${TOOLS[t].name}: ${TOOLS[t].about}`}><ToolIcon tool={t} /></span>)}
        {(player.left || !player.online) && <span class="note">{player.left ? "left" : "reconnecting"}</span>}
        {player.crew && <CrewTag crew={player.crew} players={players} />}
        <span class="score" aria-label={`${player.score} letters`}>{player.score}</span>
      </header>
      <div class="words">
        {words.map((w) => {
          const bounty = bounties?.get(w.id);
          const treasure = map?.words.includes(w.id);
          // Words I could steal right now can be clicked.
          const offered = picking?.offered.has(w.id);
          const picked = picking?.picked.has(w.id);
          const Word = offered ? "button" : "span";
          return (
            <Word
              key={w.id}
              aria-pressed={offered ? picked : undefined}
              onClick={offered ? (e) => (e.detail && e.currentTarget.blur(), picking?.toggle(w.id)) : undefined}
              onPointerEnter={offered ? (e) => e.pointerType === "mouse" && picking?.point(w.id) : undefined}
              onPointerLeave={offered ? () => picking?.point(null) : undefined}
              class={`word ${landing.has(w.id) ? "landing" : ""} ${w.hidden ? "fogged" : ""} ${treasure ? "treasure" : ""} ${bounty ? "bounty" : ""} ${bounty?.ready ? "ready" : ""} ${offered ? "offered" : ""} ${picked ? "picked" : ""}`}
            >
              {w.tiles.map((t) => {
                const curse = marks?.get(t.id);
                return <TileFace key={t.id} tile={t} state={curse && "cursed"} title={curse && CURSES[curse].name} trail={treasure ? trailAt(map!, t.id) : undefined} />;
              })}
              {bounty && <span class="need" aria-label={`, bounty: ${bounty.letters.join(" and ")}${bounty.opening && `, for a word that starts with ${bounty.opening.toUpperCase()}`}${bounty.ready ? ", ready" : ""}`}>+{bounty.letters.map((c, i) => <b key={i} aria-hidden="true">{c}</b>)}{bounty.opening && <i aria-hidden="true">{bounty.opening}…</i>}</span>}
            </Word>
          );
        })}
      </div>
    </section>
  );
}

/** The time left, as a fuse burning down. */
function Fuse({ clock, urgent }: { clock: Clock; urgent: boolean }) {
  const { ends, total, stopped } = clock;
  // Restarted by its key each time the deadline moves.
  return (
    <div class={`fuse ${urgent ? "urgent" : ""}`} aria-hidden="true">
      {stopped === null
        ? <div key={ends} style={{ animationDuration: `${total}ms`, animationDelay: `${Math.max(0, ends - performance.now()) - total}ms` }} />
        : <div key="stopped" style={{ animation: "none", width: `${(100 * stopped) / total}%` }} />}
    </div>
  );
}

/** Whose turn it is and how long they have. In full on a wide screen, two short lines on a phone. */
function Turn({ myTurn, game, clock, name, fish, full, mayFish }: {
  myTurn: boolean;
  game: NonNullable<Table["state"]["game"]>;
  clock: Clock;
  name(id: number): string;
  fish(): void;
  full: boolean;
  mayFish: boolean;
}) {
  const lastCall = game.phase === "last_call";
  const held = clock.stopped !== null;
  const secs = useSeconds(clock.ends, (myTurn || lastCall) && !held);
  if (lastCall) {
    return full
      ? <p class="lastcall"><b>Last call.</b> The bag is empty. {secs}s left, and every new word restarts the clock.</p>
      : <p class="whose lastcall"><b>Last call</b><span>{secs}s left</span></p>;
  }
  if (myTurn) {
    return (
      <button class="button main fish" disabled={!mayFish} onClick={(e) => (e.currentTarget.blur(), fish())}>
        {full ? "Fish a tile" : "Fish"} {full && !touch && <kbd>Space</kbd>} {!held && <span class="secs">{secs}</span>}
      </button>
    );
  }
  return full
    ? <p>{name(game.current!)} fishes next {!held && <span class="secs">{secs}</span>}</p>
    : <p class="whose"><b>{name(game.current!)}</b><span>{held ? "fishes next" : `fishes in ${secs}`}</span></p>;
}

function Feed({ log, you, players, name }: { log: LogEntry[]; you: number; players: Player[]; name(id: number): string }) {
  const of = (id: number, by: number) => (id === by ? (id === you ? "your own" : "their own") : id === you ? "your" : `${name(id)}'s`);
  const line = (e: LogEntry) => {
    switch (e.kind) {
      case "claim":
        if (!e.took.length) return <>{name(e.player)} called <b>{e.word}</b></>;
        return <>{name(e.player)} turned {e.took.map((t, i) => <>{i > 0 && " and "}{of(t.owner, e.player)} <b>{t.word}</b></>)} into <b>{e.word}</b></>;
      case "equipped":
        return <>{sideName(e.side, you, players)} got a <em>{TOOLS[e.tool].name}</em></>;
    }
  };
  const hurt = (e: LogEntry) => e.kind === "claim" && !together(players, e.player, you) && e.took.some((t) => t.owner === you);
  const lines = [...log].reverse();
  return (
    <ol class="feed" aria-live="polite">
      {lines.map((e, i) => <li key={`${log.length}${i}`} class={hurt(e) ? "ouch" : ""}>{line(e)}</li>)}
    </ol>
  );
}

function Notice({ refusal, rule, name, typing, lesson }: { refusal: Refusal | null; rule: FormRule; name(id: number): string; typing: boolean; lesson: boolean }) {
  const [shown, setShown] = useState<Refusal | null>(null);
  useEffect(() => {
    if (!refusal || performance.now() - refusal.at > 500) return;
    setShown(refusal);
    const t = setTimeout(() => setShown(null), 4000);
    return () => clearTimeout(t);
  }, [refusal]);
  if (!shown) return <p class="notice" role="status" />;
  const w = shown.word.toUpperCase();
  const r = shown.reason;
  const text = {
    not_playing: () => "The game is over.",
    too_short: () => `Words need at least ${(r as { min: number }).min} letters.`,
    not_a_word: () => `${w} isn't in the dictionary.`,
    missing_letters: () => `The letters for ${w} aren't all in play.`,
    too_late: () => `${name((r as { by: number }).by)} got there first.`,
    only_rearranged: () => `${w} only rearranges ${(r as { word: string }).word.toUpperCase()}. Add a tile or another word.`,
    asleep: () => `You're asleep until the others ${toWake(r as Sleep)}.`,
    license_expired: () => "Your Bounty License has run out.",
    ballast: () => `Ballast: you need at least ${(r as { min: number }).min} letters.`,
    paused: () => (lesson ? "Not yet. First do what it says up there." : "Hold on, the game is paused."),
    blocked_form: () => {
      const old = (r as { word: string }).word.toUpperCase();
      return `${w} is ${rule === "s_hook" ? `just ${old} with an S` : `a form of ${old}`}, so it can't steal it.`;
    },
  }[r.why]();
  return <p key={shown.at} class={`notice shown ${typing ? "typing" : "shake"}`} role="status">{shown.queued && `${w} is off. `}{text}</p>;
}

function TopBar({ title, left, total, host, send, leave, children }: Pick<Table, "send" | "leave"> & {
  title: string;
  left: number;
  total: number;
  host: boolean;
  children?: ComponentChildren;
}) {
  const menu = useRef<HTMLDialogElement>(null);
  const [quiet, setQuiet] = useState(isMuted());
  return (
    <header class="topbar">
      <span class="room">{title}</span>
      {children ? <p class="lastnote">{children}</p> : (
        <span class="bag">
          <progress value={left} max={total} aria-hidden="true" />
          <span>{left} {left === 1 ? "tile" : "tiles"} left</span>
        </span>
      )}
      <button class="button small" onClick={(e) => (e.currentTarget.blur(), menu.current?.showModal())}>Menu</button>
      <dialog ref={menu} onClick={(e) => e.target === menu.current && menu.current?.close()}>
        <div>
          <button class="button" onClick={() => (setMuted(!quiet), setQuiet(!quiet))}>{quiet ? "Turn sound on" : "Turn sound off"}</button>
          {host && <button class="button" onClick={() => (menu.current?.close(), send({ t: "end_game" }))}>End the game now</button>}
          <button class="button" onClick={leave}>Leave the game</button>
          <button class="button main" onClick={() => menu.current?.close()}>Keep playing</button>
        </div>
      </dialog>
    </header>
  );
}
