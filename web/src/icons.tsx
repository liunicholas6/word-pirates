// One picture per curse and pirate tool, plus the few that buttons need. Each is drawn in two flat
// colours on a tile, so it can still be told apart at 26 pixels.
import type { ComponentChildren } from "preact";
import { useId } from "preact/hooks";
import type { Curse, Tool } from "./protocol";

interface Paint {
  /** The colour of the picture. */
  ink: string;
  /** The tile behind it, for details cut out of the picture. */
  tile: string;
}

const line = (color: string, width = 2) =>
  ({ fill: "none", stroke: color, "stroke-width": width, "stroke-linecap": "round", "stroke-linejoin": "round" }) as const;

type Pictures<K extends string> = Record<K, (p: Paint) => ComponentChildren>;

const CURSES: Pictures<Curse> = {
  // An iron weight
  ballast: ({ ink }) => [
    <circle cx="12" cy="6.2" r="2.7" {...line(ink, 2.2)} />,
    <path d="M7.6 9.4h8.8L20 20H4Z" fill={ink} {...{ stroke: ink, "stroke-width": 1, "stroke-linejoin": "round" }} />,
  ],
  // A cloud sinking into bands of mist
  fog: ({ ink }) => [
    <path d="M7 12.4a3.6 3.6 0 0 1-.2-7.2 5.2 5.2 0 0 1 9.7.6 3.4 3.4 0 0 1 .6 6.6Z" fill={ink} />,
    <path d="M3.6 15.8h11M17.8 15.8h2.6M5 19.4h2.4M10.6 19.4h9" {...line(ink, 2.2)} />,
  ],
  rum: ({ ink, tile }) => [
    <path d="M9.5 2.8h5v5.4c0 1.5 2.7 2 2.7 4.6v6.6c0 1-.8 1.8-1.8 1.8H8.6c-1 0-1.8-.8-1.8-1.8v-6.6c0-2.6 2.7-3.1 2.7-4.6Z" fill={ink} />,
    <path d="M9.4 5.5h5.2" {...line(tile, 1.3)} />,
    <path d="m9.9 13 4.2 4.8M14.1 13l-4.2 4.8" {...line(tile, 1.9)} />,
  ],
};

const TOOLS: Pictures<Tool> = {
  // Three brass tubes, wide end up
  spyglass: ({ ink }) => (
    <g transform="rotate(-38 12 12)" fill={ink}>
      <rect x="1" y="9.9" width="5.8" height="4.2" rx=".8" />
      <rect x="7.8" y="8.7" width="6" height="6.6" rx=".8" />
      <rect x="14.8" y="7.2" width="7.8" height="9.6" rx="1.2" />
    </g>
  ),
  // A signed document with a wax seal, and a ribbon hanging from it
  bounty_license: ({ ink, tile }) => [
    <path d="M4.4 3h15.2v16.5H4.4Z" fill={ink} {...{ stroke: ink, "stroke-width": 1.4, "stroke-linejoin": "round" }} />,
    <path d="M7.4 6.8h9.2M7.4 10.2h9.2M7.4 13.6h2.8" {...line(tile, 1.7)} />,
    <path d="M13 15.5v7l2.3-1.7 2.3 1.7v-7Z" fill={ink} {...{ stroke: tile, "stroke-width": 1.3, "stroke-linejoin": "round" }} />,
    <circle cx="15.3" cy="15.3" r="3.4" fill={ink} {...{ stroke: tile, "stroke-width": 1.5 }} />,
  ],
  // A folded map with a path to the X
  treasure_map: ({ ink, tile }) => [
    <path d="m3 5.500 6-2 6 2 6-2v15l-6 2-6-2-6 2Z" fill={ink} {...{ stroke: ink, "stroke-width": 1, "stroke-linejoin": "round" }} />,
    <path d="M5.600 16.400c.6-3.400 3.200-1.600 4.600-3.400" {...line(tile, 1.8)} stroke-dasharray="2 2.700" />,
    <path d="m13.200 7.600 4.600 4.600M17.800 7.600l-4.600 4.600" {...line(tile, 2.2)} />,
  ],
};

const CURSE = { ink: "#ff4b3e", tile: "#0d0d0d", edge: "#7d1610" };
const TOOL = { ink: "#17409c", tile: "#ffc72c", edge: "#c08a00" };

const Icon = ({ paint, picture }: { paint: Paint & { edge: string }; picture(p: Paint): ComponentChildren }) => (
  <svg class="icon" viewBox="-2 -2 28 29.5" aria-hidden="true">
    <rect x="-2" y="-2" width="28" height="29.5" rx="4.5" fill={paint.edge} />
    <rect x="-2" y="-2" width="28" height="28" rx="4.5" fill={paint.tile} />
    {picture(paint)}
  </svg>
);

export const CurseIcon = ({ curse }: { curse: Curse }) => <Icon paint={CURSE} picture={CURSES[curse]} />;
export const ToolIcon = ({ tool }: { tool: Tool }) => <Icon paint={TOOL} picture={TOOLS[tool]} />;

/** A tool's tile in the colour of the text around it, with the picture cut out of it. */
export const ToolStencil = ({ tool }: { tool: Tool }) => {
  const cut = useId();
  return (
    <svg class="icon" viewBox="-2 -2 28 28" aria-hidden="true">
      {/* White stays, black goes. */}
      <mask id={cut} maskUnits="userSpaceOnUse" x="-2" y="-2" width="28" height="28">
        <rect x="-2" y="-2" width="28" height="28" fill="#fff" />
        {TOOLS[tool]({ ink: "#000", tile: "#fff" })}
      </mask>
      <rect x="-2" y="-2" width="28" height="28" rx="4.5" fill="currentColor" mask={`url(#${cut})`} />
    </svg>
  );
};

/** A tile that's half curse and half tool. */
export const PartyIcon = () => (
  <svg class="icon" viewBox="0 0 24 24" aria-hidden="true">
    <rect width="24" height="24" rx="4" fill={TOOL.tile} />
    <path d="M4 0h20L0 24V4a4 4 0 0 1 4-4Z" fill={CURSE.tile} />
    <path d="m4.5 4.5 6 6M10.5 4.5l-6 6" {...line(CURSE.ink, 2.6)} />
    <path d="M16.8 12.4v8.2M12.7 16.5h8.2" {...line(TOOL.ink, 2.6)} />
  </svg>
);

export const LogIcon = () => (
  <svg class="icon" viewBox="0 0 24 24" aria-hidden="true">
    <path d="M4 6h.01M9 6h11M4 12h.01M9 12h11M4 18h.01M9 18h7" {...line("currentColor", 2.6)} />
  </svg>
);

export const ShuffleIcon = () => (
  <svg class="icon" viewBox="0 0 24 24" aria-hidden="true">
    <path d="M3 7h3.5c5 0 5.5 10 10.5 10h3.5M3 17h3.5c1.7 0 2.9-1.1 3.8-2.6M13.7 9.6C14.5 8.1 15.5 7 17 7h3.5M17.5 3.7 20.8 7l-3.3 3.3M17.5 13.7l3.3 3.3-3.3 3.3" {...line("currentColor", 2.2)} />
  </svg>
);
