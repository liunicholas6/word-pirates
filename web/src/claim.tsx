// Shows how a word was taken: its tiles lift off the board, spell the new word, and land in its owner's hand.
import { useLayoutEffect, useRef, useState } from "preact/hooks";
import { together } from "./crew";
import { PlayerFlag } from "./flags";
import type { Claim, Player, State } from "./protocol";
import { reducedMotion, tileWas } from "./tiles";

/** A claim to show, and where on the screen its tiles were before it. */
export interface Heist {
  claim: Claim;
  from: Map<number, DOMRect>;
}

/** Every step of the show, in milliseconds. */
const LIFT = 420;
/** Long enough to read what was taken. */
const READ_OLD = 500;
/** One tile's way into the new word, and how long after the tile before it. */
const MOVE = 380;
const STAGGER = 60;
const READ_NEW = 650;
const LAND = 380;
/** How much faster it goes while another claim is waiting to be shown. */
const HURRY = 2.5;

/** The claims still to be shown, first one first, and what to call when that one is done. */
export function useHeists(state: State): [Heist[], () => void] {
  const [heists, setHeists] = useState<Heist[]>([]);
  // Before the board's own animation, which forgets where the tiles were.
  useLayoutEffect(() => {
    // Nobody is watching, and a hidden page doesn't animate.
    if (document.hidden) return setHeists([]);
    const found = state.events.filter((e) => e.kind === "claim").map((claim) => ({
      claim,
      from: new Map(claim.tiles.flatMap((id) => {
        const rect = tileWas(id);
        return rect ? [[id, rect] as const] : [];
      })),
    }));
    if (found.length) setHeists((waiting) => [...waiting, ...found]);
  }, [state]);
  return [heists, () => setHeists((waiting) => waiting.slice(1))];
}

/** Who did what to whom, in a few words. */
function headline({ player, took }: Claim, you: number, players: Player[]) {
  const name = (id: number) => (id === you ? "you" : (players.find((p) => p.id === id)?.name ?? "someone"));
  const me = player === you;
  const who = me ? "You" : name(player);
  const owners = [...new Set(took.map((t) => t.owner))];
  const victims = owners.filter((id) => !together(players, id, player)).map(name);
  if (victims.length) {
    const last = victims.pop();
    return `${who} ${me ? "steal" : "steals"} from ${victims.length ? `${victims.join(", ")} and ` : ""}${last}`;
  }
  if (owners.length) {
    const whose = owners.map((id) => (id === player ? (me ? "your own" : "their own") : id === you ? "your" : `${name(id)}'s`));
    return `${who} ${me ? "build" : "builds"} on ${whose.join(" and ")} words`;
  }
  return `${who} ${me ? "make" : "makes"} a new word`;
}

