import type { Hit } from "./types";
import { useEffect, useRef, useState } from "react";

let base = "";
let key = "";
export const inTauri = "__TAURI_INTERNALS__" in window;

type Listener = (ref: string) => void;
const listeners = new Map<string, Set<Listener>>();

export function on(topic: string, f: Listener): () => void {
  const set = listeners.get(topic) ?? new Set();
  listeners.set(topic, set.add(f));
  return () => void set.delete(f);
}

export async function connect(): Promise<void> {
  if (inTauri) {
    const { invoke } = await import("@tauri-apps/api/core");
    const c = await invoke<{ port: number; key: string }>("connection");
    base = `http://127.0.0.1:${c.port}`;
    key = c.key;
  } else {
    // In a browser the address printed by `vodcrafter-cli serve` carries the connection.
    const q = new URLSearchParams(location.search);
    const saved = JSON.parse(sessionStorage.getItem("connection") ?? "null") as { port: string; key: string } | null;
    const port = q.get("port") ?? saved?.port;
    key = q.get("key") ?? saved?.key ?? "";
    if (!port) throw new Error("Open the address printed by “vodcrafter-cli serve”.");
    sessionStorage.setItem("connection", JSON.stringify({ port, key }));
    base = `http://127.0.0.1:${port}`;
  }
  await rpc("settings.get");
  const es = new EventSource(`${base}/events?k=${key}`);
  let lost = false;
  es.onerror = () => (lost = true);
  es.addEventListener("ready", () => {
    // After a reconnect anything may have changed.
    if (lost) for (const set of listeners.values()) set.forEach((f) => f(""));
    lost = false;
  });
  es.onmessage = (m) => {
    for (const [topic, ref] of JSON.parse(m.data) as [string, string][]) listeners.get(topic)?.forEach((f) => f(ref));
  };
}

export class ApiError extends Error {
  constructor(
    public code: string,
    message: string,
  ) {
    super(message);
  }
}

export async function rpc<T = unknown>(method: string, params: Record<string, unknown> = {}): Promise<T> {
  let r: Response;
  try {
    r = await fetch(`${base}/rpc`, { method: "POST", headers: { "content-type": "application/json", "x-key": key }, body: JSON.stringify({ method, params }) });
  } catch {
    throw new ApiError("offline", "VodCrafter's engine is not responding. Restart the app.");
  }
  if (!r.ok) {
    const e = (await r.json().catch(() => null)) as { code: string; message: string } | null;
    throw new ApiError(e?.code ?? "unknown", e?.message ?? `Request failed (${r.status})`);
  }
  return r.json() as Promise<T>;
}

export const url = {
  media: (id: string) => `${base}/media/${id}?k=${key}`,
  thumb: (id: string, t: number, h = 90) => `${base}/thumb/${id}?k=${key}&t=${Math.round(t)}&h=${h}`,
  wave: (id: string) => `${base}/wave/${id}?k=${key}`,
  cover: (file: string) => `${base}/cover/${encodeURIComponent(file.split(/[\\/]/).pop()!)}?k=${key}`,
  export: (id: string) => `${base}/export/${id}?k=${key}`,
  still: (id: string, t: number) => `${base}/still/${id}?k=${key}&t=${Math.round(t)}`,
};

export async function raster(body: unknown, signal?: AbortSignal): Promise<ImageBitmap> {
  const r = await fetch(`${base}/raster`, { method: "POST", headers: { "content-type": "application/json", "x-key": key }, body: JSON.stringify(body), signal });
  if (!r.ok) throw new Error("text could not be drawn");
  return createImageBitmap(await r.blob(), { premultiplyAlpha: "premultiply" });
}

export interface Query<T> {
  data: T | undefined;
  error: string | null;
  loading: boolean;
  refresh: () => void;
}

/** Loads `method` and reloads whenever one of `topics` changes in any process. */
export function useQuery<T>(method: string | null, params: Record<string, unknown> = {}, topics: string[] = []): Query<T> {
  const [state, set] = useState<{ key: string; data?: T; error: string | null }>({ key: "", error: null });
  const id = method + JSON.stringify(params);
  const load = useRef(() => {});
  useEffect(() => {
    if (!method) return;
    let live = true;
    let busy = false;
    let again = false;
    const run = async () => {
      if (busy) {
        again = true;
        return;
      }
      busy = true;
      try {
        const data = await rpc<T>(method, params);
        if (live) set({ key: id, data, error: null });
      } catch (e) {
        if (live) set((s) => ({ key: id, data: s.key === id ? s.data : undefined, error: (e as Error).message }));
      }
      busy = false;
      if (again && live) {
        again = false;
        setTimeout(run, 150);
      }
    };
    load.current = run;
    void run();
    const off = topics.map((t) => on(t, () => void run()));
    return () => {
      live = false;
      off.forEach((f) => f());
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id, topics.join()]);
  const fresh = state.key === id;
  return { data: fresh ? state.data : undefined, error: fresh ? state.error : null, loading: !!method && !fresh, refresh: () => load.current() };
}

/** Word matches come at once; matches by meaning and picture join when the local models have answered. */
export function useSearch(media: string, query: string, limit: number): Query<Hit[]> & { deeper: boolean } {
  const method = media && query.length > 1 ? "analysis.search" : null;
  const words = useQuery<Hit[]>(method, { media, query, limit, words_only: true });
  const all = useQuery<Hit[]>(method, { media, query, limit });
  // An empty first answer is not a final one.
  const first = words.data?.length ? words.data : undefined;
  return { ...all, data: all.data ?? first, deeper: all.loading };
}
