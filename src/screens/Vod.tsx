import { ArrowDown, ArrowLeft, ArrowUp, Clapperboard, Ellipsis, FolderSearch, Pencil, Play, Plus, RotateCcw, ScanSearch, Search, Trash2, Wand } from "lucide-react";
import { type RefObject, useDeferredValue, useEffect, useMemo, useRef, useState } from "react";
import { rpc, url, useQuery, useSearch } from "../lib/api";
import { bytes, clamp, clock, cx, length, SEC } from "../lib/format";
import { activeJobs, attempt, confirm, go, pickFiles, toast, useApp, VIDEO } from "../lib/store";
import type { Analysis, Beat, Concept, Hit, Media, StreamEvent, Us, Utterance } from "../lib/types";
import { DEFAULT_STYLE, JobLine, type Mark, Page, shape, Thumb, TimeInput, VodMap } from "../ui/common";
import { Button, Dialog, Empty, Failure, Field, IconButton, Select, Tabs, Tag, TextArea, TextInput, useMenu } from "../ui/kit";
import { AutopilotDialog, WishFields } from "./Autopilot";

type Tab = "videos" | "moments" | "stories" | "transcript" | "search";
const words = (s: string) => s.replaceAll("_", " ");

export function Vod({ id }: { id: string }) {
  const media = useQuery<Media>("media.get", { id }, ["media"]);
  const an = useQuery<Analysis>("analysis.get", { id }, ["analysis"]);
  const concepts = useQuery<Concept[]>("concepts.list", { media: id }, ["concept"]);
  const jobs = activeJobs(useApp((s) => s.jobs)).filter((j) => j.media_id === id);
  const [tab, setTab] = useState<Tab>("videos");
  const [marks, setMarks] = useState<Mark[]>([]);
  const [lit, setLit] = useState<Set<string>>();
  const [t, setT] = useState(0);
  const [auto, setAuto] = useState(false);
  const [plan, setPlan] = useState(false);
  const [rename, setRename] = useState<string | null>(null);
  const player = useRef<HTMLVideoElement>(null);
  const menu = useMenu();
  const m = media.data;
  if (media.error)
    return (
      <Page title="Recording">
        <Failure text={media.error} />
      </Page>
    );
  if (!m) return null;

  const seek = (us: Us, play = false) => {
    setT(us);
    const v = player.current;
    if (!v) return;
    v.currentTime = us / SEC;
    if (play) void v.play().catch(() => {});
  };
  const a = an.data;
  const state = a?.status.state;
  const analysing = jobs.some((j) => j.kind === "analyze");
  const analyse = () => void attempt(rpc("analysis.start", { id }));
  const planning = jobs.some((j) => j.kind === "plan" || j.kind === "autopilot");
  const relink = async () => {
    const [path] = await pickFiles("Find the recording", VIDEO, false);
    if (path) await attempt(rpc("media.relink", { id, path }));
  };
  const remove = async () => {
    const own = m.origin?.startsWith("http");
    if (!(await confirm("Remove this recording?", `The analysis and video ideas of “${m.name}” are deleted. ${own ? "The downloaded file is deleted too." : "The file itself stays where it is."} Projects that use it lose their picture.`, "Remove"))) return;
    if (await attempt(rpc("media.remove", { id, delete_download: !!own }))) go("library");
  };
  const items = [
    { label: "Rename", icon: Pencil, run: () => setRename(m.name) },
    { label: "Find the file again", icon: FolderSearch, run: () => void relink() },
    { label: "Redo moments and stories", icon: RotateCcw, disabled: !a?.status.utterances || analysing, run: () => void attempt(async () => (await rpc("analysis.reset", { id, stage: "events" }), await rpc("analysis.start", { id }))) },
    { label: "Redo the whole analysis", icon: RotateCcw, disabled: state === "none" || analysing, run: () => void attempt(async () => (await rpc("analysis.reset", { id, stage: "all" }), await rpc("analysis.start", { id }))) },
    "-" as const,
    { label: "Remove", icon: Trash2, danger: true, run: () => void remove() },
  ];
  const live = concepts.data?.filter((c) => c.status !== "rejected") ?? [];
  return (
    <Page
      wide
      title={
        <span className="flex items-center gap-2">
          <IconButton icon={ArrowLeft} label="Back to the library" onClick={() => go("library")} />
          <span className="truncate">{m.name}</span>
        </span>
      }
      actions={
        <>
          <IconButton icon={Ellipsis} label="More actions" onClick={(e) => menu.open(e, items)} />
          <Button kind={state === "done" ? "plain" : "primary"} icon={Clapperboard} disabled={!m.online} onClick={() => setAuto(true)}>
            Make videos
          </Button>
        </>
      }
    >
      {!m.online && (
        <div className="mb-4">
          <Failure text={`The file is no longer at ${m.path}.`} />
          <Button className="mt-2" icon={FolderSearch} onClick={() => void relink()}>
            Find the file
          </Button>
        </div>
      )}
      <div className="mb-5 grid grid-cols-[minmax(320px,460px)_1fr] gap-6">
        <div>
          {m.playable ? (
            <video ref={player} src={url.media(id)} controls preload="metadata" onTimeUpdate={(e) => setT(e.currentTarget.currentTime * SEC)} className="aspect-video w-full rounded-md bg-black" />
          ) : (
            <div className="flex aspect-video flex-col items-center justify-center gap-3 rounded-md border border-line bg-panel p-6 text-center">
              <p className="text-sm text-muted">This format cannot be played directly. A preview copy fixes that; exports still use the original.</p>
              <Button busy={jobs.some((j) => j.kind === "proxy")} onClick={() => void attempt(rpc("media.proxy", { id }))}>
                Create preview copy
              </Button>
            </div>
          )}
        </div>
        <div className="min-w-0">
          <p className="text-sm text-muted">
            {length(m.duration)} · {shape(m)}
            {m.probe.video && ` · ${Math.round(m.probe.video.fps)} fps`} · {bytes(m.size)}
            {a?.status.language && ` · ${new Intl.DisplayNames(["en"], { type: "language" }).of(a.status.language) ?? a.status.language}`}
          </p>
          {m.summary && <p className="selectable mt-2 max-w-[70ch] text-base">{m.summary}</p>}
          {a?.status.warnings.map((w) => (
            <p key={w} className="mt-2 text-sm text-mark-text">
              {w}
            </p>
          ))}
          {jobs.map((j) => (
            <JobLine key={j.id} job={j}>
              <Button kind="ghost" onClick={() => void attempt(rpc("jobs.cancel", { id: j.id }))}>
                Cancel
              </Button>
            </JobLine>
          ))}
          {a && state !== "done" && !analysing && (
            <div className="mt-3">
              <p className="mb-2 max-w-[60ch] text-base text-muted">{state === "partial" ? `The analysis stopped at ${Math.round(a.status.signals * 100)}%. It continues from there.` : "Analyse the recording to get a transcript, find its moments and see which ones form a story."}</p>
              <Button icon={ScanSearch} disabled={!m.online} onClick={analyse}>
                {state === "partial" ? "Continue analysis" : "Analyse"}
              </Button>
            </div>
          )}
        </div>
      </div>
      <VodMap duration={m.duration} events={a?.events ?? []} marks={marks} lit={lit} playhead={t} onSeek={(x) => seek(x)} />
      <Tabs
        label="Recording details"
        className="mt-5"
        value={tab}
        onChange={(x) => {
          setTab(x);
          setMarks([]);
          setLit(undefined);
        }}
        items={[
          ["videos", "Video ideas", live.length],
          ["moments", "Moments", a?.events.length],
          ["stories", "Stories", a?.stories.length],
          ["transcript", "Transcript"],
          ["search", "Search"],
        ]}
      />
      <div className="pt-4">
        {tab === "videos" && (
          <>
            {live.length > 0 && (
              <div className="mb-3 flex justify-end">
                <Button icon={Plus} busy={planning} disabled={!a?.events.length} onClick={() => setPlan(true)}>
                  Find more videos
                </Button>
              </div>
            )}
            {concepts.data && live.length === 0 && (
              <Empty
                title={a?.events.length ? "No video ideas yet" : "Video ideas come after the analysis"}
                action={
                  a?.events.length ? (
                    <Button kind="primary" icon={Wand} busy={planning} onClick={() => setPlan(true)}>
                      Find videos
                    </Button>
                  ) : undefined
                }
              >
                Each idea is a separate story from the recording, with its own opening, build-up and ending.
              </Empty>
            )}
            <div className="divide-y divide-line">
              {live.map((c) => (
                <ConceptItem key={c.id} c={c} all={live} t={t} onSeek={seek} onShow={setMarks} />
              ))}
            </div>
          </>
        )}
        {tab === "moments" && a && <Moments events={a.events} media={id} onSeek={seek} />}
        {tab === "stories" && a && <Stories a={a} onSeek={seek} onLit={setLit} />}
        {tab === "transcript" && a && <Transcript id={id} a={a} duration={m.duration} t={t} onSeek={seek} />}
        {tab === "search" && <SearchTab media={id} onSeek={seek} ready={!!a?.status.utterances} />}
      </div>
      {menu.node}
      {auto && <AutopilotDialog media={m} onClose={() => setAuto(false)} />}
      {plan && <PlanDialog media={id} onClose={() => setPlan(false)} />}
      {rename !== null && (
        <Dialog
          title="Rename recording"
          onClose={() => setRename(null)}
          footer={
            <Button kind="primary" disabled={!rename.trim()} onClick={() => void attempt(rpc("media.rename", { id, name: rename })).then((r) => r && setRename(null))}>
              Rename
            </Button>
          }
        >
          <TextInput autoFocus aria-label="Name" value={rename} live={setRename} />
        </Dialog>
      )}
    </Page>
  );
}

