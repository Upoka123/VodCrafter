import { ArrowLeft, CalendarClock, Check, ChevronDown, ExternalLink, ImagePlus, Images, Plus, RotateCcw, Settings2, Sparkles, ThumbsUp, Trash2, X } from "lucide-react";
import { useState } from "react";
import { rpc, url, useQuery } from "../lib/api";
import { ago, clock, cx, SEC, when } from "../lib/format";
import { activeJobs, attempt, browse, confirm, copy, go, IMAGE, pickFiles, toast, useApp } from "../lib/store";
import type { Account, Cover, Export, Package, Privacy, ProjectSummary, Publication, When } from "../lib/types";
import { JobLine, Page, parseClock, Section, Thumb } from "../ui/common";
import { Button, ColorInput, Dialog, Empty, Failure, Field, IconButton, Select, Slider, Switch, Tabs, Tag, TextArea, TextInput } from "../ui/kit";
import { Avatar, describe, plan, PRIVACY, ScheduleDialog, useYouTube, WHEN } from "./Channel";

const LIMIT = 100;
const local = (ms: number) => new Date(ms - new Date(ms).getTimezoneOffset() * 6e4).toISOString().slice(0, 16);

const STATE: Record<Publication["status"], [string, "plain" | "mark" | "ok" | "danger"]> = {
  review: ["Needs your approval", "mark"],
  queued: ["In the queue", "plain"],
  uploading: ["Uploading", "plain"],
  uploaded: ["On YouTube", "ok"],
  failed: ["Failed", "danger"],
};

function PublicationRow({ p, project, account }: { p: Publication; project?: ProjectSummary; account?: Account }) {
  const jobs = activeJobs(useApp((s) => s.jobs));
  const job = jobs.find((j) => j.kind === "upload" && j.payload.publication === p.id);
  const [edit, setEdit] = useState(false);
  const open = !p.video_id && ["review", "queued", "failed"].includes(p.status);
  const change = (publish_at: number | null, privacy: Privacy) => void attempt(rpc("youtube.reschedule", { id: p.id, publish_at, privacy }));
  const remove = async () => {
    const ok = p.status === "uploaded" || (await confirm("Take this video out of the plan?", "It is not uploaded. The project and its texts stay.", "Take out"));
    if (ok) await attempt(rpc("youtube.remove", { id: p.id }));
  };
  return (
    <li className="py-3">
      <div className="flex items-center gap-4">
        <Thumb id={project?.poster?.[0] ?? null} t={project?.poster?.[1] ?? 0} className="h-[54px] w-24 shrink-0 rounded-sm" />
        <div className="min-w-0 flex-1">
          <button type="button" disabled={!project} onClick={() => go("publish", p.project_id)} className="block max-w-full truncate text-left text-base font-medium enabled:hover:underline">
            {project?.name ?? "Deleted project"}
          </button>
          <div className="flex items-center gap-1.5 text-sm text-muted">
            <Avatar a={account} size={16} />
            <span className="truncate">
              {account?.name} · {p.status === "uploaded" && (!p.publish_at || p.publish_at < Date.now()) ? ago(p.publish_at ?? p.created_at) : p.publish_at ? `appears ${when(p.publish_at)}` : p.privacy === "public" ? "appears when uploaded" : p.privacy}
            </span>
          </div>
        </div>
        <Tag tone={STATE[p.status][1]}>{STATE[p.status][0]}</Tag>
        {(p.status === "review" || p.status === "failed") && (
          <Button kind="primary" icon={p.status === "failed" ? RotateCcw : Check} onClick={() => void attempt(rpc("youtube.upload", { id: p.id }))}>
            {p.status === "failed" ? "Try again" : "Approve"}
          </Button>
        )}
        {p.video_id && (
          <Button icon={ExternalLink} onClick={() => void browse(`https://studio.youtube.com/video/${p.video_id}/edit`)}>
            Studio
          </Button>
        )}
        {open && <IconButton icon={CalendarClock} label="Change the time" active={edit} onClick={() => setEdit(!edit)} />}
        <IconButton icon={Trash2} label="Remove from the list" onClick={() => void remove()} />
      </div>
      {p.error && <p className="selectable mt-2 text-sm text-danger">{p.error}</p>}
      {job && <JobLine job={job} />}
      {edit && open && (
        <div className="appear mt-3 flex items-end gap-4 pl-28">
          <Field label="Visibility">
            <Select className="w-32" value={p.privacy} options={PRIVACY} onChange={(v) => change(p.publish_at, v as Privacy)} />
          </Field>
          {p.privacy === "public" && (
            <Field label="Appears">
              <input type="datetime-local" value={p.publish_at ? local(p.publish_at) : ""} min={local(Date.now())} onChange={(e) => change(e.target.value ? new Date(e.target.value).getTime() : null, p.privacy)} className="h-8 rounded-md border border-line bg-bg px-2 text-sm" />
            </Field>
          )}
          {p.publish_at && (
            <Button kind="ghost" onClick={() => change(null, p.privacy)}>
              As soon as uploaded
            </Button>
          )}
        </div>
      )}
    </li>
  );
}

