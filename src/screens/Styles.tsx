import { Blend, Copy, Trash2 } from "lucide-react";
import { useState } from "react";
import { rpc, useQuery } from "../lib/api";
import { cx } from "../lib/format";
import { attempt, confirm, go } from "../lib/store";
import type { EffectSpec, Style, StyleProfile } from "../lib/types";
import { Button, Dialog, Failure, Field, IconButton, Select, Slider, Switch, Tag, TextArea, TextInput } from "../ui/kit";
import { Row, SlideRow, TextStyleFields } from "../ui/TextStyleFields";

export function Styles({ id }: { id?: string }) {
  const q = useQuery<StyleProfile[]>("styles.list", {}, ["style"]);
  const [mix, setMix] = useState(false);
  const current = q.data?.find((s) => s.id === id) ?? q.data?.[0];
  const duplicate = async (s: StyleProfile) => {
    const n = await attempt(rpc<StyleProfile>("styles.create", { from: s.id, name: `${s.name} copy` }));
    if (n) go("styles", n.id);
  };
  return (
    <div className="flex min-h-0 flex-1">
      <aside className="flex w-60 shrink-0 flex-col border-r border-line px-3 pt-7">
        <h1 className="mb-4 px-2 font-display text-xl font-semibold">Styles</h1>
        <div className="min-h-0 flex-1 overflow-y-auto">
          {q.data?.map((s) => (
            <button key={s.id} type="button" aria-current={s.id === current?.id} onClick={() => go("styles", s.id)} className={cx("mb-0.5 block w-full rounded-md px-2 py-1.5 text-left", s.id === current?.id ? "bg-hover" : "hover:bg-hover/60")}>
              <span className="block truncate text-sm font-medium">{s.name}</span>
              <span className="block truncate text-xs text-muted">{s.builtin ? "Built in" : s.sources.length ? "Learned" : "Your style"}</span>
            </button>
          ))}
        </div>
        <Button icon={Blend} className="my-4" onClick={() => setMix(true)}>
          Combine styles
        </Button>
      </aside>
      <div className="min-w-0 flex-1 overflow-y-auto">
        {q.error && <Failure text={q.error} retry={q.refresh} />}
        {current && <Detail key={current.id} p={current} onDuplicate={() => void duplicate(current)} />}
      </div>
      {mix && q.data && <Combine all={q.data} onClose={() => setMix(false)} />}
    </div>
  );
}

