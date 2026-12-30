/*{"id": "color", "name": "Color correction", "category": "Color", "type": "effect", "passes": 1, "hint": "", "params": [{"id": "exposure", "name": "Exposure", "type": "number", "default": 0, "min": -3, "max": 3, "step": 0.01, "unit": ""}, {"id": "contrast", "name": "Contrast", "type": "number", "default": 0, "min": -1, "max": 1, "step": 0.01, "unit": ""}, {"id": "saturation", "name": "Saturation", "type": "number", "default": 0, "min": -1, "max": 2, "step": 0.01, "unit": ""}, {"id": "vibrance", "name": "Vibrance", "type": "number", "default": 0, "min": -1, "max": 1, "step": 0.01, "unit": ""}, {"id": "temperature", "name": "Temperature", "type": "number", "default": 0, "min": -1, "max": 1, "step": 0.01, "unit": ""}, {"id": "tint", "name": "Tint", "type": "number", "default": 0, "min": -1, "max": 1, "step": 0.01, "unit": ""}, {"id": "highlights", "name": "Highlights", "type": "number", "default": 0, "min": -1, "max": 1, "step": 0.01, "unit": ""}, {"id": "shadows", "name": "Shadows", "type": "number", "default": 0, "min": -1, "max": 1, "step": 0.01, "unit": ""}, {"id": "gamma", "name": "Gamma", "type": "number", "default": 1, "min": 0.2, "max": 3, "step": 0.01, "unit": ""}]}*/
fn fx(uv: vec2f) -> vec4f {
  let s = unpre(src(uv)); var c = s.rgb * exp2(p_exposure());
  c += vec3f(0.12, 0.02, -0.12) * p_temperature() + vec3f(0.05, -0.08, 0.05) * p_tint();
  let l = luma(c);
  c += (1.0 - smoothstep(0.0, 0.6, l)) * p_shadows() * 0.3 + smoothstep(0.4, 1.0, l) * p_highlights() * 0.3;
  c = (c - 0.5) * (1.0 + p_contrast()) + 0.5;
  c = pow(max(c, vec3f(0.0)), vec3f(1.0 / p_gamma()));
  let l2 = luma(c); let sat = max(c.r, max(c.g, c.b)) - min(c.r, min(c.g, c.b));
  c = mix(vec3f(l2), c, 1.0 + p_saturation() + p_vibrance() * (1.0 - clamp(sat, 0.0, 1.0)));
  return pre(vec4f(c, s.a));
}