function Overview() {
  const yt = useYouTube();
  const projects = useQuery<ProjectSummary[]>("projects.list", {}, ["project"]);
  const [schedule, setSchedule] = useState<Account | null>(null);
  const row = (p: Publication) => <PublicationRow key={p.id} p={p} project={projects.data?.find((x) => x.id === p.project_id)} account={yt.data?.accounts.find((a) => a.id === p.account_id)} />;
  const pubs = yt.data?.publications ?? [];
  const ahead = pubs.filter((p) => p.status !== "uploaded" || (p.publish_at ?? 0) > Date.now()).sort((a, b) => (a.publish_at ?? a.created_at) - (b.publish_at ?? b.created_at));
  const past = pubs.filter((p) => !ahead.includes(p));
  const planned = new Set(pubs.map((p) => p.project_id));
  const free = projects.data?.filter((p) => p.clips > 0 && !planned.has(p.id)) ?? [];
  return (
    <Page title="Publish">
      {yt.error && <Failure text={yt.error} retry={yt.refresh} />}
      {yt.data && (
        <ul className="flex flex-wrap gap-3">
          {yt.data.accounts.map((a) => (
            <li key={a.id}>
              <button type="button" onClick={() => setSchedule(a)} className="flex items-center gap-3 rounded-lg border border-line bg-panel py-2.5 pr-4 pl-3 text-left transition-colors hover:border-line-strong">
                <Avatar a={a} />
                <span>
                  <span className="block text-base font-medium">{a.name}</span>
                  <span className="block text-sm text-muted first-letter:uppercase">{describe(a.schedule)}</span>
                </span>
                <Settings2 size={15} className="ml-2 text-faint" aria-hidden />
              </button>
            </li>
          ))}
          <li>
            <button type="button" onClick={() => go("settings", "youtube")} className="flex h-full min-h-14 items-center gap-2 rounded-lg border border-dashed border-line-strong px-4 text-sm text-muted transition-colors hover:border-mark hover:text-text">
              <Plus size={16} aria-hidden /> {yt.data.accounts.length ? "Another channel" : "Connect a YouTube channel"}
            </button>
          </li>
        </ul>
      )}
      {ahead.length > 0 && (
        <Section title="Coming up">
          <ul className="stagger divide-y divide-line">{ahead.map(row)}</ul>
        </Section>
      )}
      <Section title="Ready to prepare">
        {projects.data && !free.length && <Empty title={pubs.length ? "Every video is planned" : "No videos yet"}>Edited projects appear here. VodCrafter writes title, description and chapters and draws covers for them.</Empty>}
        <ul className="stagger grid grid-cols-[repeat(auto-fill,minmax(210px,1fr))] gap-5">
          {free.map((p) => (
            <li key={p.id} className="group relative">
              <Thumb id={p.poster?.[0] ?? null} t={p.poster?.[1] ?? 0} h={270} className="aspect-video w-full rounded-md border border-line transition-[border-color] group-hover:border-line-strong" />
              <button type="button" onClick={() => go("publish", p.id)} className="mt-2 block w-full truncate text-left text-base font-medium after:absolute after:inset-0">
                {p.name}
              </button>
              <span className="text-sm text-muted">{clock(p.duration)}</span>
            </li>
          ))}
        </ul>
      </Section>
      {past.length > 0 && (
        <Section title="Published">
          <ul className="divide-y divide-line">{past.map(row)}</ul>
        </Section>
      )}
      {schedule && <ScheduleDialog account={schedule} onClose={() => setSchedule(null)} />}
    </Page>
  );
}

