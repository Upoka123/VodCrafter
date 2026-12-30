import { ChevronDown, ChevronLeft, ChevronRight, ChevronUp, Diamond, Eye, EyeOff, RotateCcw, Trash2 } from "lucide-react";
import { type ReactNode, useState } from "react";
import { clipEnd, keyed, num, PROPS } from "../lib/eval";
import { clock, cx, SEC } from "../lib/format";
import type { Clip, Ease, Effect, ParamSpec, TextStyle, Transition, Value } from "../lib/types";
import { ColorInput, IconButton, Scrub, Select, Slider, Switch, TextArea, TextInput } from "../ui/kit";
import { Row, SlideRow, TextStyleFields } from "../ui/TextStyleFields";
import { commitProp, draft, draftProp, edit, findClip, seek, selected, useClock, useEditor, withValue } from "./state";
import { TrackVolume } from "./Timeline";

const EASES: [string, string][] = [["linear", "Even"], ["in_out", "Smooth"], ["in", "Slow start"], ["out", "Slow end"], ["back", "Overshoot"], ["hold", "Jump"]];
const ANIMS: [string, string][] = [["", "None"], ["fade", "Fade"], ["pop", "Pop"], ["slide_up", "Slide up"], ["slide_down", "Slide down"], ["slide_left", "Slide left"], ["slide_right", "Slide right"], ["zoom", "Zoom"], ["spin", "Spin"]];
const BLENDS: [string, string][] = [["normal", "Normal"], ["add", "Add"], ["multiply", "Multiply"], ["screen", "Screen"], ["overlay", "Overlay"], ["soft_light", "Soft light"], ["darken", "Darken"], ["lighten", "Lighten"], ["difference", "Difference"]];

export function Block({ title, action, children, closed }: { title: string; action?: ReactNode; children: ReactNode; closed?: boolean }) {
  const [open, set] = useState(() => (localStorage.getItem(`block:${title}`) ?? (closed ? "0" : "1")) === "1");
  return (
    <section className="border-b border-line px-3 py-2">
      <div className="flex h-7 items-center">
        <button
          type="button"
          aria-expanded={open}
          onClick={() => {
            localStorage.setItem(`block:${title}`, open ? "0" : "1");
            set(!open);
          }}
          className="flex flex-1 items-center gap-1 text-left text-sm font-semibold"
        >
          <ChevronDown size={14} className={cx("text-faint transition-transform duration-100", !open && "-rotate-90")} aria-hidden />
          {title}
        </button>
        {open && action}
      </div>
      {open && <div className="pt-1 pb-1.5">{children}</div>}
    </section>
  );
}

/** Position inside the clip; follows the playhead in coarse steps while playing. */
function useLocal(c: Clip): number {
  const playing = useEditor((s) => s.playing);
  return useClock((s) => {
    const t = Math.min(c.duration, Math.max(0, s.t - c.start));
    return playing ? Math.round(t / 2e5) * 2e5 : t;
  });
}

function Keys({ clip, target, value, current }: { clip: Clip; target: string; value: Value | undefined; current: number }) {
  const t = useLocal(clip);
  const on = keyed(value);
  const at = on ? value.k.find((k) => Math.abs(k.t - t) <= 8000) : undefined;
  const prev = on ? value.k.findLast((k) => k.t < t - 8000) : undefined;
  const next = on ? value.k.find((k) => k.t > t + 8000) : undefined;
  const toggle = () => void edit(at ? "Remove keyframe" : "Add keyframe", [at ? { op: "remove_keyframe", clip: clip.id, target, t: at.t } : { op: "set_keyframe", clip: clip.id, target, t: Math.round(t), v: current, e: "in_out" }]);
  return (
    <span className="flex shrink-0 items-center">
      {on && <IconButton icon={ChevronLeft} size={12} className="h-6 w-4" label="Previous keyframe" disabled={!prev} onClick={() => prev && seek(clip.start + prev.t)} />}
      <button type="button" onClick={toggle} title={at ? "Remove keyframe" : "Add keyframe here"} aria-label={at ? "Remove keyframe" : "Add keyframe here"} className={cx("inline-flex h-6 w-5 items-center justify-center rounded-sm hover:bg-hover", on ? "text-mark-text" : "text-faint")}>
        <Diamond size={11} fill={at ? "currentColor" : "none"} aria-hidden />
      </button>
      {on && <IconButton icon={ChevronRight} size={12} className="h-6 w-4" label="Next keyframe" disabled={!next} onClick={() => next && seek(clip.start + next.t)} />}
    </span>
  );
}

