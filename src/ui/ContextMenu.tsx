import { ArrowLeft, ClipboardPaste, Copy, House, Clapperboard, Library, Scissors, Settings, TextSelect } from "lucide-react";
import { useEffect } from "react";
import { inTauri } from "../lib/api";
import { attempt, go, useApp } from "../lib/store";
import { type MenuItem, useMenu } from "./kit";

type TextBox = HTMLInputElement | HTMLTextAreaElement;

const TEXT = "textarea, input:not([type]), input[type=text], input[type=search], input[type=password], input[type=url], input[type=email], input[type=number]";

async function clipboard() {
  if (!inTauri) return navigator.clipboard.readText();
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<string>("clipboard_text").catch((e) => Promise.reject(new Error(String(e))));
}

/** Undo in the field keeps working, because the browser makes these edits itself. */
function textItems(box: TextBox): MenuItem[] {
  const fixed = box.readOnly || box.disabled;
  const picked = box.selectionStart !== box.selectionEnd;
  const secret = box.type === "password";
  const act = (f: () => void) => () => (box.focus(), f());
  return [
    { label: "Cut", icon: Scissors, keys: "Ctrl+X", disabled: !picked || fixed || secret, run: act(() => document.execCommand("cut")) },
    { label: "Copy", icon: Copy, keys: "Ctrl+C", disabled: !picked || secret, run: act(() => document.execCommand("copy")) },
    { label: "Paste", icon: ClipboardPaste, keys: "Ctrl+V", disabled: fixed, run: () => void attempt(clipboard()).then((t) => t && act(() => document.execCommand("insertText", false, box instanceof HTMLInputElement ? t.replace(/\s*\r?\n\s*/g, " ").trim() : t))()) },
    "-",
    { label: "Select all", icon: TextSelect, keys: "Ctrl+A", disabled: !box.value, run: act(() => box.select()) },
  ];
}

/** What the buttons of a list row do, so every row has a menu without describing it twice. */
function rowItems(row: Element): MenuItem[] {
  const items: MenuItem[] = [];
  const seen = new Set<string>();
  for (const b of row.querySelectorAll<HTMLButtonElement>("button:not([role]):not([aria-haspopup])")) {
    if (!b.offsetParent) continue;
    const text = (b.getAttribute("aria-label") || b.textContent || "").trim();
    // The name of the thing itself opens it.
    const label = !b.getAttribute("aria-label") && (b.classList.contains("truncate") || text.length > 32) ? "Open" : text;
    if (!label || seen.has(label)) continue;
    seen.add(label);
    items.push({ label, disabled: b.disabled, danger: /^(remove|delete)/i.test(label), run: () => b.click() });
  }
  return items.slice(0, 9);
}

/** The browser's own menu never shows; this one offers what makes sense at that place. */
export function ContextMenu() {
  const menu = useMenu();
  useEffect(() => {
    const show = (e: MouseEvent) => {
      if (e.defaultPrevented) return;
      e.preventDefault();
      const at = e.target as Element;
      const box = at.closest<TextBox>(TEXT);
      if (box) return menu.open(e, textItems(box));
      const text = getSelection()?.toString() ?? "";
      const items: MenuItem[] = text.trim() ? [{ label: "Copy", icon: Copy, keys: "Ctrl+C", run: () => void attempt(navigator.clipboard.writeText(text)) }] : [];
      const row = at.closest("main li, dialog li");
      const actions = row ? rowItems(row) : [];
      if (actions.length) items.push(...(items.length ? ["-" as const] : []), ...actions);
      const { screen } = useApp.getState().route;
      if (!items.length && screen !== "editor" && !at.closest("dialog")) {
        items.push(
          { label: "Back", icon: ArrowLeft, run: () => history.back() },
          "-",
          { label: "Home", icon: House, disabled: screen === "home", run: () => go("home") },
          { label: "Projects", icon: Clapperboard, run: () => go("projects") },
          { label: "VOD library", icon: Library, run: () => go("library") },
          { label: "Settings", icon: Settings, disabled: screen === "settings", run: () => go("settings") },
        );
      }
      if (items.length) menu.open(e, items);
    };
    addEventListener("contextmenu", show);
    return () => removeEventListener("contextmenu", show);
  }, []);
  return menu.node;
}

const CTRL = new Set(["r", "p", "u", "f", "g", "j", "h", "o", "s", "n", "t", "w", "+", "-", "=", "0"]);

/** Reloading, printing, zooming and the other habits of a browser have no place in an editor. */
export function blockBrowserKeys() {
  addEventListener(
    "keydown",
    (e) => {
      const k = e.key.toLowerCase();
      const mod = e.ctrlKey || e.metaKey;
      if (["f3", "f5", "f7", "f12", "browserback", "browserforward", "browserrefresh"].includes(k) || (mod && !e.altKey && CTRL.has(k)) || (mod && e.shiftKey && ["i", "c"].includes(k)) || (e.altKey && !mod && ["arrowleft", "arrowright"].includes(k))) e.preventDefault();
    },
    true,
  );
  addEventListener("wheel", (e) => e.ctrlKey && e.preventDefault(), { passive: false, capture: true });
}
