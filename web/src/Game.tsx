import type { ComponentChildren, RefObject } from "preact";
import { useEffect, useMemo, useRef, useState } from "preact/hooks";
import { PlayerFlag } from "./flags";
import { HexesIcon, HexIcon, HintIcon, LogIcon, ShuffleIcon } from "./icons";
import { touch, useLayout, usePotSize, useSmallerIfFull } from "./layout";
import { CoachCard, CoachLine, LESSONS } from "./lesson";
import type { Refusal, Table } from "./main";
import { Award, Hexes, HEXES, markClass, useFreshHexes, useLearned } from "./party";
import type { Blessing, Curse, LogEntry, Player, Poster, Tile, Word } from "./protocol";
import { local } from "./net";
import { isMuted, play, setMuted } from "./sound";
import { TileFace } from "./tiles";

export function Game({ you, code, state, deadline, received, refusal, send, leave }: Table) {
  const game = state.game!;
  const [draft, setDraft] = useState("");
  const last = useRef("");
  const { wide, small, keyboard } = useLayout();
  const [log, setLog] = useState(local.get<boolean>("log") ?? true);
  // On a phone the log covers the game, so it never opens by itself.
  const [reading, setReading] = useState(false);
  const [hexesOpen, setHexesOpen] = useState(local.get<boolean>("hexes") ?? true);
  const [slots, shuffle] = useSlots(game.pot);
  const myTurn = game.current === you;
  const marks = new Map(game.marks.map(([id, hex, active]) => [id, { hex, active }]));
  const asleep = game.effects.find((e) => e.hex === "rum")?.tiles ?? 0;
  const posters = new Map(game.effects.flatMap((e) => e.posters).map((p) => [p.word, p]));
  const coach = state.coach;
  const step = coach?.step;
  /** What to point at: a hint they asked for, or where the Treasure Map leads. */
  const mark = coach?.hint ?? game.effects.find((e) => e.map)?.map;
  const fresh = useFreshHexes(game);
  const memory = useLearned();
  const taps = useTaps();
  const side = wide && (log || game.effects.length > 0);
  const name = (id: number) => (id === you ? "You" : (state.players.find((p) => p.id === id)?.name ?? "Someone"));

  const [award, since] = useAward(game.award, received);
  const done = () => send({ t: "ready" });
  useEffect(() => {
    // Whatever it shows is next to its icon.
    if (game.award?.player === you) setHexesOpen(true);
    if (step?.id === "blessed") setHexesOpen(true);
  }, [!game.award, step?.id]);
  useEffect(() => {
    // Called a moment after the game stopped. Keep it for when play goes on.
    if (refusal?.reason.why === "paused") setDraft((d) => d || refusal.word);
  }, [refusal]);

  const add = (letters: string) => setDraft((d) => (d + letters).slice(0, 15));
  const call = () => {
    if (!draft || award || card) return;
    send({ t: "claim", word: draft });
    last.current = draft;
    setDraft("");
  };
  const mayFlip = !award && (!step || step.kind === "flip");
  const flip = () => myTurn && mayFlip && send({ t: "flip" });
  const hint = () => send({ t: "hint" });
  const next = () => send({ t: "next" });
  const card = step?.kind === "card";
  const cardAt = useRef(0);
  useEffect(() => void (cardAt.current = performance.now()), [card, step?.id, step?.hex]);

  const keys = useRef<(e: KeyboardEvent) => void>(() => {});
  keys.current = (e) => {
    if (e.ctrlKey || e.metaKey || e.altKey || document.querySelector("dialog[open]")) return;
    // Holding a key down shouldn't flip tile after tile.
    if (e.repeat && e.key !== "Backspace") return e.preventDefault();
    // The on-screen keyboard types into a real text box, which looks after its own letters.
    const inBox = e.target instanceof HTMLInputElement;
    if (inBox && (/^[a-z]$/i.test(e.key) || e.key === "Backspace")) return;
    const onButton = e.target instanceof HTMLButtonElement;
    if (award && (e.key === "Enter" || e.key === " ")) {
      // Not at once: whoever was busy typing would miss it.
      if (performance.now() - since > 2500) done();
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
    else if (e.key === "Escape") (setDraft(""), setReading(false));
    else if (e.key === "ArrowUp") setDraft(last.current);
    else if (e.key === "Enter" && !(onButton && !draft)) call();
    else if (e.key === " " && !onButton) flip();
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

  // Everyone else, in the order they'll play after me.
  const at = state.players.findIndex((p) => p.id === you);
  const others = [...state.players.slice(at + 1), ...state.players.slice(0, at)];
  const me = state.players[at];
  const deck = (p: Player) => ({
    player: p,
    words: game.words.filter((w) => w.owner === p.id),
    turn: game.current === p.id,
    blessings: game.blessings.filter((b) => b.player === p.id).map((b) => b.hex),
    treasure: mark?.words,
  });
  const newest = game.pot.reduce((n, t) => Math.max(n, t.id), -1);
  const decks = useRef<HTMLDivElement>(null);
  const mine = useRef<HTMLElement>(null);
  const pot = useRef<HTMLDivElement>(null);
  useSmallerIfFull(decks, small, [state, wide, small, keyboard, log]);
  useSmallerIfFull(mine, small, [state, wide, small, keyboard, log]);
  usePotSize(pot, slots.length, wide, keyboard);

  const toggleHexes = () => (setHexesOpen(!hexesOpen), local.set("hexes", !hexesOpen));
  const held = game.effects.length;
  const unread = game.effects.some((e) => !memory.learned.includes(e.hex));
  const hexes = held > 0 && hexesOpen && <Hexes effects={game.effects} fresh={fresh} {...memory} />;
  const turn = <Turn myTurn={myTurn} game={game} deadline={deadline} name={name} flip={flip} full={wide} held={!!step} mayFlip={mayFlip} />;

  return (
    <main
      class={`game ${wide ? "wide" : "narrow"} ${small ? "small" : ""} ${keyboard ? "keyboard" : ""} ${side ? "sided" : ""} ${coach ? "learning" : ""}`}
      style={{ "--others": Math.min(others.length ** 0.7, 2.5) }}
      onMouseDown={keepKeyboard}
      {...taps}
    >
      <TopBar title={coach ? LESSONS[coach.lesson].name : `Room ${code}`} left={game.tiles_left} total={state.config.tiles} host={state.host === you} send={send} leave={leave}>
        {!wide && game.phase === "last_call" && "The bag is empty. Every new word restarts the clock."}
      </TopBar>

      <div class="far">
        {!wide && hexes}
        <div class="decks" ref={decks}>
          {others.map((p) => (
            <Deck key={p.id} {...deck(p)} posters={posters} />
          ))}
        </div>
      </div>

      <section class="table">
        <Fuse deadline={deadline} total={game.ms_total} urgent={myTurn || game.phase === "last_call"} held={!!step} />
        {coach && !card && <CoachLine coach={coach} you={you} players={state.players} game={game} />}
        <div class="pot" ref={pot}>
          <div aria-label="Loose tiles">
          {slots.map((t, i) =>
            t?.letter === "?" ? (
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
              </button>
            ) : (
              <i key={`gap${i}`} />
            ),
          )}
          </div>
          {!game.pot.length && <p>No loose tiles</p>}
        </div>
        {wide ? (
          <div class="turnline">
            {turn}
            {coach && <button class={`button small ${coach.nudge ? "nudge" : ""}`} disabled={asleep > 0} onClick={(e) => (e.currentTarget.blur(), hint())}>{coach.hint ? "Tell me more" : "Hint"}</button>}
            <button class="button small" onClick={(e) => (e.currentTarget.blur(), shuffle())} disabled={game.pot.length < 2}>Shuffle</button>
            <button class="button small" onClick={(e) => (e.currentTarget.blur(), setLog(!log), local.set("log", !log))}>{log ? "Hide log" : "Show log"}</button>
          </div>
        ) : (
          <div class="tools">
            {state.config.party && (
              <button
                class={`button ${fresh.length ? "fresh" : ""}`}
                aria-label={`Curses and blessings: ${held}`}
                aria-expanded={!!hexes}
                disabled={!held}
                onClick={(e) => (e.currentTarget.blur(), toggleHexes())}
              >
                <HexesIcon /><b>{held}</b>
                {unread && !hexes && <i class="new" />}
              </button>
            )}
            {coach && <button class={`button ${coach.nudge ? "nudge" : ""}`} aria-label="Hint" disabled={asleep > 0} onClick={(e) => (e.currentTarget.blur(), hint())}><HintIcon /></button>}
            {!(coach && state.config.party) && <button class="button" aria-label="Log" aria-expanded={reading} onClick={(e) => (e.currentTarget.blur(), setReading(!reading))}><LogIcon /></button>}
            <button class="button" aria-label="Shuffle" onClick={(e) => (e.currentTarget.blur(), shuffle())} disabled={game.pot.length < 2}><ShuffleIcon /></button>
            <p class="left"><b>{game.tiles_left}</b> left</p>
          </div>
        )}
      </section>

      <Deck el={mine} {...deck(me)} marks={marks} mine />
      {coach && card && <CoachCard coach={coach} you={you} rival={others[0]?.name ?? "The bot"} game={game} left={game.tiles_left} next={next} />}
      {award && <Award award={award} you={you} players={state.players} left={award.ms_left} done={done} />}

      <section class="call">
        {!wide && turn}
        <div class="draft" style={{ "--letters": draft.length }} onClick={() => !touch && setDraft("")}>
          {draft ? [...draft].map((c, i) => <span class="tile" key={i} aria-hidden="true">{c}</span>) : (
            <Prompt asleep={asleep} />
          )}
          {touch && <TypingBox draft={draft} setDraft={setDraft} flip={flip} />}
        </div>
        <button class="button main" disabled={!draft} onClick={(e) => (e.currentTarget.blur(), call())}>Call it</button>
        <Notice refusal={refusal} name={name} typing={!!draft} lesson={!!coach} />
      </section>

      {side && (
        <aside class="side">
          {held > 0 && (
            <section>
              <button class={`fold ${fresh.length ? "fresh" : ""}`} aria-expanded={!!hexes} onClick={(e) => (e.detail && e.currentTarget.blur(), toggleHexes())}>
                Curses and blessings <b>{held}</b>
                {unread && !hexes && <i class="new" />}
              </button>
              {hexes}
            </section>
          )}
          {log && <Feed log={game.log} you={you} name={name} />}
        </aside>
      )}

      {!wide && reading && (
        <div class="logveil" onClick={(e) => e.target === e.currentTarget && setReading(false)}>
          <section aria-label="Log">
            <header>
              <h2>Log</h2>
              <button class="button small" onClick={(e) => (e.currentTarget.blur(), setReading(false))}>Close</button>
            </header>
            <Feed log={game.log} you={you} name={name} />
          </section>
        </div>
      )}
    </main>
  );
}

/** An invisible text box over the word, so phones bring up the keyboard their owner is used to. */
function TypingBox({ draft, setDraft, flip }: { draft: string; setDraft(d: string): void; flip(): void }) {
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
        // Space flips a tile, as it does on a real keyboard.
        if (/\s/.test(typed)) flip();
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

/** Keep each loose tile in one spot. New tiles fill the gaps, so the table doesn't reshuffle as you read it. */
function useSlots(pot: Tile[]): [(Tile | null)[], () => void] {
  const kept = useRef<(Tile | null)[]>([]);
  const [, redraw] = useState(0);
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

/** What the word box says while it's empty. */
function Prompt({ asleep }: { asleep: number }) {
  return <span class="prompt">{asleep ? `Asleep for ${asleep} more ${asleep === 1 ? "tile" : "tiles"}` : touch ? "Tap here to type" : "Type a word"}</span>;
}

function Deck({ player, words, turn, blessings, treasure, posters, marks, mine, el }: {
  player: Player;
  words: Word[];
  turn: boolean;
  blessings: Blessing[];
  /** Words that the Treasure Map says to take. */
  treasure?: number[];
  posters?: Map<number, Poster>;
  marks?: Map<number, { hex: Curse; active: boolean }>;
  mine?: boolean;
  el?: RefObject<HTMLElement | null>;
}) {
  return (
    <section ref={el} class={`deck ${words.length ? "" : "bare"} ${mine ? "mine" : ""} ${turn ? "turn" : ""} ${player.online ? "" : "away"}`}>
      <header>
        <PlayerFlag flag={player.flag} size={26} />
        <h2>{player.name}</h2>
        {blessings.map((h) => <span key={h} class="boon" role="img" aria-label={`Blessed: ${HEXES[h].name}`} title={`${HEXES[h].name}: ${HEXES[h].about}`}><HexIcon hex={h} blessing /></span>)}
        {(player.left || !player.online) && <span class="note">{player.left ? "left" : "reconnecting"}</span>}
        <span class="score" aria-label={`${player.score} letters`}>{player.score}</span>
      </header>
      <div class="words">
        {words.map((w) => {
          const poster = posters?.get(w.id);
          return (
            <span key={w.id} class={`word ${w.hidden ? "fogged" : ""} ${treasure?.includes(w.id) ? "treasure" : ""} ${poster ? "wanted" : ""} ${poster?.ready ? "ready" : ""}`}>
              {w.tiles.map((t) => {
                const mark = marks?.get(t.id);
                return <TileFace key={t.id} tile={t} state={markClass(mark?.active)} title={mark && HEXES[mark.hex].name} />;
              })}
              {poster && <span class="need" aria-label={`, wanted: ${poster.letters.join(" and ")}${poster.ready ? ", ready" : ""}`}>+{poster.letters.map((c, i) => <b key={i} aria-hidden="true">{c}</b>)}</span>}
            </span>
          );
        })}
      </div>
    </section>
  );
}

/** The blessing being announced, until its time is up, and when it was first seen. */
function useAward(award: NonNullable<Table["state"]["game"]>["award"], received: number) {
  const since = useRef(0);
  const [over, setOver] = useState(0);
  useEffect(() => {
    if (!award) return;
    since.current ||= received;
    const t = setTimeout(() => setOver(received), received + award.ms_left - performance.now());
    return () => clearTimeout(t);
  }, [received]);
  if (!award) since.current = 0;
  return [over === received ? null : award, since.current || received] as const;
}

/** The time left, as a fuse burning down. */
function Fuse({ deadline, total, urgent, held }: { deadline: number; total: number; urgent: boolean; held: boolean }) {
  const left = Math.max(0, deadline - performance.now());
  // Restarted by its key each time the deadline moves.
  return (
    <div class={`fuse ${urgent ? "urgent" : ""}`} aria-hidden="true">
      <div key={held ? "held" : deadline} style={held ? { animation: "none" } : { animationDuration: `${total}ms`, animationDelay: `${left - total}ms` }} />
    </div>
  );
}

function useSeconds(deadline: number, tick: boolean) {
  const read = () => Math.max(0, Math.ceil((deadline - performance.now()) / 1000));
  const [secs, setSecs] = useState(read);
  useEffect(() => {
    let was = read();
    setSecs(was);
    const t = setInterval(() => {
      const now = read();
      if (now !== was) {
        was = now;
        setSecs(now);
        if (tick && now > 0 && now <= 3) play("tick");
      }
    }, 100);
    return () => clearInterval(t);
  }, [deadline, tick]);
  return secs;
}

/** Whose turn it is and how long they have. In full on a wide screen, two short lines on a phone. */
function Turn({ myTurn, game, deadline, name, flip, full, held, mayFlip }: {
  myTurn: boolean;
  game: NonNullable<Table["state"]["game"]>;
  deadline: number;
  name(id: number): string;
  flip(): void;
  full: boolean;
  /** The clock stands still. */
  held: boolean;
  mayFlip: boolean;
}) {
  const lastCall = game.phase === "last_call";
  const secs = useSeconds(deadline, (myTurn || lastCall) && !held);
  if (lastCall) {
    return full
      ? <p class="lastcall"><b>Last call.</b> The bag is empty. {secs}s left, and every new word restarts the clock.</p>
      : <p class="whose lastcall"><b>Last call</b><span>{secs}s left</span></p>;
  }
  if (myTurn) {
    return (
      <button class="button main flip" disabled={!mayFlip} onClick={(e) => (e.currentTarget.blur(), flip())}>
        {full ? "Flip a tile" : "Flip"} {full && !touch && <kbd>Space</kbd>} {!held && <span class="secs">{secs}</span>}
      </button>
    );
  }
  return full
    ? <p>{name(game.current!)} flips next {!held && <span class="secs">{secs}</span>}</p>
    : <p class="whose"><b>{name(game.current!)}</b><span>{held ? "flips next" : `flips in ${secs}`}</span></p>;
}

function Feed({ log, you, name }: { log: LogEntry[]; you: number; name(id: number): string }) {
  const of = (id: number, by: number) => (id === by ? (id === you ? "your own" : "their own") : id === you ? "your" : `${name(id)}'s`);
  const line = (e: LogEntry) => {
    switch (e.kind) {
      case "claim":
        if (!e.took.length) return <>{name(e.player)} called <b>{e.word}</b></>;
        return <>{name(e.player)} turned {e.took.map((t, i) => <>{i > 0 && " and "}{of(t.owner, e.player)} <b>{t.word}</b></>)} into <b>{e.word}</b></>;
      case "blessed":
        return <>{e.player === you ? "You were" : `${name(e.player)} was`} blessed with a <em>{HEXES[e.hex].name}</em></>;
    }
  };
  const hurt = (e: LogEntry) => e.kind === "claim" && e.player !== you && e.took.some((t) => t.owner === you);
  const lines = [...log].reverse();
  return (
    <ol class="feed" aria-live="polite">
      {lines.map((e, i) => <li key={`${log.length}${i}`} class={hurt(e) ? "ouch" : ""}>{line(e)}</li>)}
    </ol>
  );
}

function Notice({ refusal, name, typing, lesson }: { refusal: Refusal | null; name(id: number): string; typing: boolean; lesson: boolean }) {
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
    asleep: () => `You're asleep until ${(r as { tiles: number }).tiles} more ${(r as { tiles: number }).tiles === 1 ? "tile is" : "tiles are"} flipped.`,
    ballast: () => `Ballast: you need at least ${(r as { min: number }).min} letters.`,
    paused: () => (lesson ? "Not yet. First do what it says up there." : "Hold on, everyone's reading."),
    same_root: () => `${w} is a form of ${(r as { word: string }).word.toUpperCase()}, so it can't steal it.`,
  }[r.why]();
  return <p key={shown.at} class={`notice shown ${typing ? "typing" : "shake"}`} role="status">{text}</p>;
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
