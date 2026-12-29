import type { ComponentChildren } from "preact";
import { useEffect, useState } from "preact/hooks";
import { crewColor, crewName, CrewNamer, crewsOf, crewUnder, standsOut, membersOf, RolePicker } from "./crew";
import { Bunting, PlayerFlag } from "./flags";
import type { Table } from "./main";
import { AddedWordsSetting } from "./addedWords";
import { CURSES, TOOLS } from "./party";
import { BAG_SIZE, type Config, type Curse, type FormRule, type Level, type Player, type Tool } from "./protocol";

const LEVELS: Record<Level, string> = { easy: "Easy", medium: "Medium", hard: "Hard", tutor: "Tutor" };

export function useJoinUrl(code: string) {
  const [info, setInfo] = useState<{ lan_url: string | null; public_url: string | null }>();
  useEffect(() => {
    // The public link can take a few seconds to open, so keep checking.
    const look = () => fetch("/api/info").then((r) => r.json()).then(setInfo, () => {});
    look();
    const t = setInterval(look, 4000);
    return () => clearInterval(t);
  }, []);
  if (!info) return null;
  const here = ["localhost", "127.0.0.1", "[::1]"].includes(location.hostname);
  const base = info.public_url ?? (here && info.lan_url ? info.lan_url : location.origin);
  return { url: `${base}/?r=${code}`, isPublic: !!info.public_url };
}

function copy(text: string): boolean {
  // The modern clipboard needs https, which a home network address doesn't have.
  const box = document.createElement("textarea");
  box.value = text;
  box.style.position = "fixed";
  box.style.opacity = "0";
  document.body.append(box);
  box.select();
  const ok = document.execCommand("copy");
  box.remove();
  return ok;
}

