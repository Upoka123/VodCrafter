struct U {
  res: vec2f, time: f32, progress: f32,
  pass_i: f32, duration: f32, seed: f32, opacity: f32,
  m0: vec4f, m1: vec4f,
  crop: vec4f,
  layer: vec4f,
  p: array<vec4f, 8>,
}
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var t0: texture_2d<f32>;
@group(0) @binding(3) var t1: texture_2d<f32>;
struct V { @builtin(position) pos: vec4f, @location(0) uv: vec2f }
@vertex fn vs(@builtin(vertex_index) i: u32) -> V {
  let c = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
  return V(vec4f(c.x * 2.0 - 1.0, 1.0 - c.y * 2.0, 0.0, 1.0), c);
}
const PI = 3.14159265359;
// Previous pass (premultiplied, canvas space) and the untouched layer.
fn src(uv: vec2f) -> vec4f { return textureSampleLevel(t0, samp, uv, 0.0); }
fn orig(uv: vec2f) -> vec4f { return textureSampleLevel(t1, samp, uv, 0.0); }
// Outgoing and incoming picture of a transition.
fn from_tex(uv: vec2f) -> vec4f { return src(uv); }
fn to_tex(uv: vec2f) -> vec4f { return orig(uv); }
fn inside(uv: vec2f) -> f32 { let s = step(vec2f(0.0), uv) * step(uv, vec2f(1.0)); return s.x * s.y; }
// Position within the layer (0..1 across the clip's own picture).
fn layer_uv(uv: vec2f) -> vec2f { let p = vec3f(uv * u.res, 1.0); return vec2f(dot(u.m0.xyz, p), dot(u.m1.xyz, p)); }
fn px() -> f32 { return u.res.y / 1080.0; }
fn unpre(c: vec4f) -> vec4f { return vec4f(c.rgb / max(c.a, 1e-4), c.a); }
fn pre(c: vec4f) -> vec4f { return vec4f(clamp(c.rgb, vec3f(0.0), vec3f(1.0)) * c.a, c.a); }
fn over(top: vec4f, bottom: vec4f) -> vec4f { return top + bottom * (1.0 - top.a); }
fn luma(c: vec3f) -> f32 { return dot(c, vec3f(0.2126, 0.7152, 0.0722)); }
fn hash(p: vec2f) -> f32 { let q = fract(p * vec2f(123.34, 456.21)); let d = q + dot(q, q + 45.32); return fract(d.x * d.y); }
fn noise(p: vec2f) -> f32 {
  let i = floor(p); let f = fract(p); let w = f * f * (3.0 - 2.0 * f);
  return mix(mix(hash(i), hash(i + vec2f(1.0, 0.0)), w.x), mix(hash(i + vec2f(0.0, 1.0)), hash(i + vec2f(1.0, 1.0)), w.x), w.y);
}
fn hsv(c: vec3f) -> vec3f {
  let p = mix(vec4f(c.bg, -1.0, 2.0 / 3.0), vec4f(c.gb, 0.0, -1.0 / 3.0), step(c.b, c.g));
  let q = mix(vec4f(p.xyw, c.r), vec4f(c.r, p.yzx), step(p.x, c.r));
  let d = q.x - min(q.w, q.y);
  return vec3f(abs(q.z + (q.w - q.y) / (6.0 * d + 1e-10)), d / (q.x + 1e-10), q.x);
}
fn rgb(c: vec3f) -> vec3f { let p = abs(fract(c.xxx + vec3f(1.0, 2.0 / 3.0, 1.0 / 3.0)) * 6.0 - 3.0); return c.z * mix(vec3f(1.0), clamp(p - 1.0, vec3f(0.0), vec3f(1.0)), c.y); }
fn rot(p: vec2f, deg: f32) -> vec2f { let a = radians(deg); let s = sin(a); let c = cos(a); return vec2f(c * p.x - s * p.y, s * p.x + c * p.y); }
// 17-tap gaussian along `dir` (uv units covering one radius).
fn gauss(uv: vec2f, dir: vec2f) -> vec4f {
  var acc = vec4f(0.0); var w = 0.0;
  for (var i = -8; i <= 8; i++) {
    let x = f32(i) / 8.0; let k = exp(-x * x * 3.0);
    acc += src(uv + dir * x) * k; w += k;
  }
  return acc / w;
}
fn mirror(uv: vec2f) -> vec2f { return 1.0 - abs(fract(uv * 0.5) * 2.0 - 1.0); }
