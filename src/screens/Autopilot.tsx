import { useState } from "react";
import { rpc } from "../lib/api";
import { attempt, go, toast } from "../lib/store";
import type { Media } from "../lib/types";
import { StyleSelect } from "../ui/common";
import { Button, Dialog, Field, Scrub, Switch, TextArea } from "../ui/kit";

/** Everything the planner needs; shared by planning and by the automatic run. */
export function WishFields({ count, minutes, style, brief, set, countLabel, least = 1 }: { least?: number; count: number; minutes: number; style: string; brief: string; set: (p: Partial<{ count: number; minutes: number; style: string; brief: string }>) => void; countLabel?: string }) {
  return (
    <div className="space-y-4">
      <div className="flex gap-6">
        {countLabel && (
          <Field label={countLabel}>
            <Scrub label={countLabel} value={count} min={least} max={10} step={1} commit={(v) => set({ count: v })} className="!h-8 w-[74px]" />
          </Field>
        )}
        <Field label="Length" hint={minutes ? undefined : "0 lets the story decide"}>
          <Scrub label="Length in minutes" value={minutes} min={0} max={90} step={1} unit="min" commit={(v) => set({ minutes: v })} className="!h-8 w-24" />
        </Field>
        <div className="flex-1">
          <Field label="Style">
            <StyleSelect value={style} onChange={(v) => set({ style: v })} />
          </Field>
        </div>
      </div>
      <Field label="Wishes">
        <TextArea value={brief} live={(v) => set({ brief: v })} placeholder="Focus on the boss fights, leave out the sponsor segment…" />
      </Field>
    </div>
  );
}

export function AutopilotDialog({ media, onClose }: { media: Media; onClose: () => void }) {
  const [r, setR] = useState({ count: 3, minutes: 0, style: "auto", brief: "" });
  const [clips, setClips] = useState(0);
  const [render, setRender] = useState(false);
  const [busy, setBusy] = useState(false);
  const start = async () => {
    setBusy(true);
    const j = await attempt(rpc("autopilot.start", { media: media.id, ...r, clips, export: render ? {} : null }));
    setBusy(false);
    if (!j) return;
    onClose();
    toast("Working on it. You can keep using the app or close it; the work resumes.", "info", { label: "Show", run: () => go("exports") });
  };
  return (
    <Dialog
      title="Make videos"
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button kind="primary" busy={busy} disabled={!r.count && !clips} onClick={() => void start()}>
            Start
          </Button>
        </>
      }
    >
      <p className="mb-4 text-sm text-muted">Analyses “{media.name}” if needed, plans the videos and edits a timeline for each. Everything stays editable.</p>
      <WishFields {...r} countLabel="Videos" least={clips ? 0 : 1} set={(p) => setR((s) => ({ ...s, ...p }))} />
      <div className="mt-4">
        <Field label="Upright clips for TikTok" hint={clips ? "Cut the way you taught under References" : "0: only long videos"}>
          <Scrub label="Upright clips" value={clips} min={0} max={30} step={1} commit={setClips} className="!h-8 w-[74px]" />
        </Field>
      </div>
      <div className="mt-4">
        <Switch on={render} onChange={setRender} label="Export the finished videos too" hint="Off: the timelines wait for your review" />
      </div>
    </Dialog>
  );
}
