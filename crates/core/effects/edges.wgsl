/*{"id": "edges", "name": "Line drawing", "category": "Stylize", "type": "effect", "passes": 1, "hint": "", "params": [{"id": "strength", "name": "Strength", "type": "number", "default": 2, "min": 0, "max": 8, "step": 0.1, "unit": ""}, {"id": "width", "name": "Line width", "type": "number", "default": 1.5, "min": 0.5, "max": 8, "step": 0.1, "unit": "px"}, {"id": "invert", "name": "White on black", "type": "bool", "default": false}, {"id": "mix", "name": "Keep picture", "type": "number", "default": 0, "min": 0, "max": 1, "step": 0.01, "unit": ""}]}*/
// Ported from EffectCraft (storytold/effectcraft), Find Edges; MIT OR Apache-2.0. See THIRD_PARTY_NOTICES.md.
fn lum_at(q: vec2f) -> f32 { return luma(src(q).rgb); }
fn fx(uv: vec2f) -> vec4f {
  let s = p_width() * px() / u.res; let o = src(uv); let x = vec2f(s.x, 0.0); let y = vec2f(0.0, s.y);
  let gx = lum_at(uv + x - y) + 2.0 * lum_at(uv + x) + lum_at(uv + x + y) - lum_at(uv - x - y) - 2.0 * lum_at(uv - x) - lum_at(uv - x + y);
  let gy = lum_at(uv - x + y) + 2.0 * lum_at(uv + y) + lum_at(uv + x + y) - lum_at(uv - x - y) - 2.0 * lum_at(uv - y) - lum_at(uv + x - y);
  let e = min(length(vec2f(gx, gy)) * p_strength() * 0.5, 1.0); let v = select(1.0 - e, e, p_invert() > 0.5); return vec4f(mix(vec3f(v) * o.a, o.rgb * mix(1.0, 1.0 - e, 1.0 - p_invert()), p_mix()), o.a);
}