function Detail({ p, onDuplicate }: { p: StyleProfile; onDuplicate: () => void }) {
  const fx = useQuery<EffectSpec[]>("effects.list");
  const s = p.style;
  const save = (patch: Partial<Record<keyof Style, unknown>>) => void attempt(rpc("styles.update", { id: p.id, patch }));
  const slide = (label: string, k: keyof Style, min: number, max: number, step: number, unit?: string) => <SlideRow key={k} label={label} value={s[k] as number} min={min} max={max} step={step} unit={unit} commit={(v) => save({ [k]: v })} />;
  const flag = (label: string, k: keyof Style, hint?: string) => <Switch label={label} hint={hint} on={s[k] as boolean} onChange={(v) => save({ [k]: v })} />;
  const remove = async () => {
    if (await confirm("Delete this style?", `“${p.name}” is removed. Videos already made with it do not change.`, "Delete style")) if (await attempt(rpc("styles.delete", { id: p.id }))) go("styles");
  };
  const m = s.measured as Record<string, number> | null;
  const facts = m
    ? ([
        ["cuts_per_minute", "cuts per minute"],
        ["shot_median", "s typical shot"],
        ["intro_cuts_per_minute", "cuts per minute in the intro"],
        ["words_per_minute", "words per minute"],
      ] as const).filter(([k]) => typeof m[k] === "number")
    : [];
  return (
    <div className="max-w-[980px] px-8 pt-7 pb-16">
      <div className="mb-1 flex items-center gap-2">
        {p.builtin ? <h2 className="flex-1 font-display text-xl font-semibold">{p.name}</h2> : <TextInput aria-label="Style name" value={p.name} commit={(name) => name.trim() && void attempt(rpc("styles.update", { id: p.id, name, patch: {} }))} className="h-9 flex-1 border-transparent bg-transparent px-1 font-display text-xl font-semibold" />}
        {p.builtin && <Tag>Built in</Tag>}
        <Button icon={Copy} onClick={onDuplicate}>
          Duplicate{p.builtin && " to edit"}
        </Button>
        {!p.builtin && <IconButton icon={Trash2} label="Delete style" onClick={() => void remove()} />}
      </div>
      <p className="mb-6 max-w-[70ch] text-base text-muted">{s.description}</p>
      {facts.length > 0 && (
        <p className="mb-6 text-sm text-muted">
          Measured in the reference: {facts.map(([k, name]) => `${Math.round(m![k] * 10) / 10} ${name}`).join(", ")}.
        </p>
      )}
      <fieldset disabled={p.builtin} className={cx("grid grid-cols-2 gap-x-12 gap-y-8", p.builtin && "[&_input]:pointer-events-none [&_select]:pointer-events-none")}>
        <div className="col-span-2">
          <Field label="Direction" hint="Read by the language model when it plans and edits.">
            <TextArea value={s.guidance} commit={(guidance) => save({ guidance })} />
          </Field>
        </div>
        <section>
          <h3 className="mb-2 text-base font-semibold">Pacing</h3>
          {slide("Longest pause", "max_pause", 0.1, 3, 0.05, "s")}
          {slide("Skip only from", "min_skip", 0, 10, 0.1, "s")}
          {flag("Cold open", "cold_open", "Start with the strongest moment")}
          {flag("Section titles", "section_titles")}
          <Row label="Between sections">
            <Select label="Transition" value={s.transition} options={[["cut", "Hard cut"], ...(fx.data ?? []).filter((e) => e.type === "transition").map((e) => [e.id, e.name] as [string, string])]} onChange={(transition) => save({ transition })} />
          </Row>
          {s.transition !== "cut" && slide("Duration", "transition_seconds", 0.1, 2, 0.05, "s")}
        </section>
        <section>
          <h3 className="mb-2 text-base font-semibold">Camera</h3>
          {slide("Punch-in cuts", "punch_ratio", 0, 1, 0.05)}
          {slide("Punch-in size", "punch_scale", 1, 1.6, 0.01, "×")}
          {slide("Slow zooms", "slow_zooms_per_minute", 0, 6, 0.1, "/min")}
          {slide("Zoom size", "slow_zoom_scale", 1, 1.4, 0.01, "×")}
          {slide("Accents", "effects_per_minute", 0, 8, 0.1, "/min")}
          {slide("Saturation", "saturation", 0, 2, 0.05)}
          {slide("Contrast", "contrast", 0.5, 1.6, 0.05)}
        </section>
        <section>
          <h3 className="mb-2 text-base font-semibold">Captions</h3>
          {flag("Add captions", "captions")}
          {s.captions && slide("Words at once", "caption_words", 1, 14, 1)}
          {s.captions && slide("Height", "caption_y", -0.48, 0.48, 0.01)}
          {s.captions && <TextStyleFields style={s.caption_style} commit={(x) => save({ caption_style: x })} />}
        </section>
        <section>
          <h3 className="mb-2 text-base font-semibold">Sound</h3>
          {flag("Clean up voices", "voice_enhance", "Rumble filter, gentle compression and level")}
          {flag("Background music", "music", "Picked from your music folder, set in Settings")}
          {s.music && slide("Music level", "music_db", -45, -6, 1, "dB")}
          {s.music && slide("Dip under speech", "duck_db", 0, 24, 1, "dB")}
          {p.sources.length > 0 && (
            <div className="mt-6">
              <h3 className="mb-2 text-base font-semibold">Closeness to the reference</h3>
              {slide("Follow", "closeness", 0, 1, 0.05)}
              <p className="text-sm text-muted">Low takes it as inspiration, high matches it.</p>
            </div>
          )}
        </section>
      </fieldset>
    </div>
  );
}

function Combine({ all, onClose }: { all: StyleProfile[]; onClose: () => void }) {
  const [w, setW] = useState<Record<string, number>>({});
  const [name, setName] = useState("Combined style");
  const parts = Object.entries(w).filter(([, v]) => v > 0);
  const total = parts.reduce((a, p) => a + p[1], 0);
  const save = async () => {
    const s = await attempt(rpc<StyleProfile>("styles.combine", { parts, name }));
    if (!s) return;
    onClose();
    go("styles", s.id);
  };
  return (
    <Dialog
      title="Combine styles"
      onClose={onClose}
      footer={
        <Button kind="primary" disabled={parts.length < 2 || !name.trim()} onClick={() => void save()}>
          Combine {parts.length > 1 ? parts.length : ""} styles
        </Button>
      }
    >
      <Field label="Name">
        <TextInput value={name} live={setName} />
      </Field>
      <div className="mt-4 space-y-1">
        {all.map((s) => (
          <div key={s.id} className="grid h-8 grid-cols-[150px_1fr_44px] items-center gap-3 text-sm">
            <span className={cx("truncate", !w[s.id] && "text-muted")}>{s.name}</span>
            <Slider label={`Share of ${s.name}`} value={w[s.id] ?? 0} min={0} max={1} step={0.05} live={(v) => setW({ ...w, [s.id]: v })} commit={(v) => setW({ ...w, [s.id]: v })} />
            <span className="text-right text-muted">{total ? Math.round(((w[s.id] ?? 0) / total) * 100) : 0}%</span>
          </div>
        ))}
      </div>
    </Dialog>
  );
}