function PlanDialog({ media, onClose }: { media: string; onClose: () => void }) {
  const [r, setR] = useState({ count: 4, minutes: 0, style: DEFAULT_STYLE, brief: "" });
  return (
    <Dialog
      title="Find videos"
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button kind="primary" onClick={() => void attempt(rpc("concepts.plan", { media, ...r })).then((j) => j && onClose())}>
            Find videos
          </Button>
        </>
      }
    >
      <WishFields {...r} countLabel="Ideas" set={(p) => setR((s) => ({ ...s, ...p }))} />
    </Dialog>
  );
}

function ConceptItem({ c, all, t, onSeek, onShow }: { c: Concept; all: Concept[]; t: Us; onSeek: (t: Us, play?: boolean) => void; onShow: (m: Mark[]) => void }) {
  const [open, setOpen] = useState(false);
  const [make, setMake] = useState(false);
  const jobs = activeJobs(useApp((s) => s.jobs));
  const job = jobs.find((j) => j.kind === "generate" && j.payload.concept === c.id);
  const marks = useMemo(() => c.beats.map((b) => ({ start: b.start, end: b.end, label: b.title })), [c.beats]);
  const update = (patch: object) => void attempt(rpc("concepts.update", { id: c.id, patch }));
  const beats = (list: Beat[]) => update({ beats: list });
  const patchBeat = (i: number, p: Partial<Beat>) => beats(c.beats.map((b, n) => (n === i ? { ...b, ...p } : b)));
  const move = (i: number, d: number) => {
    const l = [...c.beats];
    l.splice(i + d, 0, l.splice(i, 1)[0]);
    beats(l);
  };
  const reject = async () => {
    await attempt(rpc("concepts.update", { id: c.id, patch: { status: "rejected" } }));
    toast("Idea removed", "info", { label: "Undo", run: () => update({ status: c.status }) });
  };
  const overlap = c.overlaps.filter(([id]) => all.some((o) => o.id === id));
  return (
    <article className="py-5" onPointerEnter={() => onShow(marks)} onFocus={() => onShow(marks)}>
      <div className="flex items-start gap-5">
        <Thumb id={c.media_id} t={c.beats[0]?.start ?? 0} className="hidden h-[90px] w-40 shrink-0 rounded-sm lg:flex" />
        <div className="min-w-0 flex-1">
          <h3 className="font-display text-lg font-semibold">{c.title}</h3>
          <p className="selectable mt-1 max-w-[78ch] text-base text-muted">{c.synopsis}</p>
          <p className="mt-2 flex flex-wrap items-center gap-x-3 gap-y-1 text-sm text-faint">
            <span>about {length(c.target)}</span>
            <span>{c.beats.length} sections</span>
            <span>from {clock(Math.min(...c.beats.map((b) => b.start)))} to {clock(Math.max(...c.beats.map((b) => b.end)))}</span>
            {overlap.map(([id, r]) => (
              <span key={id} className="text-mark-text">
                shares {Math.round(r * 100)}% with “{all.find((o) => o.id === id)?.title}”
              </span>
            ))}
          </p>
        </div>
        <div className="flex shrink-0 items-center gap-1.5">
          <Button kind="ghost" aria-expanded={open} onClick={() => setOpen(!open)}>
            {open ? "Close" : "Review"}
          </Button>
          {c.project_id ? (
            <Button kind="primary" onClick={() => go("editor", c.project_id!)}>
              Open timeline
            </Button>
          ) : (
            <Button kind="primary" busy={!!job} onClick={() => setMake(true)}>
              Create timeline
            </Button>
          )}
        </div>
      </div>
      {job && <JobLine job={job} />}
      {open && (
        <div className="appear mt-5 grid grid-cols-[1fr_320px] gap-8">
          <div>
            <h4 className="mb-1 text-sm font-semibold">Sections</h4>
            <ol className="divide-y divide-line border-y border-line">
              {c.beats.map((b, i) => (
                <li key={`${b.start}-${i}`} className="group py-2.5">
                  <div className="flex items-center gap-2">
                    <IconButton icon={Play} size={14} label={`Play from ${clock(b.start)}`} onClick={() => onSeek(b.start, true)} />
                    <TextInput aria-label="Section title" value={b.title} commit={(v) => patchBeat(i, { title: v })} className="h-7 border-transparent bg-transparent px-1.5 font-medium" />
                    <TimeInput label="Section start" value={b.start} commit={(v) => patchBeat(i, { start: v })} />
                    <TimeInput label="Section end" value={b.end} commit={(v) => patchBeat(i, { end: v })} />
                    <IconButton icon={ArrowUp} size={14} label="Move up" disabled={i === 0} onClick={() => move(i, -1)} />
                    <IconButton icon={ArrowDown} size={14} label="Move down" disabled={i === c.beats.length - 1} onClick={() => move(i, 1)} />
                    <IconButton icon={Trash2} size={14} label="Remove section" disabled={c.beats.length === 1} onClick={() => beats(c.beats.filter((_, n) => n !== i))} />
                  </div>
                  <p className="pr-28 pl-[44px] text-sm text-muted">
                    <span className="text-faint">{words(b.role)}.</span> {b.purpose}
                  </p>
                </li>
              ))}
            </ol>
            <Button kind="ghost" className="mt-2" icon={Plus} onClick={() => beats([...c.beats, { role: "context", title: "New section", purpose: "", start: Math.round(t), end: Math.round(Math.min(t + 60 * SEC, c.source_duration)), events: [] }])}>
              Add section at {clock(t)}
            </Button>
          </div>
          <div className="space-y-4">
            <Field label="Title">
              <TextInput value={c.title} commit={(title) => update({ title })} />
            </Field>
            {c.alternatives.length > 0 && (
              <div className="flex flex-col items-start gap-1">
                {c.alternatives.map((x) => (
                  <button key={x} type="button" className="text-left text-sm text-muted hover:text-text" onClick={() => update({ title: x, alternatives: [c.title, ...c.alternatives.filter((y) => y !== x)] })}>
                    {x}
                  </button>
                ))}
              </div>
            )}
            <Field label="Opening">
              <TextArea value={c.hook} commit={(hook) => update({ hook })} />
            </Field>
            <Field label="Ending">
              <TextArea value={c.ending} commit={(ending) => update({ ending })} />
            </Field>
            {c.thumbnail && (
              <div>
                <span className="mb-1 block text-sm text-muted">Thumbnail idea</span>
                <p className="selectable text-sm">{c.thumbnail}</p>
              </div>
            )}
            {c.why && (
              <div>
                <span className="mb-1 block text-sm text-muted">Why this works</span>
                <p className="selectable text-sm">{c.why}</p>
              </div>
            )}
            <div className="flex gap-2 pt-1">
              {c.project_id && (
                <Button busy={!!job} onClick={() => setMake(true)}>
                  New version
                </Button>
              )}
              <Button kind="danger" icon={Trash2} onClick={() => void reject()}>
                Remove idea
              </Button>
            </div>
          </div>
        </div>
      )}
      {make && <MakeDialog c={c} onClose={() => setMake(false)} />}
    </article>
  );
}

