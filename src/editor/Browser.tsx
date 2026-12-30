import { Captions, Circle, FolderOpen, Pause, Play, Search, Shapes, Square, Type } from "lucide-react";
import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { rpc, url, useQuery, useSearch } from "../lib/api";
import { clock, cx, length, SEC } from "../lib/format";
import { activeJobs, attempt, AUDIO, IMAGE, importFiles, pickFiles, useApp, VIDEO } from "../lib/store";
import type { Analysis, Clip, Media } from "../lib/types";
import { HIT } from "../screens/Vod";
import { Thumb } from "../ui/common";
import { Button, Failure, Select, TextInput } from "../ui/kit";
import { insert, type Payload, startDrag, TEXT_STYLE, useEditor } from "./state";

type Tab = "media" | "footage" | "text" | "sounds" | "effects" | "transitions";
const TABS: [Tab, string][] = [["media", "Media"], ["footage", "Footage"], ["text", "Text"], ["sounds", "Sounds"], ["effects", "Effects"], ["transitions", "Transitions"]];

/** One thing that can be clicked to add or dragged onto the timeline. */
function Source({ payload, children, className, title }: { payload: Payload; children: ReactNode; className?: string; title?: string }) {
  return (
    <button type="button" title={title} onPointerDown={(e) => startDrag(e, payload)} onClick={() => void insert(payload)} className={cx("rounded-md text-left transition-colors duration-100 hover:bg-hover", className)}>
      {children}
    </button>
  );
}

export function Browser() {
  const [tab, setTab] = useState<Tab>("media");
  return (
    <aside aria-label="Things to add" className="flex min-h-0 flex-1 flex-col">
      <div role="tablist" aria-label="Panels" className="flex shrink-0 overflow-x-auto border-b border-line px-1 [scrollbar-width:none]">
        {TABS.map(([id, name]) => (
          <button key={id} type="button" role="tab" aria-selected={tab === id} onClick={() => setTab(id)} className={cx("-mb-px h-9 border-b-2 px-1.5 text-sm transition-colors duration-150", tab === id ? "border-mark font-semibold" : "border-transparent text-muted hover:text-text")}>
            {name}
          </button>
        ))}
      </div>
      <div key={tab} className="appear min-h-0 flex-1 overflow-y-auto p-2.5">
        {tab === "media" && <MediaTab />}
        {tab === "footage" && <Footage />}
        {tab === "text" && <TextTab />}
        {tab === "sounds" && <Sounds />}
        {tab === "effects" && <Effects type="effect" />}
        {tab === "transitions" && <Effects type="transition" />}
      </div>
    </aside>
  );
}

function MediaTab() {
  const { media, tl, project } = useEditor();
  const jobs = activeJobs(useApp((s) => s.jobs));
  const [all, setAll] = useState(false);
  const used = useMemo(() => new Set(tl!.tracks.flatMap((t) => t.clips.flatMap((c) => (c.source.type === "media" ? [c.source.media] : [])))), [tl]);
  const list = [...media.values()].filter((m) => m.role !== "reference" && m.role !== "cover" && m.origin !== "builtin" && (all || m.role === "asset" || used.has(m.id) || m.id === project?.media_id));
  const more = [...media.values()].filter((m) => m.role === "vod").length;
  return (
    <>
      <div className="mb-2 flex items-center gap-2">
        <Button icon={FolderOpen} onClick={() => void pickFiles("Add files", [...VIDEO, ...AUDIO, ...IMAGE]).then((p) => importFiles(p, "asset"))}>
          Add files
        </Button>
        {more > 0 && (
          <Button kind="ghost" onClick={() => setAll(!all)}>
            {all ? "Only this project" : "All recordings"}
          </Button>
        )}
      </div>
      {!list.length && <p className="py-4 text-sm text-muted">Add video, music, sounds or pictures. The files stay where they are.</p>}
      {list.map((m: Media) => (
        <div key={m.id}>
          <Source payload={{ kind: "media", media: m.id, name: m.name }} title="Click to add at the playhead, or drag to the timeline" className="flex w-full items-center gap-2.5 p-1.5">
            {m.probe.video ? <Thumb id={m.id} t={m.kind === "image" ? 0 : m.duration * 0.2} h={90} className="h-9 w-16 shrink-0 rounded-sm" /> : <span className="flex h-9 w-16 shrink-0 items-center justify-center rounded-sm bg-audio text-xs text-audio-ink">Audio</span>}
            <span className="min-w-0 flex-1">
              <span className="block truncate text-sm">{m.name}</span>
              <span className={cx("block text-xs", m.online ? "text-muted" : "text-danger")}>{!m.online ? "File missing" : m.kind === "image" ? "Picture" : length(m.duration)}</span>
            </span>
          </Source>
          {m.online && !m.playable && (
            <Button className="mb-2 ml-1.5" busy={jobs.some((j) => j.kind === "proxy" && j.media_id === m.id)} onClick={() => void attempt(rpc("media.proxy", { id: m.id }))}>
              Create preview copy
            </Button>
          )}
        </div>
      ))}
    </>
  );
}

