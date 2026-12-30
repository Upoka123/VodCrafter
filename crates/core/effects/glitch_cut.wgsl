/*{"id": "glitch_cut", "name": "Glitch", "category": "Transition", "type": "transition", "passes": 1, "hint": "", "params": []}*/
fn fx(uv: vec2f) -> vec4f {
  let p = u.progress; let t = floor(p * 14.0); let row = floor(uv.y * 24.0); let k = sin(p * PI); let dx = (hash(vec2f(row, t)) - 0.5) * 0.25 * k * step(0.4, hash(vec2f(t, row + 3.0)));
  let pick = step(1.0 - p, hash(vec2f(row * 1.7, t + 5.0))); let q = mirror(vec2f(uv.x + dx, uv.y)); let r = mirror(q + vec2f(0.012 * k, 0.0)); let b = mirror(q - vec2f(0.012 * k, 0.0));
  let c = mix(from_tex(q), to_tex(q), pick); return vec4f(mix(from_tex(r), to_tex(r), pick).r, c.g, mix(from_tex(b), to_tex(b), pick).b, c.a);
}
