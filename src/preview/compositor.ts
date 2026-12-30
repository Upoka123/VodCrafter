// WebGPU counterpart of crates/core/src/render/compositor.rs: same shaders, same steps.
import { rpc } from "../lib/api";
import { fittedSize, inverseTransform, num, pose, prop } from "../lib/eval";
import { clipEnd } from "../lib/eval";
import type { Blend, Clip, EffectSpec, ParamSpec, Timeline, Track, Value } from "../lib/types";

const FORMAT: GPUTextureFormat = "rgba8unorm";
const UNIFORM = 256;
const FLOATS = 56;
const MAX_PASSES = 512;
const BLENDS: Blend[] = ["normal", "add", "multiply", "screen", "overlay", "darken", "lighten", "difference", "soft_light"];

export interface Picture {
  source: HTMLVideoElement | ImageBitmap;
  /** Pixel size of the source. */
  w: number;
  h: number;
  /** Size on the canvas before the pose is applied; media is fitted instead. */
  display: [number, number];
  /** Changes when the pixels do. */
  version: number | string;
}
export type Pictures = (clip: Clip, local: number) => Picture | null;

export function parseColor(s: Value | undefined): [number, number, number, number] {
  if (typeof s !== "string" || s[0] !== "#") return [0, 0, 0, 1];
  let h = s.slice(1);
  if (h.length === 3) h = [...h].map((c) => c + c).join("");
  const n = (i: number) => parseInt(h.slice(i, i + 2), 16) / 255;
  return [n(0) || 0, n(2) || 0, n(4) || 0, h.length === 8 ? n(6) : 1];
}

export function seed(id: string): number {
  let h = 7;
  for (const b of new TextEncoder().encode(id)) h = (h * 31 + b) % 9973;
  return h / 100;
}

function pack(out: Float32Array, params: ParamSpec[], values: Record<string, Value> | undefined, t: number) {
  for (const p of params) {
    const v = values?.[p.id] ?? p.default;
    if (p.type === "color") out.set(parseColor(v), p.slot);
    else if (p.type === "choice") out[p.slot] = Math.max(0, p.options.indexOf(String(v)));
    else {
      const n = num(v, t) ?? 0;
      out[p.slot] = p.max > p.min ? Math.min(p.max, Math.max(p.min, n)) : n;
    }
  }
}

export const previous = (track: Track, c: Clip) => track.clips.find((p) => p.id !== c.id && !p.disabled && Math.abs(clipEnd(p) - c.start) <= 1000);

interface Upload {
  tex: GPUTexture;
  view: GPUTextureView;
  version: number | string;
}

export class Compositor {
  readonly specs = new Map<string, EffectSpec>();
  onlost: (() => void) | null = null;
  private pipes = new Map<string, GPURenderPipeline>();
  private pool: GPUTextureView[] = [];
  private poolTex: GPUTexture[] = [];
  private used = 0;
  private canvasTex: GPUTexture[] = [];
  private canvas: GPUTextureView[] = [];
  private front = 0;
  private uploads = new Map<string, Upload>();
  private ub: GPUBuffer;
  private data = new Float32Array((UNIFORM / 4) * MAX_PASSES);
  private pass = 0;
  private layout: GPUBindGroupLayout;
  private sampler: GPUSampler;
  private blank: GPUTextureView;
  private w = 0;
  private h = 0;

  private constructor(
    private dev: GPUDevice,
    private ctx: GPUCanvasContext,
    private screen: GPUTextureFormat,
    private base: { layer: string; blend: string; copy: string },
  ) {
    this.ub = dev.createBuffer({ size: UNIFORM * MAX_PASSES, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST });
    const tex = (binding: number): GPUBindGroupLayoutEntry => ({ binding, visibility: GPUShaderStage.FRAGMENT, texture: {} });
    this.layout = dev.createBindGroupLayout({
      entries: [
        { binding: 0, visibility: GPUShaderStage.FRAGMENT | GPUShaderStage.VERTEX, buffer: { hasDynamicOffset: true, minBindingSize: FLOATS * 4 } },
        { binding: 1, visibility: GPUShaderStage.FRAGMENT, sampler: {} },
        tex(2),
        tex(3),
      ],
    });
    this.sampler = dev.createSampler({ magFilter: "linear", minFilter: "linear" });
    this.blank = this.texture(1, 1).createView();
    void dev.lost.then((i) => i.reason !== "destroyed" && this.onlost?.());
  }