function Footage() {
  const { project, media, tl } = useEditor();
  const vods = [...media.values()].filter((m) => m.role === "vod");
  const guess = project?.media_id ?? tl!.tracks.flatMap((t) => t.clips).flatMap((c) => (c.source.type === "media" && media.get(c.source.media)?.role === "vod" ? [c.source.media] : []))[0] ?? vods[0]?.id ?? "";
  const [id, setId] = useState(guess);
  const [text, setText] = useState("");
  const [query, setQuery] = useState("");
  useEffect(() => {
    const i = setTimeout(() => setQuery(text.trim()), 300);
    return () => clearTimeout(i);
  }, [text]);
  const a = useQuery<Analysis>(id ? "analysis.get" : null, { id }, ["analysis"]);
  const q = useSearch(id, query, 50);
  if (!vods.length) return <p className="py-4 text-sm text-muted">Moments of your analysed recordings appear here.</p>;
  const rows = query.length > 1 ? (q.data ?? []).map((h) => ({ key: `${h.kind}${h.start}`, start: h.start, end: Math.max(h.end, h.start + 2 * SEC), title: h.text || "Similar picture", tag: HIT[h.kind] })) : (a.data?.events ?? []).map((e) => ({ key: e.id, start: e.start, end: e.end, title: e.title, tag: e.category.replaceAll("_", " ") }));
  return (
    <>
      {vods.length > 1 && <Select className="mb-2 w-full" label="Recording" value={id} onChange={setId} options={vods.map((v) => [v.id, v.name] as [string, string])} />}
      <div className="relative mb-2">
        <Search size={14} className="absolute top-[9px] left-2.5 text-faint" aria-hidden />
        <TextInput aria-label="Search footage" placeholder="Something said, shown or done" value={text} live={setText} className="pl-8" />
      </div>
      {q.error && <Failure text={q.error} />}
      {a.data && !a.data.events.length && query.length < 2 && <p className="py-4 text-sm text-muted">This recording has not been analysed yet.</p>}
      {q.deeper && <p role="status" className="py-2 text-sm text-muted">Looking by meaning and picture…</p>}
      {query.length > 1 && q.data?.length === 0 && <p className="py-4 text-sm text-muted">Nothing matches “{query}”.</p>}
      {rows.slice(0, 200).map((r) => (
        <Source key={r.key} payload={{ kind: "media", media: id, in: r.start, duration: r.end - r.start, name: r.title.slice(0, 60) }} className="flex w-full items-center gap-2.5 p-1.5">
          <Thumb id={id} t={(r.start + r.end) / 2} h={90} className="h-9 w-16 shrink-0 rounded-sm" />
          <span className="min-w-0 flex-1">
            <span className="line-clamp-2 text-sm">{r.title}</span>
            <span className="block text-xs text-muted">
              {clock(r.start)} · {length(r.end - r.start)} · {r.tag}
            </span>
          </span>
        </Source>
      ))}
    </>
  );
}

