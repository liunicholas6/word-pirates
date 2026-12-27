// Countdowns, on this device's clock.
import { useEffect, useState } from "preact/hooks";
import { play } from "./sound";

/** How long whoever's turn it is has left. */
export interface Clock {
  /** When it runs out, as long as it isn't stopped. */
  ends: number;
  /** All the time there was, in milliseconds. */
  total: number;
  /** What's left while it stands still, or null while it runs. */
  stopped: number | null;
}

/** Whole seconds until `ends`. The last three can be heard if `tick` is set. */
export function useSeconds(ends: number, tick = false) {
  const read = () => Math.max(0, Math.ceil((ends - performance.now()) / 1000));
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
  }, [ends, tick]);
  return secs;
}
