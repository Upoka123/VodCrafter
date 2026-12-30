/*{"id": "light_rays", "name": "Light rays", "category": "Light", "type": "effect", "passes": 1, "hint": "", "params": [{"id": "length", "name": "Length", "type": "number", "default": 0.6, "min": 0, "max": 1, "step": 0.01, "unit": ""}, {"id": "intensity", "name": "Intensity", "type": "number", "default": 1.2, "min": 0, "max": 4, "step": 0.05, "unit": ""}, {"id": "threshold", "name": "Threshold", "type": "number", "default": 0.65, "min": 0, "max": 1, "step": 0.01, "unit": ""}, {"id": "tint", "name": "Tint", "type": "color", "default": "#fff2d0"}, {"id": "cx", "name": "Center X", "type": "number", "default": 0.5, "min": -0.5, "max": 1.5, "step": 0.01, "unit": ""}, {"id": "cy", "name": "Center Y", "type": "number", "default": 0.2, "min": -0.5, "max": 1.5, "step": 0.01, "unit": ""}]}*/
// Ported from EffectCraft (storytold/effectcraft), Light Rays; MIT OR Apache-2.0. See THIRD_PARTY_NOTICES.md.
fn fx(uv: vec2f) -> vec4f {
  let c = vec2f(p_cx(), p_cy()); let o = src(uv); let j = hash(uv * u.res) / 32.0; var acc = vec3f(0.0);
  for (var i = 0; i < 32; i++) { let s = src(mix(uv, c, p_length() * (f32(i) / 32.0 + j))); acc += s.rgb * smoothstep(p_threshold(), 1.0, luma(s.rgb)) * (1.0 - f32(i) / 32.0); }
  let l = acc / 16.0 * p_intensity() * p_tint().rgb; return vec4f((1.0 - (1.0 - min(o.rgb, vec3f(1.0))) * (1.0 - clamp(l, vec3f(0.0), vec3f(1.0)))) * step(0.001, o.a), o.a);
}
