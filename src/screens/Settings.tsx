import { Copy, ExternalLink, FolderOpen, RefreshCw } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";
import { rpc, useQuery } from "../lib/api";
import { ago, bytes } from "../lib/format";
import { activeJobs, attempt, browse, confirm, copy, pickFolder, useApp } from "../lib/store";
import type { Account, Settings, SystemInfo } from "../lib/types";
import { checkUpdate, installUpdate, updatePage, useUpdate } from "../lib/update";
import { JobLine, Page } from "../ui/common";
import { Avatar, describe, ScheduleDialog, useYouTube } from "./Channel";
import { Button, Failure, IconButton, Progress, Select, Switch, Tag, TextInput } from "../ui/kit";

function Group({ title, about, id, children }: { title: string; about?: ReactNode; id?: string; children: ReactNode }) {
  return (
    <section id={id} className="grid grid-cols-[220px_1fr] gap-10 border-t border-line py-6 first-of-type:border-0 first-of-type:pt-0">
      <div>
        <h2 className="text-base font-semibold">{title}</h2>
        {about && <p className="mt-1 text-sm text-muted">{about}</p>}
      </div>
      <div className="max-w-[560px] space-y-3">{children}</div>
    </section>
  );
}
function Line({ label, hint, children }: { label: string; hint?: ReactNode; children: ReactNode }) {
  return (
    <div className="grid grid-cols-[180px_1fr] items-start gap-4">
      <span className="pt-1.5 text-sm">{label}</span>
      <div>
        {children}
        {hint && <p className="mt-1 text-xs text-muted">{hint}</p>}
      </div>
    </div>
  );
}

/** Sign-in for YouTube needs a client of the user's own, because Google gives each project its own daily limit. */
function YouTubeGroup({ s, set }: { s: Settings; set: (p: Partial<Settings>) => void }) {
  const yt = useYouTube();
  const [schedule, setSchedule] = useState<Account | null>(null);
  const [help, setHelp] = useState(false);
  const connect = async () => {
    const r = await attempt(rpc<{ url: string }>("youtube.connect"));
    if (r) await browse(r.url);
  };
  const leave = async (a: Account) => {
    if (await confirm("Disconnect this channel?", `VodCrafter forgets its access to ${a.name}. Videos already on YouTube stay there; planned ones are no longer uploaded.`, "Disconnect")) await attempt(rpc("youtube.disconnect", { id: a.id }));
  };
  const steps: [string, ReactNode][] = [
    ["Create a project", <Button key="1" className="h-7" icon={ExternalLink} onClick={() => void browse("https://console.cloud.google.com/projectcreate")}>Google Cloud</Button>],
    ["Turn on the YouTube Data API v3", <Button key="2" className="h-7" icon={ExternalLink} onClick={() => void browse("https://console.cloud.google.com/apis/library/youtube.googleapis.com")}>Open</Button>],
    ["Fill in the consent screen and set it to “In production”. While it says “Testing”, Google signs you out every 7 days.", <Button key="3" className="h-7" icon={ExternalLink} onClick={() => void browse("https://console.cloud.google.com/auth/audience")}>Open</Button>],
    ["Create an OAuth client of the type “Desktop app” and paste its ID and secret here", <Button key="4" className="h-7" icon={ExternalLink} onClick={() => void browse("https://console.cloud.google.com/auth/clients")}>Open</Button>],
    ["Verify the channel by phone, for videos over 15 minutes and custom covers", <Button key="5" className="h-7" icon={ExternalLink} onClick={() => void browse("https://www.youtube.com/verify")}>YouTube</Button>],
  ];
  const ready = yt.data?.ready;
  return (
    <Group id="youtube" title="YouTube" about="Upload finished videos with title, chapters and cover, at the times you choose. You can connect several channels.">
      {yt.data?.accounts.map((a) => (
        <div key={a.id} className="appear flex items-center gap-3 rounded-md border border-line bg-panel p-3">
          <Avatar a={a} />
          <div className="min-w-0 flex-1">
            <div className="truncate text-base font-medium">{a.name}</div>
            <div className="truncate text-sm text-muted first-letter:uppercase">{describe(a.schedule)}</div>
          </div>
          <Button onClick={() => setSchedule(a)}>Schedule</Button>
          <Button kind="ghost" onClick={() => void leave(a)}>
            Disconnect
          </Button>
        </div>
      ))}
      <div className="flex items-center gap-2">
        <Button kind={ready && !yt.data?.accounts.length ? "primary" : "plain"} disabled={!ready} onClick={() => void connect()}>
          {yt.data?.accounts.length ? "Connect another channel" : "Connect channel"}
        </Button>
        <Button kind="ghost" onClick={() => setHelp(!help)} aria-expanded={help || ready === false}>
          {ready === false ? "Set up once, below" : "How the set-up works"}
        </Button>
      </div>
      {(help || ready === false) && (
        <ol className="stagger divide-y divide-line rounded-md border border-line">
          {steps.map(([text, action], i) => (
            <li key={i} className="flex items-center gap-3 px-3 py-2 text-sm">
              <span className="flex h-5 w-5 shrink-0 items-center justify-center rounded-full bg-hover text-xs font-semibold">{i + 1}</span>
              <span className="flex-1">{text}</span>
              {action}
            </li>
          ))}
        </ol>
      )}
      <Line label="Client ID">
        <TextInput aria-label="Client ID" value={s.youtube_client_id} placeholder="….apps.googleusercontent.com" commit={(v) => set({ youtube_client_id: v.trim() })} />
      </Line>
      <Line label="Client secret" hint="Stored on this computer only. Access to your channels is kept in the Windows credential store.">
        <TextInput aria-label="Client secret" type="password" autoComplete="off" value={s.youtube_client_secret} commit={(v) => set({ youtube_client_secret: v.trim() })} />
      </Line>
      {schedule && <ScheduleDialog account={schedule} onClose={() => setSchedule(null)} />}
    </Group>
  );
}

