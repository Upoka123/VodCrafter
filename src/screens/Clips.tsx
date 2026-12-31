import { Captions, Copy, GraduationCap, Play, Plus, Smartphone, ThumbsDown, ThumbsUp, Trash2 } from "lucide-react";
import { useState } from "react";
import { rpc } from "../lib/api";
import { clock, cx, length } from "../lib/format";
import { activeJobs, attempt, copy, go, toast, useApp } from "../lib/store";
import type { Concept, Media, Us } from "../lib/types";
import { JobLine, type Mark, Thumb } from "../ui/common";
import { Button, Dialog, Empty, Field, IconButton, Scrub, Switch, TextArea, TextInput } from "../ui/kit";

/** The reference entry that teaches clips. */
export const CLIPS = "clips";

function FindDialog({ media, onClose }: { media: Media; onClose: () => void }) {
  const [r, setR] = useState({ count: 8, seconds: 0, brief: "" });
  const [make, setMake] = useState(true);
  const [render, setRender] = useState(false);
  const [busy, setBusy] = useState(false);
  const set = (p: Partial<typeof r>) => setR((o) => ({ ...o, ...p }));
  const start = async () => {
    setBusy(true);
    const j = await attempt(rpc("clips.start", { media: media.id, ...r, make, export: make && render ? {} : null }));
    setBusy(false);
    if (j) onClose();
  };
  return (
    <Dialog
      title="Find clips"
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button kind="primary" busy={busy} onClick={() => void start()}>
            Find clips
          </Button>
        </>
      }
    >
      <div className="space-y-4">
        <div className="flex gap-6">
          <Field label="Clips">
            <Scrub label="Clips" value={r.count} min={1} max={30} step={1} commit={(count) => set({ count })} className="!h-8 w-[74px]" />
          </Field>
          <Field label="Length" hint={r.seconds ? undefined : "0: as your examples and the moment need"}>
            <Scrub label="Length in seconds" value={r.seconds} min={0} max={180} step={1} unit="s" commit={(v) => set({ seconds: v > 0 ? Math.max(8, v) : 0 })} className="!h-8 w-24" />
          </Field>
        </div>
        <Field label="Wishes">
          <TextArea value={r.brief} live={(brief) => set({ brief })} placeholder="Only funny moments, nothing about sponsors…" />
        </Field>
        <Switch on={make} onChange={setMake} label="Make the clips right away" hint="Off: you choose from the proposals first" />
        <Switch on={make && render} disabled={!make} onChange={setRender} label="Export the finished files too" />
      </div>
    </Dialog>
  );
}

const post = (c: Concept) => [c.caption, c.tags.map((t) => `#${t}`).join(" ")].filter(Boolean).join("\n\n");

