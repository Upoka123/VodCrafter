import { AudioLines, Captions, Eye, EyeOff, Film, Headphones, Lock, LockOpen, Magnet, MousePointer2, Plus, Scissors, Volume2, VolumeX, ZoomIn, ZoomOut } from "lucide-react";
import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { url } from "../lib/api";
import { clipEnd, keyed, sourceOffset } from "../lib/eval";
import { clamp, clock, cx, SEC } from "../lib/format";
import type { Clip, Media, Op, Timeline as Doc, Track, Us } from "../lib/types";
import { IconButton, type MenuItem, Scrub, TextInput, useMenu } from "../ui/kit";
import { actions, clipFor, dropHandler, edit, findClip, frame, now, type Payload, seek, selected, snapFrame, total, useClock, useEditor } from "./state";

const HEAD = 184;
const RULER = 26;
const HEIGHT = { video: 58, text: 30, audio: 46 };
const ICON = { video: Film, text: Captions, audio: AudioLines };

type Gesture =
  | { kind: "move"; ids: string[]; dt: Us; rows: number; insert: boolean }
  | { kind: "trim"; id: string; edge: "start" | "end"; to: Us }
  | { kind: "fade"; id: string; edge: "in" | "out"; v: Us }
  | { kind: "marquee"; x0: number; y0: number; x1: number; y1: number };

/** Rows from top to bottom: the front-most picture first, sound last. */
export const rowsOf = (tl: Doc): Track[] => [...tl.tracks.filter((t) => t.kind !== "audio").reverse(), ...tl.tracks.filter((t) => t.kind === "audio")];

const waves = new Map<string, Promise<Uint8Array | null>>();
function wave(id: string): Promise<Uint8Array | null> {
  let w = waves.get(id);
  if (!w) {
    w = fetch(url.wave(id)).then(async (r) => (r.ok ? new Uint8Array(await r.arrayBuffer()) : null), () => null);
    waves.set(id, w);
    // Not computed yet: ask again later.
    void w.then((x) => x || setTimeout(() => waves.delete(id), 5000));
  }
  return w;
}

