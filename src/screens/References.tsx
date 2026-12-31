import { Download, Film, Folder as FolderIcon, FolderOpen, FolderPlus, ImagePlus, Images, Plus, Smartphone, ThumbsDown, ThumbsUp, Trash2, Wand, X } from "lucide-react";
import { useState } from "react";
import { rpc, url, useQuery } from "../lib/api";
import { cx, length } from "../lib/format";
import { activeJobs, attempt, confirm, go, IMAGE, importFiles, pickFiles, toast, useApp, VIDEO } from "../lib/store";
import type { Concept, Folder, Media, Sample, StyleProfile } from "../lib/types";
import { useYouTube } from "./Channel";
import { CLIPS } from "./Clips";
import { JobLine, Page, Section, Thumb } from "../ui/common";
import { Button, ColorInput, Dialog, Empty, Failure, Field, IconButton, Select, Switch, Tabs, TextArea, TextInput } from "../ui/kit";

/** Holds titles, descriptions and covers for the whole channel. */
const CHANNEL = "channel";
const IDEAS = ["IRL", "Gaming", "Discord reactions", "Reactions", "Just chatting"];
const FONTS = ["Arial Black", "Impact", "Bahnschrift", "Segoe UI Black", "Arial", "Georgia", "Comic Sans MS"];

function NewFolder({ taken, onClose }: { taken: string[]; onClose: () => void }) {
  const [name, setName] = useState("");
  const [about, setAbout] = useState("");
  const [busy, setBusy] = useState(false);
  const create = async () => {
    setBusy(true);
    const f = await attempt(rpc<Folder>("folders.create", { name, about }));
    setBusy(false);
    if (!f) return;
    onClose();
    go("references", f.id);
  };
  return (
    <Dialog
      title="New folder"
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button kind="primary" busy={busy} disabled={!name.trim()} onClick={() => void create()}>
            Create
          </Button>
        </>
      }
    >
      <div className="space-y-4">
        <div>
          <Field label="Name">
            <TextInput autoFocus value={name} live={setName} onKeyDown={(e) => e.key === "Enter" && name.trim() && void create()} />
          </Field>
          <div className="mt-2 flex flex-wrap gap-1.5">
            {IDEAS.filter((i) => !taken.includes(i)).map((i) => (
              <Button key={i} className="h-7 px-2" onClick={() => setName(i)}>
                {i}
              </Button>
            ))}
          </div>
        </div>
        <Field label="What belongs here" hint="VodCrafter compares every new video with this and picks the folder that fits.">
          <TextArea value={about} live={setAbout} placeholder="Walking around outside, meeting people, travel and food" />
        </Field>
      </div>
    </Dialog>
  );
}

function AddVideos({ folder }: { folder: string }) {
  const [links, set] = useState("");
  const list = links.split(/\s+/).filter((l) => /^https?:\/\//.test(l));
  const open = async () => {
    const ids = await importFiles(await pickFiles("Add reference videos", VIDEO), "reference");
    // A folder learns from its videos by itself.
    for (const id of ids) await attempt(folder ? rpc("folders.assign", { media: id, folder }) : rpc("styles.learn", { id }));
  };
  const download = async () => {
    let n = 0;
    for (const l of list) if (await attempt(rpc("media.download", { url: l, role: "reference", folder }))) n++;
    if (!n) return;
    set("");
    toast(n === 1 ? "Download started" : `${n} downloads started`);
  };
  return (
    <div className="flex items-center gap-3 rounded-lg border border-line bg-panel p-4">
      <Button kind="primary" icon={FolderOpen} onClick={() => void open()}>
        Open videos
      </Button>
      <span className="text-sm text-faint">or</span>
      <form
        className="flex min-w-0 flex-1 items-center gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          void download();
        }}
      >
        <TextArea rows={links.includes("\n") ? 4 : 1} className="min-h-8" aria-label="Video addresses, one per line" placeholder="Paste video links, one per line" value={links} live={set} />
        <Button type="submit" icon={Download} disabled={!list.length}>
          {list.length > 1 ? `Download ${list.length}` : "Download"}
        </Button>
      </form>
    </div>
  );
}

