/*{"id": "sharpen", "name": "Sharpen", "category": "Blur", "type": "effect", "passes": 1, "hint": "", "params": [{"id": "amount", "name": "Amount", "type": "number", "default": 0.5, "min": 0, "max": 3, "step": 0.01, "unit": ""}, {"id": "radius", "name": "Radius", "type": "number", "default": 1.2, "min": 0.5, "max": 5, "step": 0.1, "unit": "px"}]}*/
fn fx(uv: vec2f) -> vec4f {
  let d = p_radius() * px() / u.res; let s = src(uv);
  let b = 0.25 * (src(uv + vec2f(d.x, 0.0)) + src(uv - vec2f(d.x, 0.0)) + src(uv + vec2f(0.0, d.y)) + src(uv - vec2f(0.0, d.y)));
  return vec4f(clamp(s.rgb + (s.rgb - b.rgb) * p_amount(), vec3f(0.0), vec3f(s.a)), s.a);
}
