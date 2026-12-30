import type { Us } from "./types";

export const SEC = 1_000_000;

export function clock(t: Us): string {
  const s = Math.max(0, Math.floor(t / SEC));
  const h = Math.floor(s / 3600);
  const mm = Math.floor(s / 60) % 60;
  const ss = String(s % 60).padStart(2, "0");
  return h ? `${h}:${String(mm).padStart(2, "0")}:${ss}` : `${mm}:${ss}`;
}

export function timecode(t: Us, fps: number): string {
  const f = Math.floor((Math.max(0, t) / SEC) * fps + 1e-4);
  const r = Math.round(fps);
  const s = Math.floor(f / r);
  const p = (n: number) => String(n).padStart(2, "0");
  return `${p(Math.floor(s / 3600))}:${p(Math.floor(s / 60) % 60)}:${p(s % 60)}:${p(f % r)}`;
}

export function length(t: Us): string {
  const s = Math.round(t / SEC);
  if (t < 9.95 * SEC) return `${Number((t / SEC).toFixed(1))} s`;
  if (s < 60) return `${s} s`;
  if (s < 3600) return `${Math.floor(s / 60)} min${s % 60 && s < 600 ? ` ${s % 60} s` : ""}`;
  return `${Math.floor(s / 3600)} h ${Math.floor(s / 60) % 60} min`;
}

export function bytes(n: number): string {
  return n > 1e9 ? `${(n / 1e9).toFixed(1)} GB` : n > 1e6 ? `${(n / 1e6).toFixed(0)} MB` : `${Math.ceil(n / 1e3)} KB`;
}

export function ago(ms: number): string {
  const s = (Date.now() - ms) / 1000;
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
  if (s < 86400 * 7) return `${Math.floor(s / 86400)} d ago`;
  return new Date(ms).toLocaleDateString();
}

/** A moment as people say it: "today 18:00", "Fri, Jan 2, 18:00". */
export function when(ms: number): string {
  const d = new Date(ms);
  const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const away = Math.round((day(d) - day(new Date())) / 864e5);
  const time = d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  const name = away === 0 ? "today" : away === 1 ? "tomorrow" : away === -1 ? "yesterday" : d.toLocaleDateString("en", { weekday: "short", month: "short", day: "numeric" });
  return `${name} ${time}`;
}

export const clamp = (v: number, a: number, b: number) => Math.min(b, Math.max(a, v));
/** Base classes with those left out that `extra` sets itself, so the result does not depend on stylesheet order. */
export function over(base: string, extra?: string): string {
  if (!extra) return base;
  const kind = (c: string) => (c.includes(":") ? c : (c.match(/^(h|w|px|bg|text|rounded)-/)?.[0] ?? (/^border-(line|transparent)$/.test(c) ? "border-color" : c)));
  const set = new Set(extra.split(" ").map(kind));
  return `${base.split(" ").filter((c) => !set.has(kind(c))).join(" ")} ${extra}`;
}
export const cx = (...c: (string | false | null | undefined)[]) => c.filter(Boolean).join(" ");