function EaseRow({ clip, target, value }: { clip: Clip; target: string; value: Value | undefined }) {
  const t = useLocal(clip);
  if (!keyed(value) || value.k.length < 2) return null;
  const k = value.k.findLast((k) => k.t <= t + 8000) ?? value.k[0];
  if (k === value.k[value.k.length - 1]) return null;
  return (
    <Row label="">
      <Select label="Movement to the next keyframe" value={k.e ?? "linear"} options={EASES} onChange={(e) => void edit("Change movement", [{ op: "set_keyframe", clip: clip.id, target, t: k.t, v: k.v, e: e as Ease }])} />
    </Row>
  );
}

function Prop({ clips, id, label, min, max, step, unit, factor = 1, slider = true }: { clips: Clip[]; id: string; label: string; min: number; max: number; step: number; unit?: string; factor?: number; slider?: boolean }) {
  const c = clips[0];
  const t = useLocal(c);
  const raw = c.props?.[id];
  const v = (num(raw, t) ?? PROPS[id].default) * factor;
  const ids = clips.map((x) => x.id);
  const live = (x: number) => draftProp(ids, { [id]: x / factor });
  const commit = (x: number) => void commitProp(ids, { [id]: x / factor });
  const changed = keyed(raw) || Math.abs(v / factor - PROPS[id].default) > 1e-6;
  return (
    <>
      <div className="group grid min-h-8 grid-cols-[84px_1fr] items-center gap-2">
        <span className="flex items-center gap-1 text-sm text-muted">
          {label}
          {changed && (
            <button type="button" title={`Reset ${label.toLowerCase()}`} aria-label={`Reset ${label.toLowerCase()}`} onClick={() => void edit(`Reset ${label.toLowerCase()}`, [{ op: "set_prop", clips: ids, prop: id, value: null }])} className="text-faint opacity-0 group-hover:opacity-100 hover:text-text focus:opacity-100">
              <RotateCcw size={11} aria-hidden />
            </button>
          )}
        </span>
        <div className="flex min-w-0 items-center gap-1.5">
          {slider ? <Slider label={label} value={v} min={min} max={max} step={step} live={live} commit={commit} /> : <span className="flex-1" />}
          <Scrub label={`${label}, exact`} value={v} min={PROPS[id].min * factor} max={PROPS[id].max * factor} step={step} unit={unit} live={live} commit={commit} className="w-[72px] shrink-0" />
          {clips.length === 1 && <Keys clip={c} target={id} value={raw} current={v / factor} />}
        </div>
      </div>
      {clips.length === 1 && <EaseRow clip={c} target={id} value={raw} />}
    </>
  );
}

function Volume({ clips }: { clips: Clip[] }) {
  const c = clips[0];
  const t = useLocal(c);
  const raw = c.props?.volume;
  const g = num(raw, t) ?? 1;
  const db = g > 0.001 ? 20 * Math.log10(g) : -60;
  const ids = clips.map((x) => x.id);
  const back = (v: number) => (v <= -60 ? 0 : 10 ** (v / 20));
  return (
    <Row label="Level">
      <Slider label="Level" value={db} min={-60} max={18} step={0.5} live={(v) => draftProp(ids, { volume: back(v) })} commit={(v) => void commitProp(ids, { volume: back(v) })} />
      <Scrub label="Level, exact" value={db} min={-60} max={18} step={0.5} unit="dB" live={(v) => draftProp(ids, { volume: back(v) })} commit={(v) => void commitProp(ids, { volume: back(v) })} className="w-[72px] shrink-0" />
      {clips.length === 1 && <Keys clip={c} target="volume" value={raw} current={g} />}
    </Row>
  );
}

