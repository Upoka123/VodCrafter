import { useEffect } from "react";
import { create } from "zustand";
import { inTauri } from "./api";
import { attempt } from "./store";

export interface Update {
  phase: "idle" | "checking" | "downloading" | "ready" | "installing";
  current: string;
  version: string | null;
  notes: string | null;
  progress: number;
  error: string | null;
  checked_at: number | null;
  /** Installing failed repeatedly, so only the user starts it again. */
  manual: boolean;
  page: string;
}

export const useUpdate = create<{ u: Update | null }>(() => ({ u: null }));

async function call<T>(name: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(name, args).catch((e) => Promise.reject(new Error(String(e))));
}
export const checkUpdate = () => attempt(call("update_check"));
export const installUpdate = (asked: boolean) => attempt(call<boolean>("update_install", { asked }));
export const updatePage = () => attempt(call("update_page"));

const IDLE = 3 * 60_000;
/** Right after the start nothing is in hand yet, so an update may go in at once. */
const FRESH = 45_000;

/** Follows the updater and installs a new version by itself when that disturbs nobody. */
export function useUpdater() {
  useEffect(() => {
    if (!inTauri) return;
    const started = Date.now();
    let touched = 0;
    let off: (() => void) | undefined;
    let gone = false;
    const seen = () => (touched = Date.now());
    const quiet = () => {
      // Playback counts as use, in the editor and in any player.
      if (document.documentElement.hasAttribute("data-playing") || [...document.querySelectorAll("video")].some((v) => !v.paused)) return false;
      if (document.querySelector("dialog[open]")) return false;
      return touched ? Date.now() - touched > IDLE : Date.now() - started < FRESH || Date.now() - started > IDLE;
    };
    const tick = () => {
      if (useUpdate.getState().u?.phase === "ready" && quiet()) void installUpdate(false);
    };
    for (const e of ["pointerdown", "keydown", "wheel"]) addEventListener(e, seen, { passive: true, capture: true });
    const timer = setInterval(tick, 5000);
    void (async () => {
      const { listen } = await import("@tauri-apps/api/event");
      const f = await listen<Update>("update", ({ payload }) => {
        useUpdate.setState({ u: payload });
        tick();
      });
      if (gone) return f();
      off = f;
      useUpdate.setState({ u: await call<Update>("update_status") });
    })().catch(() => {});
    return () => {
      gone = true;
      off?.();
      clearInterval(timer);
      for (const e of ["pointerdown", "keydown", "wheel"]) removeEventListener(e, seen, { capture: true });
    };
  }, []);
}
