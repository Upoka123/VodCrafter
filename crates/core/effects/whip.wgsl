/*{"id": "whip", "name": "Whip pan", "category": "Transition", "type": "transition", "passes": 1, "hint": "", "params": [{"id": "direction", "name": "Direction", "type": "choice", "default": "left", "options": ["left", "right"]}]}*/
fn fx(uv: vec2f) -> vec4f {
  let p = u.progress; let s = select(1.0, -1.0, p_direction() > 0.5); let v = sin(p * PI); var acc = vec4f(0.0); let j = hash(uv * u.res) / 20.0;
  for (var i = 0; i < 20; i++) { let q = mirror(vec2f(uv.x + s * (p * 1.5 + (f32(i) / 20.0 + j - 0.5) * 0.5 * v) - s * step(0.5, p) * 1.5, uv.y)); acc += select(from_tex(q), to_tex(q), p >= 0.5); }
  return acc / 20.0;
}
