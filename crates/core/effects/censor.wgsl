/*{"id": "censor", "name": "Censor region", "category": "Blur", "type": "effect", "passes": 1, "hint": "Hides a name, chat or address", "params": [{"id": "cx", "name": "Center X", "type": "number", "default": 0.5, "min": 0, "max": 1, "step": 0.01, "unit": ""}, {"id": "cy", "name": "Center Y", "type": "number", "default": 0.5, "min": 0, "max": 1, "step": 0.01, "unit": ""}, {"id": "w", "name": "Width", "type": "number", "default": 0.25, "min": 0, "max": 1, "step": 0.01, "unit": ""}, {"id": "h", "name": "Height", "type": "number", "default": 0.15, "min": 0, "max": 1, "step": 0.01, "unit": ""}, {"id": "size", "name": "Block size", "type": "number", "default": 24, "min": 2, "max": 120, "step": 1, "unit": "px"}, {"id": "ellipse", "name": "Ellipse", "type": "bool", "default": false}]}*/
fn fx(uv: vec2f) -> vec4f {
  let q = (layer_uv(uv) - vec2f(p_cx(), p_cy())) / max(vec2f(p_w(), p_h()) * 0.5, vec2f(1e-4));
  let hit = select(max(abs(q.x), abs(q.y)), length(q), p_ellipse() > 0.5) < 1.0;
  if (!hit) { return src(uv); }
  let g = p_size() * px() / u.res; let c = (floor(uv / g) + 0.5) * g;
  return 0.25 * (src(c + g * 0.25) + src(c - g * 0.25) + src(c + vec2f(g.x, -g.y) * 0.25) + src(c + vec2f(-g.x, g.y) * 0.25));
}