/** Text that is learned from the references until the user writes their own. */
function Guide({ f, k, label, hint, rows = 4 }: { f: Folder; k: "title_guide" | "description_guide" | "cover_guide" | "footer" | "moment_guide"; label: string; hint?: string; rows?: number }) {
  return (
    <Field label={`${label}${k !== "footer" && f[k] ? (f.own.includes(k) ? " · yours" : " · learned") : ""}`} hint={hint}>
      <TextArea rows={rows} value={f[k]} placeholder={k === "footer" ? "Links, social pages, stream schedule…" : "Learned from the videos, or write your own"} commit={(v) => void attempt(rpc("folders.update", { id: f.id, patch: { [k]: v } }))} />
    </Field>
  );
}

const relearn = (f: Folder) => attempt(rpc("folders.learn", { id: f.id }));

interface Channel {
  name: string;
  handle: string;
  url: string;
  subscribers: number | null;
}

const short = (n: number) => new Intl.NumberFormat("en", { notation: "compact", maximumFractionDigits: 1 }).format(n);

/** The name of a channel is enough: its titles, descriptions and covers are read from YouTube. */
function ChannelLink({ f }: { f: Folder }) {
  const [text, set] = useState("");
  const [busy, setBusy] = useState(false);
  const [found, setFound] = useState<Channel[] | null>(null);
  const yt = useYouTube();
  const own = (yt.data?.accounts ?? []).filter((a) => a.channel && !f.channel.includes(a.channel));
  const use = async (channel: string) => {
    setBusy(true);
    const ok = await attempt(rpc("folders.update", { id: f.id, patch: { channel } }));
    setBusy(false);
    if (!ok) return;
    set("");
    setFound(null);
    if (channel) await relearn(f);
  };
  const search = async () => {
    const t = text.trim();
    // A link or an @handle means exactly one channel; a name may belong to several.
    if (t.startsWith("@") || /^(https?:\/\/|www\.|youtube\.com)/i.test(t)) return use(t);
    setBusy(true);
    const list = await attempt(rpc<Channel[]>("folders.channels", { name: t }));
    setBusy(false);
    if (list) setFound(list);
  };
  return (
    <div className="mb-4 rounded-lg border border-line bg-panel p-4">
      <form
        className="flex items-end gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          if (text.trim()) void search();
        }}
      >
        <div className="min-w-0 flex-1">
          <Field label="Learn from a YouTube channel">
            <TextInput value={text} live={(t) => (set(t), setFound(null))} placeholder="Name of the channel, @handle or link" />
          </Field>
        </div>
        <Button type="submit" kind="primary" icon={Wand} busy={busy} disabled={!text.trim()}>
          Learn
        </Button>
      </form>
      {found && (
        <ul className="stagger mt-3 divide-y divide-line border-t border-line">
          {!found.length && <li className="py-2.5 text-sm text-muted">No channel with this name. Try its @handle or link.</li>}
          {found.map((c) => (
            <li key={c.url} className="flex items-center gap-4 py-2">
              <div className="min-w-0 flex-1">
                <div className="truncate text-base font-medium">{c.name}</div>
                <div className="truncate text-sm text-muted">
                  {c.handle}
                  {c.subscribers !== null && ` · ${short(c.subscribers)} subscribers`}
                </div>
              </div>
              <Button busy={busy} onClick={() => void use(c.url)}>
                Learn from this
              </Button>
            </li>
          ))}
        </ul>
      )}
      {f.channel ? (
        <div className="mt-3 flex items-center gap-3 text-sm text-muted">
          <span className="min-w-0 truncate">
            Learned from {f.channel.replace(/^https:\/\/(www\.)?/, "")}
            {f.titles.length > 0 && `: ${f.titles.length} titles, ${f.samples.filter((s) => s.auto).length} descriptions, ${f.covers.filter((c) => c.includes("chan_")).length} covers`}
          </span>
          <button type="button" className="shrink-0 text-mark-text hover:underline" onClick={() => void relearn(f)}>
            Read again
          </button>
          <button type="button" className="shrink-0 hover:text-text hover:underline" onClick={() => void use("")}>
            Stop using it
          </button>
        </div>
      ) : (
        <p className="mt-2 text-xs text-faint">Its titles, descriptions and covers are read by themselves. No video is downloaded, and nothing changes about the editing.</p>
      )}
      {own.length > 0 && !found && (
        <div className="mt-3 flex flex-wrap items-center gap-2 text-sm text-muted">
          Your channels:
          {own.map((a) => (
            <Button key={a.id} className="h-7 px-2" onClick={() => void use(`https://www.youtube.com/channel/${a.channel}`)}>
              {a.name}
            </Button>
          ))}
        </div>
      )}
    </div>
  );
}

