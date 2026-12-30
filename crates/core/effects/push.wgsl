/*{"id": "push", "name": "Push", "category": "Transition", "type": "transition", "passes": 1, "hint": "", "params": [{"id": "direction", "name": "Direction", "type": "choice", "default": "left", "options": ["left", "right", "up", "down"]}, {"id": "blur", "name": "Motion blur", "type": "number", "default": 0.5, "min": 0, "max": 1, "step": 0.01, "unit": ""}]}*/
fn pic(q: vec2f) -> vec4f { let d = array<vec2f, 4>(vec2f(1.0, 0.0), vec2f(-1.0, 0.0), vec2f(0.0, 1.0), vec2f(0.0, -1.0))[i32(p_direction())]; let r = q - d; return from_tex(q) * inside(q) + to_tex(r) * inside(r); }
fn fx(uv: vec2f) -> vec4f {
  let d = array<vec2f, 4>(vec2f(1.0, 0.0), vec2f(-1.0, 0.0), vec2f(0.0, 1.0), vec2f(0.0, -1.0))[i32(p_direction())];
  let p = u.progress; let e = select(1.0 - pow(-2.0 * p + 2.0, 3.0) / 2.0, 4.0 * p * p * p, p < 0.5); let v = sin(p * PI) * p_blur() * 0.12; var acc = vec4f(0.0);
  for (var i = 0; i < 12; i++) { acc += pic(clamp(uv + d * (e + v * (f32(i) / 11.0 - 0.5)), min(vec2f(0.0), d), max(vec2f(1.0), 1.0 + d))); }
  return acc / 12.0;
}
