import { CircleAlert, CircleCheck, ImageOff } from "lucide-react";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { url, useQuery } from "../lib/api";
import { clamp, clock, cx, SEC } from "../lib/format";
import type { Folder, Issue, Job, Media, StreamEvent, StyleProfile, Us } from "../lib/types";
import { Progress, Select, TextInput } from "./kit";

export function Page({ title, actions, children, wide }: { title: ReactNode; actions?: ReactNode; children: ReactNode; wide?: boolean }) {
  return (
    <div className="min-h-0 flex-1 overflow-y-auto">
      <div className={cx("mx-auto px-8 pt-7 pb-16", wide ? "max-w-[1500px]" : "max-w-[1240px]")}>
        <header className="mb-6 flex min-h-8 items-center justify-between gap-4">
          <h1 className="min-w-0 truncate font-display text-xl font-semibold">{title}</h1>
          <div className="flex shrink-0 items-center gap-2">{actions}</div>
        </header>
        {children}
      </div>
    </div>
  );
}

export function Section({ title, action, children }: { title: string; action?: ReactNode; children: ReactNode }) {
  return (
    <section className="mt-9 first:mt-0">
      <div className="mb-2 flex min-h-8 items-center justify-between">
        <h2 className="text-base font-semibold">{title}</h2>
        {action}
      </div>
      {children}
    </section>
  );
}

export function Thumb({ id, t, h = 180, className }: { id: string | null; t: Us; h?: number; className?: string }) {
  const [bad, set] = useState(false);
  const [here, setHere] = useState(false);
  const src = id ? url.thumb(id, t, h) : "";
  useEffect(() => set(false), [src]);
  return (
    <span className={cx("flex items-center justify-center overflow-hidden bg-black/40 text-faint", className)}>
      {src && !bad ? <img src={src} alt="" loading="lazy" draggable={false} onLoad={() => setHere(true)} onError={() => set(true)} className={cx("h-full w-full object-cover transition-opacity duration-300", here ? "opacity-100" : "opacity-0")} /> : <ImageOff size={18} strokeWidth={1.5} aria-hidden />}
    </span>
  );
}

export const parseClock = (s: string): Us | null => {
  const p = s.trim().split(":").map(Number);
  if (!s.trim() || p.length > 3 || p.some((x) => !Number.isFinite(x) || x < 0)) return null;
  return Math.round(p.reduce((a, x) => a * 60 + x, 0) * SEC);
};

export function TimeInput({ value, commit, label }: { value: Us; commit: (t: Us) => void; label: string }) {
  return (
    <TextInput
      aria-label={label}
      value={clock(value)}
      commit={(s) => {
        const t = parseClock(s);
        if (t !== null) commit(t);
      }}
      className="h-7 w-[76px] px-2 text-right"
    />
  );
}

/** Styles and reference folders; "auto" lets the content of each video choose its folder. */
export function StyleSelect({ value, onChange }: { value: string; onChange: (id: string) => void }) {
  const styles = useQuery<StyleProfile[]>("styles.list", {}, ["style"]);
  const folders = useQuery<Folder[]>("folders.list", {}, ["folder"]);
  const list = folders.data?.filter((f) => f.style && f.id !== "clips") ?? [];
  const own = new Set(list.map((f) => f.style));
  const options: [string, string][] = [["auto", "Automatic, by content"], ...list.map((f) => [`folder:${f.id}`, `Folder: ${f.name}`] as [string, string]), ...(styles.data ?? []).filter((s) => !own.has(s.id)).map((s) => [s.id, s.name] as [string, string])];
  return <Select label="Style" value={value} onChange={onChange} options={options} />;
}
export const DEFAULT_STYLE = "builtin:story";

export interface Mark {
  start: Us;
  end: Us;
  label?: string;
}