function MakeDialog({ c, onClose }: { c: Concept; onClose: () => void }) {
  const [r, setR] = useState({ count: 1, minutes: Math.max(1, Math.round(c.target / 60 / SEC)), style: DEFAULT_STYLE, brief: "" });
  const { count: _, ...rest } = r;
  return (
    <Dialog
      title="Create timeline"
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button kind="primary" onClick={() => void attempt(rpc("concepts.generate", { concept: c.id, ...rest })).then((j) => j && onClose())}>
            Create
          </Button>
        </>
      }
    >
      <p className="mb-4 text-sm text-muted">{c.title}</p>
      <WishFields {...r} set={(p) => setR((s) => ({ ...s, ...p }))} />
    </Dialog>
  );
}

function Moments({ events, media, onSeek }: { events: StreamEvent[]; media: string; onSeek: (t: Us, play?: boolean) => void }) {
  const [cat, setCat] = useState("");
  const [sort, setSort] = useState("time");
  const [n, setN] = useState(60);
  const cats = useMemo(() => [...new Set(events.map((e) => e.category))].sort(), [events]);
  const list = useMemo(() => {
    const l = events.filter((e) => !cat || e.category === cat);
    return sort === "time" ? l : [...l].sort((a, b) => b.importance - a.importance);
  }, [events, cat, sort]);
  if (!events.length) return <Empty title="No moments yet">Analyse the recording to find reactions, conversations, wins, fails and everything between.</Empty>;
  return (
    <>
      <div className="mb-3 flex gap-2">
        <Select className="w-44" label="Kind" value={cat} onChange={setCat} options={[["", "All kinds"], ...cats.map((c) => [c, words(c)] as [string, string])]} />
        <Select className="w-44" label="Order" value={sort} onChange={setSort} options={[["time", "In order"], ["best", "Strongest first"]]} />
      </div>
      <ul className="divide-y divide-line">
        {list.slice(0, n).map((e) => (
          <li key={e.id} className="relative flex items-center gap-4 py-2 hover:bg-panel">
            <Thumb id={media} t={(e.start + e.end) / 2} className="h-[50px] w-[88px] shrink-0 rounded-sm" />
            <div className="min-w-0 flex-1">
              <button type="button" onClick={() => onSeek(e.start, true)} className="block text-left text-base font-medium after:absolute after:inset-0">
                {e.title}
              </button>
              <p className="line-clamp-2 max-w-[90ch] text-sm text-muted">{e.description}</p>
            </div>
            <Tag>{words(e.category)}</Tag>
            <span className="w-28 text-right text-sm text-muted">
              {clock(e.start)}–{clock(e.end)}
            </span>
          </li>
        ))}
      </ul>
      {list.length > n && (
        <Button className="mt-3" onClick={() => setN(n + 100)}>
          Show more ({list.length - n})
        </Button>
      )}
    </>
  );
}