function UpdateGroup({ s, set }: { s: Settings; set: (p: Partial<Settings>) => void }) {
  const { u } = useUpdate();
  if (!u) return null;
  const busy = u.phase === "checking" || u.phase === "downloading";
  return (
    <Group title="Updates" about="New versions come from GitHub and are checked against VodCrafter's signature.">
      <div className="flex items-center gap-3 rounded-md border border-line bg-panel p-3">
        <div className="min-w-0 flex-1">
          <div key={u.phase} className="appear text-base font-medium">
            {u.phase === "ready" ? `Version ${u.version} is ready` : u.phase === "downloading" ? `Downloading version ${u.version}` : u.phase === "checking" ? "Looking for updates…" : u.phase === "installing" ? "Restarting…" : u.checked_at && !u.error ? "This is the newest version" : `Version ${u.current}`}
          </div>
          <div className="text-sm text-muted">{u.phase === "ready" ? (u.manual ? "It could not be installed automatically." : s.auto_update ? "It installs itself when nothing is running, or when you close the app." : "Restart when it suits you.") : u.checked_at ? `Checked ${ago(u.checked_at)}` : "Not checked yet"}</div>
          {u.phase === "downloading" && (
            <div className="mt-2">
              <Progress value={u.progress} label="Download" />
            </div>
          )}
        </div>
        {u.phase === "ready" ? (
          <Button kind="primary" onClick={() => void installUpdate(true)}>
            Restart and update
          </Button>
        ) : (
          <Button icon={RefreshCw} busy={busy} onClick={() => void checkUpdate()}>
            Check now
          </Button>
        )}
      </div>
      {u.error && <p className="selectable text-sm text-danger">{u.error}</p>}
      {(u.error || u.manual) && (
        <Button icon={ExternalLink} onClick={() => void updatePage()}>
          Download by hand
        </Button>
      )}
      <Switch label="Update automatically" hint="Never while an analysis, export or upload is running" on={s.auto_update} onChange={(auto_update) => set({ auto_update })} />
    </Group>
  );
}

const CLAUDE: [string, string][] = [
  ["claude-opus-5-6", "Claude Opus 5.6"],
  ["claude-sonnet-5-6", "Claude Sonnet 5.6"],
  ["claude-haiku-5-5", "Claude Haiku 5.5"],
  ["claude-fable-5-2", "Claude Fable 5.2"],
];
const LANGS: [string, string][] = [["", "Detect automatically"], ["en", "English"], ["hu", "Hungarian"], ["de", "German"], ["fr", "French"], ["es", "Spanish"], ["pt", "Portuguese"], ["it", "Italian"], ["pl", "Polish"], ["cs", "Czech"], ["sk", "Slovak"], ["ro", "Romanian"], ["nl", "Dutch"], ["ru", "Russian"], ["uk", "Ukrainian"], ["tr", "Turkish"], ["ja", "Japanese"], ["ko", "Korean"], ["zh", "Chinese"]];

