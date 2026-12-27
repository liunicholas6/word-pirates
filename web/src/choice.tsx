// A word that can be made in several ways. Whoever called it picks one while the game stands still.
import { useSeconds } from "./clock";
import { PlayerFlag } from "./flags";
import type { Choice, Player, Way, Word } from "./protocol";

const NUMBERS = ["No", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine"];

/** The board stays in view around it, because whom to rob depends on what everyone has. */
export function ChoicePanel({ choice, you, players, words, ends, choose }: {
  choice: Choice;
  you: number;
  players: Player[];
  words: Word[];
  /** When the first way is taken. */
  ends: number;
  choose(way: number): void;
}) {
  const { player, offer } = choice;
  const secs = useSeconds(ends, !!offer);
  if (!offer) {
    const who = players.find((p) => p.id === player)?.name ?? "Someone";
    return (
      <div class="choosing">
        <p class="panel" role="status">{who} is choosing what to steal <span class="secs">{secs}</span></p>
      </div>
    );
  }
  return (
    <div class="choosing">
      <section class="panel" role="dialog" aria-label={`How to make ${offer.word}`}>
        <h2>{NUMBERS[offer.ways.length] ?? offer.ways.length} ways to make <b>{offer.word}</b></h2>
        <ol>
          {offer.ways.map((way, i) => (
            <li key={i}>
              <button class="way" onClick={() => choose(i)}>
                <kbd>{i + 1}</kbd>
                <Pieces way={way} words={words} />
                <Losses way={way} words={words} you={you} players={players} />
              </button>
            </li>
          ))}
        </ol>
        <p class="aside">The first one is taken in <span class="secs">{secs}</span></p>
      </section>
    </div>
  );
}

const taken = (way: Way, words: Word[]) => words.filter((w) => way.words.includes(w.id));

/** The words and loose tiles that go into it. */
function Pieces({ way, words }: { way: Way; words: Word[] }) {
  return (
    <span class="pieces">
      {taken(way, words).map((w) => (
        <span key={w.id} class={`word ${w.hidden ? "fogged" : ""}`}>
          {w.tiles.map((t) => <span key={t.id} class="tile">{t.letter}</span>)}
        </span>
      ))}
      {way.loose.length > 0 && (
        <span class="word loose">{way.loose.map((c, i) => <span key={i} class="tile">{c}</span>)}</span>
      )}
    </span>
  );
}

/** What it does to everyone's score. */
function Losses({ way, words, you, players }: { way: Way; words: Word[]; you: number; players: Player[] }) {
  const lost = (p: Player) => taken(way, words).filter((w) => w.owner === p.id).reduce((n, w) => n + w.tiles.length, 0);
  const robbed = players.filter((p) => lost(p) > 0);
  if (!robbed.length) return <span class="losses">Loose tiles only</span>;
  return (
    <span class="losses">
      {robbed.map((p) => (
        <span key={p.id}>
          <PlayerFlag flag={p.flag} size={18} />
          {p.id === you ? "Uses your own" : <>{p.name} <b>{p.score} → {p.score - lost(p)}</b></>}
        </span>
      ))}
    </span>
  );
}
