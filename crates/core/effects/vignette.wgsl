/*{"id": "vignette", "name": "Vignette", "category": "Light", "type": "effect", "passes": 1, "hint": "", "params": [{"id": "amount", "name": "Amount", "type": "number", "default": 0.5, "min": 0, "max": 1, "step": 0.01, "unit": ""}, {"id": "size", "name": "Size", "type": "number", "default": 0.75, "min": 0.1, "max": 1.5, "step": 0.01, "unit": ""}, {"id": "softness", "name": "Softness", "type": "number", "default": 0.5, "min": 0.01, "max": 1, "step": 0.01, "unit": ""}, {"id": "color", "name": "Color", "type": "color", "default": "#000000"}]}*/
fn fx(uv: vec2f) -> vec4f {
  let s = src(uv); let d = length((uv - 0.5) * vec2f(1.0, 0.85)) * 1.414;
  return vec4f(mix(s.rgb, p_color().rgb * s.a, smoothstep(p_size() - p_softness() * 0.5, p_size() + p_softness() * 0.5, d) * p_amount()), s.a);
}