const text = (name: string, value: string, style: Partial<typeof TEXT_STYLE>, props: Record<string, number> = {}, extra: Partial<Clip> = {}): Payload => ({ kind: "clip", name, clip: { name: value, duration: 4 * SEC, source: { type: "text", text: value, style: { ...TEXT_STYLE, ...style } }, props, ...extra } });
const pop = { anim_in: { kind: "pop", duration: 300_000 }, anim_out: { kind: "fade", duration: 200_000 } } as const;
const fade = { anim_in: { kind: "slide_up", duration: 400_000 }, anim_out: { kind: "fade", duration: 300_000 } } as const;
const TITLES: { p: Payload; look: string; font?: string }[] = [
  { p: text("title", "Your title", { size: 140, weight: 900 }, {}, pop), look: "text-xl font-black" },
  { p: text("lower third", "Name or place", { size: 54, weight: 700, stroke_width: 0, bg_color: "#111111d9", bg_pad: 22, bg_radius: 6, align: "left" }, { x: -0.3, y: 0.33 }, fade), look: "text-sm font-bold bg-black text-white px-2 py-1 rounded-sm" },
  { p: text("chapter title", "Chapter one", { size: 104, weight: 600, font: "Georgia", stroke_width: 0, shadow_blur: 24 }, {}, fade), look: "text-lg", font: "Georgia" },
  { p: text("callout", "Wait for it", { size: 76, weight: 800, color: "#1b1602", stroke_width: 0, bg_color: "#f4c93b", bg_pad: 20, bg_radius: 10, shadow_blur: 0, shadow_y: 0 }, { y: -0.3 }, pop), look: "text-sm font-extrabold bg-mark text-mark-ink px-2 py-1 rounded-sm" },
  { p: text("typewriter", "Three hours later…", { size: 80, weight: 500, font: "Consolas", stroke_width: 0, reveal: "typewriter" }, {}, { anim_out: { kind: "fade", duration: 300_000 } }), look: "text-sm", font: "Consolas" },
  { p: text("shout", "WHAT?!", { size: 190, weight: 900, font: "Impact", color: "#ffffff", stroke_color: "#d6201f", stroke_width: 14 }, { rotation: -4 }, { anim_in: { kind: "zoom", duration: 180_000 }, anim_out: { kind: "fade", duration: 150_000 } }), look: "text-xl [-webkit-text-stroke:1px_#d6201f]", font: "Impact" },
  { p: text("counter", "Attempt 14", { size: 60, weight: 800, stroke_width: 0, bg_color: "#ec6a5e", bg_pad: 18, bg_radius: 40, shadow_blur: 0, shadow_y: 0 }, { x: -0.36, y: -0.4 }, fade), look: "text-sm font-bold bg-[#ec6a5e] text-white px-2.5 py-1 rounded-full" },
  { p: text("time and place", "SATURDAY, 21:40", { size: 44, weight: 600, font: "Consolas", stroke_width: 0, align: "left", letter_spacing: 4, reveal: "typewriter" }, { x: -0.32, y: 0.4 }, { anim_out: { kind: "fade", duration: 300_000 } }), look: "text-xs tracking-widest", font: "Consolas" },
  { p: text("question", "Will it hold?", { size: 92, weight: 800, stroke_width: 0, shadow_blur: 30, reveal: "words" }, {}, { anim_out: { kind: "fade", duration: 300_000 } }), look: "text-base font-extrabold" },
  { p: text("quote", "“I never said that.”", { size: 74, weight: 500, font: "Georgia", italic: true, stroke_width: 0, shadow_blur: 24 }, { y: 0.24 }, fade), look: "text-sm italic", font: "Georgia" },
  { p: text("chat message", "viewer42: no way", { size: 46, weight: 600, stroke_width: 0, bg_color: "#18181bf2", bg_pad: 20, bg_radius: 12, align: "left", color: "#efeff1" }, { x: 0.3, y: 0.1 }, { anim_in: { kind: "slide_left", duration: 260_000 }, anim_out: { kind: "fade", duration: 200_000 } }), look: "text-xs font-semibold bg-[#18181b] text-white px-2 py-1 rounded-md" },
  { p: text("neon", "Late night", { size: 120, weight: 700, color: "#ff9df0", stroke_width: 0, shadow_color: "#ff2fd0", shadow_blur: 46, shadow_y: 0 }, {}, fade), look: "text-lg font-bold text-[#ff9df0] [text-shadow:0_0_10px_#ff2fd0]" },
  { p: text("subscribe", "Subscribe for part two", { size: 52, weight: 800, stroke_width: 0, bg_color: "#e02020", bg_pad: 22, bg_radius: 10, shadow_blur: 0, shadow_y: 0 }, { y: 0.38 }, { anim_in: { kind: "slide_up", duration: 350_000 }, anim_out: { kind: "slide_down", duration: 300_000 } }), look: "text-xs font-bold bg-[#e02020] text-white px-2 py-1 rounded-sm" },
  { p: text("censored", "CENSORED", { size: 72, weight: 900, stroke_width: 0, bg_color: "#000000", bg_pad: 26, bg_radius: 0, letter_spacing: 8, shadow_blur: 0, shadow_y: 0 }, {}, {}), look: "text-xs font-black tracking-widest bg-black text-white px-2 py-1" },
  { p: text("end", "To be continued…", { size: 88, weight: 600, font: "Georgia", stroke_width: 0, shadow_blur: 24 }, { x: -0.22, y: 0.34 }, { anim_in: { kind: "fade", duration: 700_000 }, anim_out: { kind: "fade", duration: 500_000 } }), look: "text-sm", font: "Georgia" },
  { p: text("caption", "Plain caption", { size: 58, weight: 700, stroke_width: 7 }, { y: 0.36 }), look: "text-sm font-bold" },
];
const shape = (name: string, s: Extract<Clip["source"], { type: "shape" }>, extra: Partial<Clip> = pop): Payload => ({ kind: "clip", name, clip: { name, duration: 4 * SEC, source: s, ...extra } });
const SHAPES: [Payload, ReactNode][] = [
  [shape("rectangle", { type: "shape", shape: "rect", w: 480, h: 270, fill: "#f4c93b", radius: 12 }), <Square key="r" size={20} />],
  [shape("ellipse", { type: "shape", shape: "ellipse", w: 320, h: 320, fill: "#f4c93b" }), <Circle key="e" size={20} />],
  [shape("ring", { type: "shape", shape: "ring", w: 360, h: 360, fill: "#ec6a5e", stroke_color: "#ec6a5e", stroke_width: 16 }), <Circle key="o" size={20} strokeWidth={4} />],
  [shape("arrow", { type: "shape", shape: "arrow", w: 360, h: 180, fill: "#ec6a5e" }), <span key="a" className="text-lg leading-none">➜</span>],
  [shape("star", { type: "shape", shape: "star", w: 280, h: 280, fill: "#f4c93b" }), <span key="s" className="text-lg leading-none">★</span>],
  [{ kind: "clip", name: "colour", clip: { name: "Colour", duration: 5 * SEC, source: { type: "solid", color: "#17191b" } } }, <span key="c" className="h-5 w-7 rounded-[2px] border border-line-strong bg-black" />],
];