function Param({ clip, spec, value, target, live, commit }: { clip: Clip; spec: ParamSpec; value: Value | undefined; target?: string; live?: (v: Value) => void; commit: (v: Value) => void }) {
  const t = useLocal(clip);
  const v = value ?? spec.default;
  if (spec.type === "color")
    return (
      <Row label={spec.name}>
        <ColorInput label={spec.name} value={String(v)} live={live} commit={commit} />
      </Row>
    );
  if (spec.type === "bool") return <Switch label={spec.name} on={num(v, t) === 1} onChange={commit} />;
  if (spec.type === "choice")
    return (
      <Row label={spec.name}>
        <Select label={spec.name} value={String(v)} options={spec.options.map((o) => [o, o[0].toUpperCase() + o.slice(1).replaceAll("_", " ")] as [string, string])} onChange={commit} />
      </Row>
    );
  const n = num(v, t) ?? 0;
  const next = (x: number) => (target ? withValue(value, Math.round(t), x) : x);
  return (
    <>
      <div className="grid min-h-8 grid-cols-[84px_1fr] items-center gap-2">
        <span className="text-sm leading-tight text-muted">{spec.name}</span>
        <div className="flex min-w-0 items-center gap-1.5">
          <Slider label={spec.name} value={n} min={spec.min} max={spec.max} step={spec.step || 0.01} live={live && ((x) => live(next(x)))} commit={(x) => commit(next(x))} />
          <Scrub label={`${spec.name}, exact`} value={n} min={spec.min} max={spec.max} step={spec.step || 0.01} unit={spec.unit} live={live && ((x) => live(next(x)))} commit={(x) => commit(next(x))} className="w-[72px] shrink-0" />
          {target && <Keys clip={clip} target={target} value={value} current={n} />}
        </div>
      </div>
      {target && <EaseRow clip={clip} target={target} value={value} />}
    </>
  );
}

function EffectItem({ clip, e, i }: { clip: Clip; e: Effect; i: number }) {
  const spec = useEditor((s) => s.specs.get(e.kind));
  const [open, setOpen] = useState(true);
  const on = e.enabled !== false;
  const up = (label: string, patch: object) => void edit(label, [{ op: "update_effect", clip: clip.id, effect: e.id, patch }]);
  const live = (id: string, v: Value) => draft([clip.id], (c) => ({ ...c, effects: c.effects?.map((x) => (x.id === e.id ? { ...x, params: { ...x.params, [id]: v } } : x)) }));
  return (
    <div className={cx("mb-1 rounded-md border border-line", !on && "opacity-55")}>
      <div className="flex h-8 items-center pr-1 pl-2">
        <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="flex-1 truncate text-left text-sm font-medium">
          {spec?.name ?? e.kind}
        </button>
        {i > 0 && <IconButton icon={ChevronUp} size={13} className="h-6 w-6" label="Apply earlier" onClick={() => void edit("Reorder effects", [{ op: "move_effect", clip: clip.id, effect: e.id, index: i - 1 }])} />}
        <IconButton icon={on ? Eye : EyeOff} size={13} className="h-6 w-6" label={on ? "Turn off" : "Turn on"} onClick={() => up(on ? "Turn effect off" : "Turn effect on", { enabled: !on })} />
        <IconButton icon={Trash2} size={13} className="h-6 w-6" label="Remove effect" onClick={() => void edit(`Remove ${spec?.name ?? "effect"}`, [{ op: "remove_effect", clip: clip.id, effect: e.id }])} />
      </div>
      {open && !!spec?.params.length && (
        <div className="px-2 pb-1.5">
          {spec.params.map((p) => (
            <Param key={p.id} clip={clip} spec={p} value={e.params?.[p.id]} target={`${e.id}.${p.id}`} live={(v) => live(p.id, v)} commit={(v) => up(`Change ${spec.name}`, { params: { [p.id]: v } })} />
          ))}
        </div>
      )}
    </div>
  );
}