/** How others get into the room. */
export function Invitation({ code }: { code: string }) {
  const join = useJoinUrl(code);
  const [copied, setCopied] = useState(false);
  if (!join) return null;
  return (
    <div class="link">
      <img src={`/api/qr.svg?text=${encodeURIComponent(join.url)}`} alt="QR code that opens this room" width="148" height="148" />
      <p>
        {join.isPublic ? "Anyone with this link can join:" : "Join from any device on the same Wi-Fi:"}
        <span class="url">{join.url.replace(/^https?:\/\//, "")}</span>
        <button
          class="button small"
          onClick={() => {
            setCopied(copy(join.url));
            setTimeout(() => setCopied(false), 2000);
          }}
        >
          {copied ? "Link copied" : "Copy link"}
        </button>
      </p>
    </div>
  );
}

/** Who will play, and in which crews. */
export function Roster({ you, state, send }: Pick<Table, "you" | "state" | "send">) {
  const host = state.host === you;
  const full = state.players.length >= 8;
  const crews = crewsOf(state.players);

  const member = (p: Player) => (
    <li key={p.id} class={p.online ? "" : "away"}>
      <PlayerFlag flag={p.flag} size={34} />
      <div class="who">
        <span class="name">{p.name}</span>
        <span class="note">
          {[
            p.id === you && "you",
            p.id === state.host && "host",
            p.bot && `${p.bot} bot`,
            !p.online && "reconnecting",
            p.wins > 0 && `${p.wins} ${p.wins === 1 ? "win" : "wins"}`,
          ].filter(Boolean).join(", ")}
        </span>
      </div>
      {(host || p.id === you) && <RolePicker player={p} players={state.players} enlist={(crew) => send({ t: "enlist", player: p.id, crew })} />}
      {host && p.id !== you && (
        <button class="button small" onClick={() => send({ t: "remove", player: p.id })} aria-label={`Remove ${p.name}`}>
          Remove
        </button>
      )}
    </li>
  );

  return (
    <div class="roster">
      <h2>Players</h2>
      <ul>
        {crews.map((crew) => (
          <li key={crew} class={standsOut(crew, state.players) ? `standout ${crewColor(crew, state.players)}` : ""}>
            {crew === crewUnder(you)
              ? <CrewNamer crew={crew} players={state.players} rename={(name) => send({ t: "name_crew", name })} />
              : standsOut(crew, state.players) && <h3 class="crewname">{crewName(crew, state.players)}</h3>}
            <ul>{membersOf(crew, state.players).map(member)}</ul>
          </li>
        ))}
      </ul>
      {state.players.length > 1 && crews.length === 1 && <p>Everyone is in the same crew, so there's nobody to beat.</p>}
      {host && !full && (
        <div class="bots">
          <span>Add a bot</span>
          {(["easy", "medium", "hard"] as const).map((level) => (
            <button key={level} class="button small" onClick={() => send({ t: "add_bot", level })}>
              {LEVELS[level]}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

export function Lobby({ you, code, state, send, leave }: Table) {
  const host = state.host === you;
  const hostName = state.players.find((p) => p.id === state.host)?.name;
  return (
    <main class="lobby">
      <section class="invite">
        <div>
          <Bunting text={code} />
          <h1 aria-label={`Room code ${[...code].join(" ")}`}>{code}</h1>
        </div>
        <Invitation code={code} />
      </section>

      <section class="gathering">
        <Roster you={you} state={state} send={send} />
        <div class="actions">
          {host ? (
            <button class="button main" onClick={() => send({ t: "start" })}>Start the game</button>
          ) : (
            <p>{hostName} will start the game.</p>
          )}
          <button class="button" onClick={leave}>Leave room</button>
        </div>
      </section>

      <Settings state={state} editable={host} send={send} />
    </main>
  );
}

const FORM_RULES: Record<FormRule, string> = {
  root: "BAKE can't become BAKED, BAKES or BAKER.",
  inflections: "BAKE can't become BAKED or BAKES, but it can become BAKER.",
  s_hook: "BAKE can't become BAKES, but it can become BAKED or BAKER.",
  unrestricted: "BAKE can become BAKED, BAKES or BAKER.",
};

export function Settings({ state, editable, send }: Pick<Table, "state" | "send"> & { editable: boolean }) {
  const { config, added_words } = state;
  const set = (part: Partial<Config>) => send({ t: "config", config: { ...config, ...part } });
  const most = config.replacement ? 300 : BAG_SIZE[config.tile_set];

  const number = (label: string, key: "tiles" | "fish_secs" | "last_call_secs" | "min_len", min: number, max: number, unit: string, step = 1) => (
    <label class="slider">
      <span>{label}</span>
      <output>{config[key]} {unit}</output>
      <input
        type="range" min={min} max={max} step={step} value={config[key]}
        onInput={(e) => (e.currentTarget.previousElementSibling!.textContent = `${e.currentTarget.value} ${unit}`)}
        onChange={(e) => set({ [key]: +e.currentTarget.value })}
      />
    </label>
  );
  const choice = <K extends keyof Config>(label: string, key: K, options: [Config[K], string][], extra?: (v: Config[K]) => Partial<Config>) => (
    <label class="choice">
      <span>{label}</span>
      <select
        value={String(config[key])}
        onChange={(e) => {
          const v = options.find((o) => String(o[0]) === e.currentTarget.value)![0];
          set({ [key]: v, ...extra?.(v) } as Partial<Config>);
        }}
      >
        {options.map(([v, text]) => <option key={String(v)} value={String(v)}>{text}</option>)}
      </select>
    </label>
  );

  return (
    <fieldset class="settings" disabled={!editable}>
      <legend>Settings</legend>
      {choice("Tiles", "tile_set", [["bananagrams", "Bananagrams (144)"], ["scrabble", "Scrabble, no blanks (98)"]], (v) => ({
        tiles: config.replacement ? config.tiles : BAG_SIZE[v],
      }))}
      {choice("After a tile is drawn", "replacement", [[false, "It stays out of the bag"], [true, "It goes back in the bag"]], (v) => ({
        tiles: v ? config.tiles : Math.min(config.tiles, BAG_SIZE[config.tile_set]),
      }))}
      {number("Game length", "tiles", 10, most, "tiles")}
      {number("Time to fish", "fish_secs", 2, 60, "seconds")}
      {number("Last call", "last_call_secs", 3, 60, "seconds")}
      {number("Shortest word", "min_len", 3, 6, "letters")}
      {choice("Steals not allowed", "form_rule", [
        ["root", "Any word with the same root"],
        ["inflections", "A plural, tense or comparison"],
        ["s_hook", "The same word plus an S"],
        ["unrestricted", "None, anything goes"],
      ])}
      <p class="hint">{FORM_RULES[config.form_rule]}</p>
      {added_words && <AddedWordsSetting added={added_words} editable={editable} save={(text) => send({ t: "added_words", text })} />}
      <PartySettings config={config} set={set} amount={config.party && choice("Cursed tiles", "party_amount", [["few", "A few"], ["some", "Some"], ["many", "Lots"]])} />
    </fieldset>
  );
}

function PartySettings({ config, set, amount }: { config: Config; set(part: Partial<Config>): void; amount: ComponentChildren }) {
  const list = <K extends string>(title: string, look: string, all: Record<K, { name: string; about: string }>, chosen: K[], choose: (c: K[]) => void) => (
    <div class={look}>
      <h3>{title}</h3>
      {(Object.keys(all) as K[]).map((k) => (
        <label class="tick" key={k}>
          <input
            type="checkbox"
            checked={chosen.includes(k)}
            onChange={(e) => choose(e.currentTarget.checked ? [...chosen, k] : chosen.filter((x) => x !== k))}
          />
          <span><b>{all[k].name}.</b> {all[k].about}</span>
        </label>
      ))}
    </div>
  );
  return (
    <div class={`party ${config.party ? "on" : ""}`}>
      <label class="tick big">
        <input type="checkbox" checked={config.party} onChange={(e) => set({ party: e.currentTarget.checked })} />
        <span>
          <b>Party mode.</b> Some tiles are secretly cursed. The more curses you hold, the more restrictions you have on the plays you can make.
          Every quarter of the game, the crew in last place gets a pirate tool to help them catch up.
        </span>
      </label>
      {config.party && (
        <>
          {amount}
          <details>
            <summary>What can turn up ({config.curses.length + config.tools.length} of {Object.keys(CURSES).length + Object.keys(TOOLS).length})</summary>
            {list<Curse>("Curses", "curse", CURSES, config.curses, (curses) => set({ curses }))}
            {list<Tool>("Pirate tools", "tool", TOOLS, config.tools, (tools) => set({ tools }))}
          </details>
        </>
      )}
    </div>
  );
}
