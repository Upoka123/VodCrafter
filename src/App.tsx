import { ArrowUpFromLine, CalendarClock, CircleArrowUp, AudioLines, Clapperboard, Film, House, Library, type LucideIcon, Radio, Settings as Cog, SlidersHorizontal, X } from "lucide-react";
import { Component, lazy, type ReactNode, Suspense, useEffect, useRef, useState } from "react";
import { connect, inTauri, on, rpc, useQuery } from "./lib/api";
import { cx } from "./lib/format";
import { activeJobs, AUDIO, confirm, dismiss, go, IMAGE, importFiles, type Screen, type Toast, toast, useApp, VIDEO } from "./lib/store";
import type { Job, Settings } from "./lib/types";
import { installUpdate, useUpdate, useUpdater } from "./lib/update";
import { Automation } from "./screens/Automation";
import { Exports } from "./screens/Exports";
import { Home } from "./screens/Home";
import { LibraryScreen } from "./screens/Library";
import { Projects } from "./screens/Projects";
import { Publish } from "./screens/Publish";
import { References } from "./screens/References";
import { SettingsScreen } from "./screens/Settings";
import { Styles } from "./screens/Styles";
import { Button, Dialog, IconButton, Progress, TextArea } from "./ui/kit";
import { ContextMenu } from "./ui/ContextMenu";
import { Logo } from "./ui/Logo";
import { useLeave, useMarker } from "./ui/motion";

const Editor = lazy(() => import("./editor/Editor"));

const NAV: [Screen, string, LucideIcon][] = [
  ["home", "Home", House],
  ["projects", "Projects", Clapperboard],
  ["library", "VOD library", Library],
  ["references", "References", Film],
  ["styles", "Styles", SlidersHorizontal],
  ["editor", "Editor", AudioLines],
  ["exports", "Exports", ArrowUpFromLine],
  ["publish", "Publish", CalendarClock],
  ["automation", "Automation", Radio],
];

class Guard extends Component<{ children: ReactNode; where: string }, { error: Error | null }> {
  state = { error: null as Error | null };
  static getDerivedStateFromError(error: Error) {
    return { error };
  }
  componentDidUpdate(p: { where: string }) {
    if (p.where !== this.props.where && this.state.error) this.setState({ error: null });
  }
  render() {
    if (!this.state.error) return this.props.children;
    return (
      <div className="m-auto max-w-md p-8">
        <h1 className="font-display text-xl font-semibold">This screen stopped working</h1>
        <p className="selectable mt-2 text-muted">{this.state.error.message}</p>
        <p className="mt-2 text-muted">Your projects are saved after every edit, so nothing is lost.</p>
        <Button kind="primary" className="mt-4" onClick={() => this.setState({ error: null })}>
          Reload this screen
        </Button>
      </div>
    );
  }
}

function Nav() {
  const { route, jobs, lastProject } = useApp();
  const { u } = useUpdate();
  const box = useRef<HTMLElement>(null);
  const at = useMarker(box, "[aria-current=page]", route.screen);
  const active = activeJobs(jobs);
  const running = active.find((j) => j.status === "running" && j.kind !== "autopilot" && j.kind !== "clips") ?? active[0];
  const item = (id: Screen, name: string, Icon: LucideIcon) => (
    <button
      key={id}
      type="button"
      aria-current={route.screen === id ? "page" : undefined}
      onClick={() => (id === "editor" && lastProject ? go("editor", lastProject) : go(id))}
      className={cx("group z-[1] flex h-8 w-full items-center gap-2.5 rounded-md px-2.5 text-left text-sm transition-colors duration-150", route.screen === id ? "font-semibold text-text" : "text-muted hover:bg-hover/60 hover:text-text")}
    >
      <Icon size={16} strokeWidth={1.8} aria-hidden className="transition-transform duration-200 ease-out group-active:scale-90" />
      {name}
    </button>
  );
  return (
    <nav ref={box} aria-label="Main" className="relative flex w-[196px] shrink-0 flex-col border-r border-line bg-panel px-2 py-3">
      {at && (
        <span aria-hidden className={cx("absolute top-0 left-0 rounded-md bg-hover", !at.still && "transition-transform duration-300 ease-out")} style={{ width: at.w, height: at.h, transform: `translate(${at.x}px, ${at.y}px)` }}>
          <span className="absolute top-2 bottom-2 left-0 w-[3px] rounded-full bg-mark" />
        </span>
      )}
      <div className="mb-4 flex items-center gap-2 px-2.5">
        <span className="logo-in">
          <Logo />
        </span>
        <span className="font-display text-lg font-bold">VodCrafter</span>
      </div>
      <div className="flex flex-col gap-0.5">{NAV.map((n) => item(...n))}</div>
      <div className="mt-auto flex flex-col gap-0.5">
        {running && (
          <button type="button" onClick={() => go("exports")} className="mb-2 rounded-md px-2.5 py-2 text-left hover:bg-hover">
            <span className="block truncate text-sm">{running.title}</span>
            <span className="mb-1.5 block truncate text-xs text-muted">{running.status === "queued" ? "Waiting" : running.message || "Working"}</span>
            <Progress value={running.status === "queued" ? null : running.progress} label={running.title} />
            {active.length > 1 && <span className="mt-1.5 block text-xs text-faint">{active.length - 1} more in the queue</span>}
          </button>
        )}
        {u && (u.phase === "ready" || u.phase === "installing") && (
          <button type="button" disabled={u.phase === "installing"} onClick={() => void installUpdate(true)} title="Closes VodCrafter, installs the new version and opens it again" className="appear z-[1] mb-2 flex items-center gap-2.5 rounded-md bg-mark-soft px-2.5 py-2 text-left text-sm text-mark-text transition-colors hover:bg-mark hover:text-mark-ink">
            <CircleArrowUp size={16} strokeWidth={1.8} className="shrink-0" aria-hidden />
            <span>
              <span className="block font-semibold">{u.phase === "installing" ? "Restarting…" : `Version ${u.version}`}</span>
              {u.phase === "ready" && <span className="block text-xs">Restart to update</span>}
            </span>
          </button>
        )}
        {item("settings", "Settings", Cog)}
      </div>
    </nav>
  );
}

