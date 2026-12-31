import { Pencil, Play, Plus, RefreshCw, Trash2 } from "lucide-react";
import { useState } from "react";
import { rpc, useQuery } from "../lib/api";
import { ago, cx, length, SEC, when } from "../lib/format";
import { activeJobs, attempt, browse, confirm, go, useApp } from "../lib/store";
import type { Watch, When } from "../lib/types";
import { Page, StyleSelect } from "../ui/common";
import { Button, Dialog, Empty, Failure, Field, IconButton, Progress, Scrub, Select, Switch, Tag, TextArea, TextInput } from "../ui/kit";
import { describe, plan, useYouTube, WHEN } from "./Channel";

type Data = Pick<Watch, "channel" | "source" | "enabled" | "min_minutes" | "count" | "clips" | "minutes" | "brief" | "style" | "publish">;
const NEW: Data = { channel: "", source: "both", enabled: true, min_minutes: 30, count: 2, clips: 0, minutes: 0, brief: "", style: "auto", publish: null };
const SOURCES: [Watch["source"], string][] = [["both", "Twitch, or vodvod if it is missing there"], ["twitch", "Twitch only"], ["vodvod", "vodvod.top only"]];

function Editor({ watch, onClose }: { watch: Watch | null; onClose: () => void }) {
  const yt = useYouTube();
  const [d, setD] = useState<Data>(() => (watch ? (Object.fromEntries(Object.keys(NEW).map((k) => [k, watch[k as keyof Data]])) as unknown as Data) : NEW));
  const [busy, setBusy] = useState(false);
  const set = (p: Partial<Data>) => setD((o) => ({ ...o, ...p }));
  const save = async () => {
    setBusy(true);
    const ok = await attempt(watch ? rpc("watch.update", { id: watch.id, patch: d }) : rpc("watch.create", { data: d }));
    setBusy(false);
    if (ok) onClose();
  };
  const account = yt.data?.accounts.find((a) => a.id === d.publish?.account);
  return (
    <Dialog
      wide
      title={watch ? `Automation for ${watch.channel}` : "New automation"}
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button kind="primary" busy={busy} disabled={!d.channel.trim()} onClick={() => void save()}>
            {watch ? "Save" : "Start watching"}
          </Button>
        </>
      }
    >
      <div className="grid grid-cols-2 gap-x-8 gap-y-4">
        <Field label="Twitch channel">
          <TextInput autoFocus={!watch} value={d.channel} live={(channel) => set({ channel })} placeholder="Name or twitch.tv address" />
        </Field>
        <Field label="Recordings from">
          <Select value={d.source} options={SOURCES} onChange={(v) => set({ source: v as Watch["source"] })} />
        </Field>
        <div className="col-span-2 grid grid-cols-4 gap-x-5">
          <Field label="Videos per stream">
            <Scrub label="Videos per stream" value={d.count} min={d.clips ? 0 : 1} max={10} step={1} commit={(count) => set({ count })} className="!h-8 w-full" />
          </Field>
          <Field label="TikTok clips" hint={d.clips ? undefined : "0: none"}>
            <Scrub label="Upright clips per stream" value={d.clips} min={d.count ? 0 : 1} max={30} step={1} commit={(clips) => set({ clips })} className="!h-8 w-full" />
          </Field>
          <Field label="Video length" hint={d.minutes ? undefined : "0: the story decides"}>
            <Scrub label="Length in minutes" value={d.minutes} min={0} max={90} step={1} unit="min" commit={(minutes) => set({ minutes })} className="!h-8 w-full" />
          </Field>
          <Field label="Skip shorter than">
            <Scrub label="Shortest stream in minutes" value={d.min_minutes} min={0} max={600} step={5} unit="min" commit={(min_minutes) => set({ min_minutes })} className="!h-8 w-full" />
          </Field>
        </div>
        <div className="col-span-2">
          <Field label="Style" hint={d.style === "auto" ? "Each video follows the reference folder that fits it" : undefined}>
            <StyleSelect value={d.style} onChange={(style) => set({ style })} />
          </Field>
        </div>
        <div className="col-span-2">
          <Field label="Wishes">
            <TextArea rows={2} value={d.brief} live={(brief) => set({ brief })} placeholder="Leave out the subathon timer, prefer funny moments…" />
          </Field>
        </div>
        <div className={d.publish ? "" : "col-span-2"}>
        <Field label="Then" hint={account ? `Channel schedule: ${describe(account.schedule)}` : "The finished video waits in Publish with title, description and covers"}>
          <Select value={d.publish?.account ?? ""} options={[["", "Keep it on this computer"], ...(yt.data?.accounts ?? []).map((a) => [a.id, `Publish on ${a.name}`] as [string, string])]} onChange={(id) => set({ publish: id ? plan(id, { review: d.publish?.review ?? true, when: d.publish?.when ?? "" }) : null })} />
        </Field>
        {!d.publish && yt.data?.accounts.length === 0 && (
          <button type="button" className="mt-2 text-sm text-mark-text hover:underline" onClick={() => (onClose(), go("settings"))}>
            Connect a YouTube channel to publish by itself
          </button>
        )}
        </div>
        {d.publish && (
          <div className="space-y-3">
            <Field label="When">
              <Select value={d.publish.when} options={[["", "As the channel's schedule says"], ...WHEN]} onChange={(v) => set({ publish: { ...d.publish!, when: v as When | "" } })} />
            </Field>
            <Switch label="Ask me before uploading" on={d.publish.review || !!account?.schedule.review} disabled={account?.schedule.review} hint={account?.schedule.review ? "Set in the channel's schedule" : undefined} onChange={(review) => set({ publish: { ...d.publish!, review } })} />
          </div>
        )}
      </div>
    </Dialog>
  );
}