  static async create(canvas: HTMLCanvasElement): Promise<Compositor> {
    const adapter = await navigator.gpu?.requestAdapter({ powerPreference: "high-performance" });
    if (!adapter) throw new Error("The preview needs WebGPU, which this system does not offer. Update the graphics driver.");
    const dev = await adapter.requestDevice();
    const [base, specs] = await Promise.all([rpc<{ layer: string; blend: string; copy: string }>("effects.base"), rpc<EffectSpec[]>("effects.list")]);
    const ctx = canvas.getContext("webgpu");
    if (!ctx) throw new Error("The preview surface could not be created.");
    const screen = navigator.gpu.getPreferredCanvasFormat();
    ctx.configure({ device: dev, format: screen, alphaMode: "opaque" });
    const c = new Compositor(dev, ctx, screen, base);
    specs.forEach((s) => c.specs.set(s.id, s));
    return c;
  }

  destroy() {
    this.dev.destroy();
  }

  private texture(w: number, h: number): GPUTexture {
    return this.dev.createTexture({ size: [w, h], format: FORMAT, usage: GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_DST });
  }

  resize(w: number, h: number) {
    if (w === this.w && h === this.h) return;
    [...this.poolTex, ...this.canvasTex].forEach((t) => t.destroy());
    this.pool = [];
    this.poolTex = [];
    this.canvasTex = [this.texture(w, h), this.texture(w, h)];
    this.canvas = this.canvasTex.map((t) => t.createView());
    (this.ctx.canvas as HTMLCanvasElement).width = w;
    (this.ctx.canvas as HTMLCanvasElement).height = h;
    this.w = w;
    this.h = h;
  }

  private pipe(key: string, wgsl: string, format: GPUTextureFormat, over: boolean): GPURenderPipeline {
    let p = this.pipes.get(key);
    if (!p) {
      const module = this.dev.createShaderModule({ code: wgsl });
      const blend: GPUBlendComponent = { srcFactor: "one", dstFactor: "one-minus-src-alpha", operation: "add" };
      p = this.dev.createRenderPipeline({
        layout: this.dev.createPipelineLayout({ bindGroupLayouts: [this.layout] }),
        vertex: { module, entryPoint: "vs" },
        fragment: { module, entryPoint: "fs", targets: [{ format, blend: over ? { color: blend, alpha: blend } : undefined }] },
      });
      this.pipes.set(key, p);
    }
    return p;
  }

  private draw(enc: GPUCommandEncoder, pipe: GPURenderPipeline, u: Float32Array, t0: GPUTextureView, t1: GPUTextureView, target: GPUTextureView, clear: GPUColor | null) {
    if (this.pass >= MAX_PASSES) return;
    const at = this.pass++;
    this.data.set(u, (at * UNIFORM) / 4);
    const bind = this.dev.createBindGroup({
      layout: this.layout,
      entries: [
        { binding: 0, resource: { buffer: this.ub, size: FLOATS * 4 } },
        { binding: 1, resource: this.sampler },
        { binding: 2, resource: t0 },
        { binding: 3, resource: t1 },
      ],
    });
    const p = enc.beginRenderPass({ colorAttachments: [{ view: target, loadOp: clear ? "clear" : "load", clearValue: clear ?? undefined, storeOp: "store" }] });
    p.setPipeline(pipe);
    p.setBindGroup(0, bind, [at * UNIFORM]);
    p.draw(3);
    p.end();
  }

  private scratch(): GPUTextureView {
    if (this.used === this.pool.length) {
      const t = this.texture(this.w, this.h);
      this.poolTex.push(t);
      this.pool.push(t.createView());
    }
    return this.pool[this.used++];
  }

  private uniforms(): Float32Array {
    const u = new Float32Array(FLOATS);
    u[0] = this.w;
    u[1] = this.h;
    u[7] = 1;
    return u;
  }

  private upload(c: Clip, local: number, pictures: Pictures): [GPUTextureView, Float32Array] | null {
    const px = pictures(c, local);
    if (!px) return null;
    let up = this.uploads.get(c.id);
    if (!up || up.tex.width !== px.w || up.tex.height !== px.h) {
      up?.tex.destroy();
      const tex = this.texture(px.w, px.h);
      up = { tex, view: tex.createView(), version: "" };
      this.uploads.set(c.id, up);
    }
    if (up.version !== px.version) {
      try {
        this.dev.queue.copyExternalImageToTexture({ source: px.source }, { texture: up.tex, premultipliedAlpha: true }, [px.w, px.h]);
        up.version = px.version;
      } catch {
        // The element has no decoded frame yet; the last picture stays.
        if (up.version === "") return null;
      }
    }
    const size = c.source.type === "media" ? fittedSize(this.w, this.h, px.display[0], px.display[1], c.fit) : c.source.type === "solid" ? ([this.w, this.h] as const) : px.display;
    const p = pose(c, local);
    const [m0, m1] = inverseTransform(this.w, this.h, size[0], size[1], p);
    const u = this.uniforms();
    u[2] = local / 1e6;
    u[5] = c.duration / 1e6;
    u[6] = seed(c.id);
    u[7] = p.opacity;
    u.set(m0, 8);
    u.set(m1, 12);
    u.set([prop(c, "crop_l", local), prop(c, "crop_t", local), prop(c, "crop_r", local), prop(c, "crop_b", local)], 16);
    u.set([size[0], size[1], 0, 0], 20);
    return [up.view, u];
  }