/** The whole recording as one strip of tape: moments stand on it, chosen parts are marked on it. */
export function VodMap({ duration, events, marks = [], playhead, onSeek, height = 58, lit }: { duration: Us; events: StreamEvent[]; marks?: Mark[]; playhead?: Us; onSeek?: (t: Us) => void; height?: number; lit?: Set<string> }) {
  const box = useRef<HTMLDivElement>(null);
  const [hover, set] = useState<{ x: number; t: Us; w: number } | null>(null);
  const pct = (t: Us) => `${(t / Math.max(1, duration)) * 100}%`;
  const at = (e: React.PointerEvent) => {
    const r = box.current!.getBoundingClientRect();
    const x = clamp(e.clientX - r.left, 0, r.width);
    return { x, t: (x / r.width) * duration, w: r.width };
  };
  const near = hover && events.filter((e) => hover.t >= e.start - duration / 200 && hover.t <= e.end + duration / 200).sort((a, b) => b.importance - a.importance)[0];
  const step = [60, 300, 600, 1800, 3600, 7200, 14400].find((s) => (duration / SEC) / s <= 13) ?? 14400;
  const ticks = Array.from({ length: Math.floor(duration / SEC / step) + 1 }, (_, i) => i * step * SEC);
  return (
    <div className="relative">
      <div
        ref={box}
        role={onSeek ? "slider" : undefined}
        tabIndex={onSeek ? 0 : undefined}
        aria-label="Position in the recording"
        aria-valuemin={0}
        aria-valuemax={Math.round(duration / SEC)}
        aria-valuenow={Math.round((playhead ?? 0) / SEC)}
        aria-valuetext={clock(playhead ?? 0)}
        style={{ height }}
        className="relative overflow-hidden rounded-md border border-line bg-panel"
        onPointerDown={(e) => {
          if (!onSeek) return;
          e.currentTarget.setPointerCapture(e.pointerId);
          onSeek(at(e).t);
        }}
        onPointerMove={(e) => {
          const h = at(e);
          set(h);
          if (e.buttons & 1) onSeek?.(h.t);
        }}
        onPointerLeave={() => set(null)}
        onKeyDown={(e) => {
          const d = e.key === "ArrowRight" ? 5 : e.key === "ArrowLeft" ? -5 : 0;
          if (d && onSeek) {
            e.preventDefault();
            onSeek(clamp((playhead ?? 0) + d * SEC * (e.shiftKey ? 12 : 1), 0, duration));
          }
        }}
      >
        {marks.map((m, i) => (
          <div key={i} className="absolute inset-y-0 bg-mark-soft" style={{ left: pct(m.start), width: `max(3px, ${pct(m.end - m.start)})` }} />
        ))}
        {events.map((e) => {
          const on = lit?.has(e.id) || marks.some((m) => e.start < m.end && e.end > m.start);
          return <div key={e.id} className={cx("tape-bar absolute bottom-0 rounded-t-[1px] transition-colors duration-300", on ? "bg-mark" : "bg-line-strong")} style={{ animationDelay: `${(e.start / Math.max(1, duration)) * 550}ms`, left: pct(e.start), width: `max(2px, calc(${pct(e.end - e.start)} - 1px))`, height: `${14 + e.importance * 62}%` }} />;
        })}
        {marks.map((m, i) => (
          <div key={i} className="tape-mark absolute top-0 h-[3px] bg-mark" style={{ animationDelay: `${250 + (m.start / Math.max(1, duration)) * 450}ms`, left: pct(m.start), width: `max(3px, ${pct(m.end - m.start)})` }} />
        ))}
        {playhead !== undefined && <div className="absolute inset-y-0 w-[2px] -translate-x-px bg-text" style={{ left: pct(playhead) }} />}
        {hover && onSeek && <div className="absolute inset-y-0 w-px bg-muted" style={{ left: hover.x }} />}
      </div>
      <div className="relative mt-1 h-4 text-xs text-faint" aria-hidden>
        {ticks.map((t) => (
          <span key={t} className={cx("absolute", t > 0 && "-translate-x-1/2")} style={{ left: pct(t) }}>
            {t / duration < 0.975 && clock(t)}
          </span>
        ))}
      </div>
      {hover && (
        <div className="pointer-events-none absolute bottom-full z-10 mb-1.5 w-60 rounded-md border border-line bg-raised px-2.5 py-1.5 text-sm shadow-[var(--shadow)]" style={{ left: clamp(hover.x - 120, 0, Math.max(0, hover.w - 240)) }}>
          <span className="text-muted">{clock(hover.t)}</span>
          {near && <span className="block">{near.title}</span>}
        </div>
      )}
    </div>
  );
}

export function JobLine({ job, children }: { job: Job; children?: ReactNode }) {
  const [now, tick] = useState(Date.now());
  useEffect(() => {
    if (job.status !== "running") return;
    const i = setInterval(() => tick(Date.now()), 1000);
    return () => clearInterval(i);
  }, [job.status]);
  const spent = job.started_at ? (now - job.started_at) / 1000 : 0;
  const left = job.progress > 0.04 && spent > 8 ? (spent / job.progress) * (1 - job.progress) : null;
  return (
    <div className="py-3">
      <div className="mb-1.5 flex items-center gap-3">
        <div className="min-w-0 flex-1">
          <div className="truncate text-base">{job.title}</div>
          <div className="truncate text-sm text-muted">
            {job.status === "queued" ? "Waiting for its turn" : job.message || "Starting"}
            {job.status === "running" && left !== null && <span className="text-faint"> · about {left > 90 ? `${Math.round(left / 60)} min` : `${Math.max(5, Math.round(left / 5) * 5)} s`} left</span>}
          </div>
        </div>
        {job.status === "running" && <span className="text-sm text-muted">{Math.floor(job.progress * 100)}%</span>}
        {children}
      </div>
      <Progress value={job.status === "queued" ? null : job.progress} label={job.title} />
    </div>
  );
}

export function Issues({ issues, onOpen }: { issues: Issue[]; onOpen?: (i: Issue) => void }) {
  if (!issues.length)
    return (
      <p className="flex items-center gap-2 py-2 text-sm text-ok">
        <CircleCheck size={15} aria-hidden /> No problems found
      </p>
    );
  return (
    <ul className="divide-y divide-line">
      {issues.map((i, n) => (
        <li key={n} className="flex items-start gap-2 py-2 text-sm">
          <CircleAlert size={15} className={cx("mt-0.5 shrink-0", i.level === "error" ? "text-danger" : i.level === "warning" ? "text-mark-text" : "text-faint")} aria-label={i.level} />
          <span className="flex-1">{i.message}</span>
          {i.t !== undefined &&
            (onOpen ? (
              <button type="button" className="text-muted underline decoration-line-strong underline-offset-2 hover:text-text" onClick={() => onOpen(i)}>
                {clock(i.t)}
              </button>
            ) : (
              <span className="text-muted">{clock(i.t)}</span>
            ))}
        </li>
      ))}
    </ul>
  );
}

export const shape = (m: Media) => (m.probe.video ? `${m.probe.video.width}×${m.probe.video.height}` : "Audio");
