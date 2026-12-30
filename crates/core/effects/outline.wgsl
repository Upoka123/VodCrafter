/*{"id": "outline", "name": "Outline", "category": "Light", "type": "effect", "passes": 1, "hint": "", "params": [{"id": "color", "name": "Color", "type": "color", "default": "#ffffff"}, {"id": "width", "name": "Width", "type": "number", "default": 6, "min": 0, "max": 40, "step": 0.5, "unit": "px"}]}*/
fn fx(uv: vec2f) -> vec4f {
  let o = src(uv); var a = 0.0;
  for (var r = 1; r <= 3; r++) { for (var i = 0; i < 24; i++) {
    let t = f32(i) / 24.0 * 2.0 * PI; let q = uv + vec2f(cos(t), sin(t)) * p_width() * px() * f32(r) / 3.0 / u.res; a = max(a, src(q).a * inside(q));
  } }
  return over(o, vec4f(p_color().rgb * a, a));
}