// ---- preview: the colours and sizes of YouTube itself, so the texts are judged as viewers see them

const YT = { font: "Roboto, Arial, sans-serif", dark: { bg: "#0f0f0f", text: "#f1f1f1", dim: "#aaaaaa", chip: "#272727" }, light: { bg: "#ffffff", text: "#0f0f0f", dim: "#606060", chip: "#f2f2f2" } };

function Description({ text, seek, dim }: { text: string; seek: (t: number) => void; dim: string }) {
  return (
    <p className="selectable text-[14px] leading-[20px] break-words whitespace-pre-wrap">
      {text.split(/(\bhttps?:\/\/\S+|#[\p{L}\p{N}_]+|^\d{1,2}(?::\d{2}){1,2}\b)/gmu).map((s, i) =>
        /^\d{1,2}(:\d{2}){1,2}$/.test(s) ? (
          <button key={i} type="button" className="text-[#3ea6ff]" onClick={() => seek((parseClock(s) ?? 0) / SEC)}>
            {s}
          </button>
        ) : /^(https?:|#)/.test(s) ? (
          <span key={i} className="text-[#3ea6ff]">
            {s}
          </span>
        ) : (
          s
        ),
      )}
      {!text && <span style={{ color: dim }}>No description yet</span>}
    </p>
  );
}

function Preview({ k, project, account, exported }: { k: Package | null; project: ProjectSummary; account?: Account; exported: Export | undefined }) {
  const [view, setView] = useState<"watch" | "feed">("watch");
  const [light, setLight] = useState(false);
  const [full, setFull] = useState(false);
  const [playing, setPlaying] = useState(false);
  const [player, setPlayer] = useState<HTMLVideoElement | null>(null);
  const c = light ? YT.light : YT.dark;
  const chosen = k?.covers.find((x) => x.id === k.cover) ?? k?.covers[0];
  const title = k?.title || project.name;
  const name = account?.name ?? "Your channel";
  const duration = clock(project.duration);
  const seek = (t: number) => {
    if (!exported) return toast("Export the video to jump to its chapters here.");
    setPlaying(true);
    if (player) {
      player.currentTime = t;
      void player.play();
    }
  };
  const cover = (cls: string) => (
    <span className={cx("relative block overflow-hidden", cls)} style={{ background: c.chip }}>
      {chosen?.file ? <img key={chosen.file} src={url.cover(chosen.file)} alt="Cover" className="crossfade h-full w-full object-cover" /> : <Thumb id={project.poster?.[0] ?? null} t={project.poster?.[1] ?? 0} h={360} className="h-full w-full" />}
      <span className="absolute right-1.5 bottom-1.5 rounded-[4px] bg-black/80 px-1 text-[12px] leading-[18px] font-medium text-white">{duration}</span>
    </span>
  );
  const others = [["w-3/4", "w-1/2"], ["w-full", "w-2/5"], ["w-2/3", "w-1/2"], ["w-5/6", "w-1/3"], ["w-3/5", "w-2/5"]];
  return (
    <section aria-label="Preview on YouTube">
      <div className="mb-3 flex items-end justify-between">
        <Tabs label="Preview" value={view} items={[["watch", "Video page"], ["feed", "Among other videos"]]} onChange={setView} className="flex-1" />
        <div className="ml-4 w-28">
          <Switch label="Light" on={light} onChange={setLight} />
        </div>
      </div>
      <div className="overflow-hidden rounded-xl border border-line p-5 transition-colors duration-300" style={{ background: c.bg, color: c.text, fontFamily: YT.font }}>
        {view === "watch" ? (
          <div key="watch" className="appear">
            <div className="relative aspect-video overflow-hidden rounded-xl bg-black">
              {playing && exported ? (
                <video ref={setPlayer} src={url.export(exported.id)} controls autoPlay className="h-full w-full" />
              ) : (
                <button type="button" disabled={!exported} onClick={() => setPlaying(true)} aria-label="Play the video" className="group h-full w-full">
                  {cover("h-full w-full")}
                  {exported && (
                    <span className="absolute inset-0 m-auto flex h-12 w-[68px] items-center justify-center rounded-xl bg-[#f03]/90 transition-transform duration-200 group-hover:scale-110">
                      <span className="ml-1 border-y-[9px] border-l-[15px] border-y-transparent border-l-white" />
                    </span>
                  )}
                </button>
              )}
            </div>
            <h2 className="selectable mt-3 text-[20px] leading-[28px] font-bold break-words">{title}</h2>
            <div className="mt-3 flex items-center gap-3">
              <Avatar a={account ?? { name, avatar: "" }} size={40} />
              <span className="min-w-0">
                <span className="block truncate text-[16px] leading-[22px] font-medium">{name}</span>
                <span className="block text-[12px]" style={{ color: c.dim }}>
                  {account?.handle || "@channel"}
                </span>
              </span>
              <span className="ml-3 rounded-full px-4 py-2 text-[14px] font-medium" style={{ background: c.text, color: c.bg }}>
                Subscribe
              </span>
              <span className="ml-auto flex items-center gap-2 rounded-full px-4 py-2 text-[14px]" style={{ background: c.chip }}>
                <ThumbsUp size={18} strokeWidth={1.6} aria-hidden /> Like
              </span>
            </div>
            <div className="mt-3 rounded-xl p-3" style={{ background: c.chip }}>
              <p className="mb-1 text-[14px] font-medium">Just now</p>
              <div className={cx(!full && "line-clamp-3")}>
                <Description text={full ? (k?.description ?? "") : (k?.description ?? "").replace(/\n+/g, "\n")} seek={seek} dim={c.dim} />
              </div>
              {(k?.description.length ?? 0) > 140 && (
                <button type="button" className="mt-1 text-[14px] font-medium" onClick={() => setFull(!full)}>
                  {full ? "Show less" : "...more"}
                </button>
              )}
            </div>
          </div>
        ) : (
          <div key="feed" className="appear grid grid-cols-3 gap-x-4 gap-y-7">
            {[0, 1, 2, 3, 4, 5].map((i) =>
              i === 1 ? (
                <div key={i}>
                  {cover("aspect-video rounded-xl")}
                  <div className="mt-3 flex gap-3">
                    <Avatar a={account ?? { name, avatar: "" }} />
                    <div className="min-w-0">
                      <p className="line-clamp-2 text-[16px] leading-[22px] font-medium">{title}</p>
                      <p className="mt-1 truncate text-[14px]" style={{ color: c.dim }}>
                        {name}
                      </p>
                      <p className="text-[14px]" style={{ color: c.dim }}>
                        Just now
                      </p>
                    </div>
                  </div>
                </div>
              ) : (
                <div key={i} aria-hidden className="opacity-60">
                  <div className="aspect-video rounded-xl" style={{ background: c.chip }} />
                  <div className="mt-3 flex gap-3">
                    <span className="h-9 w-9 shrink-0 rounded-full" style={{ background: c.chip }} />
                    <span className="flex-1 space-y-2 pt-1">
                      {others[i % others.length].map((w, n) => (
                        <span key={n} className={cx("block h-3.5 rounded", w)} style={{ background: c.chip }} />
                      ))}
                    </span>
                  </div>
                </div>
              ),
            )}
          </div>
        )}
      </div>
      {view === "feed" && title.length > 60 && <p className="mt-2 text-sm text-muted">Long titles are cut off after two lines here. The first 50 to 60 characters matter most.</p>}
    </section>
  );
}

// ---- editing

function Texts({ k, save }: { k: Package; save: (p: Partial<Package>) => void }) {
  const [draft, setDraft] = useState<string | null>(null);
  const n = [...(draft ?? k.title)].length;
  const chapter = (i: number, p: Partial<Package["chapters"][0]>) => save({ chapters: k.chapters.map((c, x) => (x === i ? { ...c, ...p } : c)) });
  return (
    <div className="space-y-5">
      <div>
        <Field label="Title" hint={<span className={cx(n > LIMIT && "text-danger")}>{`${n} of ${LIMIT} characters`}</span>}>
          <TextArea rows={2} value={draft ?? k.title} live={setDraft} onBlur={() => draft !== null && (draft.trim() && save({ title: draft.trim() }), setDraft(null))} />
        </Field>
        {k.titles.filter((t) => t !== k.title).length > 0 && (
          <ul className="stagger mt-2 space-y-0.5">
            {k.titles
              .filter((t) => t !== k.title)
              .map((t) => (
                <li key={t}>
                  <button type="button" onClick={() => save({ title: t })} className="w-full rounded-md px-2 py-1.5 text-left text-sm text-muted transition-colors hover:bg-hover hover:text-text">
                    {t}
                  </button>
                </li>
              ))}
          </ul>
        )}
      </div>
      <Field label="Description">
        <TextArea rows={6} value={k.body} commit={(body) => save({ body })} />
      </Field>
      <div>
        <div className="mb-1 flex items-center justify-between">
          <span className="text-sm text-muted">Chapters</span>
          <Button kind="ghost" icon={Plus} className="h-7 px-2" onClick={() => save({ chapters: [...k.chapters, { t: Math.min(k.duration - 10, (k.chapters.at(-1)?.t ?? -30) + 30), title: "New chapter" }] })}>
            Add
          </Button>
        </div>
        <ul className="space-y-1.5">
          {k.chapters.map((c, i) => (
            <li key={`${c.t}-${i}`} className="flex items-center gap-1.5">
              <TextInput
                aria-label={`Start of chapter ${i + 1}`}
                value={clock(c.t * SEC)}
                disabled={i === 0}
                className="w-[74px] shrink-0 px-2 text-right"
                commit={(v) => {
                  const t = parseClock(v);
                  if (t !== null) chapter(i, { t: t / SEC });
                }}
              />
              <TextInput aria-label={`Title of chapter ${i + 1}`} value={c.title} commit={(title) => title.trim() && chapter(i, { title })} />
              <IconButton icon={X} label={`Remove ${c.title}`} disabled={i === 0} onClick={() => save({ chapters: k.chapters.filter((_, x) => x !== i) })} />
            </li>
          ))}
        </ul>
        {k.chapters.length > 0 && k.chapters.length < 3 && <p className="mt-1 text-xs text-faint">YouTube shows chapters from three upwards.</p>}
      </div>
      <Field label="End of the description" hint="Links and credits">
        <TextArea rows={3} value={k.footer} commit={(footer) => save({ footer })} />
      </Field>
      <Field label="Tags" hint="Separated by commas">
        <TextArea rows={2} value={k.tags.join(", ")} commit={(v) => save({ tags: v.split(",").map((t) => t.trim()).filter(Boolean) })} />
      </Field>
      <Button onClick={() => void copy(`${k.title}\n\n${k.description}`, "Title and description copied")}>Copy title and description</Button>
    </div>
  );
}

const SIDES: [string, string][] = [["left", "Left"], ["right", "Right"], ["center", "Centre"]];
const BACKS: [string, string][] = [["scene", "The scene"], ["blur", "Blurred scene"], ["dark", "Darkened scene"], ["color", "Colour"]];

function Covers({ k, project, save }: { k: Package; project: string; save: (p: Partial<Package>) => void }) {
  const [busy, setBusy] = useState(false);
  const [at, setAt] = useState(0);
  const c = k.covers.find((x) => x.id === k.cover) ?? k.covers[0];
  const draw = async (id: string, patch: Record<string, unknown>) => {
    setBusy(true);
    await attempt(rpc("package.cover", { project, id, patch }));
    setBusy(false);
  };
  const set = (p: Partial<Cover>) => c && void draw(c.id, p);
  const slide = (label: string, key: "zoom" | "text_size" | "text_x" | "text_y" | "person_size" | "person_x" | "person_y", min: number, max: number) => (
    <Field label={label}>
      <Slider label={label} min={min} max={max} value={c![key]} commit={(v) => set({ [key]: v })} />
    </Field>
  );
  return (
    <div className="space-y-5" aria-busy={busy}>
      <ul className="stagger grid grid-cols-2 gap-2.5">
        {k.covers.map((x) => (
          <li key={x.id} className="group relative">
            <button type="button" aria-pressed={x.id === c?.id} aria-label={`Use the cover “${x.text}”`} onClick={() => save({ cover: x.id })} className={cx("block w-full overflow-hidden rounded-md outline-2 outline-offset-2 transition-[outline-color,transform] duration-150 active:scale-[0.98]", x.id === c?.id ? "outline-mark" : "outline-transparent hover:outline-line-strong")}>
              {x.file && <img key={x.file} src={url.cover(x.file)} alt="" className="crossfade aspect-video w-full object-cover" />}
            </button>
            <IconButton icon={Trash2} label="Delete this cover" className="absolute top-1 right-1 bg-black/70 text-white opacity-0 group-hover:opacity-100 focus-visible:opacity-100" onClick={() => void attempt(rpc("package.remove_cover", { project, id: x.id }))} />
          </li>
        ))}
      </ul>
      <div className="rounded-md border border-line p-3">
        <Field label={`New cover from ${clock(at * SEC)}`}>
          <Slider label="Time in the video" min={0} max={Math.max(1, Math.floor(k.duration))} step={1} value={at} live={setAt} commit={setAt} />
        </Field>
        <div className="mt-2 flex gap-2">
          <Button icon={Images} busy={busy} onClick={() => void draw("", { at, text: c?.text ?? "" })}>
            Use this moment
          </Button>
          <Button icon={ImagePlus} busy={busy} onClick={() => void pickFiles("Choose a picture", IMAGE, false).then((p) => (p[0] ? draw("", { path: p[0], text: "" }) : undefined))}>
            Own picture
          </Button>
        </div>
      </div>
      {c && (
        <div key={c.id} className="space-y-4">
          <Field label="Words on the cover">
            <TextInput value={c.text} commit={(text) => set({ text })} />
          </Field>
          <div className="grid grid-cols-2 gap-4">
            <Field label="Text stands">
              <Select value={c.side} options={SIDES} onChange={(v) => set({ side: v as Cover["side"] })} />
            </Field>
            <Field label="Background">
              <Select value={c.background} options={BACKS} onChange={(v) => set({ background: v as Cover["background"] })} />
            </Field>
            {slide("Text size", "text_size", 0.4, 2)}
            {slide("Zoom", "zoom", 1, 3)}
            {slide("Text sideways", "text_x", -0.5, 0.5)}
            {slide("Text up and down", "text_y", -0.5, 0.5)}
          </div>
          <div className="flex gap-5">
            <Field label="Text">
              <ColorInput label="Text colour" value={c.look.color} commit={(color) => set({ look: { ...c.look, color } })} />
            </Field>
            <Field label="Outline">
              <ColorInput label="Outline colour" value={c.look.stroke_color} commit={(stroke_color) => set({ look: { ...c.look, stroke_color } })} />
            </Field>
            <Field label="Accent">
              <ColorInput label="Accent colour" value={c.tint} commit={(tint) => set({ tint })} />
            </Field>
          </div>
          <Switch label="Cut out the person" hint="Puts them in front, with an outline" on={c.look.cutout} onChange={(cutout) => set({ look: { ...c.look, cutout } })} />
          {c.look.cutout && (
            <div className="grid grid-cols-3 gap-4">
              {slide("Size", "person_size", 0.4, 2)}
              {slide("Sideways", "person_x", -0.5, 0.5)}
              {slide("Up and down", "person_y", -0.5, 0.5)}
            </div>
          )}
        </div>
      )}
    </div>
  );
}

function Release({ project, pubs, accounts, summary }: { project: string; pubs: Publication[]; accounts: Account[]; summary: ProjectSummary }) {
  const [account, setAccount] = useState(accounts[0]?.id ?? "");
  const [choice, setChoice] = useState<When | "" | "exact">("");
  const [exact, setExact] = useState(() => local(Date.now() + 864e5));
  const [privacy, setPrivacy] = useState<Privacy | "">("");
  const [busy, setBusy] = useState(false);
  const [schedule, setSchedule] = useState(false);
  const a = accounts.find((x) => x.id === account);
  const p = plan(account, { when: choice === "exact" ? "" : choice, privacy, publish_at: choice === "exact" && exact ? new Date(exact).getTime() : null });
  const next = useQuery<{ at: number | null }>(a ? "youtube.next" : null, { plan: p }, ["publication", "account"]);
  if (!accounts.length)
    return (
      <Empty title="No channel connected" action={<Button kind="primary" onClick={() => go("settings", "youtube")}>Connect YouTube</Button>}>
        With a connected channel the video is uploaded with its cover and appears at the time you choose. You can connect several.
      </Empty>
    );
  const send = async () => {
    setBusy(true);
    const r = await attempt(rpc<Publication>("youtube.publish", { project, plan: p }));
    if (r?.status === "review") await attempt(rpc("youtube.upload", { id: r.id }));
    setBusy(false);
    if (r) toast(r.publish_at ? `Planned for ${when(r.publish_at)}` : "On its way to YouTube");
  };
  const open = (privacy || a?.schedule.privacy) === "public";
  return (
    <div className="space-y-5">
      {pubs.length > 0 && (
        <ul className="divide-y divide-line">
          {pubs.map((x) => (
            <PublicationRow key={x.id} p={x} project={summary} account={accounts.find((y) => y.id === x.account_id)} />
          ))}
        </ul>
      )}
      <Field label="Channel">
        <Select value={account} options={accounts.map((x) => [x.id, x.name] as [string, string])} onChange={setAccount} />
      </Field>
      <Field label="Visibility">
        <Select value={privacy} options={[["", `As usual (${PRIVACY.find((x) => x[0] === a?.schedule.privacy)?.[1].toLowerCase()})`], ...PRIVACY]} onChange={(v) => setPrivacy(v as Privacy | "")} />
      </Field>
      {open && (
        <Field label="Appears">
          <Select value={choice} options={[["", "By the channel's schedule"], ...WHEN, ["exact", "At an exact time"]]} onChange={(v) => setChoice(v as typeof choice)} />
        </Field>
      )}
      {open && choice === "exact" && <input type="datetime-local" aria-label="Exact time" value={exact} min={local(Date.now())} onChange={(e) => setExact(e.target.value)} className="appear h-8 rounded-md border border-line bg-bg px-2 text-sm" />}
      <div className="rounded-md border border-line bg-panel p-3">
        <p className="text-sm text-muted">{open ? "Will appear" : "After the upload"}</p>
        <p key={next.data?.at ?? privacy} className="crossfade font-display text-lg font-semibold first-letter:uppercase">
          {next.error ?? (!open ? `${PRIVACY.find((x) => x[0] === (privacy || a?.schedule.privacy))?.[1]}, only you decide who sees it` : next.data?.at ? when(next.data.at) : "as soon as it is uploaded")}
        </p>
      </div>
      <div className="flex items-center gap-2">
        <Button kind="primary" busy={busy} disabled={!!next.error || pubs.some((x) => x.account_id === account && x.status !== "failed")} onClick={() => void send()}>
          {open && next.data?.at ? "Upload and schedule" : "Upload"}
        </Button>
        <Button kind="ghost" onClick={() => setSchedule(true)}>
          Channel schedule
        </Button>
      </div>
      <p className="text-xs text-faint">The video is exported first if there is no finished file of the current state.</p>
      {schedule && a && <ScheduleDialog account={a} onClose={() => setSchedule(false)} />}
    </div>
  );
}

function Wishes({ project, again, onClose }: { project: string; again: boolean; onClose: () => void }) {
  const [wishes, set] = useState("");
  const start = () => void attempt(rpc("package.make", { project, wishes })).then((j) => j && onClose());
  return (
    <Dialog
      title={again ? "Write them again" : "Write title and description"}
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button kind="primary" icon={Sparkles} onClick={start}>
            Start
          </Button>
        </>
      }
    >
      <Field label="Wishes" hint={again ? "The current texts and generated covers are replaced." : "Leave empty to follow the reference folder."}>
        <TextArea autoFocus value={wishes} live={set} placeholder="A calmer title, mention the guest by name…" />
      </Field>
    </Dialog>
  );
}

