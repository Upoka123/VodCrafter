import { type RefObject, useLayoutEffect, useState } from "react";

/** Follows the selected child, so a highlight can glide from one to the next. */
export function useMarker(box: RefObject<HTMLElement | null>, selector: string, dep: unknown) {
  const [at, set] = useState<{ x: number; y: number; w: number; h: number; still: boolean } | null>(null);
  useLayoutEffect(() => {
    const measure = () => {
      const el = box.current?.querySelector<HTMLElement>(selector);
      const next = el && el.offsetWidth ? { x: el.offsetLeft, y: el.offsetTop, w: el.offsetWidth, h: el.offsetHeight } : null;
      // The first position is taken at once; only changes glide.
      set((o) => (next ? (o && o.x === next.x && o.y === next.y && o.w === next.w && o.h === next.h ? (o.still ? { ...o, still: false } : o) : { ...next, still: !o }) : null));
    };
    measure();
    const seen = new ResizeObserver(measure);
    if (box.current) seen.observe(box.current);
    return () => seen.disconnect();
  }, [box, selector, dep]);
  return at;
}

/** Lets a removed element leave with an animation: a lifeless copy plays it in its place. */
export function useLeave(ref: RefObject<HTMLElement | null>, className: string) {
  useLayoutEffect(() => {
    const el = ref.current;
    return () => {
      if (!el || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
      const r = el.getBoundingClientRect();
      const ghost = document.createElement("div");
      ghost.className = `${el.className.replace(/\b(dialog|toast|appear|m-auto)(?=\s|$)/g, "")} ${className}`;
      ghost.innerHTML = el.innerHTML;
      ghost.inert = true;
      ghost.setAttribute("aria-hidden", "true");
      Object.assign(ghost.style, { position: "fixed", left: `${r.left}px`, top: `${r.top}px`, width: `${r.width}px`, height: `${r.height}px`, margin: "0", zIndex: "70", pointerEvents: "none" });
      queueMicrotask(() => {
        // Still there: the effect only ran again.
        if (el.isConnected || !r.width) return;
        document.body.append(ghost);
        setTimeout(() => ghost.remove(), 170);
      });
    };
  }, [ref, className]);
}
