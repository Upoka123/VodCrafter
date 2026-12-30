// Plays a timeline: keeps media elements in step with a clock, mixes their sound and draws the
// picture through the compositor. Mirrors render/{compositor,audio}.rs closely enough to edit by.
import { raster, url } from "../lib/api";
import { clipEnd, fittedSize, gain, keyed, prop, sourceOffset, textState } from "../lib/eval";
import { clamp } from "../lib/format";
import type { Clip, Media, Timeline, Track, Us } from "../lib/types";
import { Compositor, type Picture, parseColor, previous } from "./compositor";

const AHEAD = 2_000_000;
const SPARE = 5;

interface Slot {
  el: HTMLVideoElement;
  media: string;
  clip: string;
  version: number;
  source: MediaElementAudioSourceNode;
  fx: AudioNode[];
  in: GainNode;
  left: GainNode;
  right: GainNode;
  out: ChannelMergerNode;
  route: string;
  freed: number;
}

interface Bitmap {
  bmp: ImageBitmap | null;
  used: number;
  id: number;
}

export class Player {
  time: Us = 0;
  playing = false;
  /** Called after every drawn frame. */
  onframe: (t: Us) => void = () => {};
  onplaying: (on: boolean) => void = () => {};
  onerror: (message: string) => void = () => {};
  private tl: Timeline | null = null;
  private media = new Map<string, Media>();
  private slots = new Map<string, Slot>();
  private spare: Slot[] = [];
  private rasters = new Map<string, Bitmap>();
  private lastRaster = new Map<string, string>();
  private images = new Map<string, ImageBitmap | null>();
  private solids = new Map<string, OffscreenCanvas>();
  private ctx: AudioContext | null = null;
  private main!: GainNode;
  private master!: GainNode;
  private meter!: AnalyserNode;
  private voice!: AnalyserNode;
  private ducks = new Map<string, GainNode>();
  private env = 0;
  private wave = new Float32Array(1024);
  private t0 = 0;
  private c0 = 0;
  private rate = 1;
  private stalled = 0;
  private frame = 0;
  private dead = false;
  private counter = 0;
  private size: [number, number] = [1280, 720];
  volume = 1;

  constructor(private comp: Compositor) {
    comp.onlost = () => this.onerror("The graphics device was reset. Reopen the project to restore the preview.");
  }

  destroy() {
    this.dead = true;
    cancelAnimationFrame(this.frame);
    for (const s of [...this.slots.values(), ...this.spare]) this.close(s);
    this.rasters.forEach((r) => r.bmp?.close());
    this.images.forEach((b) => b?.close());
    void this.ctx?.close();
    this.comp.destroy();
  }

  setMedia(list: Media[]) {
    this.media = new Map(list.map((m) => [m.id, m]));
    this.invalidate();
  }

  setTimeline(tl: Timeline) {
    this.tl = tl;
    this.invalidate();
  }

  /** Picks the smallest working size that still fills `px` device pixels. */
  fit(px: number) {
    if (!this.tl) return;
    const h = Math.min([360, 540, 720, 1080].find((s) => s >= px * 0.95) ?? 1080, this.tl.height);
    const w = Math.round((h * this.tl.width) / this.tl.height);
    this.size = [w, h];
    this.comp.resize(w, h);
    this.invalidate();
  }

  get duration(): Us {
    return this.tl ? Math.max(0, ...this.tl.tracks.flatMap((t) => t.clips.map(clipEnd))) : 0;
  }

  play(rate = 1) {
    this.audio();
    void this.ctx!.resume();
    if (rate > 0 && this.time >= this.duration - 20000) this.time = 0;
    this.rate = rate;
    this.anchor();
    if (!this.playing) {
      this.playing = true;
      this.onplaying(true);
    }
    this.invalidate();
  }

  pause() {
    if (!this.playing) return;
    this.playing = false;
    this.rate = 1;
    this.onplaying(false);
    this.invalidate();
  }

  seek(t: Us) {
    this.time = Math.max(0, Math.round(t));
    this.anchor();
    this.invalidate();
  }