function TextTab() {
  return (
    <>
      <h3 className="mb-1.5 flex items-center gap-1.5 px-1 text-sm text-muted">
        <Type size={13} aria-hidden /> Titles
      </h3>
      <div className="grid grid-cols-2 gap-1.5">
        {TITLES.map((t) => (
          <Source key={t.p.name} payload={t.p} className="flex h-16 items-center justify-center overflow-hidden border border-line bg-bg px-1 text-center">
            <span className={t.look} style={{ fontFamily: t.font }}>
              {t.p.kind === "clip" && t.p.clip.name}
            </span>
          </Source>
        ))}
      </div>
      <h3 className="mt-4 mb-1.5 flex items-center gap-1.5 px-1 text-sm text-muted">
        <Shapes size={13} aria-hidden /> Shapes
      </h3>
      <div className="grid grid-cols-6 gap-1.5">
        {SHAPES.map(([p, icon]) => (
          <Source key={p.name} payload={p} title={`Add ${p.name}`} className="flex h-10 items-center justify-center border border-line bg-bg text-muted hover:text-text">
            <span className="sr-only">Add {p.name}</span>
            {icon}
          </Source>
        ))}
      </div>
      <p className="mt-4 flex items-start gap-2 px-1 text-sm text-muted">
        <Captions size={15} className="mt-0.5 shrink-0" aria-hidden /> For captions of everything that is said, ask the assistant or pick a style with captions when you create a timeline.
      </p>
    </>
  );
}

interface Sound {
  id: string;
  name: string;
  group: string;
  hint: string;
  media: string;
  duration: number;
}