function TransitionRow({ clip, edge }: { clip: Clip; edge: "start" | "end" }) {
  const specs = useEditor((s) => s.specs);
  const x: Transition | null | undefined = edge === "start" ? clip.transition_in : clip.transition_out;
  const list = [...specs.values()].filter((s) => s.type === "transition");
  const put = (kind: string | null, duration = x?.duration ?? SEC / 2, params = x?.params ?? {}) => void edit(kind ? "Change transition" : "Remove transition", [{ op: "set_transition", clip: clip.id, edge, kind, duration: Math.round(duration), params }]);
  const spec = x && specs.get(x.kind);
  return (
    <>
      <Row label={edge === "start" ? "At the start" : "At the end"}>
        <Select label={`Transition at the ${edge}`} value={x?.kind ?? ""} options={[["", "Cut"], ...list.map((s) => [s.id, s.name] as [string, string])]} onChange={(k) => put(k || null, x?.duration, {})} />
        {x && <Scrub label="Transition duration" value={x.duration / SEC} min={0.05} max={5} step={0.05} unit="s" commit={(v) => put(x.kind, v * SEC)} className="w-[72px] shrink-0" />}
      </Row>
      {x && spec?.params.map((p) => <Param key={p.id} clip={clip} spec={p} value={x.params?.[p.id]} commit={(v) => put(x.kind, x.duration, { ...x.params, [p.id]: v })} />)}
    </>
  );
}

function AnimRow({ clips, edge }: { clips: Clip[]; edge: "anim_in" | "anim_out" }) {
  const a = clips[0][edge];
  const put = (kind: string, d = a?.duration ?? 300_000) => void edit("Change animation", clips.map((c) => ({ op: "update_clip", clip: c.id, patch: { [edge]: kind ? { kind, duration: Math.round(d) } : null } })));
  return (
    <Row label={edge === "anim_in" ? "Enter" : "Leave"}>
      <Select label={edge === "anim_in" ? "Enter animation" : "Leave animation"} value={a?.kind ?? ""} options={ANIMS} onChange={(k) => put(k)} />
      {a && <Scrub label="Animation duration" value={a.duration / SEC} min={0.05} max={5} step={0.05} unit="s" commit={(v) => put(a.kind, v * SEC)} className="w-[72px] shrink-0" />}
    </Row>
  );
}

function SpeedRow({ clips }: { clips: Clip[] }) {
  const c = clips[0];
  const media = useEditor((s) => s.media);
  if (c.source.type !== "media" || media.get(c.source.media)?.kind === "image") return null;
  const v = c.props?.speed;
  // The same footage stays in the clip, so it gets shorter or longer.
  const commit = (x: number) => void edit("Change speed", [{ op: "set_prop", clips: clips.map((k) => k.id), prop: "speed", value: x }]);
  if (keyed(v)) return <Prop clips={clips} id="speed" label="Speed" min={0.1} max={4} step={0.05} unit="×" />;
  const n = Number(v ?? 1);
  return (
    <Row label="Speed">
      <Slider label="Speed" value={n} min={0.1} max={4} step={0.05} commit={commit} />
      <Scrub label="Speed, exact" value={n} min={0.1} max={16} step={0.05} unit="×" commit={commit} className="w-[72px] shrink-0" />
      {clips.length === 1 && <Keys clip={c} target="speed" value={v} current={n} />}
    </Row>
  );
}

