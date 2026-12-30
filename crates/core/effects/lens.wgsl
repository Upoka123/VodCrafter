/*{"id": "lens", "name": "Lens / bulge", "category": "Distort", "type": "effect", "passes": 1, "hint": "", "params": [{"id": "amount", "name": "Amount", "type": "number", "default": 0.3, "min": -1, "max": 1, "step": 0.01, "unit": ""}, {"id": "radius", "name": "Radius", "type": "number", "default": 0.8, "min": 0.05, "max": 2, "step": 0.01, "unit": ""}, {"id": "cx", "name": "Center X", "type": "number", "default": 0.5, "min": 0, "max": 1, "step": 0.01, "unit": ""}, {"id": "cy", "name": "Center Y", "type": "number", "default": 0.5, "min": 0, "max": 1, "step": 0.01, "unit": ""}]}*/
fn fx(uv: vec2f) -> vec4f {
  let c = vec2f(p_cx(), p_cy()); let asp = vec2f(u.res.x / u.res.y, 1.0); let d = (uv - c) * asp; let r = length(d) / p_radius();
  if (r >= 1.0) { return src(uv); }
  let k = mix(1.0, r * r, clamp(abs(p_amount()), 0.0, 1.0) * 0.8 * (1.0 - r)); return src(c + d / asp * select(1.0 / max(k, 0.2), k, p_amount() > 0.0));
}
