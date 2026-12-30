/*{"id": "shadow", "name": "Drop shadow", "category": "Light", "type": "effect", "passes": 3, "hint": "", "params": [{"id": "color", "name": "Color", "type": "color", "default": "#000000"}, {"id": "opacity", "name": "Opacity", "type": "number", "default": 0.6, "min": 0, "max": 1, "step": 0.01, "unit": ""}, {"id": "x", "name": "Offset X", "type": "number", "default": 0, "min": -200, "max": 200, "step": 1, "unit": "px"}, {"id": "y", "name": "Offset Y", "type": "number", "default": 12, "min": -200, "max": 200, "step": 1, "unit": "px"}, {"id": "blur", "name": "Blur", "type": "number", "default": 24, "min": 0, "max": 150, "step": 1, "unit": "px"}]}*/
fn fx(uv: vec2f) -> vec4f {
  if (u.pass_i < 0.5) { return gauss(uv, vec2f(p_blur() * px() / u.res.x, 0.0)); }
  if (u.pass_i < 1.5) { return gauss(uv, vec2f(0.0, p_blur() * px() / u.res.y)); }
  let q = uv - vec2f(p_x(), p_y()) * px() / u.res; let a = src(q).a * inside(q) * p_opacity();
  return over(orig(uv), vec4f(p_color().rgb * a, a));
}