function Stories({ a, onSeek, onLit }: { a: Analysis; onSeek: (t: Us, play?: boolean) => void; onLit: (s: Set<string>) => void }) {
  const by = useMemo(() => new Map(a.events.map((e) => [e.id, e])), [a.events]);
  if (!a.stories.length) return <Empty title="No stories yet">A story connects moments across the recording: a bet and its outcome, a problem and how it was solved.</Empty>;
  return (
    <div className="divide-y divide-line">
      {a.stories.map((s) => {
        const ids = new Set(s.events.map((e) => e[0]));
        return (
          <article key={s.id} className="grid grid-cols-[minmax(240px,360px)_1fr] gap-8 py-5" onPointerEnter={() => onLit(ids)}>
            <div>
              <h3 className="font-display text-lg font-semibold">{s.title}</h3>
              <p className="selectable mt-1 text-base text-muted">{s.summary}</p>
            </div>
            <ol className="border-l border-line-strong">
              {s.events.map(([id, role]) => {
                const e = by.get(id);
                if (!e) return null;
                const why = a.links.find((l) => l.dst === id && ids.has(l.src));
                return (
                  <li key={id} className="relative pb-3 pl-5 last:pb-0">
                    <span className="absolute top-[7px] -left-[4px] h-[7px] w-[7px] rounded-full bg-mark" />
                    <button type="button" className="text-left hover:text-mark-text" onClick={() => onSeek(e.start, true)}>
                      <span className="mr-2 text-sm text-muted">{clock(e.start)}</span>
                      <span className="text-base">{e.title}</span>
                    </button>
                    <span className="ml-2 text-sm text-faint">{words(role)}</span>
                    {why && <p className="text-sm text-faint">{why.reason}</p>}
                  </li>
                );
              })}
            </ol>
          </article>
        );
      })}
    </div>
  );
}

