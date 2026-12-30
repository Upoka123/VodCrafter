/*{"id": "mask", "name": "Shape mask", "category": "Key & mask", "type": "effect", "passes": 1, "hint": "", "params": [{"id": "shape", "name": "Shape", "type": "choice", "default": "ellipse", "options": ["rectangle", "ellipse", "diamond"]}, {"id": "cx", "name": "Center X", "type": "number", "default": 0.5, "min": -0.5, "max": 1.5, "step": 0.01, "unit": ""}, {"id": "cy", "name": "Center Y", "type": "number", "default": 0.5, "min": -0.5, "max": 1.5, "step": 0.01, "unit": ""}, {"id": "w", "name": "Width", "type": "number", "default": 0.6, "min": 0, "max": 2, "step": 0.01, "unit": ""}, {"id": "h", "name": "Height", "type": "number", "default": 0.6, "min": 0, "max": 2, "step": 0.01, "unit": ""}, {"id": "angle", "name": "Rotation", "type": "number", "default": 0, "min": -180, "max": 180, "step": 1, "unit": "\u00b0"}, {"id": "feather", "name": "Feather", "type": "number", "default": 0.02, "min": 0, "max": 1, "step": 0.01, "unit": ""}, {"id": "radius", "name": "Corner radius", "type": "number", "default": 0, "min": 0, "max": 1, "step": 0.01, "unit": ""}, {"id": "invert", "name": "Invert", "type": "bool", "default": false}]}*/
fn fx(uv: vec2f) -> vec4f {
  let asp = length(u.m1.xy) / length(u.m0.xy);
  let q = rot((layer_uv(uv) - vec2f(p_cx(), p_cy())) * vec2f(asp, 1.0), -p_angle());
  let h = max(vec2f(p_w() * asp, p_h()) * 0.5, vec2f(1e-4)); var d: f32;
  if (p_shape() < 0.5) { let r = p_radius() * min(h.x, h.y); let e = abs(q) - h + r; d = length(max(e, vec2f(0.0))) + min(max(e.x, e.y), 0.0) - r; }
  else if (p_shape() < 1.5) { d = (length(q / h) - 1.0) * min(h.x, h.y); }
  else { d = (abs(q.x) / h.x + abs(q.y) / h.y - 1.0) * min(h.x, h.y); }
  let f = max(p_feather() * 0.5, length(u.m1.xy)); var a = 1.0 - smoothstep(-f, f, d);
  if (p_invert() > 0.5) { a = 1.0 - a; }
  return src(uv) * a;
}