function AskPath() {
  const ask = useApp((s) => s.ask);
  const [text, set] = useState("");
  if (!ask) return null;
  const close = (paths: string[]) => {
    ask.resolve(paths);
    useApp.setState({ ask: null });
    set("");
  };
  const paths = text.split("\n").map((s) => s.trim().replace(/^"|"$/g, "")).filter(Boolean);
  return (
    <Dialog
      title={ask.title}
      onClose={() => close([])}
      footer={
        <>
          <Button onClick={() => close([])}>Cancel</Button>
          <Button kind="primary" disabled={!paths.length} onClick={() => close(ask.multiple ? paths : paths.slice(0, 1))}>
            Use {paths.length > 1 && ask.multiple ? `${paths.length} paths` : "path"}
          </Button>
        </>
      }
    >
      <p className="mb-2 text-sm text-muted">The browser cannot open the file picker of this computer. Paste the full path{ask.multiple ? ", one per line" : ""}.</p>
      <TextArea autoFocus aria-label="Path" value={text} live={set} placeholder="D:\Recordings\stream.mp4" />
    </Dialog>
  );
}

function ConfirmDialog() {
  const c = useApp((s) => s.confirm);
  if (!c) return null;
  const close = (ok: boolean) => {
    c.resolve(ok);
    useApp.setState({ confirm: null });
  };
  return (
    <Dialog
      title={c.title}
      onClose={() => close(false)}
      footer={
        <>
          <Button onClick={() => close(false)}>Cancel</Button>
          <Button kind={c.danger ? "danger" : "primary"} autoFocus onClick={() => close(true)}>
            {c.action}
          </Button>
        </>
      }
    >
      <p className="text-base text-muted">{c.body}</p>
    </Dialog>
  );
}

function ToastCard({ t }: { t: Toast }) {
  const ref = useRef<HTMLDivElement>(null);
  useLeave(ref, "toast-ghost");
  return (
    <div ref={ref} role={t.kind === "error" ? "alert" : "status"} className="toast pointer-events-auto flex items-start gap-2 rounded-lg border border-line bg-raised py-2 pr-1.5 pl-3 shadow-[var(--shadow)]">
      <span className={cx("selectable flex-1 py-1 text-sm break-words", t.kind === "error" && "text-danger")}>{t.text}</span>
      {t.action && (
        <Button kind="ghost" className="h-7 px-2" onClick={() => (t.action!.run(), dismiss(t.id))}>
          {t.action.label}
        </Button>
      )}
      <IconButton icon={X} label="Dismiss" size={14} onClick={() => dismiss(t.id)} />
    </div>
  );
}

function Toasts() {
  const toasts = useApp((s) => s.toasts);
  return (
    <div aria-live="polite" className="pointer-events-none fixed right-4 bottom-4 z-[60] flex w-80 flex-col gap-2">
      {toasts.map((t) => (
        <ToastCard key={t.id} t={t} />
      ))}
    </div>
  );
}

const IMPORTABLE = new Set([...VIDEO, ...AUDIO, ...IMAGE]);