function useNear(ref: RefObject<HTMLElement | null>, f: () => void) {
  useEffect(() => {
    if (!ref.current) return;
    const o = new IntersectionObserver((e) => e[0].isIntersecting && f(), { rootMargin: "600px" });
    o.observe(ref.current);
    return () => o.disconnect();
  });
}

function Transcript({ id, a, duration, t, onSeek }: { id: string; a: Analysis; duration: Us; t: Us; onSeek: (t: Us, play?: boolean) => void }) {
  const [from, setFrom] = useState(() => Math.max(0, Math.floor(t / 6e8) * 6e8));
  const [span, setSpan] = useState(1.2e9);
  const to = Math.min(duration, from + span);
  const q = useQuery<Utterance[]>("analysis.transcript", { id, from: Math.round(from), to: Math.round(to) }, ["analysis"]);
  const [last, setLast] = useState<Utterance[]>([]);
  useEffect(() => {
    if (q.data) setLast(q.data);
  }, [q.data]);
  const end = useRef<HTMLDivElement>(null);
  useNear(end, () => q.data && to < duration && setSpan(span + 1.2e9));
  const names = new Map(a.speakers.map((s) => [s.idx, s.name || `Speaker ${s.idx + 1}`]));
  if (!a.status.utterances) return <Empty title="No transcript yet">The transcript is written during the analysis.</Empty>;
  return (
    <div className="grid grid-cols-[1fr_260px] gap-8">
      <div>
        {from > 0 && (
          <Button kind="ghost" onClick={() => setFrom(Math.max(0, from - 6e8))}>
            Show from {clock(Math.max(0, from - 6e8))}
          </Button>
        )}
        <div className="selectable max-w-[80ch]">
          {last.map((u, i) => (
            <p key={u.id} className={cx("grid grid-cols-[64px_1fr] py-0.5 text-base", t >= u.start && t < u.end && "bg-mark-soft")}>
              <button type="button" className="text-left text-sm text-faint hover:text-text" onClick={() => onSeek(u.start, true)}>
                {clock(u.start)}
              </button>
              <span>
                {names.size > 1 && u.speaker !== null && u.speaker !== last[i - 1]?.speaker && <b className="mr-2 font-semibold">{names.get(u.speaker)}</b>}
                {u.text}
              </span>
            </p>
          ))}
        </div>
        <div ref={end} className="h-6" />
      </div>
      <div className="space-y-4">
        <Field label="Jump to">
          <TimeInput
            label="Jump to time"
            value={from}
            commit={(v) => {
              setFrom(clamp(v, 0, Math.max(0, duration - SEC)));
              setSpan(1.2e9);
            }}
          />
        </Field>
        {a.speakers.length > 0 && (
          <div>
            <h3 className="mb-1 text-sm text-muted">Speakers</h3>
            {a.speakers.map((s) => (
              <div key={s.idx} className="mb-1.5 flex items-center gap-2">
                <TextInput aria-label={`Name of speaker ${s.idx + 1}`} placeholder={`Speaker ${s.idx + 1}`} value={s.name ?? ""} commit={(name) => void attempt(rpc("analysis.rename_speaker", { id, idx: s.idx, name }))} />
                <span className="w-16 text-right text-xs text-faint">{length(s.seconds * SEC)}</span>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}

export const HIT: Record<Hit["kind"], string> = { speech: "Said", event: "Moment", topic: "Topic", picture: "Picture", screen_text: "On screen" };

function SearchTab({ media, onSeek, ready }: { media: string; onSeek: (t: Us, play?: boolean) => void; ready: boolean }) {
  const [text, set] = useState("");
  const query = useDeferredValue(text.trim());
  const [stable, setStable] = useState("");
  useEffect(() => {
    const i = setTimeout(() => setStable(query), 300);
    return () => clearTimeout(i);
  }, [query]);
  const q = useSearch(media, stable, 60);
  if (!ready) return <Empty title="Search works after the analysis">You will be able to look for something said, shown or done anywhere in the recording.</Empty>;
  return (
    <>
      <div className="relative max-w-xl">
        <Search size={15} className="absolute top-2 left-2.5 text-faint" aria-hidden />
        <TextInput autoFocus aria-label="Search the recording" placeholder="the horse gets stolen, chat laughs, red health bar…" value={text} live={set} className="pl-8" />
      </div>
      {q.error && <Failure text={q.error} />}
      {q.data?.length === 0 && <p className="mt-4 text-muted">Nothing matches “{stable}”.</p>}
      {q.deeper && <p role="status" className="mt-3 text-sm text-muted">Looking by meaning and picture…</p>}
      <ul className="mt-3 divide-y divide-line">
        {q.data?.map((h, i) => (
          <li key={i} className="relative flex items-center gap-4 py-2 hover:bg-panel">
            <Thumb id={media} t={h.start} className="h-[50px] w-[88px] shrink-0 rounded-sm" />
            <button type="button" onClick={() => onSeek(h.start, true)} className="min-w-0 flex-1 text-left text-base after:absolute after:inset-0">
              {h.text || "Similar picture"}
            </button>
            <Tag>{HIT[h.kind]}</Tag>
            <span className="w-16 text-right text-sm text-muted">{clock(h.start)}</span>
          </li>
        ))}
      </ul>
    </>
  );
}
