import { ChevronFirst, ChevronLast, Pause, Play, StepBack, StepForward, Volume2, VolumeX } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { clipEnd, pose } from "../lib/eval";
import { clamp, timecode } from "../lib/format";
import type { Clip } from "../lib/types";
import { Compositor } from "../preview/compositor";
import { Player } from "../preview/player";
import { toast } from "../lib/store";
import { IconButton, Slider } from "../ui/kit";
import { commitProp, draftProp, fps, frame, now, player, seek, selected, toggle, total, useClock, useEditor } from "./state";

export function Stage() {
  const canvas = useRef<HTMLCanvasElement>(null);
  const area = useRef<HTMLDivElement>(null);
  const tl = useEditor((s) => s.tl)!;
  const media = useEditor((s) => s.media);
  const [ready, setReady] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [size, setSize] = useState<[number, number]>([0, 0]);
  const aspect = tl.width / tl.height;

  useEffect(() => {
    let live = true;
    let p: Player | null = null;
    void Compositor.create(canvas.current!).then(
      (c) => {
        if (!live) return c.destroy();
        p = new Player(c);
        p.onframe = (t) => useClock.setState({ t });
        p.onplaying = (playing) => {
          useEditor.setState({ playing });
          document.documentElement.toggleAttribute("data-playing", playing);
        };
        p.onerror = (m) => toast(m, "error");
        player.current = p;
        const s = useEditor.getState();
        p.setMedia([...s.media.values()]);
        if (s.tl) p.setTimeline(s.tl);
        p.seek(now());
        setReady(true);
      },
      (e: Error) => live && setError(e.message),
    );
    return () => {
      live = false;
      p?.destroy();
      player.current = null;
      useEditor.setState({ playing: false });
      document.documentElement.removeAttribute("data-playing");
    };
  }, []);
  useEffect(() => player.current?.setMedia([...media.values()]), [media, ready]);
  useEffect(() => player.current?.setTimeline(tl), [tl, ready]);
  useEffect(() => {
    const o = new ResizeObserver(([e]) => {
      const { width, height } = e.contentRect;
      const w = Math.max(80, Math.floor(Math.min(width, height * aspect)));
      setSize([w, Math.round(w / aspect)]);
    });
    o.observe(area.current!);
    return () => o.disconnect();
  }, [aspect]);
  useEffect(() => {
    if (ready && size[1]) player.current?.fit(size[1] * devicePixelRatio);
  }, [size, ready, tl.width, tl.height]);

  return (
    <section aria-label="Preview" className="flex min-w-0 flex-1 flex-col bg-bg">
      <div ref={area} className="relative m-3 mb-0 flex min-h-0 flex-1 items-center justify-center overflow-hidden" onPointerDown={(e) => e.target === e.currentTarget && useEditor.setState({ selection: [] })}>
        <div style={{ width: size[0], height: size[1] }} className="relative bg-black">
          <canvas ref={canvas} className="block h-full w-full" />
          {error ? <p className="absolute inset-0 flex items-center justify-center p-8 text-center text-white">{error}</p> : <Handles w={size[0]} h={size[1]} />}
        </div>
      </div>
      <Transport />
    </section>
  );
}

function Meter() {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    let id = 0;
    let shown = 0;
    const loop = () => {
      const p = player.current?.level() ?? 0;
      const db = p > 0.0001 ? 20 * Math.log10(p) : -60;
      shown = Math.max(clamp((db + 48) / 48, 0, 1), shown - 0.025);
      if (ref.current) {
        ref.current.style.width = `${shown * 100}%`;
        ref.current.style.background = db > -0.5 ? "var(--danger)" : "var(--ok)";
      }
      id = requestAnimationFrame(loop);
    };
    loop();
    return () => cancelAnimationFrame(id);
  }, []);
  return (
    <div title="Output level" className="h-1.5 w-20 overflow-hidden rounded-full bg-line">
      <div ref={ref} className="h-full" />
    </div>
  );
}

