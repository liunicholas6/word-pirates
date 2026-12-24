import { local } from "./net";

let ctx: AudioContext | null = null;
let muted = local.get<boolean>("muted") ?? false;

export const isMuted = () => muted;
export function setMuted(m: boolean) {
  muted = m;
  local.set("muted", m);
}

// Browsers allow sound only after the first tap or key press.
for (const kind of ["pointerdown", "keydown"]) {
  window.addEventListener(kind, () => {
    try {
      ctx ??= new AudioContext();
      if (ctx.state === "suspended") void ctx.resume();
    } catch {
      /* no audio here */
    }
  });
}

function tone(freq: number, at: number, length: number, volume: number, type: OscillatorType = "triangle", to = freq) {
  if (!ctx) return;
  const t = ctx.currentTime + at;
  const osc = ctx.createOscillator();
  const gain = ctx.createGain();
  osc.type = type;
  osc.frequency.setValueAtTime(freq, t);
  osc.frequency.exponentialRampToValueAtTime(to, t + length);
  gain.gain.setValueAtTime(volume, t);
  gain.gain.exponentialRampToValueAtTime(0.0001, t + length);
  osc.connect(gain).connect(ctx.destination);
  osc.start(t);
  osc.stop(t + length);
}

/** A tile landing on wood: a short burst of filtered noise. */
function clack(at: number, volume: number, pitch = 1800) {
  if (!ctx) return;
  const t = ctx.currentTime + at;
  const n = Math.floor(ctx.sampleRate * 0.05);
  const buffer = ctx.createBuffer(1, n, ctx.sampleRate);
  const data = buffer.getChannelData(0);
  for (let i = 0; i < n; i++) data[i] = (Math.random() * 2 - 1) * (1 - i / n) ** 6;
  const src = ctx.createBufferSource();
  src.buffer = buffer;
  const filter = ctx.createBiquadFilter();
  filter.type = "bandpass";
  filter.frequency.value = pitch;
  const gain = ctx.createGain();
  gain.gain.value = volume;
  src.connect(filter).connect(gain).connect(ctx.destination);
  src.start(t);
}

const sounds = {
  flip: () => clack(0, 0.7),
  claim: () => [0, 1, 2].forEach((i) => clack(i * 0.05, 0.6, 1500 + 400 * i)),
  /** I took someone's word. */
  steal: () => [392, 523, 784].forEach((f, i) => tone(f, i * 0.07, 0.22, 0.12)),
  /** Someone took mine. */
  robbed: () => tone(330, 0, 0.45, 0.16, "sawtooth", 98),
  curse: () => [196, 185, 131].forEach((f, i) => tone(f, i * 0.16, 0.4, 0.13, "sawtooth", f * 0.94)),
  /** A fanfare: everything stops for this one. */
  blessing: () => {
    [523, 523, 523, 784].forEach((f, i) => tone(f, i * 0.13, i === 3 ? 0.7 : 0.14, 0.13, "sawtooth"));
    [1047, 1319, 1568, 2093].forEach((f, i) => tone(f, 0.5 + i * 0.07, 0.6, 0.08, "sine"));
  },
  no: () => tone(160, 0, 0.14, 0.12, "square", 120),
  turn: () => [659, 880].forEach((f, i) => tone(f, i * 0.1, 0.2, 0.1)),
  tick: () => clack(0, 0.35, 3200),
  bell: () => [0, 0.32].forEach((at) => (tone(1046, at, 0.9, 0.12, "sine"), tone(2637, at, 0.5, 0.04, "sine"))),
  end: () => [523, 659, 784, 1046].forEach((f, i) => tone(f, i * 0.13, 0.4, 0.12)),
};

export function play(name: keyof typeof sounds) {
  if (!muted && ctx?.state === "running") sounds[name]();
}