/** Files dropped on the window: recordings by default, references or project media where that is meant. */
async function dropped(paths: string[]) {
  const files = paths.filter((p) => IMPORTABLE.has(p.split(".").pop()!.toLowerCase()));
  if (!files.length) return toast("Only video, audio and picture files can be added.", "error");
  const { screen } = useApp.getState().route;
  const role = screen === "references" ? "reference" : screen === "editor" ? "asset" : "vod";
  const ids = await importFiles(files, role);
  if (role === "vod" && ids.length) go("library", ids.length === 1 ? ids[0] : undefined);
  else if (ids.length) toast(ids.length === 1 ? "File added" : `${ids.length} files added`);
}

/** Connects file drops and the close button of the desktop window. */
function useWindow() {
  const [over, setOver] = useState(false);
  useEffect(() => {
    if (!inTauri) return;
    const offs: Promise<() => void>[] = [];
    void import("@tauri-apps/api/webview").then(({ getCurrentWebview }) =>
      offs.push(
        getCurrentWebview().onDragDropEvent(({ payload: p }) => {
          if (p.type === "enter") setOver(p.paths.length > 0);
          if (p.type === "leave" || p.type === "drop") setOver(false);
          if (p.type === "drop" && p.paths.length) void dropped(p.paths);
        }),
      ),
    );
    void import("@tauri-apps/api/window").then(({ getCurrentWindow }) =>
      offs.push(
        getCurrentWindow().onCloseRequested(async (e) => {
          const lost = activeJobs(useApp.getState().jobs).filter((j) => j.kind === "export" && j.status === "running");
          if (lost.length && !(await confirm("Quit while exporting?", `“${lost[0].title.replace("Export · ", "")}” is not finished and would start again from the beginning. Analysis and downloads continue where they stopped.`, "Quit"))) e.preventDefault();
        }),
      ),
    );
    return () => offs.forEach((p) => void p.then((f) => f()));
  }, []);
  return over;
}

function Shell() {
  const over = useWindow();
  const route = useApp((s) => s.route);
  const settings = useQuery<Settings>("settings.get", {}, ["settings"]);
  useEffect(() => {
    if (settings.data) document.documentElement.dataset.theme = settings.data.theme;
  }, [settings.data]);
  useEffect(() => {
    let busy = false;
    let again = false;
    const load = async () => {
      if (busy) return void (again = true);
      busy = true;
      await rpc<Job[]>("jobs.list").then((jobs) => useApp.setState({ jobs })).catch(() => {});
      busy = false;
      if (again) {
        again = false;
        void load();
      }
    };
    void load();
    return on("job", () => void load());
  }, []);
  const where = `${route.screen}/${route.id ?? ""}`;
  const screens: Record<Screen, ReactNode> = {
    home: <Home />,
    projects: <Projects />,
    library: <LibraryScreen id={route.id} />,
    references: <References id={route.id} />,
    styles: <Styles id={route.id} />,
    editor: route.id ? <Editor key={route.id} id={route.id} /> : <Projects />,
    exports: <Exports />,
    publish: <Publish id={route.id} />,
    automation: <Automation />,
    settings: <SettingsScreen at={route.id} />,
  };
  return (
    <div className="flex h-full">
      {!(route.screen === "editor" && route.id) && <Nav />}
      <main className="flex min-w-0 flex-1 flex-col">
        <Guard where={where}>
          <Suspense fallback={null}>
            <div key={route.screen} className={cx("flex min-h-0 flex-1 flex-col", route.screen !== "editor" && "screen")}>
              {screens[route.screen]}
            </div>
          </Suspense>
        </Guard>
      </main>
      {over && <div className="pointer-events-none fixed inset-2 z-50 flex items-center justify-center rounded-lg border-2 border-dashed border-mark bg-bg/80 font-display text-xl font-semibold">Drop to add {route.screen === "references" ? "a reference" : route.screen === "editor" ? "to this project" : "a recording"}</div>}
      <AskPath />
      <ConfirmDialog />
      <Toasts />
      <ContextMenu />
    </div>
  );
}

export function App() {
  useUpdater();
  const [state, set] = useState<"wait" | "ready" | Error>("wait");
  useEffect(() => {
    connect().then(
      () => set("ready"),
      (e: Error) => set(e),
    );
  }, []);
  if (state === "ready") return <Shell />;
  if (state === "wait") return null;
  return (
    <div className="flex h-full flex-col items-start justify-center gap-3 px-[18vw]">
      <Logo size={40} />
      <h1 className="font-display text-xl font-semibold">VodCrafter could not start its engine</h1>
      <p className="selectable max-w-prose text-base text-muted">{state.message}</p>
      <Button kind="primary" onClick={() => location.reload()}>
        Try again
      </Button>
    </div>
  );
}
