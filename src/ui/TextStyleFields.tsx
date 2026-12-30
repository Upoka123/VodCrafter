import { useQuery } from "../lib/api";
import type { TextStyle } from "../lib/types";
import { ColorInput, Scrub, Select, Slider, Switch } from "./kit";

export function Row({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="grid min-h-8 grid-cols-[96px_1fr] items-center gap-2">
      <span className="text-sm text-muted">{label}</span>
      <div className="flex min-w-0 items-center gap-2">{children}</div>
    </div>
  );
}

export function SlideRow({ label, value, min, max, step = 0.01, unit, live, commit }: { label: string; value: number; min: number; max: number; step?: number; unit?: string; live?: (v: number) => void; commit: (v: number) => void }) {
  return (
    <Row label={label}>
      <Slider label={label} value={value} min={min} max={max} step={step} live={live} commit={commit} />
      <Scrub label={`${label}, exact`} value={value} min={min} max={max} step={step} unit={unit} live={live} commit={commit} className="w-[72px] shrink-0" />
    </Row>
  );
}

const REVEAL: [string, string][] = [
  ["none", "None"],
  ["highlight", "Highlight spoken word"],
  ["fill", "Fill as spoken"],
  ["words", "Word by word"],
  ["typewriter", "Typewriter"],
];

export function TextStyleFields({ style: s, live, commit, timed = true }: { style: TextStyle; live?: (p: Partial<TextStyle>) => void; commit: (p: Partial<TextStyle>) => void; timed?: boolean }) {
  const fonts = useQuery<string[]>("fonts.list");
  const slide = (label: string, k: keyof TextStyle, min: number, max: number, step = 1, unit?: string) => <SlideRow label={label} value={s[k] as number} min={min} max={max} step={step} unit={unit} live={live && ((v) => live({ [k]: v }))} commit={(v) => commit({ [k]: v })} />;
  const color = (label: string, k: keyof TextStyle) => (
    <Row label={label}>
      <ColorInput label={label} value={s[k] as string} live={live && ((v) => live({ [k]: v }))} commit={(v) => commit({ [k]: v })} />
    </Row>
  );
  return (
    <div>
      <Row label="Font">
        <Select label="Font" value={s.font} options={fonts.data ?? [s.font]} onChange={(font) => commit({ font })} />
      </Row>
      <Row label="Weight">
        <Select label="Weight" value={String(s.weight)} options={[["400", "Regular"], ["500", "Medium"], ["600", "Semibold"], ["700", "Bold"], ["800", "Extra bold"], ["900", "Black"]]} onChange={(w) => commit({ weight: Number(w) })} />
      </Row>
      {slide("Size", "size", 12, 260)}
      <Row label="Align">
        <Select label="Align" value={s.align} options={[["left", "Left"], ["center", "Centre"], ["right", "Right"]]} onChange={(a) => commit({ align: a as TextStyle["align"] })} />
      </Row>
      {color("Colour", "color")}
      {color("Outline", "stroke_color")}
      {slide("Outline width", "stroke_width", 0, 30, 0.5)}
      {color("Shadow", "shadow_color")}
      {slide("Shadow blur", "shadow_blur", 0, 60)}
      {slide("Shadow drop", "shadow_y", -40, 40)}
      {color("Background", "bg_color")}
      {s.bg_color !== "" && slide("Padding", "bg_pad", 0, 80)}
      {s.bg_color !== "" && slide("Rounding", "bg_radius", 0, 80)}
      {slide("Line height", "line_height", 0.7, 2.5, 0.05)}
      {slide("Spacing", "letter_spacing", -10, 40, 0.5)}
      {slide("Wrap width", "max_width", 0.1, 1, 0.01)}
      <Row label="Reveal">
        <Select label="Reveal" value={s.reveal} options={timed ? REVEAL : REVEAL.filter((r) => r[0] === "none" || r[0] === "typewriter")} onChange={(r) => commit({ reveal: r as TextStyle["reveal"] })} />
      </Row>
      {["highlight", "fill"].includes(s.reveal) && color("Highlight", "highlight_color")}
      <Switch label="Capital letters" on={s.uppercase} onChange={(uppercase) => commit({ uppercase })} />
      <Switch label="Italic" on={s.italic} onChange={(italic) => commit({ italic })} />
    </div>
  );
}
