/*{"id": "spin", "name": "Spin", "category": "Transition", "type": "transition", "passes": 1, "hint": "fast and energetic, for a change of place", "params": [{"id": "turns", "name": "Turns", "type": "number", "default": 0.5, "min": 0.1, "max": 3, "step": 0.05, "unit": ""}, {"id": "blur", "name": "Blur", "type": "number", "default": 0.6, "min": 0, "max": 1, "step": 0.01, "unit": ""}, {"id": "zoom", "name": "Zoom", "type": "number", "default": 0.35, "min": 0, "max": 1, "step": 0.01, "unit": ""}]}*/
// Ported from FilmCraft (storytold/filmcraft), Spin; MIT OR Apache-2.0. See THIRD_PARTY_NOTICES.md.
fn fx(uv: vec2f) -> vec4f {
  let p = u.progress; let first = p < 0.5; let asp = vec2f(u.res.x / u.res.y, 1.0); var acc = vec4f(0.0);
  for (var i = 0; i < 14; i++) {
    let t = clamp(p + (f32(i) / 13.0 - 0.5) * 0.14 * p_blur(), 0.0, 1.0); let e = select(1.0 - pow(2.0 - 2.0 * t, 3.0) / 2.0, 4.0 * t * t * t, t < 0.5);
    let ang = 360.0 * p_turns() * select(e - 1.0, e, first); let z = 1.0 + p_zoom() * sin(PI * t);
    let q = mirror(rot((uv - 0.5) * asp, -ang) / z / asp + 0.5); acc += select(to_tex(q), from_tex(q), first);
  }
  return acc / 14.0;
}