function TextBlock({ clips }: { clips: Clip[] }) {
  const c = clips[0];
  if (c.source.type !== "text") return null;
  const src = c.source;
  const track = findClip(useEditor.getState().tl, c.id)!.track;
  const ids = clips.map((x) => x.id);
  const live = (p: Partial<TextStyle>) => draft(ids, (x) => (x.source.type === "text" ? { ...x, source: { ...x.source, style: { ...x.source.style, ...p } } } : x));
  const captions = track.clips.filter((x) => x.source.type === "text").length;
  return (
    <Block title="Text">
      {clips.length === 1 && (
        <TextArea
          aria-label="Text"
          value={src.text}
          commit={(text) => {
            // Same number of words keeps their timing; otherwise the timing is spread evenly.
            const list = text.split(/\s+/).filter(Boolean);
            const old = src.words ?? [];
            const words = !old.length ? undefined : list.map((w, i) => (list.length === old.length ? { ...old[i], text: w } : { t: Math.round((i * c.duration) / list.length), d: Math.round(c.duration / list.length), text: w }));
            void edit("Edit text", [{ op: "update_clip", clip: c.id, patch: { source: { text, ...(words && { words }) }, ...(c.name === src.text && { name: text }) } }]);
          }}
          className="mb-2"
        />
      )}
      <TextStyleFields style={src.style} timed={!!src.words?.length} live={live} commit={(patch) => void edit("Change text style", [{ op: "style_text", clips: ids, patch }])} />
      {clips.length < captions && (
        <button type="button" className="mt-2 text-sm text-mark-text underline decoration-mark/40 underline-offset-2 hover:decoration-mark" onClick={() => void edit(`Restyle ${track.name}`, [{ op: "style_text", track: track.id, patch: src.style }])}>
          Use this look for all {captions} on “{track.name}”
        </button>
      )}
    </Block>
  );
}

function ShapeBlock({ c }: { c: Clip }) {
  const src = c.source;
  if (src.type !== "shape" && src.type !== "solid") return null;
  const put = (label: string, p: object) => void edit(label, [{ op: "update_clip", clip: c.id, patch: { source: p } }]);
  const live = (p: object) => draft([c.id], (x) => ({ ...x, source: { ...x.source, ...p } as Clip["source"] }));
  if (src.type === "solid")
    return (
      <Block title="Colour">
        <ColorInput label="Colour" value={src.color} live={(color) => live({ color })} commit={(color) => put("Change colour", { color })} />
      </Block>
    );
  const slide = (label: string, k: "w" | "h" | "stroke_width" | "radius", max: number) => <SlideRow label={label} value={src[k] ?? 0} min={k === "w" || k === "h" ? 4 : 0} max={max} step={1} live={(v) => live({ [k]: v })} commit={(v) => put("Change shape", { [k]: v })} />;
  return (
    <Block title="Shape">
      <Row label="Form">
        <Select label="Form" value={src.shape} options={[["rect", "Rectangle"], ["ellipse", "Ellipse"], ["triangle", "Triangle"], ["arrow", "Arrow"], ["star", "Star"], ["ring", "Ring"]]} onChange={(shape) => put("Change shape", { shape })} />
      </Row>
      {slide("Width", "w", 1920)}
      {slide("Height", "h", 1080)}
      <Row label="Fill">
        <ColorInput label="Fill" value={src.fill} live={(fill) => live({ fill })} commit={(fill) => put("Change fill", { fill })} />
      </Row>
      <Row label="Outline">
        <ColorInput label="Outline" value={src.stroke_color ?? ""} live={(v) => live({ stroke_color: v })} commit={(v) => put("Change outline", { stroke_color: v })} />
      </Row>
      {slide("Outline width", "stroke_width", 60)}
      {src.shape === "rect" && slide("Rounding", "radius", 200)}
    </Block>
  );
}

