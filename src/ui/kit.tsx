import { useLeave, useMarker } from "./motion";
import { ChevronDown, X, type LucideIcon } from "lucide-react";
import { type ButtonHTMLAttributes, type InputHTMLAttributes, type ReactNode, type TextareaHTMLAttributes, useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { clamp, cx, over } from "../lib/format";

type Kind = "primary" | "plain" | "ghost" | "danger";
const KINDS: Record<Kind, string> = {
  primary: "bg-mark text-mark-ink font-semibold hover:bg-mark-hover",
  plain: "bg-raised text-text border border-line hover:bg-hover hover:border-line-strong",
  ghost: "text-muted hover:text-text hover:bg-hover",
  danger: "text-danger border border-line hover:bg-danger-soft",
};

export function Button({ kind = "plain", icon: Icon, busy, children, className, ...p }: ButtonHTMLAttributes<HTMLButtonElement> & { kind?: Kind; icon?: LucideIcon; busy?: boolean }) {
  return (
    <button type="button" {...p} disabled={p.disabled || busy} aria-busy={busy} className={over(`inline-flex h-8 shrink-0 items-center justify-center gap-1.5 rounded-md px-3 text-sm whitespace-nowrap transition-[background-color,border-color,transform] duration-150 active:scale-[0.97] disabled:pointer-events-none disabled:opacity-45 ${KINDS[kind]}`, className)}>
      {Icon && <Icon size={15} strokeWidth={1.9} aria-hidden />}
      {children}
    </button>
  );
}

export function IconButton({ icon: Icon, label, active, size = 16, className, ...p }: ButtonHTMLAttributes<HTMLButtonElement> & { icon: LucideIcon; label: string; active?: boolean; size?: number }) {
  return (
    <button type="button" title={label} aria-label={label} aria-pressed={active} {...p} className={over(`inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-md transition-colors duration-100 disabled:pointer-events-none disabled:opacity-35 ${active ? "bg-mark-soft text-mark-text" : "text-muted hover:bg-hover hover:text-text"}`, className)}>
      <Icon size={size} strokeWidth={1.8} aria-hidden />
    </button>
  );
}

const FIELD = "w-full rounded-md border border-line bg-bg px-2.5 text-sm text-text placeholder:text-faint hover:border-line-strong focus:border-mark focus:outline-none";

/** Text input that reports its value on Enter or blur, so typing is one undo step. */
export function TextInput({ value, commit, live, className, ...p }: Omit<InputHTMLAttributes<HTMLInputElement>, "value" | "onChange"> & { value: string; commit?: (v: string) => void; live?: (v: string) => void }) {
  const [v, set] = useState(value);
  const editing = useRef(false);
  useEffect(() => {
    if (!editing.current) set(value);
  }, [value]);
  const done = () => {
    editing.current = false;
    if (v !== value) commit?.(v);
  };
  return (
    <input
      type="text"
      spellCheck={false}
      {...p}
      value={live ? value : v}
      onFocus={() => (editing.current = true)}
      onChange={(e) => {
        set(e.target.value);
        live?.(e.target.value);
      }}
      onBlur={done}
      onKeyDown={(e) => {
        // In a form Enter sends it, which needs the focus to stay here.
        if (e.key === "Enter" && !live) e.currentTarget.blur();
        if (e.key === "Escape" && !live) {
          set(value);
          requestAnimationFrame(() => (e.target as HTMLInputElement).blur());
        }
        p.onKeyDown?.(e);
      }}
      className={over(`${FIELD} h-8`, className)}
    />
  );
}

export function TextArea({ value, commit, live, className, ...p }: Omit<TextareaHTMLAttributes<HTMLTextAreaElement>, "value" | "onChange"> & { value: string; commit?: (v: string) => void; live?: (v: string) => void }) {
  const [v, set] = useState(value);
  const editing = useRef(false);
  useEffect(() => {
    if (!editing.current) set(value);
  }, [value]);
  return (
    <textarea
      rows={3}
      {...p}
      value={live ? value : v}
      onFocus={() => (editing.current = true)}
      onChange={(e) => {
        set(e.target.value);
        live?.(e.target.value);
      }}
      onBlur={() => {
        editing.current = false;
        if (v !== value) commit?.(v);
      }}
      className={cx(FIELD, "field-sizing-content max-h-60 min-h-16 resize-none py-1.5", className)}
    />
  );
}

export function Select({ value, options, onChange, label, className }: { value: string; options: [string, string][] | string[]; onChange: (v: string) => void; label?: string; className?: string }) {
  const list = options.map((o) => (typeof o === "string" ? [o, o] : o));
  return (
    <span className={cx("relative inline-block", className ?? "w-full")}>
      <select aria-label={label} value={value} onChange={(e) => onChange(e.target.value)} className={cx(FIELD, "h-8 appearance-none pr-7")}>
        {!list.some((o) => o[0] === value) && <option value={value}>{value || "—"}</option>}
        {list.map(([id, name]) => (
          <option key={id} value={id} className="bg-raised">
            {name}
          </option>
        ))}
      </select>
      <ChevronDown size={14} className="pointer-events-none absolute top-2.5 right-2 text-faint" aria-hidden />
    </span>
  );
}

export function Switch({ on, onChange, label, hint, disabled }: { on: boolean; onChange: (v: boolean) => void; label: string; hint?: string; disabled?: boolean }) {
  return (
    <button type="button" role="switch" aria-checked={on} disabled={disabled} onClick={() => onChange(!on)} className="flex w-full items-center justify-between gap-3 rounded-sm py-1 text-left disabled:opacity-45">
      <span>
        <span className="block text-sm">{label}</span>
        {hint && <span className="block text-xs text-muted">{hint}</span>}
      </span>
      <span className={cx("relative h-[18px] w-8 shrink-0 rounded-full border transition-colors duration-150", on ? "border-mark bg-mark" : "border-line-strong bg-bg")}>
        <span className={cx("absolute top-[2px] left-[2px] h-3 w-3 rounded-full transition-transform duration-250 ease-[cubic-bezier(0.3,1.5,0.5,1)]", on ? "translate-x-[14px] bg-mark-ink" : "bg-muted")} />
      </span>
    </button>
  );
}

export function Field({ label, hint, children }: { label: string; hint?: ReactNode; children: ReactNode }) {
  return (
    <label className="block">
      <span className="mb-1 block text-sm text-muted">{label}</span>
      {children}
      {hint && <span className="mt-1 block text-xs text-faint">{hint}</span>}
    </label>
  );
}

const show = (v: number, step: number) => String(Number(v.toFixed(step >= 1 ? 0 : step >= 0.1 ? 1 : 2)));

/** Number that can be typed, dragged sideways or changed with the arrow keys. */
export function Scrub({ value, min, max, step = 0.01, unit = "", label, live, commit, className }: { value: number; min: number; max: number; step?: number; unit?: string; label: string; live?: (v: number) => void; commit: (v: number) => void; className?: string }) {
  const [text, set] = useState<string | null>(null);
  const drag = useRef<{ x: number; v: number; moved: boolean; last: number } | null>(null);
  const input = useRef<HTMLInputElement>(null);
  const snap = (v: number) => clamp(Number((Math.round(v / step) * step).toFixed(5)), min, max);
  const done = () => {
    const v = text === null ? NaN : parseFloat(text.replace(",", "."));
    set(null);
    if (Number.isFinite(v) && Math.abs(v - value) > step / 100) commit(clamp(v, min, max));
  };
  return (
    <span className={cx("inline-flex h-7 items-center rounded-md border border-line bg-bg px-2 text-sm focus-within:border-mark hover:border-line-strong", className ?? "w-[74px]")}>
      <input
        ref={input}
        aria-label={label}
        role="spinbutton"
        aria-valuenow={value}
        aria-valuemin={min}
        aria-valuemax={max}
        value={text ?? show(value, step)}
        onChange={(e) => set(e.target.value)}
        onFocus={(e) => !drag.current && e.target.select()}
        onBlur={done}
        onKeyDown={(e) => {
          if (e.key === "Enter") e.currentTarget.blur();
          if (e.key === "Escape") {
            set(null);
            requestAnimationFrame(() => input.current?.blur());
          }
          if (e.key === "ArrowUp" || e.key === "ArrowDown") {
            e.preventDefault();
            set(null);
            commit(snap(value + (e.key === "ArrowUp" ? 1 : -1) * step * (e.shiftKey ? 10 : 1)));
          }
        }}
        onPointerDown={(e) => {
          if (document.activeElement === e.currentTarget) return;
          e.preventDefault();
          e.currentTarget.setPointerCapture(e.pointerId);
          drag.current = { x: e.clientX, v: value, moved: false, last: value };
        }}
        onPointerMove={(e) => {
          const d = drag.current;
          if (!d) return;
          if (Math.abs(e.clientX - d.x) > 2) d.moved = true;
          if (!d.moved) return;
          d.last = snap(d.v + (e.clientX - d.x) * step * (e.shiftKey ? 5 : 1));
          live?.(d.last);
        }}
        onPointerUp={() => {
          const d = drag.current;
          drag.current = null;
          if (!d) return;
          if (d.moved) commit(d.last);
          else input.current?.focus();
        }}
        className="w-full min-w-0 cursor-ew-resize bg-transparent outline-none focus:cursor-text"
      />
      {unit && <span className="pl-1 text-xs text-faint">{unit}</span>}
    </span>
  );
}

export function Slider({ value, min, max, step = 0.01, label, live, commit }: { value: number; min: number; max: number; step?: number; label: string; live?: (v: number) => void; commit: (v: number) => void }) {
  const [v, set] = useState<number | null>(null);
  const at = v ?? value;
  const end = () => {
    if (v !== null) commit(v);
    set(null);
  };
  return (
    <input
      type="range"
      aria-label={label}
      min={min}
      max={max}
      step={step}
      value={at}
      onChange={(e) => {
        const x = Number(e.target.value);
        set(x);
        live?.(x);
      }}
      onPointerUp={end}
      onKeyUp={end}
      onBlur={end}
      style={{ background: `linear-gradient(to right, var(--muted) ${clamp(((at - min) / (max - min)) * 100, 0, 100)}%, var(--line) 0)` }}
      className="h-[3px] w-full min-w-0 appearance-none rounded-full [&::-webkit-slider-thumb]:h-3.5 [&::-webkit-slider-thumb]:w-2 [&::-webkit-slider-thumb]:appearance-none [&::-webkit-slider-thumb]:rounded-[2px] [&::-webkit-slider-thumb]:bg-text"
    />
  );
}

export function ColorInput({ value, label, live, commit }: { value: string; label: string; live?: (v: string) => void; commit: (v: string) => void }) {
  const rgb = /^#[0-9a-f]{6}/i.test(value) ? value.slice(0, 7) : "#000000";
  const alpha = value.length === 9 ? parseInt(value.slice(7), 16) / 255 : value ? 1 : 0;
  const make = (c: string, a: number) => (a >= 0.999 ? c : c + Math.round(a * 255).toString(16).padStart(2, "0"));
  const last = useRef(rgb);
  const el = useRef<HTMLInputElement>(null);
  const fn = useRef(commit);
  fn.current = commit;
  const a = useRef(alpha);
  a.current = alpha || 1;
  // React maps onChange to input events; the native change event marks the end of a choice.
  useEffect(() => {
    const n = el.current!;
    const h = () => fn.current(make(n.value, a.current));
    n.addEventListener("change", h);
    return () => n.removeEventListener("change", h);
  }, []);
  return (
    <span className="flex items-center gap-2">
      <input
        ref={el}
        type="color"
        aria-label={label}
        value={rgb}
        onChange={(e) => {
          last.current = e.target.value;
          live?.(make(e.target.value, a.current));
        }}
        className="h-7 w-9 shrink-0 rounded-md border border-line bg-bg p-[3px] [&::-webkit-color-swatch]:rounded-[3px] [&::-webkit-color-swatch]:border-0 [&::-webkit-color-swatch-wrapper]:p-0"
      />
      <Scrub label={`${label} opacity`} value={Math.round(alpha * 100)} min={0} max={100} step={1} unit="%" live={(v) => live?.(make(rgb, v / 100))} commit={(v) => commit(make(rgb, v / 100))} className="w-16" />
    </span>
  );
}

export function Tabs<T extends string>({ value, items, onChange, className, label }: { value: T; items: [T, string, number?][]; onChange: (v: T) => void; className?: string; label: string }) {
  const box = useRef<HTMLDivElement>(null);
  const at = useMarker(box, "[aria-selected=true]", `${value}${items.map((i) => i[1] + i[2]).join()}`);
  return (
    <div ref={box} role="tablist" aria-label={label} className={cx("relative flex gap-4 border-b border-line", className)}>
      {at && <span aria-hidden className={cx("absolute -bottom-px left-0 h-[2px] bg-mark", !at.still && "transition-[transform,width] duration-300 ease-out")} style={{ width: at.w, transform: `translateX(${at.x}px)` }} />}
      {items.map(([id, name, count]) => (
        <button
          key={id}
          type="button"
          role="tab"
          aria-selected={value === id}
          tabIndex={value === id ? 0 : -1}
          onClick={() => onChange(id)}
          onKeyDown={(e) => {
            const d = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
            if (!d) return;
            const next = items[(items.findIndex((i) => i[0] === id) + d + items.length) % items.length][0];
            onChange(next);
            const list = e.currentTarget.parentElement!;
            requestAnimationFrame(() => list.querySelector<HTMLElement>("[aria-selected=true]")?.focus());
          }}
          className={cx("h-9 text-sm whitespace-nowrap transition-colors duration-150", value === id ? "font-semibold text-text" : "text-muted hover:text-text")}
        >
          {name}
          {count !== undefined && <span className="ml-1.5 text-xs font-normal text-faint">{count}</span>}
        </button>
      ))}
    </div>
  );
}

export function Progress({ value, label }: { value: number | null; label: string }) {
  return (
    <div role="progressbar" aria-label={label} aria-valuenow={value === null ? undefined : Math.round(value * 100)} aria-valuemin={0} aria-valuemax={100} className="h-[3px] overflow-hidden rounded-full bg-line">
      {value === null ? <div className="h-full w-1/3 animate-[sweep_1.4s_linear_infinite] bg-mark" /> : <div className="working h-full rounded-full bg-mark transition-[width] duration-700 ease-out" style={{ width: `${clamp(value, 0, 1) * 100}%` }} />}
    </div>
  );
}

export function Empty({ title, children, action, icon: Icon }: { icon?: LucideIcon; title: string; children?: ReactNode; action?: ReactNode }) {
  return (
    <div className="mt-6 flex flex-col items-center gap-2 rounded-lg border border-dashed border-line px-6 py-16 text-center">
      {Icon && <Icon size={28} strokeWidth={1.5} aria-hidden className="mb-2 text-faint" />}
      <h2 className="font-display text-lg font-semibold">{title}</h2>
      {children && <div className="max-w-[52ch] text-base text-pretty text-muted">{children}</div>}
      {action && <div className="mt-2 flex gap-2">{action}</div>}
    </div>
  );
}

export function Failure({ text, retry }: { text: string; retry?: () => void }) {
  return (
    <div role="alert" className="flex items-center justify-between gap-3 rounded-md border border-danger/40 bg-danger-soft px-3 py-2 text-sm">
      <span className="selectable">{text}</span>
      {retry && (
        <Button kind="ghost" onClick={retry}>
          Try again
        </Button>
      )}
    </div>
  );
}

export function Tag({ children, tone = "plain" }: { children: ReactNode; tone?: "plain" | "mark" | "ok" | "danger" }) {
  const t = { plain: "bg-hover text-muted", mark: "bg-mark-soft text-mark-text", ok: "bg-ok-soft text-ok", danger: "bg-danger-soft text-danger" }[tone];
  return <span className={cx("inline-flex h-5 items-center rounded-sm px-1.5 text-xs font-medium whitespace-nowrap", t)}>{children}</span>;
}

export function Dialog({ title, onClose, children, footer, wide }: { title: string; onClose: () => void; children: ReactNode; footer?: ReactNode; wide?: boolean }) {
  const ref = useRef<HTMLDialogElement>(null);
  const id = useId();
  useLeave(ref, "dialog-ghost");
  useEffect(() => {
    const d = ref.current!;
    if (d.open) return;
    d.showModal();
    // Without this the whole window takes the focus, and with it the focus ring.
    d.querySelector<HTMLElement>("input:not([type]), input[type=text], textarea")?.focus();
  }, []);
  return createPortal(
    <dialog
      ref={ref}
      aria-labelledby={id}
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
      onKeyDown={(e) => e.stopPropagation()}
      onPointerDown={(e) => e.target === ref.current && onClose()}
      className={cx("dialog m-auto rounded-lg border border-line bg-panel text-text shadow-[var(--shadow)] backdrop:bg-black/55", wide ? "w-[640px]" : "w-[460px]")}
    >
      <div className="flex max-h-[84vh] flex-col">
        <header className="flex items-center justify-between px-5 pt-4 pb-2">
          <h2 id={id} className="font-display text-lg font-semibold">
            {title}
          </h2>
          <IconButton icon={X} label="Close" onClick={onClose} />
        </header>
        <div className="min-h-0 flex-1 overflow-y-auto px-5 pb-4">{children}</div>
        {footer && <footer className="flex justify-end gap-2 border-t border-line px-5 py-3">{footer}</footer>}
      </div>
    </dialog>,
    document.body,
  );
}

export type MenuItem = { label: string; run: () => void; icon?: LucideIcon; keys?: string; danger?: boolean; disabled?: boolean } | "-";

export function Menu({ x, y, items, onClose }: { x: number; y: number; items: MenuItem[]; onClose: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, set] = useState({ x, y });
  useLayoutEffect(() => {
    const r = ref.current!.getBoundingClientRect();
    set({ x: Math.max(4, Math.min(x, innerWidth - r.width - 4)), y: Math.max(4, Math.min(y, innerHeight - r.height - 4)) });
    const back = document.activeElement as HTMLElement | null;
    ref.current!.querySelector<HTMLElement>("button:not(:disabled)")?.focus();
    return () => back?.focus?.();
  }, [x, y]);
  useEffect(() => {
    const down = (e: PointerEvent) => !ref.current?.contains(e.target as Node) && onClose();
    addEventListener("pointerdown", down, true);
    addEventListener("blur", onClose);
    return () => {
      removeEventListener("pointerdown", down, true);
      removeEventListener("blur", onClose);
    };
  }, [onClose]);
  return createPortal(
    <div
      ref={ref}
      role="menu"
      style={{ left: pos.x, top: pos.y }}
      onContextMenu={(e) => e.preventDefault()}
      onKeyDown={(e) => {
        e.stopPropagation();
        const all = [...ref.current!.querySelectorAll<HTMLElement>("button:not(:disabled)")];
        const i = all.indexOf(document.activeElement as HTMLElement);
        if (e.key === "Escape" || e.key === "Tab") onClose();
        if (e.key === "ArrowDown") all[(i + 1) % all.length]?.focus();
        if (e.key === "ArrowUp") all[(i - 1 + all.length) % all.length]?.focus();
        if (e.key.startsWith("Arrow") || e.key === "Tab" || e.key === "Escape") e.preventDefault();
      }}
      className="menu fixed z-50 min-w-48 rounded-lg border border-line bg-raised p-1 shadow-[var(--shadow)]"
    >
      {items.map((it, i) =>
        it === "-" ? (
          <div key={i} className="my-1 h-px bg-line" />
        ) : (
          <button
            key={i}
            type="button"
            role="menuitem"
            disabled={it.disabled}
            onClick={() => {
              onClose();
              it.run();
            }}
            className={cx("flex h-7 w-full items-center gap-2 rounded-sm px-2 text-left text-sm outline-none focus:bg-hover hover:bg-hover disabled:opacity-40", it.danger && "text-danger")}
          >
            {it.icon && <it.icon size={14} strokeWidth={1.8} aria-hidden />}
            <span className="flex-1">{it.label}</span>
            {it.keys && <span className="text-xs text-faint">{it.keys}</span>}
          </button>
        ),
      )}
    </div>,
    // Everything outside an open dialog is out of reach, so the menu has to be inside it.
    [...document.querySelectorAll("dialog[open]")].at(-1) ?? document.body,
  );
}

/** Menu opened by a button or a context-menu event. */
export function useMenu() {
  const [m, set] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const open = (e: { clientX: number; clientY: number; preventDefault: () => void; currentTarget?: EventTarget | null; type?: string }, items: MenuItem[]) => {
    e.preventDefault();
    if (e.type === "click" && e.currentTarget instanceof HTMLElement) {
      const r = e.currentTarget.getBoundingClientRect();
      set({ x: r.left, y: r.bottom + 4, items });
    } else set({ x: e.clientX, y: e.clientY, items });
  };
  return { open, node: m && <Menu {...m} onClose={() => set(null)} /> };
}
