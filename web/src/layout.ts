// Making the game fit the screen it's on.
import type { RefObject } from "preact";
import { useLayoutEffect, useState } from "preact/hooks";

export const touch = matchMedia("(pointer: coarse)").matches;
const roomy = matchMedia("(min-width: 1100px)");
const cramped = matchMedia("(max-width: 700px), (max-height: 620px)");

/**
 * Which of the layouts to use, and the part of the screen it has to fit into. The on-screen keyboard
 * covers the page without resizing it, so media queries alone can't tell.
 */
export function useLayout() {
  const read = () => {
    const view = window.visualViewport;
    const keyboard = touch && !!view && view.height < 500 && document.activeElement instanceof HTMLInputElement;
    return { keyboard, wide: roomy.matches && !keyboard, small: cramped.matches || keyboard };
  };
  const [layout, setLayout] = useState(read);
  useLayoutEffect(() => {
    const view = window.visualViewport;
    const fit = () => {
      if (touch && view) {
        if (view.scale > 1.01) return; // zoomed in by hand
        const root = document.documentElement;
        root.style.setProperty("--view-top", `${view.offsetTop}px`);
        root.style.setProperty("--view-height", `${view.height}px`);
      }
      const now = read();
      setLayout((was) => (Object.keys(now) as (keyof typeof now)[]).every((k) => was[k] === now[k]) ? was : now);
    };
    fit();
    const sources: [EventTarget | null, string][] = [
      [view, "resize"], [view, "scroll"], [roomy, "change"], [cramped, "change"], [document, "focusin"], [document, "focusout"],
    ];
    sources.forEach(([on, kind]) => on?.addEventListener(kind, fit));
    return () => sources.forEach(([on, kind]) => on?.removeEventListener(kind, fit));
  }, []);
  return layout;
}

/** Run `fit` whenever something changed, or the element or the whole game got a different size. */
export function useFit(ref: RefObject<HTMLElement | null>, fit: (el: HTMLElement) => void, changed: unknown[]) {
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    fit(el);
    const o = new ResizeObserver(() => fit(el));
    o.observe(el);
    o.observe(el.closest(".game")!);
    return () => o.disconnect();
  }, changed);
}

/** Shrink the tiles in a deck until every word can be seen without scrolling. */
export function useSmallerIfFull(ref: RefObject<HTMLElement | null>, small: boolean, changed: unknown[]) {
  useFit(ref, (el) => {
    const [most, least] = small ? [27, 14] : [30, 17];
    // Tiles on their way here from elsewhere would count as words that don't fit.
    el.classList.add("measuring");
    let size = most;
    do el.style.setProperty("--deck-tile", `${size}px`);
    while (el.scrollHeight > el.clientHeight + 1 && --size >= least);
    el.classList.remove("measuring");
  }, changed);
}

/** The biggest tiles that fit, in fixed columns so that nothing slides when a tile is added. */
export function usePotSize(ref: RefObject<HTMLElement | null>, count: number, wide: boolean, keyboard: boolean) {
  useFit(ref, (el) => {
    // On a phone the table gets a fixed share of the screen, so the tiles stay put while the
    // words around them come and go.
    const height = wide ? el.clientHeight : Math.max(70, el.closest(".game")!.clientHeight * 0.2);
    el.style.minHeight = wide ? "" : `${height}px`;
    const sizes = [64, 58, 52, 46, 44, 40, 37, 34, 31, 28, 25, 23, 20].filter((s) => wide ? s >= 23 : s * 7 <= el.clientWidth);
    // A tall table gets a compact block in the middle, a short one gets long rows.
    const widest = !wide ? 14 : height > 280 ? 8 : 12;
    const pick = (s: number) => {
      const cols = Math.min(Math.floor((el.clientWidth + s * 0.1) / (s * 1.1)), widest);
      return { s, cols, fits: Math.ceil(count / cols) * s * 1.1 <= height };
    };
    const { s, cols } = sizes.map(pick).find((p) => p.fits) ?? pick(sizes[sizes.length - 1]);
    el.style.setProperty("--tile", `${s}px`);
    el.style.setProperty("--cols", `${cols}`);
  }, [count, wide, keyboard]);
}