const STATUS = { waiting: "Waiting until complete", skipped: "Skipped", started: "Done" } as const;

function Row({ w, onEdit }: { w: Watch; onEdit: () => void }) {
  const all = useApp((s) => s.jobs);
  const [busy, setBusy] = useState(false);
  const yt = useYouTube();
  const account = yt.data?.accounts.find((a) => a.id === w.publish?.account);
  const check = async () => {
    setBusy(true);
    await attempt(rpc("watch.check", { id: w.id }));
    setBusy(false);
  };
  const remove = async () => {
    if (await confirm("Stop watching this channel?", `New streams of ${w.channel} are no longer picked up. Finished videos stay.`, "Remove")) await attempt(rpc("watch.remove", { id: w.id }));
  };
  return (
    <li className="py-6 first:pt-0">
      <div className="flex items-start gap-4">
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2.5">
            <button type="button" onClick={() => void browse(`https://www.twitch.tv/${w.channel}`)} className="truncate font-display text-lg font-semibold hover:underline">
              {w.channel}
            </button>
            {w.enabled ? <Tag tone="ok">Watching</Tag> : <Tag>Paused</Tag>}
          </div>
          <p className="mt-0.5 text-sm text-muted">
            {[w.count > 0 && (w.count === 1 ? "1 video" : `${w.count} videos`), w.clips > 0 && (w.clips === 1 ? "1 clip" : `${w.clips} clips`)].filter(Boolean).join(" and ")} per stream{w.minutes > 0 && `, about ${w.minutes} min`}
            {" → "}
            {account ? `${account.name}, ${w.publish?.when ? WHEN.find((x) => x[0] === w.publish?.when)?.[1].toLowerCase() : describe(account.schedule)}` : "kept for you in Publish"}
            {w.checked_at && <span className="text-faint"> · checked {ago(w.checked_at)}</span>}
          </p>
        </div>
        <Button icon={RefreshCw} busy={busy} onClick={() => void check()}>
          Check now
        </Button>
        <IconButton icon={Pencil} label={`Change ${w.channel}`} className="h-8 w-8" onClick={onEdit} />
        <IconButton icon={Trash2} label={`Remove ${w.channel}`} className="h-8 w-8" onClick={() => void remove()} />
        <span className="w-9 pt-0.5">
          <Switch label="" on={w.enabled} onChange={(enabled) => void attempt(rpc("watch.update", { id: w.id, patch: { enabled } }))} />
        </span>
      </div>
      {w.error && (
        <div className="mt-3">
          <Failure text={w.error} retry={() => void check()} />
        </div>
      )}
      <ul className="mt-3 divide-y divide-line border-y border-line">
        {!w.items.length && <li className="py-2.5 text-sm text-muted">No recordings found yet.</li>}
        {w.items.slice(0, 6).map((i) => {
          const job = all.find((j) => j.id === i.job_id);
          const running = job && activeJobs([job]).length > 0;
          const failed = job?.status === "failed" || job?.status === "cancelled";
          return (
            <li key={i.key} className="flex items-center gap-4 py-2 text-sm">
              <div className="min-w-0 flex-1">
                <span className="block truncate">{i.title || "Untitled stream"}</span>
                <span className="block text-xs text-muted">
                  {i.started_at ? `${when(i.started_at)} · ` : ""}
                  {length(i.duration * SEC)}
                </span>
              </div>
              {running ? (
                <div className="w-56">
                  <span className="mb-1 block truncate text-xs text-muted">{job.status === "queued" ? "Waiting for its turn" : job.message}</span>
                  <Progress value={job.status === "queued" ? null : job.progress} label={job.title} />
                </div>
              ) : failed ? (
                <span className="max-w-72 truncate text-danger" title={job.error ?? undefined}>
                  {job.error ?? "Cancelled"}
                </span>
              ) : (
                <span className={cx(i.status === "started" ? "text-ok" : "text-muted")}>{STATUS[i.status]}</span>
              )}
              {failed ? (
                <Button className="h-7" onClick={() => void attempt(rpc("jobs.retry", { id: job.id }))}>
                  Try again
                </Button>
              ) : (
                i.status !== "started" && (
                  <Button className="h-7" icon={Play} onClick={() => void attempt(rpc("watch.begin", { id: w.id, key: i.key }))}>
                    Edit now
                  </Button>
                )
              )}
            </li>
          );
        })}
      </ul>
    </li>
  );
}

export function Automation() {
  const q = useQuery<Watch[]>("watch.list", {}, ["watch", "job"]);
  const [edit, setEdit] = useState<Watch | "new" | null>(null);
  return (
    <Page
      title="Automation"
      actions={
        !!q.data?.length && (
          <Button kind="primary" icon={Plus} onClick={() => setEdit("new")}>
            Watch a channel
          </Button>
        )
      }
    >
      {q.error && <Failure text={q.error} retry={q.refresh} />}
      {q.data?.length === 0 && (
        <Empty
          title="Streams that edit themselves"
          action={
            <Button kind="primary" icon={Plus} onClick={() => setEdit("new")}>
              Watch a channel
            </Button>
          }
        >
          <p>Name a Twitch channel. When a stream ends, VodCrafter downloads it, finds the stories, cuts the videos in the style of the fitting reference folder and prepares title, description and cover.</p>
          <p className="mt-2">You only have to leave the app running. The computer stays awake while it works.</p>
        </Empty>
      )}
      <ul className="divide-y divide-line">
        {q.data?.map((w) => (
          <Row key={w.id} w={w} onEdit={() => setEdit(w)} />
        ))}
      </ul>
      {edit && <Editor watch={edit === "new" ? null : edit} onClose={() => setEdit(null)} />}
    </Page>
  );
}