  private clipTexture(enc: GPUCommandEncoder, c: Clip, local: number, pictures: Pictures): GPUTextureView | null {
    const up = this.upload(c, local, pictures);
    if (!up) return null;
    let cur = this.scratch();
    this.draw(enc, this.pipe("layer", this.base.layer, FORMAT, false), up[1], up[0], this.blank, cur, [0, 0, 0, 0]);
    for (const e of c.effects ?? []) {
      const spec = this.specs.get(e.kind);
      if (e.enabled === false || !spec) continue;
      const orig = cur;
      const u = up[1].slice();
      u.fill(0, 24);
      pack(u.subarray(24), spec.params, e.params, local);
      for (let i = 0; i < spec.passes; i++) {
        const out = this.scratch();
        u[4] = i;
        this.draw(enc, this.pipe(e.kind, spec.wgsl, FORMAT, false), u, cur, orig, out, [0, 0, 0, 0]);
        cur = out;
      }
    }
    return cur;
  }

  private merge(enc: GPUCommandEncoder, layer: GPUTextureView, blend: Blend = "normal") {
    const u = this.uniforms();
    if (blend === "normal") {
      this.draw(enc, this.pipe("copy_over", this.base.copy, FORMAT, true), u, layer, this.blank, this.canvas[this.front], null);
      return;
    }
    u[23] = BLENDS.indexOf(blend);
    const back = 1 - this.front;
    this.draw(enc, this.pipe("blend", this.base.blend, FORMAT, false), u, this.canvas[this.front], layer, this.canvas[back], [0, 0, 0, 0]);
    this.front = back;
  }

  render(tl: Timeline, t: number, pictures: Pictures) {
    const enc = this.dev.createCommandEncoder();
    this.pass = 0;
    this.front = 0;
    this.used = 0;
    const bg = parseColor(tl.background);
    this.draw(enc, this.pipe("copy_over", this.base.copy, FORMAT, true), this.uniforms(), this.blank, this.blank, this.canvas[0], [bg[0], bg[1], bg[2], 1]);
    const alive = new Set<string>();
    for (const track of tl.tracks) {
      if (track.kind === "audio" || track.hidden) continue;
      const c = track.clips.find((c) => !c.disabled && c.start <= t && t < clipEnd(c));
      if (!c) continue;
      alive.add(c.id);
      this.used = 0;
      const local = t - c.start;
      const entering = c.transition_in && local < c.transition_in.duration ? c.transition_in : null;
      const nextEnters = () => track.clips.some((n) => n.transition_in && !n.disabled && n.id !== c.id && Math.abs(n.start - clipEnd(c)) <= 1000);
      const leaving = !entering && c.transition_out && c.duration - local <= c.transition_out.duration && !nextEnters() ? c.transition_out : null;
      const x = entering ?? leaving;
      const spec = x && this.specs.get(x.kind);
      if (x && spec) {
        const me = this.clipTexture(enc, c, local, pictures) ?? this.blank;
        const prev = entering ? previous(track, c) : undefined;
        if (prev) alive.add(prev.id);
        const other = (prev && this.clipTexture(enc, prev, t - prev.start, pictures)) ?? this.blank;
        const u = this.uniforms();
        const d = Math.max(1, x.duration);
        u[2] = local / 1e6;
        u[3] = Math.min(1, Math.max(0, entering ? local / d : 1 - (c.duration - local) / d));
        u[5] = d / 1e6;
        pack(u.subarray(24), spec.params, x.params, local);
        const out = this.scratch();
        this.draw(enc, this.pipe(x.kind, spec.wgsl, FORMAT, false), u, entering ? other : me, entering ? me : this.blank, out, [0, 0, 0, 0]);
        this.merge(enc, out, c.blend);
      } else if (c.effects?.some((e) => e.enabled !== false) || (c.blend && c.blend !== "normal")) {
        const l = this.clipTexture(enc, c, local, pictures);
        if (l) this.merge(enc, l, c.blend);
      } else {
        const up = this.upload(c, local, pictures);
        if (up) this.draw(enc, this.pipe("layer_over", this.base.layer, FORMAT, true), up[1], up[0], this.blank, this.canvas[this.front], null);
      }
    }
    this.draw(enc, this.pipe("screen", this.base.copy, this.screen, false), this.uniforms(), this.canvas[this.front], this.blank, this.ctx.getCurrentTexture().createView(), [0, 0, 0, 1]);
    this.dev.queue.writeBuffer(this.ub, 0, this.data, 0, (this.pass * UNIFORM) / 4);
    this.dev.queue.submit([enc.finish()]);
    for (const [id, u] of this.uploads) {
      if (!alive.has(id)) {
        u.tex.destroy();
        this.uploads.delete(id);
      }
    }
  }
}
