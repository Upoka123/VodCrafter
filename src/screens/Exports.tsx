import { ArrowUpFromLine, ChevronRight, FolderOpen, RotateCcw, Trash2 } from "lucide-react";
import { useState } from "react";
import { inTauri, rpc, url, useQuery } from "../lib/api";
import { ago, bytes, cx } from "../lib/format";
import { activeJobs, attempt, confirm, go, reveal, useApp } from "../lib/store";
import type { Export } from "../lib/types";
import { Issues, JobLine, Page, Section } from "../ui/common";
import { Button, Dialog, Empty, Failure, IconButton, Tag } from "../ui/kit";

export function Exports() {
  const jobs = useApp((s) => s.jobs);
  const q = useQuery<Export[]>("export.list", {}, ["export"]);
  const [open, setOpen] = useState<string | null>(null);
  const [play, setPlay] = useState<Export | null>(null);
  const active = activeJobs(jobs);
  const failed = jobs.filter((j) => j.status === "failed" || j.status === "cancelled");
  const remove = async (e: Export) => {
    if (await confirm("Delete this export?", e.exists ? `“${e.name}” is deleted from your disk.` : "The entry is removed; the file is already gone.", "Delete")) await attempt(rpc("export.remove", { id: e.id, delete_file: e.exists }));
  };
  return (
    <Page title="Exports">
      {active.length > 0 && (
        <Section title="Queue">
          <div className="divide-y divide-line">
            {active.map((j) => (
              <JobLine key={j.id} job={j}>
                <Button kind="ghost" onClick={() => void attempt(rpc("jobs.cancel", { id: j.id }))}>
                  Cancel
                </Button>
              </JobLine>
            ))}
          </div>
        </Section>
      )}
      {failed.length > 0 && (
        <Section
          title="Stopped"
          action={
            <Button kind="ghost" onClick={() => void attempt(rpc("jobs.clear"))}>
              Clear list
            </Button>
          }
        >
          <ul className="divide-y divide-line">
            {failed.slice(0, 12).map((j) => (
              <li key={j.id} className="flex items-center gap-3 py-2.5">
                <div className="min-w-0 flex-1">
                  <div className="truncate text-base">{j.title}</div>
                  <div className={cx("selectable text-sm break-words", j.status === "failed" ? "text-danger" : "text-muted")}>{j.status === "failed" ? j.error : "Cancelled"}</div>
                </div>
                <Button icon={RotateCcw} onClick={() => void attempt(rpc("jobs.retry", { id: j.id }))}>
                  {j.progress > 0 && ["analyze", "autopilot", "clips", "download"].includes(j.kind) ? "Continue" : "Try again"}
                </Button>
              </li>
            ))}
          </ul>
        </Section>
      )}
      <Section title="Finished videos">
        {q.error && <Failure text={q.error} retry={q.refresh} />}
        {q.data?.length === 0 && (
          <Empty icon={ArrowUpFromLine} title="Nothing exported yet" action={<Button onClick={() => go("projects")}>Open projects</Button>}>
            Export a project from the editor. Every finished file is checked for black or frozen pictures, silence and loudness.
          </Empty>
        )}
        <ul className="divide-y divide-line">
          {q.data?.map((e) => {
            const n = e.report?.issues.filter((i) => i.level !== "info").length ?? 0;
            return (
              <li key={e.id}>
                <div className="flex items-center gap-3 py-2.5">
                  <IconButton icon={ChevronRight} label={open === e.id ? "Hide report" : "Show report"} aria-expanded={open === e.id} className={cx("transition-transform", open === e.id && "rotate-90")} onClick={() => setOpen(open === e.id ? null : e.id)} />
                  <div className="min-w-0 flex-1">
                    <button type="button" disabled={!e.exists} onClick={() => setPlay(e)} className="block max-w-full truncate text-left text-base font-medium enabled:hover:underline">
                      {e.name}
                    </button>
                    <div className="text-sm text-muted">
                      {e.exists ? bytes(e.size) : "File was moved or deleted"} · {ago(e.created_at)}
                    </div>
                  </div>
                  {e.report && (n ? <Tag tone={e.report.passed ? "mark" : "danger"}>{n === 1 ? "1 note" : `${n} notes`}</Tag> : <Tag tone="ok">Checked</Tag>)}
                  {e.exists && (
                    <Button icon={FolderOpen} onClick={() => void reveal(e.path)}>
                      {inTauri ? "Show in folder" : "Copy path"}
                    </Button>
                  )}
                  <IconButton icon={Trash2} label={`Delete ${e.name}`} onClick={() => void remove(e)} />
                </div>
                {open === e.id && (
                  <div className="appear pb-4 pl-10">
                    <p className="selectable text-sm break-all text-muted">{e.path}</p>
                    {e.report?.loudness != null && (
                      <p className="mt-1 text-sm text-muted">
                        Loudness {e.report.loudness.toFixed(1)} LUFS{e.report.true_peak != null && `, peak ${e.report.true_peak.toFixed(1)} dBTP`}
                      </p>
                    )}
                    {e.report?.fixes.map((f) => (
                      <p key={f} className="mt-1 text-sm">
                        {f}
                      </p>
                    ))}
                    {e.report && <Issues issues={e.report.issues} />}
                  </div>
                )}
              </li>
            );
          })}
        </ul>
      </Section>
      {play && (
        <Dialog wide title={play.name} onClose={() => setPlay(null)}>
          <video src={url.export(play.id)} controls autoPlay className="w-full rounded-md bg-black" />
        </Dialog>
      )}
    </Page>
  );
}