  invalidate() {
    if (!this.frame && !this.dead) this.frame = requestAnimationFrame(() => this.step());
  }

  /** Peak level of the last moment, 0..1. */
  level(): number {
    if (!this.ctx || !this.playing) return 0;
    this.meter.getFloatTimeDomainData(this.wave);
    let p = 0;
    for (const x of this.wave) p = Math.max(p, Math.abs(x));
    return p;
  }

  /** Unposed size of a clip as a fraction of the picture. */
  box(c: Clip): [number, number] | null {
    const [w, h] = this.size;
    if (c.source.type === "solid") return [1, 1];
    if (c.source.type === "media") {
      const v = this.media.get(c.source.media)?.probe.video;
      if (!v) return null;
      const [a, b] = fittedSize(w, h, v.width, v.height, c.fit);
      return [a / w, b / h];
    }
    const key = this.lastRaster.get(c.id);
    const r = key && this.rasters.get(key);
    if (!r || !r.bmp) return null;
    const over = Number(key.split("|", 1)[0]);
    return [r.bmp.width / over / w, r.bmp.height / over / h];
  }

  private anchor() {
    this.t0 = this.time;
    this.c0 = performance.now();
  }

  private audio() {
    if (this.ctx) return;
    this.ctx = new AudioContext({ latencyHint: "interactive", sampleRate: 48000 });
    this.main = this.ctx.createGain();
    this.master = this.ctx.createGain();
    this.voice = this.ctx.createAnalyser();
    this.voice.fftSize = 1024;
    this.meter = this.ctx.createAnalyser();
    this.meter.fftSize = 1024;
    this.main.connect(this.master);
    this.main.connect(this.voice);
    this.master.connect(this.meter);
    this.master.connect(this.ctx.destination);
    for (const s of [...this.slots.values(), ...this.spare]) this.wire(s);
  }

  private wire(s: Slot) {
    const a = this.ctx!;
    s.source = a.createMediaElementSource(s.el);
    s.in = a.createGain();
    s.in.channelCount = 2;
    s.in.channelCountMode = "explicit";
    const split = a.createChannelSplitter(2);
    s.left = a.createGain();
    s.right = a.createGain();
    s.left.gain.value = s.right.gain.value = 0;
    s.out = a.createChannelMerger(2);
    s.in.connect(split);
    split.connect(s.left, 0).connect(s.out, 0, 0);
    split.connect(s.right, 1).connect(s.out, 0, 1);
    s.source.connect(s.in);
    s.fx = [];
    s.route = "";
  }

  private routeSlot(s: Slot, c: Clip, track: Track) {
    const route = `${c.voice_enhance ? 1 : 0}|${track.duck_db ? track.id : ""}`;
    if (s.route === route) return;
    const a = this.ctx!;
    s.source.disconnect();
    s.fx.forEach((n) => n.disconnect());
    s.fx = [];
    if (c.voice_enhance) {
      const eq = (type: BiquadFilterType, f: number, g = 0) => new BiquadFilterNode(a, { type, frequency: f, gain: g, Q: type === "peaking" ? 1 : 0.7 });
      s.fx = [eq("highpass", 80), eq("peaking", 250, -2), eq("peaking", 3500, 3), new DynamicsCompressorNode(a, { threshold: -22, ratio: 3, attack: 0.008, release: 0.12, knee: 6 })];
    }
    [s.source, ...s.fx].reduce((x, y) => x.connect(y)).connect(s.in);
    s.out.disconnect();
    let dst: AudioNode = this.main;
    if (track.duck_db) {
      let d = this.ducks.get(track.id);
      if (!d) {
        d = a.createGain();
        d.connect(this.master);
        this.ducks.set(track.id, d);
      }
      dst = d;
    }
    s.out.connect(dst);
    s.route = route;
  }

  private close(s: Slot) {
    s.el.pause();
    s.el.removeAttribute("src");
    s.el.load();
    s.source?.disconnect();
    s.out?.disconnect();
  }

