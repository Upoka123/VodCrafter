import { ArrowLeft, ArrowUpFromLine, CalendarClock, History, Keyboard, Redo2, ShieldCheck, Undo2 } from "lucide-react";
import { useEffect, useState } from "react";
import { rpc, useQuery } from "../lib/api";
import { ago, clamp, cx } from "../lib/format";
import { activeJobs, attempt, go, toast, useApp } from "../lib/store";
import type { HistoryEntry, Issue } from "../lib/types";
import { Issues } from "../ui/common";
import { Button, Dialog, Failure, IconButton, Progress, TextInput } from "../ui/kit";
import { Assistant } from "./Assistant";
import { Browser } from "./Browser";
import { ExportDialog } from "./ExportDialog";
import { Inspector } from "./Inspector";
import { Stage } from "./Stage";
import { actions, frame, now, open, player, seek, toggle, total, undo, useEditor } from "./state";
import { TimelineView } from "./Timeline";

const KEYS: [string, string][] = [
  ["Space", "Play or pause"],
  ["J  K  L", "Back a second, stop, play (again for faster)"],
  ["←  →", "One frame; with Shift one second"],
  ["↑  ↓", "Previous or next cut"],
  ["S", "Split at the playhead"],
  ["Q  W", "Cut away before or after the playhead"],
  ["Delete", "Delete; with Shift also close the gap"],
  ["I  O", "Mark the start or end of a range"],
  ["M", "Add marker"],
  ["V  B  N", "Select, razor, snapping"],
  ["Ctrl C, V, D", "Copy, paste, duplicate"],
  ["Ctrl Z, Y", "Undo, redo"],
  ["+  −  \\", "Zoom in, out, show everything"],
  ["Ctrl wheel", "Zoom at the pointer"],
  ["Alt while moving", "Insert between clips"],
];

let rate = 1;
const zoom = (detail: string) => dispatchEvent(new CustomEvent("timeline-zoom", { detail }));

function onKey(e: KeyboardEvent) {
  const el = e.target as HTMLElement;
  if (el.closest("dialog, [role=menu], textarea, select") || (el instanceof HTMLInputElement && el.type !== "range")) return;
  const s = useEditor.getState();
  if (!s.tl) return;
  const step = frame(s.tl);
  const ctrl = e.ctrlKey || e.metaKey;
  const k = e.key.length === 1 ? e.key.toLowerCase() : e.key;
  const run = (f: () => void) => {
    e.preventDefault();
    f();
  };
  if (ctrl) {
    if (k === "z") run(() => undo(e.shiftKey));
    else if (k === "y") run(() => undo(true));
    else if (k === "a") run(actions.selectAll);
    else if (k === "c" && !getSelection()?.toString()) run(actions.copy);
    else if (k === "x") run(() => (actions.copy(), actions.remove()));
    else if (k === "v") run(() => void actions.paste());
    else if (k === "d") run(() => void actions.duplicate());
    else if (k === "e") run(() => useEditor.setState({ dialog: "export" }));
    return;
  }
  if (e.altKey) return;
  // A focused button keeps its own Space and Enter; the arrows of a slider or tab stay with it.
  if (k === " " && el.closest("button, [role=tab]") && el.matches(":focus-visible")) return;
  if (k.startsWith("Arrow") && el.closest("[role=tab], input")) return;
  const p = player.current;
  switch (k) {
    case " ":
      return run(toggle);
    case "k":
      return run(() => p?.pause());
    case "l":
      return run(() => p?.play((rate = s.playing ? Math.min(4, rate * 2) : 1)));
    case "j":
      return run(() => seek(now() - 1e6));
    case "ArrowLeft":
      return run(() => seek(now() - (e.shiftKey ? 1e6 : step)));
    case "ArrowRight":
      return run(() => seek(now() + (e.shiftKey ? 1e6 : step)));
    case "ArrowUp":
      return run(() => actions.jump(-1));
    case "ArrowDown":
      return run(() => actions.jump(1));
    case "Home":
      return run(() => seek(0));
    case "End":
      return run(() => seek(total(s.tl!)));
    case "s":
      return run(actions.split);
    case "q":
      return run(() => actions.trimTo("start"));
    case "w":
      return run(() => actions.trimTo("end"));
    case "Delete":
    case "Backspace":
      return run(() => actions.remove(e.shiftKey));
    case "m":
      return run(actions.marker);
    case "i":
      return run(() => actions.mark(0));
    case "o":
      return run(() => actions.mark(1));
    case "v":
      return run(() => useEditor.setState({ tool: "select" }));
    case "b":
      return run(() => useEditor.setState({ tool: "razor" }));
    case "n":
      return run(() => useEditor.setState({ snapping: !s.snapping }));
    case "+":
    case "=":
      return run(() => zoom("in"));
    case "-":
      return run(() => zoom("out"));
    case "\\":
      return run(() => zoom("fit"));
    case "?":
      return run(() => useEditor.setState({ dialog: "keys" }));
    case "Escape":
      return run(() => useEditor.setState({ selection: [], tool: "select" }));
  }
}