function Detail({ id }: { id: string }) {
  const projects = useQuery<ProjectSummary[]>("projects.list", {}, ["project"]);
  const q = useQuery<Package | null>("package.get", { project: id }, ["package", "project"]);
  const exportsQ = useQuery<Export[]>("export.list", {}, ["export"]);
  const yt = useYouTube();
  const job = activeJobs(useApp((s) => s.jobs)).find((j) => j.kind === "package" && j.project_id === id);
  const [tab, setTab] = useState<"text" | "cover" | "release">("text");
  const [ask, setAsk] = useState(false);
  const p = projects.data?.find((x) => x.id === id);
  if (projects.error || q.error) return <Page title="Publish"><Failure text={(projects.error || q.error)!} retry={() => (projects.refresh(), q.refresh())} /></Page>;
  if (projects.data && !p) return <Page title="Publish"><Empty title="This project no longer exists" action={<Button onClick={() => go("publish")}>Back</Button>} /></Page>;
  if (!p || q.data === undefined || !yt.data) return null;
  const k = q.data;
  const save = (patch: Partial<Package>) => void attempt(rpc("package.update", { project: id, patch }));
  const pubs = yt.data.publications.filter((x) => x.project_id === id);
  const account = yt.data.accounts.find((a) => a.id === pubs[0]?.account_id) ?? yt.data.accounts[0];
  return (
    <Page
      wide
      title={
        <span className="flex items-center gap-2">
          <IconButton icon={ArrowLeft} label="Back to Publish" onClick={() => go("publish")} />
          <span className="truncate">{p.name}</span>
        </span>
      }
      actions={
        <>
          <Button onClick={() => go("editor", id)}>Open in the editor</Button>
          <Button kind={k ? "plain" : "primary"} icon={Sparkles} busy={!!job} onClick={() => setAsk(true)}>
            {k ? "Write again" : "Write title and covers"}
          </Button>
        </>
      }
    >
      {job && <JobLine job={job} />}
      {k?.stale && !job && (
        <p className="appear mb-4 flex items-center gap-2 text-sm text-mark-text">
          <ChevronDown size={15} className="-rotate-90" aria-hidden /> The video was edited after these texts were written. Check the chapters.
        </p>
      )}
      <div className="grid grid-cols-[minmax(0,1fr)_380px] items-start gap-8">
        <Preview k={k} project={p} account={account} exported={exportsQ.data?.find((e) => e.project_id === id && e.exists)} />
        <div>
          <Tabs label="Edit" value={tab} items={[["text", "Text"], ["cover", "Covers", k?.covers.length], ["release", "Release"]]} onChange={setTab} className="mb-4" />
          <div key={tab} className="appear">
            {tab === "release" ? (
              <Release project={id} pubs={pubs} accounts={yt.data.accounts} summary={p} />
            ) : k ? (
              tab === "text" ? <Texts k={k} save={save} /> : <Covers k={k} project={id} save={save} />
            ) : (
              <div className="text-base text-muted">
                <p>VodCrafter reads what happens in the video and writes several titles, a description with chapters at the right times and tags. It also draws covers from the best moments.</p>
                <Button className="mt-4" onClick={() => save({ title: p.name.slice(0, LIMIT) })}>
                  Write it myself
                </Button>
              </div>
            )}
          </div>
        </div>
      </div>
      {ask && <Wishes project={id} again={!!k} onClose={() => setAsk(false)} />}
    </Page>
  );
}

export const Publish = ({ id }: { id?: string }) => (id ? <Detail key={id} id={id} /> : <Overview />);
