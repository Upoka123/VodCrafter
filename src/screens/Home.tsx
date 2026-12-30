import { ArrowRight, Download, FolderOpen, Clapperboard } from "lucide-react";
import { useState } from "react";
import { rpc, useQuery } from "../lib/api";
import { ago, length } from "../lib/format";
import { activeJobs, attempt, go, importFiles, pickFiles, toast, useApp, VIDEO } from "../lib/store";
import type { AnalysisStatus, Media, ProjectSummary, SystemInfo } from "../lib/types";
import { JobLine, Page, Section, Thumb } from "../ui/common";
import { Button, Tag, TextInput } from "../ui/kit";
import { AutopilotDialog } from "./Autopilot";

export function AddRecording() {
  const [link, set] = useState("");
  const [busy, setBusy] = useState(false);
  const download = async () => {
    setBusy(true);
    const j = await attempt(rpc("media.download", { url: link, role: "vod" }));
    setBusy(false);
    if (j) {
      set("");
      toast("Download started", "info", { label: "Show", run: () => go("exports") });
    }
  };
  const open = async () => {
    const ids = await importFiles(await pickFiles("Add recordings", VIDEO), "vod");
    if (ids.length === 1) go("library", ids[0]);
    else if (ids.length) go("library");
  };
  return (
    <div className="flex flex-wrap items-center gap-3 rounded-lg border border-line bg-panel p-4">
      <Button kind="primary" icon={FolderOpen} onClick={() => void open()}>
        Open recording
      </Button>
      <span className="text-sm text-faint">or</span>
      <form
        className="flex min-w-72 flex-1 gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          if (link.trim()) void download();
        }}
      >
        <TextInput aria-label="Address of the recording" placeholder="Twitch or YouTube page, or .m3u8 link" value={link} live={set} />
        <Button type="submit" icon={Download} busy={busy} disabled={!link.trim()}>
          Download
        </Button>
      </form>
    </div>
  );
}

export function VodRow({ m, onAutopilot }: { m: Media; onAutopilot?: () => void }) {
  const a = useQuery<AnalysisStatus>("analysis.status", { id: m.id }, ["analysis"]);
  const s = a.data;
  return (
    <li className="group relative flex items-center gap-4 rounded-md px-2 py-2 hover:bg-panel">
      <Thumb id={m.id} t={Math.min(m.duration * 0.3, 1.8e9)} className="h-[54px] w-24 shrink-0 rounded-sm" />
      <div className="min-w-0 flex-1">
        <button type="button" onClick={() => go("library", m.id)} className="block max-w-full truncate text-left text-base font-medium after:absolute after:inset-0">
          {m.name}
        </button>
        <div className="text-sm text-muted">
          {length(m.duration)}
          {s && s.events > 0 && ` · ${s.events} moments · ${s.stories} ${s.stories === 1 ? "story" : "stories"}`}
        </div>
      </div>
      {!m.online ? <Tag tone="danger">File missing</Tag> : s?.state === "done" ? <Tag tone="ok">Analysed</Tag> : s?.state === "partial" ? <Tag tone="mark">Partly analysed</Tag> : s ? <Tag>Not analysed</Tag> : null}
      {onAutopilot && m.online && (
        <Button kind="ghost" icon={Clapperboard} className="relative z-10" onClick={onAutopilot}>
          Make videos
        </Button>
      )}
    </li>
  );
}

export function ProjectCard({ p, children }: { p: ProjectSummary; children?: React.ReactNode }) {
  return (
    <article className="group relative">
      <Thumb id={p.poster?.[0] ?? null} t={p.poster?.[1] ?? 0} h={270} className="aspect-video w-full rounded-md border border-line transition-[border-color,transform,box-shadow] duration-200 ease-out group-hover:-translate-y-0.5 group-hover:border-line-strong group-hover:shadow-[var(--shadow)]" />
      <div className="mt-2 flex items-start gap-1">
        <div className="min-w-0 flex-1">
          <button type="button" onClick={() => go("editor", p.id)} className="block w-full truncate text-left text-base font-medium after:absolute after:inset-0">
            {p.name}
          </button>
          <div className="text-sm text-muted">
            {p.clips ? length(p.duration) : "Empty"} · {ago(p.updated_at)}
          </div>
        </div>
        <div className="relative z-10">{children}</div>
      </div>
    </article>
  );
}

export function Home() {
  const jobs = activeJobs(useApp((s) => s.jobs));
  const projects = useQuery<ProjectSummary[]>("projects.list", {}, ["project"]);
  const vods = useQuery<Media[]>("media.list", { role: "vod" }, ["media"]);
  const info = useQuery<SystemInfo>("system.info", {}, ["settings", "job"]);
  const [auto, setAuto] = useState<Media | null>(null);
  const recent = projects.data?.slice(0, 4) ?? [];
  const setup = info.data && [
    info.data.ffmpeg_error && { text: "FFmpeg was not found, so nothing can be imported or exported.", go: "Choose its folder" },
    !info.data.ai_installed && { text: "The speech and picture models are not installed. Recordings cannot be analysed yet.", go: "Install them" },
    !info.data.llm && { text: "No language model is connected. Videos can still be found, but only by simple rules.", go: "Connect one" },
  ].filter((x): x is { text: string; go: string } => !!x);
  return (
    <Page title="Start with a recording">
      <AddRecording />
      {!!setup?.length && (
        <ul className="mt-4 divide-y divide-line border-y border-line">
          {setup.map((s) => (
            <li key={s.go} className="flex items-center justify-between gap-4 py-2 text-sm">
              <span>{s.text}</span>
              <Button kind="ghost" onClick={() => go("settings")}>
                {s.go}
                <ArrowRight size={14} aria-hidden />
              </Button>
            </li>
          ))}
        </ul>
      )}
      {jobs.length > 0 && (
        <Section title="In progress">
          <div className="divide-y divide-line">
            {jobs.slice(0, 4).map((j) => (
              <JobLine key={j.id} job={j} />
            ))}
          </div>
        </Section>
      )}
      {recent.length > 0 && (
        <Section
          title="Continue editing"
          action={
            <Button kind="ghost" onClick={() => go("projects")}>
              All projects
            </Button>
          }
        >
          <div className="stagger grid grid-cols-[repeat(auto-fill,minmax(210px,1fr))] gap-5">
            {recent.map((p) => (
              <ProjectCard key={p.id} p={p} />
            ))}
          </div>
        </Section>
      )}
      {!!vods.data?.length && (
        <Section title="Recordings">
          <ul className="stagger -mx-2">
            {vods.data.slice(0, 6).map((m) => (
              <VodRow key={m.id} m={m} onAutopilot={() => setAuto(m)} />
            ))}
          </ul>
        </Section>
      )}
      {vods.data?.length === 0 && (
        <div className="mt-10 max-w-[58ch] text-base text-muted">
          <p>Add a stream of any length. VodCrafter listens to it, watches it and works out which moments belong together. You then get several video ideas, and each one opens as an editable timeline.</p>
        </div>
      )}
      {auto && <AutopilotDialog media={auto} onClose={() => setAuto(null)} />}
    </Page>
  );
}