function TextExamples({ f }: { f: Folder }) {
  const [title, setTitle] = useState("");
  const [description, setDescription] = useState("");
  const [links, setLinks] = useState("");
  const urls = links.split(/\s+/).filter((l) => /^https:\/\//.test(l));
  const save = (samples: Sample[]) => attempt(rpc("folders.update", { id: f.id, patch: { samples } }));
  const add = async (more: Partial<Sample>[]) => {
    if (!(await save([...f.samples, ...more.map((m) => ({ url: "", title: "", description: "", cover: "", auto: false, ...m }))]))) return false;
    void relearn(f);
    return true;
  };
  return (
    <>
      <div className="grid grid-cols-2 gap-5">
        <form
          className="flex flex-col gap-3 rounded-lg border border-line bg-panel p-4"
          onSubmit={(e) => {
            e.preventDefault();
            void add([{ title: title.trim(), description: description.trim() }]).then((ok) => ok && (setTitle(""), setDescription("")));
          }}
        >
          <Field label="Example title">
            <TextInput value={title} live={setTitle} placeholder="I Survived 24 Hours in Tokyo With 0 Yen" />
          </Field>
          <Field label="Example description">
            <TextArea rows={5} value={description} live={setDescription} placeholder="Paste a whole description, links included" />
          </Field>
          <Button type="submit" icon={Plus} className="self-start" disabled={!title.trim() && !description.trim()}>
            Add example
          </Button>
        </form>
        <form
          className="flex flex-col gap-3 rounded-lg border border-line bg-panel p-4"
          onSubmit={(e) => {
            e.preventDefault();
            void add(urls.map((url) => ({ url }))).then((ok) => ok && setLinks(""));
          }}
        >
          <Field label="Or from video links" hint="Reads only title, description and cover. The videos are not downloaded.">
            <TextArea rows={7} value={links} live={setLinks} placeholder="Paste YouTube links, one per line" />
          </Field>
          <Button type="submit" icon={Plus} className="self-start" disabled={!urls.length}>
            {urls.length > 1 ? `Read ${urls.length} videos` : "Read video"}
          </Button>
        </form>
      </div>
      {f.samples.length > 0 && (
        <ul className="stagger mt-4 divide-y divide-line border-y border-line">
          {f.samples.map((x, i) => (
            <li key={`${i}${x.url}${x.title}`} className="flex items-center gap-4 py-2.5">
              {x.cover && <img src={url.cover(x.cover)} alt="" loading="lazy" className="aspect-video w-24 shrink-0 rounded-sm object-cover" />}
              <div className="min-w-0 flex-1">
                <div className="truncate text-base font-medium">{x.title || (x.url ? "Not read yet" : "Description only")}</div>
                <div className="line-clamp-2 text-sm text-muted">{x.description || x.url}</div>
              </div>
              {x.auto ? <span className="text-xs text-faint">From the channel</span> : <IconButton icon={Trash2} label="Remove example" onClick={() => void save(f.samples.filter((_, k) => k !== i))} />}
            </li>
          ))}
        </ul>
      )}
      <Section title="How VodCrafter writes them">
        <div className="grid grid-cols-2 gap-5">
          <Guide f={f} k="title_guide" label="Titles" />
          <Guide f={f} k="description_guide" label="Descriptions" />
          <div className="col-span-2">
            <Guide f={f} k="footer" label="End of every description" hint="Added exactly as written" />
          </div>
        </div>
      </Section>
    </>
  );
}

function CoverExamples({ f }: { f: Folder }) {
  const patch = (p: Partial<Folder>) => void attempt(rpc("folders.update", { id: f.id, patch: p }));
  const look = (p: Partial<Folder["look"]>) => patch({ look: { ...f.look, ...p } });
  const add = async () => {
    const paths = await pickFiles("Add example covers", IMAGE);
    if (paths.length && (await attempt(rpc("folders.covers", { id: f.id, paths })))) void relearn(f);
  };
  const read = f.samples.filter((s) => s.cover && !s.auto);
  return (
    <>
      <div className="flex items-center gap-4 rounded-lg border border-line bg-panel p-4">
        <Button kind="primary" icon={ImagePlus} onClick={() => void add()}>
          Add covers
        </Button>
        <p className="text-sm text-muted">Pictures of covers you like, yours or from other channels. Five to ten show the look well.</p>
      </div>
      {f.covers.length + read.length > 0 && (
        <ul className="stagger mt-4 grid grid-cols-[repeat(auto-fill,minmax(180px,1fr))] gap-3">
          {f.covers.map((c) => (
            <li key={c} className="group relative">
              <img src={url.cover(c)} alt="Example cover" loading="lazy" className="aspect-video w-full rounded-md object-cover" />
              <IconButton icon={X} label="Remove example" className="absolute top-1 right-1 bg-black/70 text-white opacity-0 group-hover:opacity-100 focus-visible:opacity-100" onClick={() => patch({ covers: f.covers.filter((x) => x !== c) })} />
            </li>
          ))}
          {read.map((s) => (
            <li key={s.cover}>
              <img src={url.cover(s.cover)} alt={`Cover of ${s.title}`} title={s.title} loading="lazy" className="aspect-video w-full rounded-md object-cover" />
            </li>
          ))}
        </ul>
      )}
      <Section title="How VodCrafter makes them">
        <div className="grid grid-cols-2 gap-5">
          <Guide f={f} k="cover_guide" label="Composition" rows={8} />
          <div className="space-y-3">
            <Field label="Lettering">
              <Select value={f.look.font} options={FONTS.includes(f.look.font) ? FONTS : [f.look.font, ...FONTS]} onChange={(font) => look({ font })} />
            </Field>
            <div className="flex gap-5">
              <Field label="Colour">
                <ColorInput label="Text colour" value={f.look.color} commit={(color) => look({ color })} />
              </Field>
              <Field label="Outline">
                <ColorInput label="Outline colour" value={f.look.stroke_color} commit={(stroke_color) => look({ stroke_color })} />
              </Field>
              <Field label="Box">
                <ColorInput label="Box colour" value={f.look.box_color} commit={(box_color) => look({ box_color })} />
              </Field>
            </div>
            <Switch label="Capital letters" on={f.look.uppercase} onChange={(uppercase) => look({ uppercase })} />
            <Switch label="Cut out the person" hint="Puts them in front of the scene" on={f.look.cutout} onChange={(cutout) => look({ cutout })} />
          </div>
        </div>
      </Section>
    </>
  );
}

const useLearning = (id: string) => activeJobs(useApp((s) => s.jobs)).find((j) => j.kind === "folder" && j.payload.folder === id);

/** Titles, descriptions and covers for every video of the channel. Editing is learned from videos only. */
function ChannelStyle() {
  const q = useQuery<Folder>("folders.get", { id: CHANNEL }, ["folder"]);
  const [tab, setTab] = useState<"text" | "covers">("text");
  const job = useLearning(CHANNEL);
  const f = q.data;
  if (q.error) return <Failure text={q.error} retry={q.refresh} />;
  if (!f) return null;
  return (
    <>
      <p className="mb-4 max-w-[68ch] text-base text-muted">Show VodCrafter which titles, descriptions and covers suit your channel, and it makes new ones the same way. This changes nothing about how videos are cut. A folder can have its own.</p>
      <ChannelLink f={f} />
      {job && <JobLine job={job} />}
      <Tabs label="Examples" className="mt-2 mb-5" value={tab} onChange={setTab} items={[["text", "Titles and descriptions", f.samples.length], ["covers", "Covers", f.covers.length + f.samples.filter((s) => s.cover && !s.auto).length]]} />
      {tab === "text" ? <TextExamples f={f} /> : <CoverExamples f={f} />}
    </>
  );
}

/** Teaches upright clips: examples, rules in words, and the verdicts given on earlier clips. */
function ClipStyle({ children }: { children: React.ReactNode }) {
  const q = useQuery<Folder>("folders.get", { id: CLIPS }, ["folder", "media"]);
  const rated = useQuery<Concept[]>("concepts.list", {}, ["concept"]).data?.filter((c) => c.short && c.rating !== 0) ?? [];
  const [channel, setChannel] = useState("");
  const [busy, setBusy] = useState(false);
  const job = useLearning(CLIPS);
  const f = q.data;
  if (q.error) return <Failure text={q.error} retry={q.refresh} />;
  if (!f) return null;
  const patch = (p: Partial<Folder>) => void attempt(rpc("folders.update", { id: CLIPS, patch: p }));
  const study = async () => {
    setBusy(true);
    const l = await attempt(rpc<unknown[]>("clips.study", { channel }));
    setBusy(false);
    if (!l) return;
    setChannel("");
    toast(l.length === 1 ? "1 clip is being downloaded" : `${l.length} clips are being downloaded`);
  };
  return (
    <>
      <p className="mb-4 max-w-[68ch] text-base text-muted">Show VodCrafter clips that work, and it finds and cuts yours the same way: which moments, how they start, how fast they are, how the picture is framed and what stands on it. Nothing here changes long videos.</p>
      <form
        className="mb-3 flex items-end gap-2 rounded-lg border border-line bg-panel p-4"
        onSubmit={(e) => {
          e.preventDefault();
          if (channel.trim()) void study();
        }}
      >
        <div className="min-w-0 flex-1">
          <Field label="Learn from the six most watched recent clips of a channel">
            <TextInput value={channel} live={setChannel} placeholder="TikTok @name, or the link of a TikTok or YouTube channel" />
          </Field>
        </div>
        <Button type="submit" kind="primary" icon={Wand} busy={busy} disabled={!channel.trim()}>
          Learn
        </Button>
      </form>
      <AddVideos folder={CLIPS} />
      {job && <JobLine job={job} />}
      {children}
      <Section
        title="How VodCrafter makes clips"
        action={
          <div className="flex gap-1">
            {f.style && (
              <Button kind="ghost" onClick={() => go("styles", f.style)}>
                Cuts and captions
              </Button>
            )}
            {f.media.length > 0 && (
              <Button kind="ghost" icon={Wand} busy={!!job} onClick={() => void relearn(f)}>
                Learn again
              </Button>
            )}
          </div>
        }
      >
        <div className="grid grid-cols-2 gap-5">
          <div className="col-span-2">
            <Field label="Your rules" hint="Always followed">
              <TextArea rows={3} value={f.rules} commit={(rules) => patch({ rules })} placeholder="Never longer than 40 seconds. Start with the punchline. No swearing in the headline." />
            </Field>
          </div>
          <Guide f={f} k="moment_guide" label="Which moments" rows={8} />
          <div className="space-y-4">
            <Field label="Picture">
              <Select
                label="Framing"
                value={f.layout || "auto"}
                options={[["auto", "Automatic, by what is shown"], ["fill", "Always fill the screen"], ["fit", "Whole picture on a blurred background"]]}
                onChange={(v) => patch({ layout: v as Folder["layout"] })}
              />
            </Field>
            <Guide f={f} k="title_guide" label="Text on the picture" rows={5} />
          </div>
          <div className="col-span-2">
            <Guide f={f} k="description_guide" label="Text of the post and hashtags" />
          </div>
        </div>
      </Section>
      <Section title="Your verdicts">
        {!rated.length && <p className="text-sm text-muted">Rate clips with thumbs up or down in a recording's Clips tab. A short reason helps most: the next clips follow it.</p>}
        <ul className="divide-y divide-line">
          {rated.map((c) => (
            <li key={c.id} className="flex items-center gap-3 py-2.5">
              {c.rating > 0 ? <ThumbsUp size={15} className="shrink-0 text-ok" aria-label="Liked" /> : <ThumbsDown size={15} className="shrink-0 text-danger" aria-label="Not liked" />}
              <div className="min-w-0 flex-1">
                <div className="truncate text-base font-medium">{c.title}</div>
                <div className="truncate text-sm text-muted">{c.note || c.synopsis}</div>
              </div>
              <IconButton icon={X} label={`Forget the verdict on ${c.title}`} onClick={() => void attempt(rpc("concepts.update", { id: c.id, patch: { rating: 0, note: "" } }))} />
            </li>
          ))}
        </ul>
      </Section>
    </>
  );
}

function FolderDetail({ f, children }: { f: Folder; children: React.ReactNode }) {
  const job = useLearning(f.id);
  const [tab, setTab] = useState<"videos" | "text" | "covers">("videos");
  const patch = (p: Partial<Folder>, name?: string) => void attempt(rpc("folders.update", { id: f.id, name, patch: p }));
  const remove = async () => {
    if (!(await confirm("Delete this folder?", `The videos of “${f.name}” stay in the library without a folder. What was learned from them together is removed.`, "Delete folder"))) return;
    if (await attempt(rpc("folders.delete", { id: f.id }))) go("references");
  };
  return (
    <>
      <div className="mb-4 flex items-start gap-3">
        <div className="min-w-0 flex-1 space-y-2">
          <TextInput aria-label="Folder name" value={f.name} commit={(v) => v.trim() && patch({}, v)} className="h-9 border-transparent bg-transparent px-0 text-lg font-semibold hover:px-2 focus:px-2" />
          <TextArea aria-label="What belongs here" rows={2} value={f.about} placeholder="What belongs here? This decides which new videos follow this folder." commit={(about) => patch({ about })} />
        </div>
        <Button icon={Wand} busy={!!job} onClick={() => void relearn(f)}>
          Learn again
        </Button>
        <IconButton icon={Trash2} label="Delete folder" className="h-8 w-8" onClick={() => void remove()} />
      </div>
      {job && <JobLine job={job} />}
      <Tabs label="Examples" className="mb-5" value={tab} onChange={setTab} items={[["videos", "Videos", f.media.length], ["text", "Titles and descriptions", f.samples.length], ["covers", "Covers", f.covers.length + f.samples.filter((s) => s.cover && !s.auto).length]]} />
      {tab === "videos" && (
        <>
          <AddVideos folder={f.id} />
          {children}
          <Section
            title="Editing"
            action={
              f.style ? (
                <Button kind="ghost" onClick={() => go("styles", f.style)}>
                  Open style
                </Button>
              ) : undefined
            }
          >
            <p className="text-sm text-muted">{f.style ? `One style from ${f.learned.length === 1 ? "one video" : `${f.learned.length} videos`}: pacing, zooms, transitions, captions and sound.` : "Add videos and VodCrafter learns how they are cut."}</p>
          </Section>
        </>
      )}
      {tab !== "videos" && (
        <>
          <p className="mb-4 max-w-[68ch] text-sm text-muted">Only for videos of this folder. What is empty here comes from Titles and covers of the whole channel. Titles, descriptions and covers of the folder's videos count as well.</p>
          <ChannelLink f={f} />
          {tab === "text" ? <TextExamples f={f} /> : <CoverExamples f={f} />}
        </>
      )}
    </>
  );
}

export function References({ id }: { id?: string }) {
  const q = useQuery<Media[]>("media.list", { role: "reference" }, ["media"]);
  const fq = useQuery<Folder[]>("folders.list", {}, ["folder", "media"]);
  const styles = useQuery<StyleProfile[]>("styles.list", {}, ["style"]);
  const jobs = activeJobs(useApp((s) => s.jobs));
  const [fresh, setFresh] = useState(false);
  const folders = (fq.data ?? []).filter((x) => x.id !== CHANNEL && x.id !== CLIPS);
  const channel = id === CHANNEL;
  const clips = id === CLIPS;
  const at = channel ? CHANNEL : clips ? CLIPS : (folders.find((x) => x.id === id)?.id ?? (id === "loose" ? "loose" : undefined));
  const f = folders.find((x) => x.id === id);
  const loose = q.data?.filter((m) => !m.folder_id) ?? [];
  const list = clips ? (q.data?.filter((m) => m.folder_id === CLIPS) ?? []) : f ? (q.data?.filter((m) => m.folder_id === f.id) ?? []) : id === "loose" ? loose : (q.data ?? []);
  const remove = async (m: Media) => {
    if (await confirm("Remove this reference?", `“${m.name}” leaves the library. Styles learned from it stay.`, "Remove")) await attempt(rpc("media.remove", { id: m.id, delete_download: !!m.origin?.startsWith("http") }));
  };
  const tab = (key: string | undefined, name: string, count?: number, Icon = FolderIcon) => (
    <button key={key ?? "all"} type="button" aria-current={at === key ? "page" : undefined} onClick={() => go("references", key)} className={cx("flex h-8 w-full items-center gap-2 rounded-md px-2 text-left text-sm", at === key ? "bg-hover font-semibold" : "text-muted hover:bg-hover/60 hover:text-text")}>
      <Icon size={15} strokeWidth={1.8} className="shrink-0" aria-hidden />
      <span className="min-w-0 flex-1 truncate">{name}</span>
      <span className="text-xs text-faint">{count}</span>
    </button>
  );
  const downloads = jobs.filter((j) => j.kind === "download" && j.payload.role === "reference" && (clips ? j.payload.folder === CLIPS : !f || j.payload.folder === f.id));
  const rows = (
    <>
      {downloads.map((j) => (
        <JobLine key={j.id} job={j} />
      ))}
      {q.data && !list.length && !downloads.length && (clips ? <p className="py-5 text-sm text-muted">Five to ten clips you wish were yours teach the most.</p> : f ? <p className="py-5 text-sm text-muted">Three to five videos of the same kind teach a folder well.</p> : <Empty icon={Film} title="No references yet">Add finished videos whose editing you like, sorted into folders such as IRL or gaming. Each folder becomes its own style.</Empty>)}
      <ul className="stagger mt-3 divide-y divide-line">
        {list.map((m) => {
          const job = jobs.find((j) => j.kind === "reference" && j.media_id === m.id);
          const learned = styles.data?.filter((s) => s.sources.includes(m.id)) ?? [];
          return (
            <li key={m.id} className="py-2.5">
              <div className="flex items-center gap-4">
                <Thumb id={m.id} t={m.duration * 0.2} className="h-[54px] w-24 shrink-0 rounded-sm" />
                <div className="min-w-0 flex-1">
                  <div className="truncate text-base font-medium">{m.name}</div>
                  <div className="truncate text-sm text-muted">
                    {length(m.duration)}
                    {!f && learned.map((s) => ` · ${s.name}`)}
                  </div>
                </div>
                <Select className="w-40" label={`Folder of ${m.name}`} value={m.folder_id ?? ""} options={[["", "No folder"], [CLIPS, "TikTok clips"], ...folders.map((x) => [x.id, x.name] as [string, string])]} onChange={(folder) => void attempt(rpc("folders.assign", { media: m.id, folder }))} />
                {!m.folder_id && (
                  <Button icon={Wand} busy={!!job} disabled={!m.online} onClick={() => void attempt(rpc("styles.learn", { id: m.id }))}>
                    {learned.length ? "Learn again" : "Learn style"}
                  </Button>
                )}
                <IconButton icon={Trash2} label={`Remove ${m.name}`} onClick={() => void remove(m)} />
              </div>
              {job && <JobLine job={job} />}
            </li>
          );
        })}
      </ul>
    </>
  );
  return (
    <Page
      title="References"
      wide
      actions={
        <Button kind={folders.length ? "plain" : "primary"} icon={FolderPlus} onClick={() => setFresh(true)}>
          New folder
        </Button>
      }
    >
      <div className="grid grid-cols-[200px_minmax(0,1fr)] gap-8">
        <nav aria-label="Folders" className="space-y-0.5">
          {tab(undefined, "All videos", q.data?.length ?? 0, Film)}
          {tab(CHANNEL, "Titles and covers", undefined, Images)}
          {tab(CLIPS, "TikTok clips", q.data?.filter((m) => m.folder_id === CLIPS).length || undefined, Smartphone)}
          {folders.length > 0 && <h2 className="px-2 pt-4 pb-1 text-xs text-faint">Folders</h2>}
          {folders.map((x) => tab(x.id, x.name, x.media.length))}
          {folders.length > 0 && loose.length > 0 && tab("loose", "Without a folder", loose.length)}
        </nav>
        <div className="min-w-0">
          {(q.error || fq.error) && <Failure text={(q.error || fq.error)!} retry={() => (q.refresh(), fq.refresh())} />}
          {channel ? (
            <ChannelStyle />
          ) : clips ? (
            <ClipStyle>{rows}</ClipStyle>
          ) : f ? (
            <FolderDetail key={f.id} f={f}>
              {rows}
            </FolderDetail>
          ) : (
            <>
              <p className="mb-4 max-w-[68ch] text-base text-muted">VodCrafter studies these videos: how they are cut and told. It never uses their footage or music. To teach only titles, descriptions or covers, open <button type="button" className="text-mark-text hover:underline" onClick={() => go("references", CHANNEL)}>Titles and covers</button>.</p>
              <AddVideos folder="" />
              {rows}
            </>
          )}
        </div>
      </div>
      {fresh && <NewFolder taken={folders.map((x) => x.name)} onClose={() => setFresh(false)} />}
    </Page>
  );
}