function Transport() {
  const tl = useEditor((s) => s.tl)!;
  const playing = useEditor((s) => s.playing);
  const time = useRef<HTMLSpanElement>(null);
  const [vol, setVol] = useState(1);
  const f = fps(tl);
  useEffect(() => {
    const put = (t: number) => {
      time.current!.textContent = timecode(t, f);
    };
    put(now());
    return useClock.subscribe((s) => put(s.t));
  }, [f]);
  const volume = (v: number) => {
    setVol(v);
    if (player.current) {
      player.current.volume = v * v;
      player.current.invalidate();
    }
  };
  return (
    <div className="grid h-11 shrink-0 grid-cols-3 items-center px-3">
      <div className="text-sm">
        <span ref={time} className="font-medium" /> <span className="text-faint">/ {timecode(total(tl), f)}</span>
      </div>
      <div className="flex items-center justify-center gap-0.5">
        <IconButton icon={ChevronFirst} label="Go to start (Home)" onClick={() => seek(0)} />
        <IconButton icon={StepBack} label="Previous frame (←)" onClick={() => seek(now() - frame(tl))} />
        <button type="button" onClick={toggle} title={playing ? "Pause (Space)" : "Play (Space)"} aria-label={playing ? "Pause" : "Play"} className="mx-1 inline-flex h-8 w-8 items-center justify-center rounded-full bg-text text-bg transition-transform duration-100 active:scale-95">
          {playing ? <Pause size={15} fill="currentColor" aria-hidden /> : <Play size={15} fill="currentColor" className="translate-x-px" aria-hidden />}
        </button>
        <IconButton icon={StepForward} label="Next frame (→)" onClick={() => seek(now() + frame(tl))} />
        <IconButton icon={ChevronLast} label="Go to end (End)" onClick={() => seek(total(tl))} />
      </div>
      <div className="flex items-center justify-end gap-2">
        <Meter />
        <IconButton icon={vol ? Volume2 : VolumeX} label={vol ? "Mute preview" : "Unmute preview"} onClick={() => volume(vol ? 0 : 1)} />
        <div className="w-20">
          <Slider label="Preview volume" value={vol} min={0} max={1} live={volume} commit={volume} />
        </div>
      </div>
    </div>
  );
}

