import "@fontsource-variable/big-shoulders-stencil/wght.css";
import "@fontsource-variable/bricolage-grotesque/wght.css";
import "./styles.css";
import { render } from "preact";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "preact/hooks";
import { Boarding } from "./Boarding";
import { together } from "./crew";
import { Game } from "./Game";
import { Home } from "./Home";
import { Lobby } from "./Lobby";
import { Connection, local, type Session, tab } from "./net";
import type { ClientMsg, ErrorKind, Hello, Reason, State, Steal } from "./protocol";
import { Results } from "./Results";
import { play } from "./sound";
import { moveTiles, rememberTiles } from "./tiles";

const PROBLEMS: Record<ErrorKind, string> = {
  no_such_room: "That room isn't open. Check the code with whoever started it.",
  room_full: "That room already has 8 players.",
  too_many_rooms: "The server is hosting as many rooms as it can. Try again in a while.",
  too_many_rooms_from_address: "Too many rooms are open from your internet connection. Try again in a while.",
  removed: "The host removed you from the room.",
  replaced: "You're playing in another tab or on another device.",
  bad_message: "",
};

export interface Refusal {
  word: string;
  reason: Reason;
  /** The word had been waiting for the next tile. */
  queued: boolean;
  at: number;
}

export interface Table {
  you: number;
  code: string;
  state: State;
  /** When the current countdown ends, on this device's clock. */
  deadline: number;
  /** When this state arrived, for counting down from. */
  received: number;
  /** Answers from the results screen, by word. */
  steals: Record<number, Steal[]>;
  refusal: Refusal | null;
  send(msg: ClientMsg): void;
  leave(): void;
}

function soundFor(s: State, you: number, before: State | null) {
  for (const e of s.events) {
    if (e.kind === "fish") play("fish");
    else if (e.kind === "claim") {
      const stolen = e.took.filter((t) => !together(s.players, t.owner, e.player));
      if (stolen.some((t) => t.owner === you)) play("robbed");
      else if (e.player === you && stolen.length) play("steal");
      else play("claim");
    } else if (e.kind === "equipped") play("tool");
    else if (e.kind === "last_call") play("bell");
    else if (e.kind === "over") play("end");
  }
  if (s.game?.current === you && before?.game?.current !== you) play("turn");
}

function App() {
  const conn = useRef<Connection | null>(null);
  const you = useRef(0);
  const [session, setSession] = useState<Session | null>(null);
  const [state, setState] = useState<State | null>(null);
  const [received, setReceived] = useState(0);
  const [steals, setSteals] = useState<Record<number, Steal[]>>({});
  const [online, setOnline] = useState(true);
  const [refusal, setRefusal] = useState<Refusal | null>(null);
  const [problem, setProblem] = useState("");
  const [busy, setBusy] = useState(false);
  const latest = useRef<State | null>(null);

  const reset = () => {
    conn.current?.close();
    conn.current = null;
    latest.current = null;
    setSession(null);
    setState(null);
    setBusy(false);
    setOnline(true);
  };

  const enter = useCallback((hello: Hello) => {
    conn.current?.close();
    setProblem("");
    setBusy(true);
    conn.current = new Connection(hello, {
      welcome(id, s) {
        you.current = id;
        setSession(s);
        tab.set("session", s);
        local.set("session", s);
        history.replaceState(null, "", `?r=${s.code}`);
      },
      state(s) {
        rememberTiles();
        soundFor(s, you.current, latest.current);
        latest.current = s;
        setState(s);
        setBusy(false);
        setReceived(performance.now());
        if (s.stage !== "over") setSteals({});
      },
      reject(word, reason, queued) {
        play("no");
        setRefusal({ word, reason, queued, at: performance.now() });
      },
      steals: (word, found) => setSteals((all) => ({ ...all, [word]: found })),
      error(kind) {
        const seated = !!latest.current;
        reset();
        // A dead room isn't worth coming back to. A replaced seat is: it's still ours.
        if (kind !== "replaced") {
          tab.set("session", null);
          if (kind !== "room_full") local.set("session", null);
        }
        setProblem(kind === "no_such_room" && seated ? "That room has closed, because the game was restarted." : PROBLEMS[kind]);
      },
      online: setOnline,
    });
  }, []);

  useEffect(() => {
    // Reloading the page puts you straight back in your seat.
    const s = tab.get<Session>("session");
    const link = new URLSearchParams(location.search);
    const code = link.get("r");
    if (s && !link.has("learn") && (!code || code === s.code)) enter({ t: "join", ...s });
  }, []);

  useLayoutEffect(moveTiles, [state]);

  const leave = () => {
    conn.current?.send({ t: "leave" });
    tab.set("session", null);
    local.set("session", null);
    history.replaceState(null, "", location.pathname);
    // Give the message a moment to go out before closing.
    const c = conn.current;
    conn.current = null;
    setTimeout(() => c?.close(), 100);
    reset();
  };

  if (!session || !state) return <Home problem={problem} busy={busy} enter={enter} />;
  const table: Table = {
    you: you.current,
    code: session.code,
    state,
    deadline: received + (state.game?.ms_left ?? 0),
    received,
    steals,
    refusal,
    send: (m) => conn.current?.send(m),
    leave,
  };
  const boarding = state.players.some((p) => p.id === you.current && p.boarding);
  return (
    <>
      {!online && <div class="offline" role="status">Connection lost. Reconnecting...</div>}
      {state.stage === "lobby" ? <Lobby {...table} /> : state.stage === "over" ? <Results {...table} /> : boarding ? <Boarding {...table} /> : <Game {...table} />}
    </>
  );
}

render(<App />, document.getElementById("app")!);