export function SettingsScreen({ at }: { at?: string }) {
  const q = useQuery<Settings>("settings.get", {}, ["settings"]);
  const info = useQuery<SystemInfo>("system.info", {}, ["settings", "job"]);
  const setup = activeJobs(useApp((s) => s.jobs)).find((j) => j.kind === "setup_ai");
  const s = q.data;
  const loaded = !!s;
  useEffect(() => {
    if (loaded && at) document.getElementById(at)?.scrollIntoView({ block: "start" });
  }, [loaded, at]);
  const i = info.data;
  if (q.error) return <Page title="Settings"><Failure text={q.error} retry={q.refresh} /></Page>;
  if (!s) return null;
  const set = (patch: Partial<Settings>) => void attempt(rpc("settings.update", { patch }));
  const folder = (k: "export_dir" | "music_dir" | "ffmpeg_dir", empty: string, title: string) => (
    <div className="flex gap-2">
      <TextInput aria-label={title} value={s[k]} placeholder={empty} commit={(v) => set({ [k]: v })} />
      <IconButton icon={FolderOpen} label={title} className="h-8 w-8" onClick={() => void pickFolder(title).then((p) => p && set({ [k]: p }))} />
    </div>
  );
  const anthropic = s.llm_provider === "anthropic" || s.llm_provider === "auto";
  const claude = anthropic || s.llm_provider === "claude_code";
  const mcp = i?.mcp && `claude mcp add vodcrafter -- "${i.mcp.command}" ${i.mcp.args.join(" ")}`;
  const using = { anthropic: "Using the Claude API", claude_code: "Using Claude Code", openai: "Using your own server" };
  return (
    <Page title="Settings">
      <Group title="Appearance">
        <Line label="Theme">
          <Select label="Theme" value={s.theme} options={[["dark", "Dark"], ["light", "Light"]]} onChange={(v) => set({ theme: v as Settings["theme"] })} />
        </Line>
      </Group>
      <Group title="Speech and picture models" about="They run on this computer. Your recordings are never uploaded.">
        {i && !i.ai_installed && !setup && (
          <div className="flex items-center justify-between gap-4 rounded-md border border-line bg-panel p-3">
            <p className="text-sm">Not installed. The download is about 6 GB.</p>
            <Button kind="primary" onClick={() => void attempt(rpc("setup.start"))}>
              Install
            </Button>
          </div>
        )}
        {setup && <JobLine job={setup} />}
        {i?.ai_installed && <Tag tone="ok">Installed</Tag>}
        <Line label="Speech model" hint="Turbo suits almost everything. Large is slower and a little better with accents and noise.">
          <Select label="Speech model" value={s.whisper_model} options={[["large-v3-turbo", "Large v3 Turbo"], ["large-v3", "Large v3"], ["medium", "Medium"], ["small", "Small, for little video memory"]]} onChange={(v) => set({ whisper_model: v })} />
        </Line>
        <Line label="Spoken language">
          <Select label="Spoken language" value={s.language} options={LANGS} onChange={(v) => set({ language: v })} />
        </Line>
        <Switch label="Tell speakers apart" on={s.speaker_detection} onChange={(v) => set({ speaker_detection: v })} />
        <Switch label="Look at the picture" hint="Scenes, faces and gameplay" on={s.visual_analysis} onChange={(v) => set({ visual_analysis: v })} />
        <Switch label="Read text on screen" on={s.ocr} disabled={!s.visual_analysis} onChange={(v) => set({ ocr: v })} />
      </Group>
      <Group title="Language model" about="Connects moments into stories, plans and edits videos, and runs the assistant. It receives transcripts and short descriptions, never the recording.">
        <Line label="Provider" hint={i && (i.llm ? using[i.llm] : "Nothing is connected. Videos are found by simple rules only.")}>
          <Select
            label="Provider"
            value={s.llm_provider}
            options={[
              ["auto", "Automatic"],
              ["claude_code", `Claude Code${i && !i.claude_code ? " (not found)" : ""}`],
              ["anthropic", "Claude API"],
              ["openai", "Other server (OpenAI format, Ollama, LM Studio)"],
              ["none", "None"],
            ]}
            onChange={(v) => set({ llm_provider: v as Settings["llm_provider"] })}
          />
        </Line>
        {anthropic && (
          <Line label="Claude API key" hint="Stored on this computer only.">
            <TextInput aria-label="Claude API key" type="password" autoComplete="off" value={s.anthropic_api_key} placeholder="sk-ant-…" commit={(v) => set({ anthropic_api_key: v.trim() })} />
          </Line>
        )}
        {claude && (
          <>
            <Line label="Planning and editing" hint={s.llm_model === "claude-opus-5-6" || s.llm_model.startsWith("claude-fable") ? "This model needs 30-day data retention on your Anthropic account." : undefined}>
              <Select label="Model for planning and editing" value={s.llm_model} options={CLAUDE} onChange={(v) => set({ llm_model: v })} />
            </Line>
            <Line label="Reading the transcript" hint="Many small requests. A smaller model costs less here.">
              <Select label="Model for reading the transcript" value={s.llm_scan_model} options={CLAUDE} onChange={(v) => set({ llm_scan_model: v })} />
            </Line>
            <Line label="Effort">
              <Select label="Effort" value={s.llm_effort} options={[["low", "Low"], ["medium", "Medium"], ["high", "High"], ["xhigh", "Very high"]]} onChange={(v) => set({ llm_effort: v })} />
            </Line>
          </>
        )}
        {s.llm_provider === "openai" && (
          <>
            <Line label="Address">
              <TextInput aria-label="Address" value={s.openai_base_url} commit={(v) => set({ openai_base_url: v.trim() })} />
            </Line>
            <Line label="Model">
              <TextInput aria-label="Model" value={s.openai_model} placeholder="qwen3:14b" commit={(v) => set({ openai_model: v.trim() })} />
            </Line>
            <Line label="Key" hint="Leave empty for a local server.">
              <TextInput aria-label="Key" type="password" autoComplete="off" value={s.openai_api_key} commit={(v) => set({ openai_api_key: v.trim() })} />
            </Line>
          </>
        )}
        <Switch label="Send key pictures" hint="A few still frames of important moments help it understand what happened" on={s.vision_review} disabled={s.llm_provider === "none"} onChange={(v) => set({ vision_review: v })} />
      </Group>
      <YouTubeGroup s={s} set={set} />
      <Group title="Claude Code" about="Lets Claude Code work in VodCrafter: search recordings, edit timelines, export.">
        {mcp ? (
          <div className="flex items-center gap-2 rounded-md border border-line bg-panel py-1.5 pr-1.5 pl-3">
            <code className="selectable min-w-0 flex-1 text-xs break-all">{mcp}</code>
            <IconButton icon={Copy} label="Copy command" onClick={() => void copy(mcp, "Command copied")} />
          </div>
        ) : (
          <p className="text-sm text-muted">The companion program is missing from this installation.</p>
        )}
      </Group>
      <Group title="Folders and export">
        <Line label="Exports go to">{folder("export_dir", i?.export_dir ?? "", "Choose the export folder")}</Line>
        <Line label="Music" hint="Styles with background music pick from here.">
          {folder("music_dir", "Not set", "Choose the music folder")}
        </Line>
        <Line label="FFmpeg" hint={i?.ffmpeg_error ? <span className="text-danger">{i.ffmpeg_error}</span> : i?.ffmpeg}>
          {folder("ffmpeg_dir", "Found automatically", "Choose the FFmpeg folder")}
        </Line>
        <Line label="Video encoder">
          <Select label="Video encoder" value={s.encoder} options={[["auto", `Automatic${i ? (i.nvenc ? " (graphics card)" : " (processor)") : ""}`], ["nvenc", "Graphics card (NVENC)"], ["cpu", "Processor (x264, x265)"]]} onChange={(v) => set({ encoder: v })} />
        </Line>
      </Group>
      <UpdateGroup s={s} set={set} />
      {i && (
        <p className="selectable border-t border-line pt-4 text-sm text-faint">
          VodCrafter {i.version} · Library in {i.data_dir}
          {i.free_bytes !== null && ` · ${bytes(i.free_bytes)} free`}
        </p>
      )}
    </Page>
  );
}