function ClipItem({ c, onSeek, onShow }: { c: Concept; onSeek: (t: Us, play?: boolean) => void; onShow: (m: Mark[]) => void }) {
  const [open, setOpen] = useState(false);
  const jobs = activeJobs(useApp((s) => s.jobs));
  const job = jobs.find((j) => j.kind === "generate" && j.payload.concept === c.id);
  const waiting = jobs.some((j) => j.kind === "clips" && (j.payload.concepts as string[]).includes(c.id));
  const at = c.beats[0]?.start ?? 0;
  const update = (patch: object) => attempt(rpc("concepts.update", { id: c.id, patch }));
  const rate = async (v: number) => {
    const rating = c.rating === v ? 0 : v;
    if ((await update({ rating })) && rating) setOpen(true);
  };
  const make = () => void attempt(rpc("clips.start", { media: c.media_id, concepts: [c.id], make: true }));
  const remove = async () => {
    if (await update({ status: "rejected" })) toast("Clip removed", "info", { label: "Undo", run: () => void update({ status: c.status }) });
  };
  return (
    <article className="py-4" onPointerEnter={() => onShow(c.beats.map((b) => ({ start: b.start, end: b.end, label: c.title })))}>
      <div className="flex items-start gap-4">
        <button type="button" aria-label={`Play the moment at ${clock(at)}`} onClick={() => onSeek(at, true)} className="group relative shrink-0 rounded-sm">
          <Thumb id={c.media_id} t={c.beats[0] ? (c.beats[0].start + c.beats[0].end) / 2 : 0} className="h-24 w-[54px] rounded-sm" />
          <Play size={16} aria-hidden className="absolute inset-0 m-auto text-white opacity-0 drop-shadow transition-opacity group-hover:opacity-100 group-focus-visible:opacity-100" />
        </button>
        <div className="min-w-0 flex-1">
          <h3 className="font-display text-lg font-semibold">{c.title}</h3>
          <p className="selectable mt-0.5 max-w-[78ch] text-base text-muted">{c.synopsis}</p>
          <p className="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-sm text-faint">
            <span>{length(c.target)}</span>
            <span>at {clock(at)}</span>
            {c.hook && <span>“{c.hook}”</span>}
          </p>
        </div>
        <div className="flex shrink-0 items-center gap-1.5">
          <IconButton icon={ThumbsUp} label="More clips like this" active={c.rating > 0} aria-pressed={c.rating > 0} onClick={() => void rate(1)} />
          <IconButton icon={ThumbsDown} label="Fewer clips like this" active={c.rating < 0} aria-pressed={c.rating < 0} onClick={() => void rate(-1)} />
          <Button kind="ghost" aria-expanded={open} onClick={() => setOpen(!open)}>
            {open ? "Close" : "Details"}
          </Button>
          {c.project_id ? (
            <Button kind="primary" onClick={() => go("editor", c.project_id!)}>
              Open timeline
            </Button>
          ) : (
            <Button kind="primary" busy={!!job || waiting} onClick={make}>
              Make clip
            </Button>
          )}
        </div>
      </div>
      {job && <JobLine job={job} />}
      {open && (
        <div className="appear mt-4 grid grid-cols-2 gap-x-8 gap-y-4 pl-[70px]">
          {c.rating !== 0 && (
            <div className="col-span-2">
              <Field label={c.rating > 0 ? "What makes it good?" : "What is wrong with it?"} hint="The next clips follow this">
                <TextInput autoFocus={!c.note} value={c.note} commit={(note) => void update({ note })} placeholder={c.rating > 0 ? "Starts in the middle of the joke, short" : "Too much talk before the point"} />
              </Field>
            </div>
          )}
          <Field label="Text on the picture">
            <TextInput value={c.hook} commit={(hook) => void update({ hook, worded: true })} />
          </Field>
          <Field label="Title">
            <TextInput value={c.title} commit={(title) => void update({ title })} />
          </Field>
          <div>
            <Field label="Text of the post">
              <TextArea rows={3} value={c.caption} commit={(caption) => void update({ caption, worded: true })} />
            </Field>
          </div>
          <Field label="Hashtags">
            <TextArea rows={3} value={c.tags.map((t) => `#${t}`).join(" ")} commit={(v) => void update({ tags: v.split(/[\s,]+/).map((t) => t.replace(/^#+/, "")).filter(Boolean), worded: true })} />
          </Field>
          {c.why && <p className="selectable col-span-2 max-w-[78ch] text-sm text-muted">{c.why}</p>}
          <div className="col-span-2 flex gap-2">
            <Button icon={Copy} disabled={!post(c)} onClick={() => void copy(post(c))}>
              Copy post
            </Button>
            {c.project_id && (
              <Button busy={!!job || waiting} onClick={make}>
                New version
              </Button>
            )}
            <Button kind="danger" icon={Trash2} onClick={() => void remove()}>
              Remove clip
            </Button>
          </div>
        </div>
      )}
    </article>
  );
}

/** Upright clips of one recording. */
export function Clips({ media, clips, ready, onSeek, onShow }: { media: Media; clips: Concept[]; ready: boolean; onSeek: (t: Us, play?: boolean) => void; onShow: (m: Mark[]) => void }) {
  const [find, setFind] = useState(false);
  const jobs = activeJobs(useApp((s) => s.jobs)).filter((j) => j.media_id === media.id);
  const searching = jobs.some((j) => j.kind === "clip_plan" || (j.kind === "clips" && !(j.payload.concepts as string[]).length));
  const open = clips.filter((c) => !c.project_id);
  const teach = (
    <Button kind="ghost" icon={GraduationCap} onClick={() => go("references", CLIPS)}>
      Teach clips
    </Button>
  );
  return (
    <>
      {clips.length > 0 ? (
        <div className="mb-1 flex items-center justify-end gap-2">
          {teach}
          {open.length > 1 && (
            <Button icon={Captions} disabled={searching} onClick={() => void attempt(rpc("clips.start", { media: media.id, concepts: open.map((c) => c.id), make: true }))}>
              Make all {open.length}
            </Button>
          )}
          <Button icon={Plus} busy={searching} onClick={() => setFind(true)}>
            Find more clips
          </Button>
        </div>
      ) : (
        <Empty
          icon={Smartphone}
          title={ready ? "No clips yet" : "Clips come after the analysis"}
          action={
            ready ? (
              <>
                <Button kind="primary" icon={Smartphone} busy={searching} onClick={() => setFind(true)}>
                  Find clips
                </Button>
                {teach}
              </>
            ) : undefined
          }
        >
          Short upright videos for TikTok, Shorts and Reels: one strong moment each, framed on the faces, with captions, a headline and the text of the post.
        </Empty>
      )}
      <div className={cx("divide-y divide-line", clips.length > 0 && "stagger")}>
        {clips.map((c) => (
          <ClipItem key={c.id} c={c} onSeek={onSeek} onShow={onShow} />
        ))}
      </div>
      {find && <FindDialog media={media} onClose={() => setFind(false)} />}
    </>
  );
}
