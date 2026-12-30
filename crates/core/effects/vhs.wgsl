/*{"id": "vhs", "name": "VHS", "category": "Film", "type": "effect", "passes": 1, "hint": "", "params": [{"id": "amount", "name": "Amount", "type": "number", "default": 0.6, "min": 0, "max": 1, "step": 0.01, "unit": ""}]}*/
fn fx(uv: vec2f) -> vec4f {
  let a = p_amount(); let j = (noise(vec2f(uv.y * 80.0, u.time * 14.0)) - 0.5) * 0.004 * a; let band = smoothstep(0.97, 1.0, sin(uv.y * 3.0 - u.time * 1.3)) * 0.02 * a;
  let q = vec2f(uv.x + j + band, uv.y); let k = 0.004 * a; let g = src(mirror(q));
  var c = vec3f(src(mirror(q + vec2f(k, 0.0))).r, g.g, src(mirror(q - vec2f(k, 0.0))).b);
  c = mix(c, vec3f(luma(c)), 0.25 * a) + (hash(uv * u.res + u.time) - 0.5) * 0.12 * a; c *= 1.0 - 0.12 * a * (0.5 + 0.5 * sin(uv.y * 1080.0 * PI * 0.5));
  return vec4f(clamp(c, vec3f(0.0), vec3f(1.0)) * g.a, g.a);
}
