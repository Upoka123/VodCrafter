import { create } from "zustand";
import { on, rpc } from "../lib/api";
import { clipEnd, keyed, PROPS } from "../lib/eval";
import { clamp } from "../lib/format";
import { toast } from "../lib/store";
import type { Clip, Edit, EffectSpec, Media, Op, Project, TextStyle, Timeline, Track, Us, Value } from "../lib/types";
import type { Player } from "../preview/player";

export type Payload =
  | { kind: "media"; media: string; in?: Us; duration?: Us; name: string }
  | { kind: "effect" | "transition"; id: string; name: string }
  | { kind: "clip"; clip: Omit<Clip, "id" | "start">; name: string };

interface State {
  project: Project | null;
  error: string | null;
  /** What the views show: the saved timeline, or an unfinished gesture on top of it. */
  tl: Timeline | null;
  media: Map<string, Media>;
  specs: Map<string, EffectSpec>;
  selection: string[];
  playing: boolean;
  saving: number;
  tool: "select" | "razor";
  snapping: boolean;
  range: [Us, Us] | null;
  dragging: { payload: Payload; x: number; y: number } | null;
  dialog: "export" | "check" | "keys" | null;
}

export const useEditor = create<State>(() => ({ project: null, error: null, tl: null, media: new Map(), specs: new Map(), selection: [], playing: false, saving: 0, tool: "select", snapping: true, range: null, dragging: null, dialog: null }));
const get = useEditor.getState;
const set = useEditor.setState;

/** The playhead changes on every frame, so it lives outside the main state. */
export const useClock = create<{ t: Us }>(() => ({ t: 0 }));
export const player: { current: Player | null } = { current: null };

export const seek = (t: Us) => {
  const v = Math.max(0, Math.round(t));
  useClock.setState({ t: v });
  player.current?.seek(v);
};
export const now = () => useClock.getState().t;
export const toggle = () => (get().playing ? player.current?.pause() : player.current?.play());

export const fps = (tl: Timeline) => tl.fps_num / tl.fps_den;
export const frame = (tl: Timeline) => 1e6 / fps(tl);
export const snapFrame = (tl: Timeline, t: Us) => Math.round(Math.round(t / frame(tl)) * frame(tl));
export const total = (tl: Timeline) => Math.max(0, ...tl.tracks.flatMap((t) => t.clips.map(clipEnd)));

export function findClip(tl: Timeline | null, id: string | undefined): { clip: Clip; track: Track } | null {
  if (id) for (const track of tl?.tracks ?? []) for (const clip of track.clips) if (clip.id === id) return { clip, track };
  return null;
}
export const selected = (s: Pick<State, "tl" | "selection">) => s.selection.map((id) => findClip(s.tl, id)).filter((x): x is { clip: Clip; track: Track } => !!x);

function show(p: Project) {
  const ids = new Set(p.timeline.tracks.flatMap((t) => t.clips.map((c) => c.id)));
  set((s) => ({ project: p, tl: p.timeline, selection: s.selection.filter((id) => ids.has(id)), error: null }));
}

export async function open(id: string): Promise<() => void> {
  set({ project: null, tl: null, error: null, selection: [], playing: false, range: null, dialog: null, tool: "select" });
  useClock.setState({ t: 0 });
  const loadMedia = async () => {
    const list = await rpc<Media[]>("media.list");
    set({ media: new Map(list.map((m) => [m.id, m])) });
  };
  const load = async () => show(await rpc<Project>("projects.get", { id }));
  try {
    const [, , specs] = await Promise.all([load(), loadMedia(), rpc<EffectSpec[]>("effects.list")]);
    set({ specs: new Map(specs.map((s) => [s.id, s])) });
  } catch (e) {
    set({ error: (e as Error).message });
  }
  const offs = [
    on("project", (ref) => {
      // Our own edits also arrive here; anything newer came from the assistant or another program.
      if ((ref && ref !== id) || get().saving) return;
      void rpc<Project>("projects.get", { id }).then((p) => {
        const cur = get().project;
        if (cur && !get().saving && (p.revision !== cur.revision || p.name !== cur.name || p.can_undo !== cur.can_undo || p.can_redo !== cur.can_redo)) show(p);
      }, () => {});
    }),
    on("media", () => void loadMedia().catch(() => {})),
  ];
  return () => offs.forEach((f) => f());
}

let queue: Promise<unknown> = Promise.resolve();
function enqueue(run: () => Promise<Edit>): Promise<Edit | null> {
  set((s) => ({ saving: s.saving + 1 }));
  const r = queue.then(run).then(
    (e) => {
      set((s) => ({ saving: s.saving - 1 }));
      const p = get().project;
      if (p) show({ ...p, revision: e.revision, can_undo: e.can_undo, can_redo: e.can_redo, timeline: e.timeline });
      return e;
    },
    (e: Error) => {
      set((s) => ({ saving: s.saving - 1, tl: s.project?.timeline ?? null }));
      toast(e.message, "error");
      return null;
    },
  );
  queue = r;
  return r;
}