/** Divider that resizes a neighbouring pane; the size is remembered. */
function useSize(key: string, initial: number, min: number, max: number, dir: 1 | -1, axis: "x" | "y") {
  const [v, set] = useState(() => clamp(Number(localStorage.getItem(key) ?? initial), min, max));
  const save = (n: number) => {
    const c = clamp(n, min, max);
    set(c);
    localStorage.setItem(key, String(c));
  };
  const bar = (
    <div
      role="separator"
      aria-orientation={axis === "x" ? "vertical" : "horizontal"}
      aria-valuenow={v}
      aria-label="Resize panel"
      tabIndex={0}
      onDoubleClick={() => save(initial)}
      onKeyDown={(e) => {
        const d = e.key === (axis === "x" ? "ArrowRight" : "ArrowDown") ? 16 : e.key === (axis === "x" ? "ArrowLeft" : "ArrowUp") ? -16 : 0;
        if (!d) return;
        e.preventDefault();
        e.stopPropagation();
        save(v + d * dir);
      }}
      onPointerDown={(e) => {
        const from = axis === "x" ? e.clientX : e.clientY;
        const el = e.currentTarget;
        el.setPointerCapture(e.pointerId);
        const move = (ev: PointerEvent) => save(v + ((axis === "x" ? ev.clientX : ev.clientY) - from) * dir);
        el.addEventListener("pointermove", move);
        el.addEventListener("lostpointercapture", () => el.removeEventListener("pointermove", move), { once: true });
      }}
      className={cx("relative z-10 shrink-0 bg-line transition-colors hover:bg-mark focus-visible:bg-mark", axis === "x" ? "w-px cursor-col-resize after:absolute after:inset-y-0 after:-left-1 after:w-2.5" : "h-px cursor-row-resize after:absolute after:inset-x-0 after:-top-1 after:h-2.5")}
    />
  );
  return [v, bar] as const;
}

function HistoryList({ id }: { id: string }) {
  const q = useQuery<HistoryEntry[]>("projects.history", { id }, ["project"]);
  const project = useEditor((s) => s.project)!;
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex gap-2 border-b border-line p-2.5">
        <Button icon={Undo2} disabled={!project.can_undo} onClick={() => undo()}>
          Undo
        </Button>
        <Button icon={Redo2} disabled={!project.can_redo} onClick={() => undo(true)}>
          Redo
        </Button>
      </div>
      <ol className="min-h-0 flex-1 overflow-y-auto p-1.5">
        {q.data?.map((h) => (
          <li key={h.seq} aria-current={h.current} className={cx("flex items-baseline gap-2 rounded-md px-2 py-1 text-sm", h.current ? "bg-hover font-medium" : "text-muted")}>
            <span className="min-w-0 flex-1 truncate">{h.label}</span>
            <span className="shrink-0 text-xs text-faint">
              {h.author !== "user" && `${h.author} · `}
              {ago(h.at)}
            </span>
          </li>
        ))}
      </ol>
    </div>
  );
}

function CheckDialog({ id, onClose }: { id: string; onClose: () => void }) {
  const q = useQuery<Issue[]>("projects.check", { id }, ["project"]);
  const [busy, setBusy] = useState(false);
  const repair = async () => {
    setBusy(true);
    const r = await attempt(rpc<unknown>("projects.repair", { id }));
    setBusy(false);
    if (r !== undefined) toast(Array.isArray(r) && r.length === 0 ? "There was nothing to fix automatically" : "Fixed what could be fixed");
  };
  return (
    <Dialog
      title="Check timeline"
      onClose={onClose}
      footer={
        <Button busy={busy} disabled={!q.data?.length} onClick={() => void repair()}>
          Fix automatically
        </Button>
      }
    >
      <p className="mb-2 text-sm text-muted">Looks for gaps, missing files, flashes of a few frames and text outside the picture.</p>
      {q.error && <Failure text={q.error} />}
      {q.data && (
        <Issues
          issues={q.data}
          onOpen={(i) => {
            seek(i.t ?? 0);
            useEditor.setState({ selection: i.clip ? [i.clip] : [] });
            onClose();
          }}
        />
      )}
    </Dialog>
  );
}

type Side = "inspector" | "assistant" | "history";