  private open(media: string, clip: string, at: number): Slot {
    const near = this.spare.filter((s) => s.media === media).sort((a, b) => Math.abs(a.el.currentTime - at) - Math.abs(b.el.currentTime - at))[0];
    if (near) {
      this.spare.splice(this.spare.indexOf(near), 1);
      near.clip = clip;
      return near;
    }
    const el = document.createElement("video");
    el.crossOrigin = "anonymous";
    el.preload = "auto";
    el.playsInline = true;
    const s = { el, media, clip, version: 0, fx: [] as AudioNode[], route: "", freed: 0 } as unknown as Slot;
    const drew = () => {
      s.version++;
      this.invalidate();
      if (!this.dead) el.requestVideoFrameCallback(drew);
    };
    el.requestVideoFrameCallback(drew);
    el.addEventListener("seeked", () => {
      s.version++;
      this.invalidate();
    });
    el.addEventListener("loadeddata", () => this.invalidate());
    el.addEventListener("error", () => el.src && !this.dead && this.onerror(`“${this.media.get(media)?.name ?? "A file"}” cannot be played here. Create a preview copy for it in the media panel.`));
    el.src = url.media(media);
    el.currentTime = at;
    if (this.ctx) this.wire(s);
    return s;
  }

  private step() {
    this.frame = 0;
    const tl = this.tl;
    if (!tl || this.dead) return;
    if (this.playing) {
      const now = performance.now();
      const waiting = [...this.slots.values()].some((s) => {
        const c = this.find(s.clip);
        return c && this.time >= c.start && this.time < clipEnd(c) && (s.el.seeking || s.el.readyState < 2) && !s.el.error;
      });
      // Hold the clock while the next shot is still loading, but never forever.
      if (waiting && now - this.stalled < 1500) this.anchor();
      else {
        if (!waiting) this.stalled = now;
        this.time = this.t0 + (now - this.c0) * 1000 * this.rate;
      }
      const end = this.duration;
      if (this.time >= end || this.time < 0) {
        this.time = clamp(this.time, 0, end);
        this.pause();
      }
    }
    this.sync(tl);
    this.comp.render(tl, this.time, (c, local) => this.picture(c, local));
    this.prefetch(tl);
    this.onframe(this.time);
    if (this.playing) this.invalidate();
  }

  private index = new Map<string, Clip>();
  private indexed: Timeline | null = null;
  private find(id: string): Clip | undefined {
    if (this.indexed !== this.tl) {
      this.index = new Map(this.tl!.tracks.flatMap((t) => t.clips.map((c) => [c.id, c])));
      this.indexed = this.tl;
    }
    return this.index.get(id);
  }