/** Built-in sounds, free to use in any video. */
function Sounds() {
  const q = useQuery<Sound[]>("sounds.list");
  const known = useEditor((s) => s.media);
  const [find, setFind] = useState("");
  const [on, setOn] = useState<string | null>(null);
  const audio = useRef<HTMLAudioElement | null>(null);
  useEffect(() => () => audio.current?.pause(), []);
  // The first visit creates the files, so the editor learns about them here.
  useEffect(() => {
    if (q.data?.some((s) => !known.has(s.media))) void rpc<Media[]>("media.list").then((l) => useEditor.setState({ media: new Map(l.map((m) => [m.id, m])) }));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [q.data]);
  const listen = (s: Sound) => {
    audio.current?.pause();
    if (on === s.id) return setOn(null);
    const a = new Audio(url.media(s.media));
    audio.current = a;
    a.onended = a.onerror = () => setOn(null);
    setOn(s.id);
    void a.play().catch(() => setOn(null));
  };
  const list = q.data?.filter((s) => `${s.name} ${s.group} ${s.hint}`.toLowerCase().includes(find.toLowerCase())) ?? [];
  return (
    <>
      <TextInput aria-label="Find a sound" placeholder="Find" value={find} live={setFind} className="mb-2" />
      {q.error && <Failure text={q.error} retry={q.refresh} />}
      {!q.data && !q.error && <p role="status" className="py-3 text-sm text-muted">Preparing the sounds…</p>}
      {q.data && !list.length && <p className="py-3 text-sm text-muted">Nothing is called “{find}”. Your own sounds can be added under Media.</p>}
      {[...new Set(list.map((s) => s.group))].map((g) => (
        <div key={g} className="mb-3">
          <h3 className="mb-0.5 px-1.5 text-xs text-faint">{g}</h3>
          {list
            .filter((s) => s.group === g)
            .map((s) => (
              <div key={s.id} className="flex items-center gap-1">
                <button type="button" aria-label={on === s.id ? `Stop ${s.name}` : `Listen to ${s.name}`} onClick={() => listen(s)} className={cx("flex h-7 w-7 shrink-0 items-center justify-center rounded-full transition-colors duration-150", on === s.id ? "bg-mark text-mark-ink" : "bg-audio text-audio-ink hover:bg-mark hover:text-mark-ink")}>
                  {on === s.id ? <Pause size={12} fill="currentColor" aria-hidden /> : <Play size={12} fill="currentColor" className="translate-x-px" aria-hidden />}
                </button>
                <Source payload={{ kind: "media", media: s.media, name: s.name }} title="Click to add at the playhead, or drag to the timeline" className="min-w-0 flex-1 px-1.5 py-1">
                  <span className="flex justify-between text-sm">
                    {s.name}
                    <span className="text-xs text-faint">{length(s.duration)}</span>
                  </span>
                  <span className="block truncate text-xs text-muted">{s.hint}</span>
                </Source>
              </div>
            ))}
        </div>
      ))}
    </>
  );
}

function Effects({ type }: { type: "effect" | "transition" }) {
  const specs = useEditor((s) => s.specs);
  const [find, setFind] = useState("");
  const list = [...specs.values()].filter((s) => s.type === type && `${s.name} ${s.category} ${s.hint}`.toLowerCase().includes(find.toLowerCase()));
  const cats = [...new Set(list.map((s) => s.category))].sort();
  return (
    <>
      <TextInput aria-label={type === "effect" ? "Find an effect" : "Find a transition"} placeholder="Find" value={find} live={setFind} className="mb-2" />
      {!list.length && <p className="py-3 text-sm text-muted">Nothing is called “{find}”.</p>}
      {cats.map((c) => (
        <div key={c} className="mb-3">
          {cats.length > 1 && <h3 className="mb-0.5 px-1.5 text-xs text-faint first-letter:uppercase">{c}</h3>}
          {list
            .filter((s) => s.category === c)
            .map((s) => (
              <Source key={s.id} payload={{ kind: type, id: s.id, name: s.name }} className="block w-full px-1.5 py-1">
                <span className="flex items-center gap-1.5 text-sm">
                  {s.name}
                  {s.custom && <span className="text-xs text-mark-text">yours</span>}
                </span>
                <span className="block text-xs text-muted">{s.hint}</span>
              </Source>
            ))}
        </div>
      ))}
    </>
  );
}
