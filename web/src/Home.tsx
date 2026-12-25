import { useState } from "preact/hooks";
import { Bunting } from "./flags";
import { local, type Session } from "./net";
import { LESSONS, Lessons } from "./lesson";
import type { Hello, Lesson } from "./protocol";
import { Letters } from "./tiles";

interface Props {
  problem: string;
  busy: boolean;
  enter(hello: Hello): void;
}

export function Home({ problem, busy, enter }: Props) {
  // A link to a lesson leaves nothing else to choose.
  const [lesson, setLesson] = useState(() => {
    const asked = new URLSearchParams(location.search).get("learn");
    return asked && asked in LESSONS ? (asked as Lesson) : null;
  });
  const invited = (new URLSearchParams(location.search).get("r") ?? "").toUpperCase();
  const old = local.get<Session>("session");
  const [name, setName] = useState(local.get<string>("name") ?? "");
  const [code, setCode] = useState(invited);
  const [missing, setMissing] = useState("");
  const canReturn = old && (!invited || old.code === invited);

  const go = (hello: Hello) => {
    local.set("name", hello.name);
    enter(hello);
  };
  const ready = (then: (name: string) => void) => {
    if (!name.trim()) return setMissing("Type your name first.");
    setMissing("");
    then(name.trim());
  };
  const join = () =>
    ready((name) => {
      if (code.length !== 4) return setMissing("Room codes have 4 letters.");
      go({ t: "join", code, name });
    });
  const learn = (lesson: Lesson) => ready((name) => go({ t: "learn", name, lesson }));
  const create = () => ready((name) => go({ t: "create", name }));
  /** The likelier choice is the bright button, and the one Enter presses. */
  const way = (main: boolean, act: () => void) => ({
    type: main ? ("submit" as const) : ("button" as const),
    class: `button ${main ? "main" : ""}`,
    disabled: busy,
    onClick: main ? undefined : act,
  });

  return (
    <main class="home">
      <header>
        <Bunting text="WORD PIRATES" />
        <h1>Word Pirates</h1>
      </header>

      <form
        class="card"
        onSubmit={(e) => {
          e.preventDefault();
          lesson ? learn(lesson) : code.length === 4 ? join() : create();
        }}
      >
        {problem && <p class="problem" role="alert">{problem}</p>}
        {canReturn && !lesson && (
          <button type="button" class="button wide" disabled={busy} onClick={() => go({ t: "join", ...old })}>
            Go back to room {old.code} as {old.name}
          </button>
        )}
        <label>
          Your name
          <input
            value={name}
            maxLength={16}
            autocomplete="off"
            autofocus
            onInput={(e) => setName(e.currentTarget.value)}
          />
        </label>
        {lesson ? (
          <div class="ways">
            <p>{LESSONS[lesson].about}</p>
            <button type="submit" class="button main" disabled={busy}>{LESSONS[lesson].name}</button>
            <button type="button" class="button" onClick={() => (setLesson(null), history.replaceState(null, "", location.pathname))}>I want a normal game</button>
          </div>
        ) : <div class="ways">
          <div class="join">
            <label>
              Room code
              <input
                class="code"
                value={code}
                maxLength={4}
                autocomplete="off"
                autocapitalize="characters"
                spellcheck={false}
                onInput={(e) => {
                  const v = e.currentTarget.value.toUpperCase().replace(/[^A-Z]/g, "");
                  e.currentTarget.value = v;
                  setCode(v);
                }}
              />
            </label>
            <button {...way(code.length === 4, join)}>
              Join room
            </button>
          </div>
          <button {...way(code.length !== 4, create)}>
            Start a new room
          </button>
        </div>}
        {missing && <p class="problem" role="alert">{missing}</p>}
        {!lesson && <Lessons busy={busy} learn={learn} />}
      </form>

      <Rules />
    </main>
  );
}

export const Rules = () => (
  <section class="rules">
    <h2>How to play</h2>
    <p>
      Take turns fishing up letter tiles. You can fish a tile with the space bar, or wait until the tile is fished up automatically.
    </p>
    <p>
      Take letter tiles by calling words. You can call a word by anagramming tiles in the middle.
    </p>
    <p>
      Additionally, you can steal a word on the board by using all of its letters and adding at least one more from the middle:
    </p>
    <p class="example">
      <Letters text="care" /> <b>+</b> <Letters text="s" /> <b>=</b> <Letters text="scare" />
    </p>
    <p>You can also join whole words together:</p>
    <p class="example">
      <Letters text="tea" /> <b>+</b> <Letters text="ring" /> <b>=</b> <Letters text="granite" />
    </p>
    <p>
      A steal has to make a different word, not another form of the same one. CARE can become SCARE, but not CARES or
      CAREFUL.
    </p>
    <p>
      When the bag is empty, everyone gets a last call. Each new word restarts it. Whoever has the most tiles at the end wins.
    </p>
  </section>
);
