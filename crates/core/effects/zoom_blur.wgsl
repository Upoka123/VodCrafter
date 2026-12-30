/*{"id": "zoom_blur", "name": "Zoom blur", "category": "Blur", "type": "effect", "passes": 1, "hint": "", "params": [{"id": "amount", "name": "Amount", "type": "number", "default": 0.2, "min": 0, "max": 1, "step": 0.01, "unit": ""}, {"id": "cx", "name": "Center X", "type": "number", "default": 0.5, "min": 0, "max": 1, "step": 0.01, "unit": ""}, {"id": "cy", "name": "Center Y", "type": "number", "default": 0.5, "min": 0, "max": 1, "step": 0.01, "unit": ""}]}*/
fn fx(uv: vec2f) -> vec4f {
  let c = vec2f(p_cx(), p_cy()); var acc = vec4f(0.0); let j = hash(uv * u.res) / 24.0;
  for (var i = 0; i < 24; i++) { acc += src(c + (uv - c) * (1.0 - p_amount() * (f32(i) / 24.0 + j) * 0.5)); }
  return acc / 24.0;
}
