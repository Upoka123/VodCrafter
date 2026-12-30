// Mirror of crates/core/src/timeline/eval.rs; eval.test.ts compares both against golden.json.
import type { AnimKind, Clip, Ease, Fit, Keyframe, Value } from "./types";

export const PROPS: Record<string, { name: string; default: number; min: number; max: number }> = {
  x: { name: "Position X", default: 0, min: -3, max: 3 },
  y: { name: "Position Y", default: 0, min: -3, max: 3 },
  scale: { name: "Scale", default: 1, min: 0, max: 20 },
  rotation: { name: "Rotation", default: 0, min: -3600, max: 3600 },
  opacity: { name: "Opacity", default: 1, min: 0, max: 1 },
  crop_l: { name: "Left", default: 0, min: 0, max: 0.99 },
  crop_t: { name: "Top", default: 0, min: 0, max: 0.99 },
  crop_r: { name: "Right", default: 0, min: 0, max: 0.99 },
  crop_b: { name: "Bottom", default: 0, min: 0, max: 0.99 },
  volume: { name: "Volume", default: 1, min: 0, max: 8 },
  pan: { name: "Pan", default: 0, min: -1, max: 1 },
  speed: { name: "Speed", default: 1, min: 0.1, max: 16 },
};

export function ease(e: Ease, v: number): number {
  const x = Math.min(1, Math.max(0, v));
  switch (e) {
    case "hold":
      return 0;
    case "in":
      return x * x * x;
    case "out":
      return 1 - (1 - x) ** 3;
    case "in_out":
      return x < 0.5 ? 4 * x * x * x : 1 - (-2 * x + 2) ** 3 / 2;
    case "back":
      return 1 + 2.70158 * (x - 1) ** 3 + 1.70158 * (x - 1) ** 2;
    default:
      return x;
  }
}

export function evalKeys(k: Keyframe[], t: number): number {
  if (!k.length) return 0;
  if (t <= k[0].t) return k[0].v;
  for (let i = 1; i < k.length; i++) {
    const [a, b] = [k[i - 1], k[i]];
    if (t < b.t) return a.v + (b.v - a.v) * ease(a.e ?? "linear", (t - a.t) / Math.max(1, b.t - a.t));
  }
  return k[k.length - 1].v;
}

export const keyed = (v: Value | undefined): v is { k: Keyframe[] } => typeof v === "object" && v !== null;

export function num(v: Value | undefined, t: number): number | undefined {
  if (typeof v === "number") return v;
  if (typeof v === "boolean") return v ? 1 : 0;
  if (keyed(v)) return evalKeys(v.k, t);
  return undefined;
}

export const prop = (c: Clip, id: string, t: number): number => num(c.props?.[id], t) ?? PROPS[id]?.default ?? 0;
export const clipEnd = (c: Clip) => c.start + c.duration;

export function sourceOffset(c: Clip, t: number): number {
  const s = c.props?.speed;
  if (!keyed(s)) return Math.round(t * (s === undefined ? 1 : Math.max(0.05, Number(s))));
  const points = [0, ...s.k.map((k) => k.t).filter((x) => x > 0 && x < t), t];
  let total = 0;
  for (let i = 1; i < points.length; i++) {
    const [a, b, n] = [points[i - 1], points[i], 8];
    if (b <= a) continue;
    const h = (b - a) / n;
    let acc = 0;
    for (let j = 0; j <= n; j++) {
      const at = j === n ? b - 1 : a + Math.trunc(h * j);
      acc += (j === 0 || j === n ? 1 : j % 2 ? 4 : 2) * Math.max(0.05, evalKeys(s.k, at));
    }
    total += (acc * h) / 3;
  }
  return Math.round(total);
}

export interface Pose {
  x: number;
  y: number;
  scale: number;
  rotation: number;
  opacity: number;
}

function animate(p: Pose, kind: AnimKind, x: number) {
  const e = ease("out", x);
  p.opacity *= e;
  if (kind === "pop") p.scale *= 0.6 + 0.4 * ease("back", x);
  if (kind === "slide_up") p.y += 0.08 * (1 - e);
  if (kind === "slide_down") p.y -= 0.08 * (1 - e);
  if (kind === "slide_left") p.x += 0.08 * (1 - e);
  if (kind === "slide_right") p.x -= 0.08 * (1 - e);
  if (kind === "zoom") p.scale *= 1 + 0.5 * (1 - e);
  if (kind === "spin") p.rotation -= 90 * (1 - e);
}

export function pose(c: Clip, t: number): Pose {
  const p: Pose = { x: prop(c, "x", t), y: prop(c, "y", t), scale: prop(c, "scale", t), rotation: prop(c, "rotation", t), opacity: Math.min(1, Math.max(0, prop(c, "opacity", t))) };
  if (c.anim_in && t < c.anim_in.duration) animate(p, c.anim_in.kind, t / Math.max(1, c.anim_in.duration));
  const left = c.duration - t;
  if (c.anim_out && left < c.anim_out.duration) animate(p, c.anim_out.kind, left / Math.max(1, c.anim_out.duration));
  return p;
}

export function gain(c: Clip, t: number): number {
  if (c.muted || c.disabled) return 0;
  let g = prop(c, "volume", t);
  if (c.fade_in && t < c.fade_in) g *= t / c.fade_in;
  const left = c.duration - t;
  if (c.fade_out && left < c.fade_out) g *= Math.max(0, left / c.fade_out);
  return g;
}

export function textState(c: Clip, t: number): number {
  if (c.source.type !== "text") return -1;
  const { text, style, words } = c.source;
  if (style.reveal === "none") return -1;
  if (style.reveal === "typewriter") {
    const n = [...text].length;
    const span = Math.max(1, Math.min(c.duration * 0.6, n * 45000));
    return Math.min(n, Math.max(0, Math.ceil((t / span) * n)));
  }
  let at = -1;
  (words ?? []).forEach((w, i) => {
    if (w.t <= t) at = i;
  });
  return at;
}

type Row = [number, number, number];
export function inverseTransform(cw: number, ch: number, bw: number, bh: number, p: Pose): [Row, Row] {
  const w = Math.max(1e-6, bw * p.scale);
  const h = Math.max(1e-6, bh * p.scale);
  const cx = cw * (0.5 + p.x);
  const cy = ch * (0.5 + p.y);
  const a = (p.rotation * Math.PI) / 180;
  const [s, c] = [Math.sin(a), Math.cos(a)];
  return [
    [c / w, s / w, 0.5 - (c * cx + s * cy) / w],
    [-s / h, c / h, 0.5 - (-s * cx + c * cy) / h],
  ];
}

export function fittedSize(cw: number, ch: number, sw: number, sh: number, fit: Fit = "contain"): [number, number] {
  if (fit === "stretch") return [cw, ch];
  const [sx, sy] = [cw / Math.max(1, sw), ch / Math.max(1, sh)];
  const s = fit === "cover" ? Math.max(sx, sy) : Math.min(sx, sy);
  return [sw * s, sh * s];
}