export default function Editor({ id }: { id: string }) {
  const { project, tl, error, dialog, saving, dragging } = useEditor();
  const jobs = activeJobs(useApp((s) => s.jobs)).filter((j) => j.kind === "export" && j.project_id === id);
  const [side, setSide] = useState<Side>("inspector");
  const [left, leftBar] = useSize("pane:left", 344, 220, 480, 1, "x");
  const [right, rightBar] = useSize("pane:right", 320, 270, 520, -1, "x");
  const [bottom, bottomBar] = useSize("pane:bottom", 320, 150, 640, -1, "y");
  useEffect(() => {
    let off = () => {};
    let gone = false;
    void open(id).then((f) => (gone ? f() : (off = f)));
    addEventListener("keydown", onKey);
    return () => {
      gone = true;
      off();
      removeEventListener("keydown", onKey);
    };
  }, [id]);
  const close = (d: typeof dialog = null) => useEditor.setState({ dialog: d });
  if (error)
    return (
      <div className="m-auto max-w-md p-8">
        <h1 className="mb-3 font-display text-xl font-semibold">This project could not be opened</h1>
        <Failure text={error} />
        <Button className="mt-4" onClick={() => go("projects")}>
          Back to projects
        </Button>
      </div>
    );
  if (!project || project.id !== id || !tl) return null;
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <header className="flex h-11 shrink-0 items-center gap-1 border-b border-line bg-panel px-2">
        <IconButton icon={ArrowLeft} label="Back to projects" onClick={() => go("projects")} />
        <TextInput aria-label="Project name" value={project.name} commit={(name) => name.trim() && void attempt(rpc("projects.rename", { id, name }))} className="h-7 w-80 border-transparent bg-transparent px-1.5 font-semibold" />
        <span className="text-xs text-faint" aria-live="polite">
          {saving ? "Saving…" : "Saved"}
        </span>
        <span className="mx-2 h-4 w-px bg-line" />
        <IconButton icon={Undo2} label="Undo (Ctrl Z)" disabled={!project.can_undo} onClick={() => undo()} />
        <IconButton icon={Redo2} label="Redo (Ctrl Y)" disabled={!project.can_redo} onClick={() => undo(true)} />
        <span className="ml-auto" />
        {jobs[0] && (
          <button type="button" onClick={() => go("exports")} className="mr-2 w-36 rounded-md px-2 py-1 text-left hover:bg-hover">
            <span className="mb-1 block text-xs text-muted">Exporting {Math.floor(jobs[0].progress * 100)}%</span>
            <Progress value={jobs[0].progress} label="Export" />
          </button>
        )}
        <IconButton icon={Keyboard} label="Keyboard shortcuts (?)" onClick={() => close("keys")} />
        <IconButton icon={ShieldCheck} label="Check timeline" onClick={() => close("check")} />
        <Button icon={CalendarClock} className="ml-1.5" onClick={() => go("publish", id)}>
          Publish
        </Button>
        <Button kind="primary" icon={ArrowUpFromLine} className="ml-1.5" onClick={() => close("export")}>
          Export
        </Button>
      </header>
      <div className="flex min-h-0 flex-1">
        <div style={{ width: left }} className="flex shrink-0 flex-col bg-panel">
          <Browser />
        </div>
        {leftBar}
        <Stage />
        {rightBar}
        <div style={{ width: right }} className="flex shrink-0 flex-col bg-panel">
          <div role="tablist" aria-label="Side panel" className="flex shrink-0 border-b border-line px-1">
            {([["inspector", "Inspector"], ["assistant", "Assistant"], ["history", "History"]] as const).map(([k, name]) => (
              <button key={k} type="button" role="tab" aria-selected={side === k} onClick={() => setSide(k)} className={cx("-mb-px flex h-9 items-center gap-1.5 border-b-2 px-2.5 text-sm", side === k ? "border-mark font-semibold" : "border-transparent text-muted hover:text-text")}>
                {k === "history" && <History size={13} aria-hidden />}
                {name}
              </button>
            ))}
          </div>
          {side === "inspector" ? <Inspector /> : side === "assistant" ? <Assistant id={id} /> : <HistoryList id={id} />}
        </div>
      </div>
      {bottomBar}
      <div style={{ height: bottom }} className="flex shrink-0 flex-col">
        <TimelineView />
      </div>
      {dragging && (
        <div style={{ left: dragging.x + 10, top: dragging.y + 10 }} className="pointer-events-none fixed z-50 max-w-56 truncate rounded-md border border-mark bg-raised px-2 py-1 text-sm shadow-[var(--shadow)]">
          {dragging.payload.name}
        </div>
      )}
      {dialog === "export" && <ExportDialog onClose={() => close()} />}
      {dialog === "check" && <CheckDialog id={id} onClose={() => close()} />}
      {dialog === "keys" && (
        <Dialog title="Keyboard shortcuts" onClose={() => close()}>
          <dl className="divide-y divide-line">
            {KEYS.map(([k, what]) => (
              <div key={k} className="flex justify-between gap-6 py-1.5 text-sm">
                <dt className="font-medium whitespace-pre">{k}</dt>
                <dd className="text-right text-muted">{what}</dd>
              </div>
            ))}
          </dl>
        </Dialog>
      )}
    </div>
  );
}