function Wave({ clip, media, x0, x1, pps, height }: { clip: Clip; media: string; x0: number; x1: number; pps: number; height: number }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const [peaks, set] = useState<Uint8Array | null>(null);
  useEffect(() => {
    let live = true;
    let timer = 0;
    const load = () =>
      void wave(media).then((p) => {
        if (!live) return;
        if (p) set(p);
        else timer = window.setTimeout(load, 6000);
      });
    load();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [media]);
  const w = Math.max(1, Math.ceil(x1 - x0));
  const src = clip.source.type === "media" ? clip.source.in : 0;
  const speed = clip.props?.speed;
  const vol = clip.props?.volume;
  const g = clip.muted ? 0 : typeof vol === "number" ? vol : 1;
  useLayoutEffect(() => {
    const c = ref.current;
    if (!c || !peaks) return;
    const dpr = devicePixelRatio;
    c.width = w * dpr;
    c.height = height * dpr;
    const d = c.getContext("2d")!;
    d.scale(dpr, dpr);
    d.fillStyle = getComputedStyle(c).color;
    const ramp = keyed(speed);
    const s = ramp ? 1 : Number(speed ?? 1);
    const at = (x: number) => {
      const t = ((x0 + x) / pps) * SEC;
      return ((src + (ramp ? sourceOffset(clip, t) : t * s)) / SEC) * 50;
    };
    let a = at(0);
    for (let x = 0; x < w; x++) {
      const b = at(x + 1);
      let p = 0;
      for (let i = Math.floor(a); i <= Math.floor(b); i++) p = Math.max(p, peaks[i] ?? 0);
      a = b;
      const h = Math.max(1, Math.min(1, (p / 255) * g) * (height - 2));
      d.fillRect(x, height - h, 1, h);
    }
  }, [peaks, w, x0, pps, src, speed, g, height, clip]);
  return <canvas ref={ref} style={{ left: x0, width: w, height }} className="pointer-events-none absolute bottom-0" />;
}

function Strip({ clip, m, x0, x1, pps }: { clip: Clip; m: Media; x0: number; x1: number; pps: number }) {
  const w = 74;
  const src = clip.source.type === "media" ? clip.source.in : 0;
  const cells = [];
  for (let i = Math.floor(x0 / w); i * w < x1; i++) {
    const t = Math.min(((i * w) / pps) * SEC, clip.duration);
    // Rounded times let neighbouring zoom levels share pictures.
    const q = Math.max(SEC, 2 ** Math.round(Math.log2((w / pps) * SEC)));
    const at = m.kind === "image" ? 0 : clamp(Math.round((src + sourceOffset(clip, t)) / q) * q, src, m.duration);
    cells.push(<img key={i} src={url.thumb(m.id, at, 90)} alt="" loading="lazy" decoding="async" draggable={false} style={{ left: i * w, width: w }} className="absolute top-0 h-full object-cover opacity-85" />);
  }
  return <>{cells}</>;
}

const Item = memo(function Item({ clip, track, m, x, w, view, pps, on, dim }: { clip: Clip; track: Track; m?: Media; x: number; w: number; view: [number, number]; pps: number; on: boolean; dim: boolean }) {
  const h = HEIGHT[track.kind] - 4;
  const [x0, x1] = [clamp(view[0] - x, 0, w), clamp(view[1] - x, 0, w)];
  const text = clip.source.type === "text" ? clip.source.text : clip.name;
  const sound = clip.source.type === "media" && m && m.probe.audio.length > 0;
  const tone = track.kind === "audio" ? "bg-audio text-audio-ink" : clip.source.type === "text" ? "bg-textclip text-textclip-ink" : clip.source.type === "media" ? "bg-video text-video-ink" : "bg-shape text-text";
  const keys = on ? [...Object.values(clip.props ?? {}), ...(clip.effects ?? []).flatMap((e) => Object.values(e.params ?? {}))].flatMap((v) => (keyed(v) ? v.k.map((k) => k.t) : [])) : [];
  const px = (t: Us) => (t / SEC) * pps;
  return (
    <div data-clip={clip.id} title={w < 60 ? text : undefined} style={{ left: x, width: Math.max(2, w - 1), height: h }} className={cx("absolute top-[2px] overflow-hidden rounded-sm", tone, on && "z-10 outline-2 -outline-offset-1 outline-mark", (dim || clip.disabled) && "opacity-40")}>
      {track.kind === "video" && m?.probe.video && w > 24 && <Strip clip={clip} m={m} x0={x0} x1={x1} pps={pps} />}
      {sound && w > 6 && (
        <div className={cx("absolute inset-x-0 bottom-0", track.kind === "video" ? "bg-black/55 text-white/85" : "")} style={{ height: track.kind === "video" ? 18 : h - 16 }}>
          <Wave clip={clip} media={m.id} x0={x0} x1={x1} pps={pps} height={track.kind === "video" ? 18 : h - 16} />
        </div>
      )}
      {w > 26 && (
        <span style={{ marginLeft: x0 }} className={cx("pointer-events-none relative block w-fit max-w-full truncate px-1.5 text-xs leading-[17px]", track.kind === "video" && m?.probe.video && "rounded-br-sm bg-black/60 text-white", clip.source.type === "text" && "leading-[26px]")}>
          {clip.muted && sound && "Muted · "}
          {text}
        </span>
      )}
      {[clip.transition_in && { l: 0, d: clip.transition_in.duration }, clip.transition_out && { l: w - px(clip.transition_out.duration), d: clip.transition_out.duration }].map(
        (t, i) => t && <span key={i} style={{ left: t.l, width: Math.max(3, px(t.d)), background: "repeating-linear-gradient(135deg, var(--mark) 0 2px, transparent 2px 6px)" }} className="pointer-events-none absolute inset-y-0 opacity-80" />,
      )}
      {sound && w > 30 && (
        <>
          {!!clip.fade_in && <svg className="pointer-events-none absolute top-0 left-0" width={px(clip.fade_in)} height={h} preserveAspectRatio="none" viewBox="0 0 1 1"><path d="M0 0H1L0 1Z" fill="#000" opacity=".5" /></svg>}
          {!!clip.fade_out && <svg className="pointer-events-none absolute top-0 right-0" width={px(clip.fade_out)} height={h} preserveAspectRatio="none" viewBox="0 0 1 1"><path d="M0 0H1V1Z" fill="#000" opacity=".5" /></svg>}
          {on && <span data-fade="in" title="Drag to fade in" style={{ left: clamp(px(clip.fade_in ?? 0), 4, w - 12) }} className="absolute top-0.5 h-2.5 w-2 cursor-ew-resize rounded-b-sm bg-white shadow" />}
          {on && <span data-fade="out" title="Drag to fade out" style={{ right: clamp(px(clip.fade_out ?? 0), 4, w - 12) }} className="absolute top-0.5 h-2.5 w-2 cursor-ew-resize rounded-b-sm bg-white shadow" />}
        </>
      )}
      {keys.map((t, i) => (
        <span key={i} style={{ left: px(t) - 3 }} className="pointer-events-none absolute bottom-1 h-1.5 w-1.5 rotate-45 bg-mark" />
      ))}
      {w > 14 && <span data-edge="start" className="absolute inset-y-0 left-0 w-1.5 cursor-ew-resize hover:bg-mark" />}
      {w > 14 && <span data-edge="end" className="absolute inset-y-0 right-0 w-1.5 cursor-ew-resize hover:bg-mark" />}
    </div>
  );
});

function Head({ track }: { track: Track }) {
  const [name, setName] = useState(false);
  const menu = useMenu();
  const patch = (label: string, p: object) => void edit(label, [{ op: "update_track", track: track.id, patch: p }]);
  const index = useEditor.getState().tl!.tracks.findIndex((t) => t.id === track.id);
  const up = track.kind === "audio" ? -1 : 1;
  const Icon = ICON[track.kind];
  const items: MenuItem[] = [
    { label: "Rename", run: () => setName(true) },
    { label: "Move up", run: () => void edit("Move track", [{ op: "move_track", track: track.id, index: clamp(index + up, 0, 99) }]) },
    { label: "Move down", run: () => void edit("Move track", [{ op: "move_track", track: track.id, index: clamp(index - up, 0, 99) }]) },
    { label: "Close gaps", disabled: track.locked, run: () => void edit("Close gaps", [{ op: "close_gaps", track: track.id }]) },
    { label: "Select everything on it", run: () => useEditor.setState({ selection: track.clips.map((c) => c.id) }) },
    "-",
    { label: "Delete track", danger: true, disabled: track.locked, run: () => void edit("Delete track", [{ op: "remove_track", track: track.id }]) },
  ];
  return (
    <div style={{ height: HEIGHT[track.kind], width: HEAD }} onContextMenu={(e) => menu.open(e, items)} onDoubleClick={() => setName(true)} className="sticky left-0 z-20 flex shrink-0 items-center gap-1 border-r border-b border-line bg-panel pr-1 pl-2">
      <Icon size={13} className="shrink-0 text-faint" aria-hidden />
      {name ? (
        <TextInput
          autoFocus
          aria-label="Track name"
          value={track.name}
          commit={(v) => v.trim() && patch("Rename track", { name: v.trim() })}
          onKeyDown={(e) => e.stopPropagation()}
          onBlurCapture={() => setTimeout(() => setName(false))}
          className="h-6 px-1"
        />
      ) : (
        <span className="min-w-0 flex-1 truncate text-xs">{track.name}</span>
      )}
      {track.kind !== "text" && <IconButton size={13} className={cx("h-6 w-6", track.muted && "text-danger")} icon={track.muted ? VolumeX : Volume2} label={track.muted ? "Unmute track" : "Mute track"} active={track.muted} onClick={() => patch(track.muted ? "Unmute track" : "Mute track", { muted: !track.muted })} />}
      {track.kind === "audio" ? (
        <IconButton size={13} className="h-6 w-6" icon={Headphones} label={track.solo ? "Hear all tracks" : "Hear only this track"} active={track.solo} onClick={() => patch("Solo track", { solo: !track.solo })} />
      ) : (
        <IconButton size={13} className="h-6 w-6" icon={track.hidden ? EyeOff : Eye} label={track.hidden ? "Show track" : "Hide track"} active={track.hidden} onClick={() => patch(track.hidden ? "Show track" : "Hide track", { hidden: !track.hidden })} />
      )}
      <IconButton size={13} className="h-6 w-6" icon={track.locked ? Lock : LockOpen} label={track.locked ? "Unlock track" : "Lock track"} active={track.locked} onClick={() => patch(track.locked ? "Unlock track" : "Lock track", { locked: !track.locked })} />
      {menu.node}
    </div>
  );
}

function Playhead({ pps, height, scroller }: { pps: number; height: number; scroller: React.RefObject<HTMLDivElement | null> }) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const place = (t: Us) => {
      const x = (t / SEC) * pps;
      ref.current!.style.transform = `translateX(${x}px)`;
      const s = scroller.current;
      if (!s || !useEditor.getState().playing) return;
      const w = s.clientWidth - HEAD;
      if (x > s.scrollLeft + w * 0.94 || x < s.scrollLeft) s.scrollLeft = Math.max(0, x - w * 0.1);
    };
    place(now());
    return useClock.subscribe((s) => place(s.t));
  }, [pps, scroller]);
  return (
    <div ref={ref} style={{ left: HEAD, height }} className="pointer-events-none absolute top-0 z-30 w-0">
      <div className="absolute top-0 -left-px h-full w-[2px] bg-mark" />
      <svg width="13" height="15" className="absolute top-2 -left-[6.5px] fill-mark" aria-hidden>
        <path d="M0 1a1 1 0 0 1 1-1h11a1 1 0 0 1 1 1v8L6.500 15 0 9Z" />
      </svg>
    </div>
  );
}

