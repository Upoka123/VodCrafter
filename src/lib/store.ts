import { create } from "zustand";
import { inTauri, rpc } from "./api";
import type { Job } from "./types";

export type Screen = "home" | "projects" | "library" | "references" | "styles" | "editor" | "exports" | "publish" | "automation" | "settings";
export interface Route {
  screen: Screen;
  id?: string;
}
export interface Toast {
  id: number;
  kind: "info" | "error";
  text: string;
  action?: { label: string; run: () => void };
}
interface AskPath {
  title: string;
  multiple: boolean;
  resolve: (paths: string[]) => void;
}
interface Confirm {
  title: string;
  body: string;
  action: string;
  danger: boolean;
  resolve: (ok: boolean) => void;
}

const SCREENS: Screen[] = ["home", "projects", "library", "references", "styles", "editor", "exports", "publish", "automation", "settings"];
function parse(): Route {
  const [screen, id] = location.hash.replace(/^#\/?/, "").split("/");
  return SCREENS.includes(screen as Screen) ? { screen: screen as Screen, id: id || undefined } : { screen: "home" };
}

export const useApp = create<{ route: Route; toasts: Toast[]; jobs: Job[]; ask: AskPath | null; confirm: Confirm | null; lastProject: string | null }>(() => ({
  route: parse(),
  toasts: [],
  jobs: [],
  ask: null,
  confirm: null,
  lastProject: localStorage.getItem("project"),
}));

addEventListener("hashchange", () => {
  const route = parse();
  if (route.screen === "editor" && route.id) {
    localStorage.setItem("project", route.id);
    useApp.setState({ route, lastProject: route.id });
  } else useApp.setState({ route });
});

export const go = (screen: Screen, id?: string) => void (location.hash = `/${screen}${id ? `/${id}` : ""}`);

let n = 0;
export function toast(text: string, kind: Toast["kind"] = "info", action?: Toast["action"]) {
  const id = ++n;
  useApp.setState((s) => ({ toasts: [...s.toasts.filter((t) => t.text !== text).slice(-3), { id, kind, text, action }] }));
  setTimeout(() => dismiss(id), kind === "error" ? 9000 : 5000);
}
export const dismiss = (id: number) => useApp.setState((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) }));

/** Runs an action and reports a failure to the user. */
export async function attempt<T>(f: Promise<T> | (() => Promise<T>)): Promise<T | undefined> {
  try {
    return await (typeof f === "function" ? f() : f);
  } catch (e) {
    toast((e as Error).message, "error");
    return undefined;
  }
}

export const confirm = (title: string, body: string, action: string, danger = true) =>
  new Promise<boolean>((resolve) => useApp.setState({ confirm: { title, body, action, danger, resolve } }));

export const VIDEO = ["mp4", "mkv", "mov", "webm", "avi", "flv", "ts", "m4v", "mpg", "wmv"];
export const AUDIO = ["mp3", "wav", "m4a", "aac", "flac", "ogg", "opus"];
export const IMAGE = ["png", "jpg", "jpeg", "webp", "bmp", "gif"];

export async function pickFiles(title: string, extensions: string[], multiple = true): Promise<string[]> {
  if (inTauri) {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const r = await open({ title, multiple, filters: [{ name: "Media", extensions }] });
    return r === null ? [] : Array.isArray(r) ? r : [r];
  }
  return new Promise((resolve) => useApp.setState({ ask: { title, multiple, resolve } }));
}
export async function pickFolder(title: string): Promise<string | null> {
  if (inTauri) {
    const { open } = await import("@tauri-apps/plugin-dialog");
    return open({ title, directory: true });
  }
  return new Promise((resolve) => useApp.setState({ ask: { title, multiple: false, resolve: (p) => resolve(p[0] ?? null) } }));
}

/** Shows a finished file in the system file manager; only possible in the desktop app. */
export async function reveal(path: string) {
  if (!inTauri) return copy(path, "Path copied");
  const { invoke } = await import("@tauri-apps/api/core");
  await attempt(invoke("reveal", { path }));
}
/** Opens a page of Google, YouTube or Twitch in the user's own browser. */
export async function browse(address: string) {
  if (!inTauri) return void window.open(address, "_blank", "noopener");
  const { invoke } = await import("@tauri-apps/api/core");
  await attempt(invoke("browse", { url: address }).catch((e) => Promise.reject(new Error(String(e)))));
}
export async function copy(text: string, message = "Copied") {
  await attempt(navigator.clipboard.writeText(text).then(() => toast(message)));
}

export async function importFiles(paths: string[], role: string): Promise<string[]> {
  if (!paths.length) return [];
  const r = await attempt(rpc<{ media: { id: string }[]; failed: { path: string; message: string }[] }>("media.import", { paths, role }));
  r?.failed.forEach((f) => toast(`${f.path.split(/[\\/]/).pop()}: ${f.message}`, "error"));
  return r?.media.map((m) => m.id) ?? [];
}

export const activeJobs = (jobs: Job[]) => jobs.filter((j) => j.status === "running" || j.status === "queued");