export function Inspector() {
  const s = useEditor();
  const list = selected(s);
  if (!list.length) return <Overview />;
  const clips = list.map((x) => x.clip);
  const c = clips[0];
  const picture = list.every((x) => x.track.kind !== "audio");
  const sound = list.every((x) => x.clip.source.type === "media" && (s.media.get(x.clip.source.media)?.probe.audio.length ?? 0) > 0);
  const all = (label: string, patch: object) => void edit(label, clips.map((x) => ({ op: "update_clip", clip: x.id, patch })));
  const isMedia = c.source.type === "media";
  const w = s.tl!.width;
  const h = s.tl!.height;
  return (
    <div className="min-h-0 flex-1 overflow-y-auto">
      <header className="border-b border-line px-3 py-2.5">
        {clips.length === 1 ? <TextInput aria-label="Clip name" value={c.name || (c.source.type === "text" ? c.source.text : "Clip")} commit={(name) => all("Rename clip", { name })} className="h-7 border-transparent bg-transparent px-1 font-semibold" /> : <p className="px-1 text-sm font-semibold">{clips.length} clips</p>}
        <p className="px-1 text-xs text-muted">
          {clock(c.start)} to {clock(clipEnd(c))} · {(c.duration / SEC).toFixed(2)} s{c.source.type === "media" && ` · from ${clock(c.source.in)}`}
        </p>
        {c.note && clips.length === 1 && <p className="selectable mt-1 px-1 text-sm text-muted">{c.note}</p>}
      </header>
      <TextBlock clips={clips} />
      {clips.length === 1 && <ShapeBlock c={c} />}
      {picture && (
        <Block title="Transform">
          <Prop clips={clips} id="scale" label="Scale" min={0} max={3} step={1} unit="%" factor={100} />
          <Prop clips={clips} id="x" label="Across" min={-w / 2} max={w / 2} step={1} unit="px" factor={w} />
          <Prop clips={clips} id="y" label="Down" min={-h / 2} max={h / 2} step={1} unit="px" factor={h} />
          <Prop clips={clips} id="rotation" label="Rotation" min={-180} max={180} step={1} unit="°" />
          <Prop clips={clips} id="opacity" label="Opacity" min={0} max={100} step={1} unit="%" factor={100} />
          <Row label="Blend">
            <Select label="Blend" value={c.blend ?? "normal"} options={BLENDS} onChange={(blend) => all("Change blending", { blend })} />
          </Row>
          {isMedia && (
            <Row label="Fit">
              <Select label="Fit" value={c.fit ?? "contain"} options={[["contain", "Show everything"], ["cover", "Fill the picture"], ["stretch", "Stretch"]]} onChange={(fit) => all("Change fit", { fit })} />
            </Row>
          )}
        </Block>
      )}
      {picture && isMedia && (
        <Block title="Crop" closed>
          {(["crop_l", "crop_r", "crop_t", "crop_b"] as const).map((k) => (
            <Prop key={k} clips={clips} id={k} label={PROPS[k].name} min={0} max={99} step={1} unit="%" factor={100} />
          ))}
        </Block>
      )}
      {isMedia && (
        <Block title="Time" closed>
          <SpeedRow clips={clips} />
          <Switch label="Turned on" on={!c.disabled} onChange={(v) => all(v ? "Turn clip on" : "Turn clip off", { disabled: !v })} />
        </Block>
      )}
      {sound && (
        <Block title="Sound">
          <Volume clips={clips} />
          <Prop clips={clips} id="pan" label="Balance" min={-100} max={100} step={1} factor={100} />
          <SlideRow label="Fade in" value={(c.fade_in ?? 0) / SEC} min={0} max={5} step={0.05} unit="s" commit={(v) => all("Fade in", { fade_in: Math.round(v * SEC) })} />
          <SlideRow label="Fade out" value={(c.fade_out ?? 0) / SEC} min={0} max={5} step={0.05} unit="s" commit={(v) => all("Fade out", { fade_out: Math.round(v * SEC) })} />
          <Switch label="Mute" on={!!c.muted} onChange={(muted) => all(muted ? "Mute" : "Unmute", { muted })} />
          <Switch label="Clean up voice" hint="Less rumble, clearer and more even" on={!!c.voice_enhance} onChange={(voice_enhance) => all("Clean up voice", { voice_enhance })} />
          <Switch label="Reduce noise" hint="Heard in the export, not in the preview" on={!!c.denoise} onChange={(denoise) => all("Reduce noise", { denoise })} />
        </Block>
      )}
      {picture && (
        <Block title="Enter and leave" closed={isMedia}>
          <AnimRow clips={clips} edge="anim_in" />
          <AnimRow clips={clips} edge="anim_out" />
        </Block>
      )}
      {picture && clips.length === 1 && (
        <>
          <Block title="Transitions" closed={!isMedia}>
            <TransitionRow clip={c} edge="start" />
            <TransitionRow clip={c} edge="end" />
          </Block>
          <Block title="Effects">{c.effects?.length ? c.effects.map((e, i) => <EffectItem key={e.id} clip={c} e={e} i={i} />) : <p className="text-sm text-muted">Pick one in the Effects panel, or drag it onto the clip.</p>}</Block>
        </>
      )}
    </div>
  );
}

