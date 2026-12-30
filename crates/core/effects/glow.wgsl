/*{"id": "glow", "name": "Glow", "category": "Light", "type": "effect", "passes": 4, "hint": "", "params": [{"id": "radius", "name": "Radius", "type": "number", "default": 40, "min": 1, "max": 200, "step": 1, "unit": "px"}, {"id": "intensity", "name": "Intensity", "type": "number", "default": 0.8, "min": 0, "max": 3, "step": 0.01, "unit": ""}, {"id": "threshold", "name": "Threshold", "type": "number", "default": 0.6, "min": 0, "max": 1, "step": 0.01, "unit": ""}, {"id": "tint", "name": "Tint", "type": "color", "default": "#ffffff"}]}*/
fn fx(uv: vec2f) -> vec4f {
  if (u.pass_i < 0.5) { let s = src(uv); return s * smoothstep(p_threshold() - 0.1, p_threshold() + 0.1, luma(unpre(s).rgb)); }
  if (u.pass_i < 1.5) { return gauss(uv, vec2f(p_radius() * px() / u.res.x, 0.0)); }
  if (u.pass_i < 2.5) { return gauss(uv, vec2f(0.0, p_radius() * px() / u.res.y)); }
  let o = orig(uv); let g = src(uv) * p_intensity();
  let c = 1.0 - (1.0 - o.rgb) * (1.0 - clamp(g.rgb * p_tint().rgb, vec3f(0.0), vec3f(1.0)));
  let a = max(o.a, clamp(g.a, 0.0, 1.0)); return vec4f(min(c, vec3f(a)), a);
}