  private sync(tl: Timeline) {
    const t = this.time;
    const need: { c: Clip; track: Track; on: boolean }[] = [];
    const solo = tl.tracks.some((x) => x.solo);
    for (const track of tl.tracks) {
      if (track.kind === "text") continue;
      for (const c of track.clips) {
        if (c.disabled || c.source.type !== "media" || t < c.start - AHEAD || t >= clipEnd(c)) continue;
        const m = this.media.get(c.source.media);
        if (!m || m.kind === "image" || !m.online || !m.playable) continue;
        const on = t >= c.start;
        need.push({ c, track, on });
        if (on && c.transition_in && t - c.start < c.transition_in.duration) {
          const p = previous(track, c);
          if (p?.source.type === "media" && this.media.get(p.source.media)?.kind === "video") need.push({ c: p, track, on: true });
        }
      }
    }
    const ids = new Set(need.map((n) => n.c.id));
    // Playback that simply continues across a cut keeps its element, so there is nothing to seek.
    for (const n of need) {
      if (!n.on || this.slots.has(n.c.id)) continue;
      for (const [id, s] of this.slots) {
        const a = this.find(id);
        if (a && !ids.has(id) && continues(a, n.c)) {
          this.slots.delete(id);
          s.clip = n.c.id;
          this.slots.set(n.c.id, s);
          break;
        }
      }
    }
    for (const [id, s] of this.slots) {
      if (ids.has(id)) continue;
      this.slots.delete(id);
      s.el.pause();
      if (this.ctx) s.left.gain.value = s.right.gain.value = 0;
      s.freed = performance.now();
      this.spare.push(s);
    }
    for (const { c, track, on } of need) {
      const src = c.source as Extract<Clip["source"], { type: "media" }>;
      const local = Math.max(0, t - c.start);
      const want = Math.max(0, (src.in + sourceOffset(c, local)) / 1e6);
      let s = this.slots.get(c.id);
      if (!s) {
        if (!on && need.some((n) => n.on && continues(n.c, c))) continue;
        s = this.open(src.media, c.id, want);
        this.slots.set(c.id, s);
      }
      const el = s.el;
      const speed = clamp(keyed(c.props?.speed) ? prop(c, "speed", local) : prop(c, "speed", 0), 0.0625, 16) * this.rate;
      if (this.ctx) this.routeSlot(s, c, track);
      const heard = on && this.playing && this.rate > 0 && !track.muted && (!solo || track.solo) && t < clipEnd(c);
      if (this.ctx) {
        const g = heard ? gain(c, local) * (track.volume ?? 1) : 0;
        const pan = prop(c, "pan", local);
        const now = this.ctx.currentTime;
        s.left.gain.setTargetAtTime(g * Math.min(1, 1 - pan), now, 0.006);
        s.right.gain.setTargetAtTime(g * Math.min(1, 1 + pan), now, 0.006);
      }
      const drift = el.currentTime - want;
      if (on && this.playing && this.rate > 0) {
        if (el.paused) {
          if (Math.abs(drift) > 0.05 && !el.seeking) el.currentTime = want;
          void el.play().catch(() => {});
        } else if (Math.abs(drift) > 0.3) {
          if (!el.seeking) el.currentTime = want + 0.03;
        }
        const rate = clamp(speed * (Math.abs(drift) > 0.025 && Math.abs(drift) <= 0.3 ? 1 - clamp(drift, -0.08, 0.08) : 1), 0.0625, 16);
        if (Math.abs(el.playbackRate - rate) > 0.004) el.playbackRate = rate;
      } else {
        if (!el.paused) el.pause();
        // A finished seek triggers another pass, so scrubbing always ends on the latest position.
        if (Math.abs(drift) > 0.008 && !el.seeking) el.currentTime = want;
      }
    }
    while (this.spare.length > SPARE) this.close(this.spare.shift()!);
    this.duck(tl);
    if (this.ctx) this.master.gain.setTargetAtTime(this.volume, this.ctx.currentTime, 0.01);
  }

  private duck(tl: Timeline) {
    if (!this.ctx || !this.ducks.size) return;
    this.voice.getFloatTimeDomainData(this.wave);
    const rms = Math.sqrt(this.wave.reduce((a, x) => a + x * x, 0) / this.wave.length);
    this.env += (rms - this.env) * (rms > this.env ? 0.45 : 0.03);
    const amount = clamp((this.env - 0.006) / 0.012, 0, 1);
    for (const [id, g] of this.ducks) {
      const db = tl.tracks.find((x) => x.id === id)?.duck_db ?? 0;
      g.gain.setTargetAtTime(10 ** ((-db * amount) / 20), this.ctx.currentTime, 0.1);
    }
  }