function Overview() {
  const tl = useEditor((s) => s.tl)!;
  const put = (label: string, patch: object) => void edit(label, [{ op: "update_settings", patch }]);
  const size = `${tl.width}x${tl.height}`;
  return (
    <div className="min-h-0 flex-1 overflow-y-auto">
      <Block title="Project format">
        <Row label="Picture">
          <Select label="Picture size" value={size} options={[["1920x1080", "1920 × 1080"], ["2560x1440", "2560 × 1440"], ["3840x2160", "3840 × 2160"], ["1080x1920", "1080 × 1920"], ["1080x1080", "1080 × 1080"], ...(["1920x1080", "2560x1440", "3840x2160", "1080x1920", "1080x1080"].includes(size) ? [] : [[size, size.replace("x", " × ")] as [string, string]])]} onChange={(v) => put("Change picture size", { width: Number(v.split("x")[0]), height: Number(v.split("x")[1]) })} />
        </Row>
        <Row label="Frame rate">
          <Select label="Frame rate" value={`${tl.fps_num}/${tl.fps_den}`} options={[["24/1", "24"], ["25/1", "25"], ["30000/1001", "29.97"], ["30/1", "30"], ["50/1", "50"], ["60000/1001", "59.94"], ["60/1", "60"]]} onChange={(v) => put("Change frame rate", { fps_num: Number(v.split("/")[0]), fps_den: Number(v.split("/")[1]) })} />
        </Row>
        <Row label="Background">
          <ColorInput label="Background" value={tl.background} commit={(background) => put("Change background", { background: background.slice(0, 7) })} />
        </Row>
      </Block>
      <Block title="Mix">
        {tl.tracks
          .filter((t) => t.kind !== "text")
          .map((t) => (
            <div key={t.id} className="mb-1">
              <Row label={t.name}>
                <span className="flex-1" />
                <TrackVolume track={t} />
              </Row>
              {t.kind === "audio" && (
                <Row label="">
                  <span className="flex-1 text-right text-xs text-faint">Dip under speech</span>
                  <Scrub label={`How far ${t.name} dips under speech`} value={t.duck_db ?? 0} min={0} max={30} step={1} unit="dB" commit={(duck_db) => void edit("Dip under speech", [{ op: "update_track", track: t.id, patch: { duck_db } }])} />
                </Row>
              )}
            </div>
          ))}
      </Block>
      <p className="p-3 text-sm text-muted">Select a clip to change it.</p>
    </div>
  );
}
