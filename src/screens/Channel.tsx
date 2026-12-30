import { Plus, X } from "lucide-react";
import { useState } from "react";
import { rpc, url, useQuery } from "../lib/api";
import { cx } from "../lib/format";
import { attempt } from "../lib/store";
import type { Account, Plan, Privacy, Schedule, When, YouTube } from "../lib/types";
import { Button, Dialog, Field, IconButton, Select, Switch } from "../ui/kit";

export const useYouTube = () => useQuery<YouTube>("youtube.get", {}, ["account", "publication", "settings"]);

export const PRIVACY: [Privacy, string][] = [["public", "Public"], ["unlisted", "Unlisted"], ["private", "Private"]];
export const WHEN: [When, string][] = [["slots", "At the next free time"], ["next_day", "The day after the stream"], ["now", "As soon as it is ready"]];
const DAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const CATEGORIES: [string, string][] = [["24", "Entertainment"], ["20", "Gaming"], ["22", "People and blogs"], ["23", "Comedy"], ["1", "Film and animation"], ["10", "Music"], ["17", "Sports"], ["19", "Travel and events"], ["25", "News"], ["26", "How-to and style"], ["27", "Education"], ["28", "Science and technology"]];

/** What a schedule means, in one line. */
export function describe(s: Schedule): string {
  const at = s.times.join(", ");
  const days = s.days.length && s.days.length < 7 ? s.days.map((d) => DAYS[d - 1]).join(", ") : "every day";
  const base = s.when === "now" ? "as soon as it is ready" : s.when === "next_day" ? `the day after the stream, ${at}` : `${days}, ${at}`;
  return s.review ? `${base}, after your approval` : base;
}

export function Avatar({ a, size = 36 }: { a: Pick<Account, "name" | "avatar"> | undefined; size?: number }) {
  return a?.avatar ? (
    <img src={url.cover(a.avatar)} alt="" width={size} height={size} className="shrink-0 rounded-full object-cover" style={{ width: size, height: size }} />
  ) : (
    <span aria-hidden className="flex shrink-0 items-center justify-center rounded-full bg-mark font-semibold text-mark-ink" style={{ width: size, height: size, fontSize: size * 0.42 }}>
      {(a?.name ?? "V").slice(0, 1).toUpperCase()}
    </span>
  );
}

export function ScheduleDialog({ account, onClose }: { account: Account; onClose: () => void }) {
  const [s, setS] = useState(account.schedule);
  const [busy, setBusy] = useState(false);
  const set = (p: Partial<Schedule>) => setS((o) => ({ ...o, ...p }));
  const save = async () => {
    setBusy(true);
    const times = [...new Set(s.times.filter(Boolean))].sort();
    const ok = await attempt(rpc("youtube.schedule", { id: account.id, patch: { ...s, times } }));
    setBusy(false);
    if (ok) onClose();
  };
  const timed = s.when !== "now";
  return (
    <Dialog
      title={`Schedule of ${account.name}`}
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button kind="primary" busy={busy} disabled={timed && !s.times.some(Boolean)} onClick={() => void save()}>
            Save
          </Button>
        </>
      }
    >
      <div className="space-y-4">
        <Field label="Videos appear">
          <Select value={s.when} options={WHEN} onChange={(v) => set({ when: v as When })} />
        </Field>
        {timed && (
          <div>
            <span className="mb-1 block text-sm text-muted">{s.when === "next_day" ? "Time" : "Times"}</span>
            <div className="flex flex-wrap items-center gap-2">
              {s.times.map((t, i) => (
                <span key={i} className="flex items-center rounded-md border border-line bg-bg">
                  <input type="time" aria-label={`Time ${i + 1}`} value={t} onChange={(e) => set({ times: s.times.map((x, n) => (n === i ? e.target.value : x)) })} className="h-8 bg-transparent px-2 text-sm focus:outline-none" />
                  {s.times.length > 1 && <IconButton icon={X} size={13} label={`Remove ${t}`} onClick={() => set({ times: s.times.filter((_, n) => n !== i) })} />}
                </span>
              ))}
              <Button kind="ghost" icon={Plus} onClick={() => set({ times: [...s.times, "20:00"] })}>
                Add time
              </Button>
            </div>
          </div>
        )}
        {timed && (
          <div>
            <span className="mb-1 block text-sm text-muted">Days</span>
            <div role="group" aria-label="Days" className="flex gap-1">
              {DAYS.map((d, i) => {
                const on = !s.days.length || s.days.includes(i + 1);
                return (
                  <button
                    key={d}
                    type="button"
                    aria-pressed={on}
                    onClick={() => {
                      const all = s.days.length ? s.days : [1, 2, 3, 4, 5, 6, 7];
                      const next = on ? all.filter((x) => x !== i + 1) : [...all, i + 1].sort();
                      if (next.length) set({ days: next.length === 7 ? [] : next });
                    }}
                    className={cx("h-8 flex-1 rounded-md border text-sm", on ? "border-mark bg-mark-soft text-mark-text" : "border-line text-muted hover:border-line-strong")}
                  >
                    {d}
                  </button>
                );
              })}
            </div>
          </div>
        )}
        <div className="grid grid-cols-2 gap-4">
          <Field label="Visibility" hint={s.privacy !== "public" ? "Only public videos can appear at a set time" : undefined}>
            <Select value={s.privacy} options={PRIVACY} onChange={(v) => set({ privacy: v as Privacy })} />
          </Field>
          <Field label="Category">
            <Select value={s.category} options={CATEGORIES} onChange={(category) => set({ category })} />
          </Field>
        </div>
        <Switch label="Ask me before uploading" hint="Off: finished videos go up by themselves" on={s.review} onChange={(review) => set({ review })} />
        <Switch label="Notify subscribers" on={s.notify} onChange={(notify) => set({ notify })} />
        <Switch label="Made for children" on={s.made_for_kids} onChange={(made_for_kids) => set({ made_for_kids })} />
      </div>
    </Dialog>
  );
}

export const plan = (account: string, p: Partial<Plan> = {}): Plan => ({ account, review: false, when: "", privacy: "", publish_at: null, ...p });