  private picture(c: Clip, local: Us): Picture | null {
    const src = c.source;
    if (src.type === "media") {
      const m = this.media.get(src.media);
      if (!m?.probe.video) return null;
      const display: [number, number] = [m.probe.video.width, m.probe.video.height];
      if (m.kind === "image") {
        const b = this.images.get(m.id);
        if (b === undefined) {
          this.images.set(m.id, null);
          void fetch(url.media(m.id))
            .then((r) => r.blob())
            .then((b) => createImageBitmap(b))
            .then((b) => {
              this.images.set(m.id, b);
              this.invalidate();
            })
            .catch(() => {});
        }
        return b ? { source: b, w: b.width, h: b.height, display, version: 1 } : null;
      }
      const s = this.slots.get(c.id);
      if (!s || s.el.readyState < 2 || !s.el.videoWidth) return null;
      return { source: s.el, w: s.el.videoWidth, h: s.el.videoHeight, display, version: s.version };
    }
    if (src.type === "solid") {
      let o = this.solids.get(src.color);
      if (!o) {
        o = new OffscreenCanvas(1, 1);
        const g = o.getContext("2d")!;
        const [r, gr, b, a] = parseColor(src.color);
        g.fillStyle = `rgba(${r * 255},${gr * 255},${b * 255},${a})`;
        g.fillRect(0, 0, 1, 1);
        this.solids.set(src.color, o);
      }
      return { source: o as unknown as ImageBitmap, w: 1, h: 1, display: [1, 1], version: src.color };
    }
    const key = this.want(c, local);
    let r = this.rasters.get(key)!;
    let k = key;
    if (!r.bmp) {
      // Keep the previous drawing until the new one arrives.
      k = this.lastRaster.get(c.id) ?? "";
      const old = this.rasters.get(k);
      if (!old?.bmp) return null;
      r = old;
    } else this.lastRaster.set(c.id, key);
    r.used = ++this.counter;
    const over = Number(k.split("|", 1)[0]);
    return { source: r.bmp!, w: r.bmp!.width, h: r.bmp!.height, display: [r.bmp!.width / over, r.bmp!.height / over], version: r.id };
  }

  /** Requests the drawing of a text or shape clip and returns its cache key. */
  private want(c: Clip, local: Us): string {
    const s = c.props?.scale;
    const max = Math.max(keyed(s) ? Math.max(...s.k.map((k) => k.v)) : Number(s ?? 1), c.anim_in?.kind === "zoom" ? 1.5 : 0);
    const over = max > 2 ? 4 : max > 1.05 ? 2 : 1;
    const state = textState(c, local);
    const src = c.source.type === "text" ? { ...c.source, words: undefined } : c.source;
    const [w, h] = this.size;
    const key = `${over}|${state}|${w}x${h}|${JSON.stringify(src)}`;
    if (!this.rasters.has(key)) {
      const entry: Bitmap = { bmp: null, used: ++this.counter, id: ++this.counter };
      this.rasters.set(key, entry);
      raster({ source: src, state, over, w, h }).then(
        (b) => {
          entry.bmp = b;
          this.invalidate();
        },
        () => setTimeout(() => this.rasters.delete(key), 2000),
      );
      if (this.rasters.size > 260) {
        const old = [...this.rasters].filter((x) => x[1].bmp && x[1].used < this.counter - 200).sort((a, b) => a[1].used - b[1].used);
        for (const [k, v] of old.slice(0, 60)) {
          v.bmp!.close();
          this.rasters.delete(k);
        }
      }
    }
    return key;
  }

  private prefetch(tl: Timeline) {
    const t = this.time;
    for (const track of tl.tracks) {
      if (track.hidden || track.kind === "audio") continue;
      for (const c of track.clips) {
        if (c.start > t + 1_200_000) break;
        if (c.disabled || clipEnd(c) < t || (c.source.type !== "text" && c.source.type !== "shape")) continue;
        this.want(c, Math.max(0, t - c.start));
        if (this.playing) for (const d of [250_000, 600_000]) if (t + d < clipEnd(c)) this.want(c, Math.max(0, t + d - c.start));
      }
    }
  }
}

function continues(a: Clip, b: Clip): boolean {
  if (a.source.type !== "media" || b.source.type !== "media" || a.source.media !== b.source.media) return false;
  if (keyed(a.props?.speed) || keyed(b.props?.speed) || prop(a, "speed", 0) !== prop(b, "speed", 0)) return false;
  return Math.abs(clipEnd(a) - b.start) < 2000 && Math.abs(a.source.in + sourceOffset(a, a.duration) - b.source.in) < 40000;
}