/** Applies operations as one undoable step. */
export function edit(label: string, ops: Op[]): Promise<Edit | null> {
  const id = get().project?.id;
  if (!id || !ops.length) return Promise.resolve(null);
  return enqueue(() => rpc<Edit>("projects.edit", { id, label, ops }));
}
export function undo(redo = false) {
  const p = get().project;
  if (!p || !(redo ? p.can_redo : p.can_undo)) return;
  void enqueue(() => rpc<Edit>("projects.undo", { id: p.id, redo })).then((e) => e && toast(`${redo ? "Redid" : "Undid"}: ${e.label}`));
}

/** Shows changed clips without saving them, while a slider or handle is being dragged. */
export function draft(ids: string[], change: (c: Clip) => Clip) {
  const base = get().project?.timeline;
  if (!base) return;
  const want = new Set(ids);
  set({ tl: { ...base, tracks: base.tracks.map((t) => (t.clips.some((c) => want.has(c.id)) ? { ...t, clips: t.clips.map((c) => (want.has(c.id) ? change(c) : c)) } : t)) } });
}

/** Writes a value the way the server will: as a key at the playhead when the property is animated. */
export function withValue(v: Value | undefined, t: Us, x: number): Value {
  if (!keyed(v)) return x;
  const k = v.k.filter((k) => Math.abs(k.t - t) > 8000);
  const e = v.k.find((k) => Math.abs(k.t - t) <= 8000)?.e ?? "in_out";
  return { k: [...k, { t, v: x, e }].sort((a, b) => a.t - b.t) };
}

export const local = (c: Clip) => clamp(now() - c.start, 0, c.duration);

export function draftProp(ids: string[], values: Record<string, number>) {
  draft(ids, (c) => {
    const props = { ...c.props };
    for (const [k, v] of Object.entries(values)) props[k] = withValue(props[k], local(c), v);
    return { ...c, props };
  });
}
export function commitProp(ids: string[], values: Record<string, number>, label?: string) {
  const ops: Op[] = [];
  for (const id of ids) {
    const c = findClip(get().project?.timeline ?? null, id)?.clip;
    if (!c) continue;
    for (const [prop, v] of Object.entries(values)) {
      const cur = c.props?.[prop];
      if (keyed(cur)) {
        const next = withValue(cur, local(c), v) as { k: { t: Us; v: number }[] };
        ops.push({ op: "set_prop", clips: [id], prop, value: next });
      } else ops.push({ op: "set_prop", clips: [id], prop, value: v });
    }
  }
  return edit(label ?? `Change ${Object.keys(values).map((k) => (PROPS[k]?.name ?? k).toLowerCase()).join(", ")}`, ops);
}

export const TEXT_STYLE: TextStyle = { font: "Segoe UI", size: 96, weight: 800, italic: false, color: "#ffffff", stroke_color: "#000000", stroke_width: 6, shadow_color: "#000000a0", shadow_x: 0, shadow_y: 4, shadow_blur: 10, bg_color: "", bg_pad: 18, bg_radius: 12, align: "center", line_height: 1.15, letter_spacing: 0, max_width: 0.86, uppercase: false, reveal: "none", highlight_color: "#ffd23f" };

/** Clip for a payload dropped at `start`, or null when it changes existing clips instead. */
export function clipFor(p: Payload, start: Us): Clip | null {
  if (p.kind === "clip") return { ...p.clip, id: "", start };
  if (p.kind !== "media") return null;
  const m = get().media.get(p.media);
  if (!m) return null;
  const from = p.in ?? 0;
  const duration = p.duration ?? (m.kind === "image" ? 5e6 : m.duration - from);
  return { id: "", name: p.name, start, duration: Math.round(duration), source: { type: "media", media: p.media, in: Math.round(from) } };
}

/** Adds at the playhead (clips) or to the selection (effects). */
export async function insert(p: Payload) {
  const s = get();
  if (p.kind === "effect" || p.kind === "transition") {
    const clips = selected(s).filter((x) => x.track.kind !== "audio").map((x) => x.clip.id);
    if (!clips.length) return toast(p.kind === "effect" ? "Select a clip first, then choose the effect." : "Select the clip that should start with this transition.");
    await edit(`Add ${p.name}`, p.kind === "effect" ? [{ op: "add_effect", clips, kind: p.id }] : clips.map((clip) => ({ op: "set_transition", clip, edge: "start", kind: p.id })));
    return;
  }
  const clip = clipFor(p, now());
  if (!clip) return;
  const r = await edit(`Add ${p.name}`, [{ op: "add_clip", clip }]);
  if (r?.created[0]) set({ selection: [r.created[0]] });
}