/** Plays one claim. It never gets in the way of taps or keys, because the game goes on. */
export function HeistShow({ heist, you, players, hurry, done }: {
  heist: Heist;
  you: number;
  players: Player[];
  /** Another claim is waiting. */
  hurry: boolean;
  done(): void;
}) {
  const { claim } = heist;
  const root = useRef<HTMLDivElement>(null);
  const rate = useRef(1);
  rate.current = hurry ? HURRY : 1;
  const running = useRef<Animation[]>([]);
  const finish = useRef(done);
  finish.current = done;

  const letters = new Map(claim.tiles.map((id, i) => [id, claim.word[i]]));
  const taken = new Set(claim.took.flatMap((t) => t.tiles));
  const loose = claim.tiles.filter((id) => !taken.has(id));
  const flag = (id: number) => players.find((p) => p.id === id)?.flag ?? 0;

  useLayoutEffect(() => {
    let stopped = false;
    void play(root.current!, heist, (el, frames, timing) => {
      const a = el.animate(frames, { ...timing, fill: "both" });
      a.playbackRate = rate.current;
      running.current.push(a);
      return a.finished;
    }).catch(() => {
      /* Cancelled: the page moved on. */
    }).then(() => stopped || finish.current());
    return () => {
      stopped = true;
      running.current.forEach((a) => a.cancel());
      running.current = [];
    };
  }, [heist]);
  useLayoutEffect(() => running.current.forEach((a) => a.updatePlaybackRate(rate.current)), [hurry]);

  const ghosts = (ids: number[]) => ids.map((id) => <span key={id} class="tile" data-old={id}>{letters.get(id)}</span>);
  return (
    <div class="heist" ref={root} style={{ "--tiles": claim.tiles.length, "--groups": claim.took.length + (loose.length ? 1 : 0) }} aria-hidden="true">
      <div class="stage">
        <p><PlayerFlag flag={flag(claim.player)} size={22} />{headline(claim, you, players)}</p>
        {claim.took.length > 0 && (
          <div class="sources">
            {claim.took.map((t) => (
              <span key={t.tiles[0]} class="source"><PlayerFlag flag={flag(t.owner)} size={18} /><span>{ghosts(t.tiles)}</span></span>
            ))}
            {loose.length > 0 && <span class="source"><b>+</b><span>{ghosts(loose)}</span></span>}
          </div>
        )}
        <div class="spelled">{claim.tiles.map((id) => <i key={id} data-new={id} />)}</div>
      </div>
      {claim.tiles.map((id) => <span key={id} class="tile flying" data-flying={id}>{letters.get(id)}</span>)}
    </div>
  );
}

type Animate = (el: Element, frames: Keyframe[], timing: KeyframeAnimationOptions) => Promise<unknown>;

/** Moves the flying tiles from the board to the stage, into the new word, and back to the board. */
async function play(root: HTMLElement, { claim, from }: Heist, animate: Animate) {
  const still = reducedMotion();
  const stage = root.querySelector(".stage")!;
  const find = (kind: string, id: number) => root.querySelector<HTMLElement>(`[data-${kind}="${id}"]`);
  const tiles = claim.tiles.map((id, i) => {
    const el = find("flying", id)!;
    const size = el.getBoundingClientRect().width;
    const over = (r: DOMRect) => `translate(${r.left}px, ${r.top}px) scale(${r.width / size})`;
    return { id, i, el, over, old: find("old", id)?.getBoundingClientRect(), goal: find("new", id)!.getBoundingClientRect() };
  });

  // Off the board. A tile that wasn't on the screen just appears.
  const lift = still ? 1 : LIFT;
  void animate(stage, [{ opacity: 0 }, { opacity: 1 }], { duration: 200 });
  await Promise.all(tiles.map(({ id, el, over, old, goal }) => {
    const start = still ? undefined : from.get(id);
    const to = over(old ?? goal);
    return animate(el, [start ? { transform: over(start) } : { transform: to, opacity: 0 }, { transform: to, opacity: 1 }], { duration: lift, easing: "cubic-bezier(.3,.9,.3,1)" });
  }));

  // Into the new word, in reading order, so that it spells itself out.
  if (claim.took.length) {
    await Promise.all(tiles.map(({ i, el, over, old, goal }) =>
      animate(el, [{ transform: over(old!) }, { transform: over(goal) }], {
        duration: still ? 1 : MOVE,
        delay: READ_OLD + i * STAGGER,
        easing: "cubic-bezier(.4,0,.2,1)",
      })));
  }

  // Into its owner's hand, unless somebody has taken it from there already.
  const landing = tiles.map(({ id }) => document.querySelector(`.word [data-tile="${id}"]`)?.getBoundingClientRect());
  const timing = { duration: still ? 1 : LAND, delay: READ_NEW, easing: "cubic-bezier(.5,0,.3,1)" };
  await Promise.all([
    animate(stage, [{ opacity: 1 }, { opacity: 0 }], timing),
    ...tiles.map(({ el, over, goal }, i) => {
      const end = still ? undefined : landing[i];
      return animate(el, [{ transform: over(goal), opacity: 1 }, end ? { transform: over(end), opacity: 1 } : { transform: over(goal), opacity: 0 }], timing);
    }),
  ]);
}