export function TimelineView() {
  const { tl, media, selection, tool, snapping, range, dragging } = useEditor();
  const doc = tl!;
  const scroller = useRef<HTMLDivElement>(null);
  const [pps, setPps] = useState(0);
  const [view, setView] = useState({ x: 0, w: 1200 });
  const [g, setG] = useState<Gesture | null>(null);
  const gesture = useRef<Gesture | null>(null);
  const [guide, setGuide] = useState<Us | null>(null);
  const menu = useMenu();
  const length = useMemo(() => total(doc), [doc]);
  const rows = useMemo(() => rowsOf(doc), [doc]);
  const tops = useMemo(() => {
    let y = RULER;
    return rows.map((r) => {
      const t = y;
      y += HEIGHT[r.kind];
      return t;
    });
  }, [rows]);
  const height = RULER + rows.reduce((a, r) => a + HEIGHT[r.kind], 0);
  const scale = pps || 60;
  const inner = Math.max(view.w, (length / SEC) * scale + view.w * 0.4);

  const fit = useCallback(() => {
    const s = scroller.current;
    if (!s) return;
    setPps(clamp((s.clientWidth - HEAD - 40) / Math.max(5, length / SEC), 0.05, 400));
    s.scrollLeft = 0;
  }, [length]);
  useLayoutEffect(() => {
    if (!pps) fit();
  }, [pps, fit]);
  useEffect(() => {
    const s = scroller.current!;
    const o = new ResizeObserver(() => setView({ x: s.scrollLeft, w: s.clientWidth - HEAD }));
    o.observe(s);
    return () => o.disconnect();
  }, []);

  const anchor = useRef<{ t: number; px: number } | null>(null);
  const zoom = useCallback(
    (k: number, px?: number) => {
      const s = scroller.current!;
      const at = px ?? clamp((now() / SEC) * scale - s.scrollLeft, 0, s.clientWidth - HEAD);
      anchor.current = { t: (s.scrollLeft + at) / scale, px: at };
      setPps(clamp(scale * k, 0.05, 600));
    },
    [scale],
  );
  useLayoutEffect(() => {
    if (anchor.current) scroller.current!.scrollLeft = anchor.current.t * scale - anchor.current.px;
    anchor.current = null;
  }, [scale]);
  useEffect(() => {
    const s = scroller.current!;
    const wheel = (e: WheelEvent) => {
      if (e.ctrlKey || e.altKey) {
        e.preventDefault();
        zoom(Math.exp(-e.deltaY * 0.0022), clamp(e.clientX - s.getBoundingClientRect().left - HEAD, 0, s.clientWidth));
      } else if (!e.shiftKey && !e.deltaX && s.scrollHeight <= s.clientHeight + 1) {
        e.preventDefault();
        s.scrollLeft += e.deltaY;
      }
    };
    s.addEventListener("wheel", wheel, { passive: false });
    const keys = (e: Event) => {
      const d = (e as CustomEvent<string>).detail;
      if (d === "fit") fit();
      else zoom(d === "in" ? 1.4 : 1 / 1.4);
    };
    addEventListener("timeline-zoom", keys);
    return () => {
      s.removeEventListener("wheel", wheel);
      removeEventListener("timeline-zoom", keys);
    };
  }, [zoom, fit]);

  const time = (clientX: number) => ((clientX - scroller.current!.getBoundingClientRect().left - HEAD + scroller.current!.scrollLeft) / scale) * SEC;
  const yOf = (clientY: number) => clientY - scroller.current!.getBoundingClientRect().top + scroller.current!.scrollTop;
  const rowAt = (clientY: number) => {
    const y = yOf(clientY);
    return tops.findIndex((t, i) => y >= t && y < t + HEIGHT[rows[i].kind]);
  };
  /** Nearest snap target of any of the given times; returns the offset to add. */
  const snap = (times: Us[], skip: string[], playhead = true): Us => {
    if (!useEditor.getState().snapping) return 0;
    const hide = new Set(skip);
    const targets = [0, ...(playhead ? [now()] : []), ...doc.markers.map((m) => m.t), ...(range ?? []), ...doc.tracks.flatMap((t) => t.clips.filter((c) => !hide.has(c.id)).flatMap((c) => [c.start, clipEnd(c)]))];
    let best = (8 / scale) * SEC;
    let off = 0;
    let hit: Us | null = null;
    for (const t of times)
      for (const p of targets)
        if (Math.abs(p - t) < best) {
          best = Math.abs(p - t);
          off = p - t;
          hit = p;
        }
    setGuide(hit);
    return off;
  };
  const update = (x: Gesture | null) => {
    gesture.current = x;
    setG(x);
  };

  const scrub = (e: React.PointerEvent) => {
    if (e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    seek(time(e.clientX));
  };

  const down = (e: React.PointerEvent) => {
    if (e.button !== 0) return;
    const el = e.target as HTMLElement;
    const id = el.closest<HTMLElement>("[data-clip]")?.dataset.clip;
    const hit = findClip(doc, id);
    const [x, y] = [e.clientX, e.clientY];
    const multi = e.ctrlKey || e.shiftKey || e.metaKey;
    const start = time(x);
    if (hit && tool === "razor") {
      const at = snapFrame(doc, start + snap([start], [], true));
      setGuide(null);
      if (!hit.track.locked) void edit("Split", [{ op: "split_clips", at, clips: [hit.clip.id] }]);
      return;
    }
    let sel = selection;
    if (hit) {
      if (multi) sel = selection.includes(hit.clip.id) ? selection.filter((s) => s !== hit.clip.id) : [...selection, hit.clip.id];
      else if (!selection.includes(hit.clip.id)) sel = [hit.clip.id];
      useEditor.setState({ selection: sel });
      if (multi || hit.track.locked) return;
    } else if (!multi) useEditor.setState({ selection: [] });
    const edge = el.dataset.edge as "start" | "end" | undefined;
    const fade = el.dataset.fade as "in" | "out" | undefined;
    const base = multi ? selection : [];
    const moving = sel.filter((s) => !findClip(doc, s)?.track.locked);
    const from = rowAt(y);
    let active = false;
    let last = { x, y, alt: false };
    const s = scroller.current!;
    const left0 = s.scrollLeft;
    const apply = () => {
      const t = time(last.x);
      if (!active && Math.hypot(last.x - x, last.y - y) < 4) return;
      active = true;
      if (hit && fade) {
        const v = fade === "in" ? t - hit.clip.start : clipEnd(hit.clip) - t;
        update({ kind: "fade", id: hit.clip.id, edge: fade, v: Math.round(clamp(v, 0, hit.clip.duration)) });
      } else if (hit && edge) {
        const to = t + snap([t], [hit.clip.id]);
        update({ kind: "trim", id: hit.clip.id, edge, to: snapFrame(doc, limit(hit.clip, hit.track, edge, to, media)) });
      } else if (hit) {
        const clips = moving.map((m) => findClip(doc, m)!.clip);
        const first = Math.min(...clips.map((c) => c.start));
        let dt = Math.max(-first, t - start);
        dt += snap(clips.flatMap((c) => [c.start + dt, clipEnd(c) + dt]), moving);
        dt = snapFrame(doc, first + dt) - first;
        const to = rowAt(last.y);
        const same = to >= 0 && from >= 0 && rows[to].kind === hit.track.kind && !rows[to].locked;
        update({ kind: "move", ids: moving, dt, rows: same ? to - from : 0, insert: last.alt });
      } else {
        const m: Gesture = { kind: "marquee", x0: (start / SEC) * scale, y0: yOf(y) - (scroller.current!.scrollTop - top0), x1: (t / SEC) * scale, y1: yOf(last.y) };
        update(m);
        const [a, b] = [Math.min(m.x0, m.x1), Math.max(m.x0, m.x1)].map((p) => (p / scale) * SEC);
        const [c, d] = [Math.min(m.y0, m.y1), Math.max(m.y0, m.y1)];
        const inside = rows.flatMap((r, i) => (tops[i] < d && tops[i] + HEIGHT[r.kind] > c && !r.locked ? r.clips.filter((k) => k.start < b && clipEnd(k) > a).map((k) => k.id) : []));
        useEditor.setState({ selection: [...new Set([...base, ...inside])] });
      }
    };
    const top0 = s.scrollTop;
    // Keep scrolling while the pointer rests near an edge.
    const auto = setInterval(() => {
      if (!active) return;
      const r = s.getBoundingClientRect();
      const d = last.x > r.right - 30 ? last.x - r.right + 30 : last.x < r.left + HEAD + 20 ? last.x - r.left - HEAD - 20 : 0;
      if (!d) return;
      s.scrollLeft += clamp(d, -40, 40);
      apply();
    }, 30);
    const move = (ev: PointerEvent) => {
      last = { x: ev.clientX, y: ev.clientY, alt: ev.altKey };
      apply();
    };
    const end = (ev: Event) => {
      clearInterval(auto);
      removeEventListener("pointermove", move);
      removeEventListener("pointerup", end);
      removeEventListener("pointercancel", end);
      removeEventListener("keydown", esc, true);
      const f = gesture.current;
      setGuide(null);
      if (ev.type !== "pointerup") {
        s.scrollLeft = left0;
        return update(null);
      }
      if (!active) {
        if (hit && !multi && selection.includes(hit.clip.id)) useEditor.setState({ selection: [hit.clip.id] });
        if (!hit) seek(start);
        return;
      }
      void finish(f).then(() => update(null));
    };
    const esc = (k: KeyboardEvent) => {
      if (k.key !== "Escape") return;
      k.stopPropagation();
      end(k);
    };
    addEventListener("pointermove", move);
    addEventListener("pointerup", end);
    addEventListener("pointercancel", end);
    addEventListener("keydown", esc, true);
  };

  const finish = async (f: Gesture | null) => {
    if (f?.kind === "trim") {
      const c = findClip(doc, f.id)!.clip;
      if (f.to !== (f.edge === "start" ? c.start : clipEnd(c))) await edit("Trim", [{ op: "trim_clip", clip: f.id, edge: f.edge, to: f.to }]);
    } else if (f?.kind === "fade") await edit(f.edge === "in" ? "Fade in" : "Fade out", [{ op: "update_clip", clip: f.id, patch: { [f.edge === "in" ? "fade_in" : "fade_out"]: f.v } }]);
    else if (f?.kind === "move" && f.ids.length && (f.dt || f.rows)) {
      const op: Op = { op: "move_clips", clips: f.ids, delta: f.dt, collision: f.insert ? "insert" : "new_track" };
      if (f.rows) {
        const first = rows.findIndex((r) => r.clips.some((c) => c.id === f.ids[0]));
        const to = rows[clamp(first + f.rows, 0, rows.length - 1)];
        op.track = to.id;
      }
      await edit("Move", [op]);
    }
  };

  // Drops from the panels.
  const target = (p: Payload, x: number, y: number) => {
    const r = scroller.current!.getBoundingClientRect();
    if (x < r.left + HEAD || x > r.right || y < r.top || y > r.bottom) return null;
    const row = rowAt(y);
    const t = Math.max(0, time(x));
    if (p.kind === "effect" || p.kind === "transition") {
      const c = row >= 0 && rows[row].kind !== "audio" ? rows[row].clips.find((c) => t >= c.start && t < clipEnd(c)) : undefined;
      return c ? { clip: c, row, t } : null;
    }
    return { clip: undefined, row, t };
  };
  dropHandler.current = (p, x, y) => {
    const to = target(p, x, y);
    if (!to) return;
    if (p.kind === "effect") void edit(`Add ${p.name}`, [{ op: "add_effect", clips: [to.clip!.id], kind: p.id }]);
    else if (p.kind === "transition") void edit(`Add ${p.name}`, [{ op: "set_transition", clip: to.clip!.id, edge: to.t < to.clip!.start + to.clip!.duration / 2 ? "start" : "end", kind: p.id }]);
    else {
      const clip = clipFor(p, 0);
      if (!clip) return;
      clip.start = Math.round(to.t + snap([to.t, to.t + clip.duration], []));
      setGuide(null);
      const isAudio = p.kind === "media" && !media.get(p.media)?.probe.video;
      const kind = isAudio ? "audio" : p.kind === "clip" && p.clip.source.type !== "solid" ? "text" : "video";
      const row = rows[to.row];
      const track = row && !row.locked && (row.kind === kind || (kind === "video" && row.kind === "audio")) ? row.id : undefined;
      void edit(`Add ${p.name}`, [{ op: "add_clip", clip, track }]).then((r) => r?.created[0] && useEditor.setState({ selection: [r.created[0]] }));
    }
  };
  const over = dragging && target(dragging.payload, dragging.x, dragging.y);
  const ghost = over && !over.clip ? clipFor(dragging.payload, over.t) : null;

  const context = (e: React.MouseEvent) => {
    const id = (e.target as HTMLElement).closest<HTMLElement>("[data-clip]")?.dataset.clip;
    const hit = findClip(doc, id);
    if (!hit) {
      const t = Math.max(0, Math.round(time(e.clientX)));
      return menu.open(e, [
        { label: "Paste", keys: "Ctrl V", run: () => (seek(t), void actions.paste()) },
        { label: "Add marker here", run: () => void edit("Add marker", [{ op: "add_marker", t }]) },
        "-",
        ...(["video", "text", "audio"] as const).map((kind) => ({ label: `Add ${kind} track`, run: () => void edit(`Add ${kind} track`, [{ op: "add_track", kind }]) })),
      ]);
    }
    if (!selection.includes(hit.clip.id)) useEditor.setState({ selection: [hit.clip.id] });
    const list = selected(useEditor.getState());
    const all = (label: string, patch: object) => void edit(label, list.map((x) => ({ op: "update_clip", clip: x.clip.id, patch })));
    const c = hit.clip;
    const withSound = c.source.type === "media" && (media.get(c.source.media)?.probe.audio.length ?? 0) > 0;
    menu.open(e, [
      { label: "Split at playhead", keys: "S", run: actions.split },
      { label: "Copy", keys: "Ctrl C", run: actions.copy },
      { label: "Duplicate", keys: "Ctrl D", run: () => void actions.duplicate() },
      "-",
      ...(withSound ? [{ label: c.muted ? "Unmute" : "Mute", run: () => all(c.muted ? "Unmute" : "Mute", { muted: !c.muted }) }] : []),
      ...(withSound && hit.track.kind === "video" ? [{ label: "Detach audio", run: () => void edit("Detach audio", list.filter((x) => x.track.kind === "video" && x.clip.source.type === "media").map((x) => ({ op: "detach_audio", clip: x.clip.id }))) }] : []),
      { label: c.disabled ? "Turn on" : "Turn off", run: () => all(c.disabled ? "Turn clip on" : "Turn clip off", { disabled: !c.disabled }) },
      "-",
      { label: "Delete", keys: "Del", danger: true, run: () => actions.remove() },
      { label: "Delete and close gap", keys: "Shift Del", danger: true, run: () => actions.remove(true) },
    ]);
  };

  // Shapes the clips for the gesture in progress.
  const shown = (row: number): { clip: Clip; dim: boolean }[] => {
    const track = rows[row];
    let list = track.clips.map((clip) => ({ clip, dim: false }));
    if (g?.kind === "move") {
      const ids = new Set(g.ids);
      list = list.filter((x) => !ids.has(x.clip.id));
      const src = rows[row - g.rows];
      if (src?.kind === track.kind) list.push(...src.clips.filter((c) => ids.has(c.id)).map((c) => ({ clip: { ...c, start: c.start + g.dt }, dim: false })));
    } else if (g?.kind === "trim")
      list = list.map((x) => {
        if (x.clip.id !== g.id) return x;
        const c = x.clip;
        if (g.edge === "end") return { clip: { ...c, duration: g.to - c.start }, dim: false };
        const d = g.to - c.start;
        const source = c.source.type === "media" ? { ...c.source, in: c.source.in + (d >= 0 ? sourceOffset(c, d) : d) } : c.source;
        return { clip: { ...c, start: g.to, duration: c.duration - d, source }, dim: false };
      });
    else if (g?.kind === "fade") list = list.map((x) => (x.clip.id === g.id ? { clip: { ...x.clip, [g.edge === "in" ? "fade_in" : "fade_out"]: g.v }, dim: false } : x));
    return list;
  };
  const from = ((view.x - 300) / scale) * SEC;
  const to = ((view.x + view.w + 300) / scale) * SEC;
  const px = (t: Us) => (t / SEC) * scale;
  const visible = useMemo((): [number, number] => [view.x - 40, view.x + view.w + 40], [view]);

  const tick = [1 / 10, 0.5, 1, 2, 5, 10, 30, 60, 120, 300, 600, 1800, 3600].find((s) => s * scale >= 78) ?? 3600;
  const ticks = [];
  for (let i = Math.max(0, Math.floor(view.x / scale / tick)); i * tick * scale < view.x + view.w + 80; i++) ticks.push(i * tick);
  const trimmed = g?.kind === "trim" ? g : null;

  return (
    <section aria-label="Timeline" className="flex min-h-0 flex-1 flex-col bg-bg">
      <div className="flex h-9 shrink-0 items-center gap-1 border-b border-line bg-panel px-2">
        <IconButton icon={MousePointer2} label="Select (V)" active={tool === "select"} onClick={() => useEditor.setState({ tool: "select" })} />
        <IconButton icon={Scissors} label="Razor (B)" active={tool === "razor"} onClick={() => useEditor.setState({ tool: "razor" })} />
        <IconButton icon={Magnet} label="Snapping (N)" active={snapping} onClick={() => useEditor.setState({ snapping: !snapping })} />
        <button
          type="button"
          className="ml-1 inline-flex h-7 items-center gap-1 rounded-md px-2 text-sm text-muted hover:bg-hover hover:text-text"
          onClick={(e) => menu.open(e, (["video", "text", "audio"] as const).map((kind) => ({ label: `${kind[0].toUpperCase()}${kind.slice(1)} track`, icon: ICON[kind], run: () => void edit(`Add ${kind} track`, [{ op: "add_track", kind }]) })))}
        >
          <Plus size={14} aria-hidden /> Track
        </button>
        {range && (
          <span className="ml-3 flex items-center gap-2 text-sm text-muted">
            Range {clock(range[0])}–{clock(range[1])}
            <button type="button" className="rounded-sm px-1.5 py-0.5 text-danger hover:bg-danger-soft" onClick={() => (useEditor.setState({ selection: [] }), actions.remove())}>
              Cut out
            </button>
            <button type="button" className="rounded-sm px-1.5 py-0.5 hover:bg-hover hover:text-text" onClick={() => useEditor.setState({ range: null })}>
              Clear
            </button>
          </span>
        )}
        <span className="ml-auto" />
        <IconButton icon={ZoomOut} label="Zoom out (−)" onClick={() => zoom(1 / 1.5)} />
        <button type="button" className="h-7 rounded-md px-2 text-sm text-muted hover:bg-hover hover:text-text" title="Show everything (\)" onClick={fit}>
          Fit
        </button>
        <IconButton icon={ZoomIn} label="Zoom in (+)" onClick={() => zoom(1.5)} />
      </div>
      <div ref={scroller} onScroll={(e) => setView({ x: e.currentTarget.scrollLeft, w: e.currentTarget.clientWidth - HEAD })} className={cx("relative min-h-0 flex-1 overflow-auto overscroll-none", tool === "razor" && "cursor-crosshair")}>
        <div style={{ width: HEAD + inner, height: Math.max(height + 40, 0) }} className="relative min-h-full">
          <div className="sticky top-0 z-30 flex" style={{ height: RULER }}>
            <div style={{ width: HEAD }} className="sticky left-0 z-40 shrink-0 border-r border-b border-line bg-panel" />
            <div
              onPointerDown={scrub}
              onPointerMove={(e) => e.buttons & 1 && e.currentTarget.hasPointerCapture(e.pointerId) && seek(time(e.clientX))}
              className="relative flex-1 border-b border-line bg-panel"
            >
              {ticks.map((t) => (
                <span key={t} style={{ left: t * scale }} className="pointer-events-none absolute bottom-0 h-2 border-l border-line-strong">
                  <span className="absolute bottom-1.5 left-1 text-xs whitespace-nowrap text-faint">{tick < 1 ? `${clock(t * SEC)}.${Math.round((t % 1) * 10)}` : clock(t * SEC)}</span>
                </span>
              ))}
              {range && <span style={{ left: px(range[0]), width: px(range[1] - range[0]) }} className="pointer-events-none absolute inset-y-0 border-x-2 border-mark bg-mark-soft" />}
              {doc.markers.map((m) => (
                <button
                  key={m.id}
                  type="button"
                  title={m.label || "Marker"}
                  aria-label={`Marker ${m.label} at ${clock(m.t)}`}
                  style={{ left: px(m.t) - 5 }}
                  onPointerDown={(e) => e.stopPropagation()}
                  onClick={() => seek(m.t)}
                  onContextMenu={(e) => (e.stopPropagation(), menu.open(e, [{ label: "Delete marker", danger: true, run: () => void edit("Delete marker", [{ op: "remove_marker", marker: m.id }]) }]))}
                  className="absolute top-0 h-3 w-2.5 bg-danger [clip-path:polygon(0_0,100%_0,100%_60%,50%_100%,0_60%)]"
                />
              ))}
            </div>
          </div>
          <div onPointerDown={down} onContextMenu={context} className="min-h-full">
            {rows.map((track, i) => (
              <div key={track.id} className="flex">
                <div onPointerDown={(e) => e.stopPropagation()} onContextMenu={(e) => e.stopPropagation()} className="sticky left-0 z-20">
                  <Head track={track} />
                </div>
                <div style={{ height: HEIGHT[track.kind] }} className={cx("relative flex-1 border-b border-line", track.locked && "bg-[repeating-linear-gradient(135deg,var(--line)_0_1px,transparent_1px_8px)]", over && over.row === i && "bg-mark-soft", (track.hidden || track.muted) && "opacity-50")}>
                  {shown(i)
                    .filter(({ clip }) => clip.start < to && clipEnd(clip) > from)
                    .map(({ clip, dim }) => (
                      <Item key={clip.id} clip={clip} track={track} m={clip.source.type === "media" ? media.get(clip.source.media) : undefined} x={px(clip.start)} w={px(clip.duration)} view={visible} pps={scale} on={selection.includes(clip.id) || over?.clip?.id === clip.id} dim={dim} />
                    ))}
                  {ghost && over?.row === i && <div style={{ left: px(ghost.start), width: Math.max(4, px(ghost.duration)) }} className="pointer-events-none absolute inset-y-[2px] rounded-sm border border-mark bg-mark-soft" />}
                </div>
              </div>
            ))}
            {rows.every((r) => !r.clips.length) && <p className="sticky left-[180px] w-fit pt-5 text-sm text-muted">Drag footage, text or music here from the panel on the left.</p>}
          </div>
          {guide !== null && g && <div style={{ left: HEAD + px(guide), height }} className="pointer-events-none absolute top-0 z-30 w-px bg-text" />}
          {trimmed && (
            <div style={{ left: HEAD + px(trimmed.to) + 8, top: 4 }} className="pointer-events-none absolute z-40 rounded-sm bg-raised px-1.5 text-xs shadow">
              {clock(trimmed.to)} · {(findDuration(doc, trimmed) / SEC).toFixed(2)} s
            </div>
          )}
          {g?.kind === "marquee" && <div style={{ left: HEAD + Math.min(g.x0, g.x1), top: Math.min(g.y0, g.y1), width: Math.abs(g.x1 - g.x0), height: Math.abs(g.y1 - g.y0) }} className="pointer-events-none absolute z-20 border border-mark bg-mark-soft" />}
          <Playhead pps={scale} height={Math.max(height, 0)} scroller={scroller} />
        </div>
      </div>
      {menu.node}
    </section>
  );
}

function findDuration(doc: Doc, g: { id: string; edge: "start" | "end"; to: Us }): Us {
  const c = findClip(doc, g.id)?.clip;
  return c ? (g.edge === "start" ? clipEnd(c) - g.to : g.to - c.start) : 0;
}

/** Keeps a trim inside the source material, off its neighbours and above one frame. */
function limit(c: Clip, track: Track, edge: "start" | "end", to: Us, media: Map<string, Media>): Us {
  const before = Math.max(0, ...track.clips.filter((x) => x.id !== c.id && x.start < c.start).map(clipEnd));
  const after = Math.min(Infinity, ...track.clips.filter((x) => x.id !== c.id && x.start >= clipEnd(c)).map((x) => x.start));
  const min = frame(useEditor.getState().tl!);
  const src = c.source;
  const m = src.type === "media" ? media.get(src.media) : undefined;
  const speed = Math.max(0.05, Number(keyed(c.props?.speed) ? 1 : (c.props?.speed ?? 1)));
  if (edge === "start") return clamp(to, src.type === "media" && m?.kind !== "image" ? Math.max(before, c.start - src.in / speed) : before, clipEnd(c) - min);
  return clamp(to, c.start + min, src.type === "media" && m && m.kind !== "image" ? Math.min(after, c.start + (m.duration - src.in) / speed) : after);
}

export function TrackVolume({ track }: { track: Track }) {
  const db = (track.volume ?? 1) > 0 ? 20 * Math.log10(track.volume ?? 1) : -60;
  return <Scrub label={`${track.name} level`} value={db} min={-60} max={12} step={0.5} unit="dB" commit={(v) => void edit("Track level", [{ op: "update_track", track: track.id, patch: { volume: v <= -60 ? 0 : 10 ** (v / 20) } }])} />;
}