/** Starts dragging something from a panel towards the timeline. */
export function startDrag(e: React.PointerEvent, payload: Payload) {
  if (e.button !== 0) return;
  const from = { x: e.clientX, y: e.clientY };
  let live = false;
  const move = (ev: PointerEvent) => {
    if (!live && Math.hypot(ev.clientX - from.x, ev.clientY - from.y) < 5) return;
    live = true;
    set({ dragging: { payload, x: ev.clientX, y: ev.clientY } });
  };
  const stop = (ev: Event) => {
    removeEventListener("pointermove", move);
    removeEventListener("pointerup", stop);
    removeEventListener("pointercancel", stop);
    removeEventListener("keydown", esc, true);
    if (!live) return;
    if (ev.type === "pointerup") dropHandler.current?.(payload, (ev as PointerEvent).clientX, (ev as PointerEvent).clientY);
    set({ dragging: null });
    // The click that follows a drag must not also insert at the playhead.
    addEventListener("click", (c) => c.stopPropagation(), { capture: true, once: true });
  };
  const esc = (k: KeyboardEvent) => {
    if (k.key !== "Escape") return;
    k.stopPropagation();
    stop(k);
  };
  addEventListener("pointermove", move);
  addEventListener("pointerup", stop);
  addEventListener("pointercancel", stop);
  addEventListener("keydown", esc, true);
}
export const dropHandler: { current: ((p: Payload, x: number, y: number) => void) | null } = { current: null };

let clipboard: Clip[] = [];
export const actions = {
  split() {
    const s = get();
    const t = snapFrame(s.tl!, now());
    const under = (x: { clip: Clip }) => t > x.clip.start && t < clipEnd(x.clip);
    const sel = selected(s).filter(under);
    const clips = (sel.length ? sel.map((x) => x.clip) : s.tl!.tracks.filter((k) => !k.locked).flatMap((k) => k.clips).filter((clip) => under({ clip }))).map((c) => c.id);
    if (clips.length) void edit("Split", [{ op: "split_clips", at: t, clips }]);
  },
  remove(ripple = false) {
    const s = get();
    if (s.range && !s.selection.length) {
      void edit("Cut range", [{ op: "cut_range", start: s.range[0], end: s.range[1], ripple: true }]);
      set({ range: null });
      return;
    }
    if (s.selection.length) void edit(ripple ? "Ripple delete" : "Delete", [{ op: "remove_clips", clips: s.selection, ripple }]);
  },
  async duplicate() {
    const clips = get().selection;
    const r = clips.length ? await edit("Duplicate", [{ op: "duplicate_clips", clips }]) : null;
    if (r) set({ selection: r.created.filter((id) => findClip(r.timeline, id)) });
  },
  copy() {
    clipboard = selected(get()).map((x) => structuredClone(x.clip));
    if (clipboard.length) toast(clipboard.length === 1 ? "Clip copied" : `${clipboard.length} clips copied`);
  },
  async paste() {
    if (!clipboard.length) return;
    const first = Math.min(...clipboard.map((c) => c.start));
    const r = await edit("Paste", clipboard.map((c) => ({ op: "add_clip", clip: { ...c, id: "", start: now() + c.start - first, effects: c.effects?.map((e) => ({ ...e, id: crypto.randomUUID().slice(0, 8) })) } })));
    if (r) set({ selection: r.created });
  },
  trimTo(edge: "start" | "end") {
    const s = get();
    const t = snapFrame(s.tl!, now());
    const hit = selected(s).filter((x) => t > x.clip.start && t < clipEnd(x.clip));
    if (hit.length) void edit("Trim to playhead", hit.map((x) => ({ op: "trim_clip", clip: x.clip.id, edge, to: t, ripple: true })));
  },
  marker() {
    void edit("Add marker", [{ op: "add_marker", t: now(), label: "" }]);
  },
  selectAll() {
    set({ selection: get().tl!.tracks.filter((t) => !t.locked).flatMap((t) => t.clips.map((c) => c.id)) });
  },
  jump(dir: 1 | -1) {
    const tl = get().tl!;
    const t = now();
    const points = [0, ...tl.tracks.filter((k) => k.kind !== "text").flatMap((k) => k.clips.flatMap((c) => [c.start, clipEnd(c)])), ...tl.markers.map((m) => m.t)].sort((a, b) => a - b);
    const next = dir > 0 ? points.find((p) => p > t + 1000) : points.findLast((p) => p < t - 1000);
    if (next !== undefined) seek(next);
  },
  mark(edge: 0 | 1) {
    const end = total(get().tl!);
    const [a, b] = get().range ?? [0, end];
    const t = now();
    const r: [Us, Us] = edge ? [Math.min(a, t), t] : [t, Math.max(b, t)];
    set({ range: r[1] - r[0] > 1000 ? r : null });
  },
};