/** Outline of the selected clip with handles for position, size and rotation. */
function Handles({ w, h }: { w: number; h: number }) {
  const s = useEditor();
  const t = useClock((c) => c.t);
  const [, again] = useState(0);
  const [lines, setLines] = useState<[boolean, boolean]>([false, false]);
  const root = useRef<HTMLDivElement>(null);
  const visible = (c: Clip) => t >= c.start && t < clipEnd(c);
  const list = selected(s).filter((x) => x.track.kind !== "audio" && !x.track.hidden);
  const hit = list.length === 1 && visible(list[0].clip) ? list[0] : null;
  const box = hit && player.current?.box(hit.clip);
  useEffect(() => {
    // The size of new text is known only once it has been drawn.
    if (!hit || box) return;
    const i = setTimeout(() => again((n) => n + 1), 80);
    return () => clearTimeout(i);
  });

  const pick = (e: React.PointerEvent) => {
    if (e.button !== 0) return;
    const r = root.current!.getBoundingClientRect();
    const [x, y] = [(e.clientX - r.left) / w - 0.5, (e.clientY - r.top) / h - 0.5];
    const tracks = [...s.tl!.tracks].reverse().filter((k) => k.kind !== "audio" && !k.hidden && !k.locked);
    for (const k of tracks) {
      const c = k.clips.find((c) => !c.disabled && visible(c));
      const b = c && player.current?.box(c);
      if (!c || !b) continue;
      const p = pose(c, t - c.start);
      const a = (-p.rotation * Math.PI) / 180;
      const [dx, dy] = [(x - p.x) * w, (y - p.y) * h];
      if (Math.abs(dx * Math.cos(a) - dy * Math.sin(a)) <= (b[0] * w * p.scale) / 2 && Math.abs(dx * Math.sin(a) + dy * Math.cos(a)) <= (b[1] * h * p.scale) / 2) {
        useEditor.setState({ selection: [c.id] });
        return drag(e, c, "move");
      }
    }
    useEditor.setState({ selection: [] });
  };

  const drag = (e: React.PointerEvent, c: Clip, mode: "move" | "scale" | "rotate") => {
    if (e.button !== 0) return;
    e.stopPropagation();
    if (s.playing) player.current?.pause();
    const r = root.current!.getBoundingClientRect();
    const at = clamp(now() - c.start, 0, c.duration);
    // Entry and exit animations are left out, the handles change the resting pose.
    const p = pose({ ...c, anim_in: null, anim_out: null }, at);
    const center = [r.left + (0.5 + p.x) * w, r.top + (0.5 + p.y) * h];
    const from = [e.clientX, e.clientY];
    const d0 = Math.hypot(from[0] - center[0], from[1] - center[1]);
    const a0 = Math.atan2(from[1] - center[1], from[0] - center[0]);
    let values: Record<string, number> | null = null;
    const move = (ev: PointerEvent) => {
      if (!values && Math.hypot(ev.clientX - from[0], ev.clientY - from[1]) < 3) return;
      if (mode === "move") {
        let x = p.x + (ev.clientX - from[0]) / w;
        let y = p.y + (ev.clientY - from[1]) / h;
        if (ev.shiftKey) Math.abs(ev.clientX - from[0]) > Math.abs(ev.clientY - from[1]) ? (y = p.y) : (x = p.x);
        const [sx, sy] = [Math.abs(x) * w < 7 && !ev.altKey, Math.abs(y) * h < 7 && !ev.altKey];
        setLines([sx, sy]);
        values = { x: sx ? 0 : Number(x.toFixed(4)), y: sy ? 0 : Number(y.toFixed(4)) };
      } else if (mode === "scale") values = { scale: Number(clamp((p.scale * Math.hypot(ev.clientX - center[0], ev.clientY - center[1])) / Math.max(4, d0), 0.02, 20).toFixed(3)) };
      else {
        let a = p.rotation + ((Math.atan2(ev.clientY - center[1], ev.clientX - center[0]) - a0) * 180) / Math.PI;
        a = ((((a + 180) % 360) + 360) % 360) - 180;
        values = { rotation: ev.shiftKey ? Math.round(a / 15) * 15 : Math.abs(a) < 2 ? 0 : Number(a.toFixed(1)) };
      }
      draftProp([c.id], values);
    };
    const end = (ev: Event) => {
      removeEventListener("pointermove", move);
      removeEventListener("pointerup", end);
      removeEventListener("pointercancel", end);
      setLines([false, false]);
      if (values && ev.type === "pointerup") void commitProp([c.id], values, mode === "move" ? "Move on screen" : mode === "scale" ? "Resize" : "Rotate");
      else if (values) useEditor.setState((x) => ({ tl: x.project!.timeline }));
    };
    addEventListener("pointermove", move);
    addEventListener("pointerup", end);
    addEventListener("pointercancel", end);
  };

  const p = hit && pose(hit.clip, t - hit.clip.start);
  return (
    <div ref={root} className="absolute inset-0" onPointerDown={pick}>
      {lines[0] && <div className="absolute inset-y-0 left-1/2 w-px bg-mark" />}
      {lines[1] && <div className="absolute inset-x-0 top-1/2 h-px bg-mark" />}
      {hit && box && p && !s.playing && (
        <div
          className={hit.track.locked ? "pointer-events-none absolute border border-mark/50" : "absolute cursor-move border border-mark"}
          style={{ left: (0.5 + p.x) * w, top: (0.5 + p.y) * h, width: box[0] * w * p.scale, height: box[1] * h * p.scale, transform: `translate(-50%, -50%) rotate(${p.rotation}deg)` }}
          onPointerDown={(e) => drag(e, hit.clip, "move")}
        >
          {!hit.track.locked && (
            <>
              {["-top-[5px] -left-[5px] cursor-nwse-resize", "-top-[5px] -right-[5px] cursor-nesw-resize", "-bottom-[5px] -left-[5px] cursor-nesw-resize", "-right-[5px] -bottom-[5px] cursor-nwse-resize"].map((k) => (
                <span key={k} onPointerDown={(e) => drag(e, hit.clip, "scale")} className={`absolute h-2.5 w-2.5 rounded-[2px] border border-black/60 bg-mark ${k}`} />
              ))}
              <span onPointerDown={(e) => drag(e, hit.clip, "rotate")} title="Rotate, Shift for steps of 15°" className="absolute bottom-2 left-1/2 h-3 w-3 -translate-x-1/2 cursor-grab rounded-full border border-black/60 bg-mark" />
            </>
          )}
        </div>
      )}
    </div>
  );
}
