import { ArrowUp, Check, Eraser, LoaderCircle, Square, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { rpc, useQuery } from "../lib/api";
import { clock, cx } from "../lib/format";
import { attempt, confirm, go } from "../lib/store";
import type { ChatMessage } from "../lib/types";
import { Button, IconButton } from "../ui/kit";
import { now, selected, useEditor } from "./state";

const IDEAS = ["Tighten the pauses in the first minute", "Add a title at the beginning", "Zoom in on the best reaction", "Find a moment that would make a better opening"];

function context(): string {
  const s = useEditor.getState();
  const list = selected(s).slice(0, 12);
  return [`Playhead at ${(now() / 1e6).toFixed(2)} s.`, list.length ? `Selected clips: ${list.map((x) => `${x.clip.id} (“${x.clip.name.slice(0, 50)}” on ${x.track.name}, ${(x.clip.start / 1e6).toFixed(2)}–${((x.clip.start + x.clip.duration) / 1e6).toFixed(2)} s)`).join(", ")}.` : "Nothing is selected.", s.range ? `Marked range ${clock(s.range[0])}–${clock(s.range[1])}.` : ""].join(" ");
}

function Bubble({ m, live }: { m: ChatMessage; live?: boolean }) {
  if (m.role === "user") return <p className="selectable ml-8 self-end rounded-lg rounded-br-sm bg-hover px-3 py-2 text-base break-words whitespace-pre-wrap">{m.text}</p>;
  return (
    <div className="mr-3">
      {m.steps?.length > 0 && (
        <ul className="mb-1.5 space-y-0.5">
          {m.steps.map((s, i) => (
            <li key={i} className="flex items-start gap-1.5 text-sm text-muted">
              {s.status === "running" ? <LoaderCircle size={13} className="mt-[3px] shrink-0 animate-spin" aria-label="Running" /> : s.status === "failed" ? <X size={13} className="mt-[3px] shrink-0 text-danger" aria-label="Failed" /> : <Check size={13} className="mt-[3px] shrink-0 text-ok" aria-label="Done" />}
              <span className="min-w-0 break-words">
                {s.tool.replace(/^mcp__\w+?__/, "").replaceAll("_", " ")}
                {s.detail && <span className="text-faint"> · {s.detail}</span>}
              </span>
            </li>
          ))}
        </ul>
      )}
      {m.text && <p className="selectable text-base break-words whitespace-pre-wrap">{m.text.replaceAll("**", "")}</p>}
      {m.error && <p className="selectable mt-1 text-sm text-danger">{m.error}</p>}
      {live && !m.text && !m.steps?.some((s) => s.status === "running") && <p className="text-sm text-muted">Thinking…</p>}
    </div>
  );
}

export function Assistant({ id }: { id: string }) {
  const q = useQuery<{ messages: ChatMessage[]; live: ChatMessage | null; provider: string | null }>("chat.get", { id }, ["chat", "settings"]);
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const end = useRef<HTMLDivElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const d = q.data;
  const size = (d?.messages.length ?? 0) + (d?.live ? (d.live.text?.length ?? 0) + d.live.steps.length : 0);
  useEffect(() => {
    const b = box.current;
    if (b && b.scrollHeight - b.scrollTop - b.clientHeight < 260) end.current?.scrollIntoView({ block: "end" });
  }, [size]);
  const send = async (t: string) => {
    if (!t.trim() || busy || d?.live) return;
    setBusy(true);
    if (await attempt(rpc("chat.send", { id, text: t, context: context() }))) {
      setText("");
      q.refresh();
    }
    setBusy(false);
  };
  if (d && !d.provider)
    return (
      <div className="p-4">
        <p className="mb-3 text-base text-muted">The assistant edits this timeline for you. It needs a language model: Claude Code, a Claude API key or a local server.</p>
        <Button onClick={() => go("settings")}>Connect one</Button>
      </div>
    );
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div ref={box} className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto p-3">
        {d && !d.messages.length && !d.live && (
          <div>
            <p className="mb-3 text-base text-muted">Say what should change. Every edit lands on the timeline and can be undone.</p>
            <div className="flex flex-col items-start gap-1.5">
              {IDEAS.map((i) => (
                <button key={i} type="button" onClick={() => setText(i)} className="rounded-md border border-line px-2.5 py-1.5 text-left text-sm text-muted hover:border-line-strong hover:text-text">
                  {i}
                </button>
              ))}
            </div>
          </div>
        )}
        {d?.messages.map((m, i) => <Bubble key={m.id ?? i} m={m} />)}
        {d?.live && <Bubble m={d.live} live />}
        <div ref={end} />
      </div>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          void send(text);
        }}
        className="m-2.5 mt-0 rounded-lg border border-line bg-bg p-1.5 focus-within:border-mark"
      >
        <textarea
          aria-label="Message to the assistant"
          rows={2}
          value={text}
          placeholder="Cut everything between the two jokes…"
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            e.stopPropagation();
            if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
              e.preventDefault();
              void send(text);
            }
          }}
          className="field-sizing-content max-h-40 min-h-10 w-full resize-none bg-transparent px-1.5 py-1 text-base outline-none placeholder:text-faint"
        />
        <div className="flex items-center justify-between">
          <IconButton
            icon={Eraser}
            label="Clear conversation"
            disabled={!d?.messages.length || !!d.live}
            onClick={() => void confirm("Clear this conversation?", "The messages are removed. Edits made by the assistant stay.", "Clear").then((ok) => ok && attempt(rpc("chat.clear", { id })))}
          />
          {d?.live ? (
            <IconButton icon={Square} size={13} label="Stop" active onClick={() => void attempt(rpc("chat.stop", { id }))} />
          ) : (
            <button type="submit" aria-label="Send" title="Send (Enter)" disabled={!text.trim() || busy} className={cx("inline-flex h-7 w-7 items-center justify-center rounded-md bg-mark text-mark-ink hover:bg-mark-hover disabled:bg-hover disabled:text-faint")}>
              <ArrowUp size={15} strokeWidth={2.4} aria-hidden />
            </button>
          )}
        </div>
      </form>
    </div>
  );
}
