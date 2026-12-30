/*{"id": "jaws", "name": "Jaws", "category": "Transition", "type": "transition", "passes": 1, "hint": "the picture opens like teeth; loud, for jokes", "params": [{"id": "shape", "name": "Shape", "type": "choice", "default": "spikes", "options": ["spikes", "teeth", "blocks", "waves"]}, {"id": "width", "name": "Tooth width", "type": "number", "default": 160, "min": 20, "max": 800, "step": 5, "unit": "px"}, {"id": "height", "name": "Tooth height", "type": "number", "default": 90, "min": 0, "max": 400, "step": 5, "unit": "px"}, {"id": "angle", "name": "Angle", "type": "number", "default": 0, "min": -180, "max": 180, "step": 1, "unit": "\u00b0"}]}*/
// Ported from EffectCraft (storytold/effectcraft), CC Jaws; MIT OR Apache-2.0. See THIRD_PARTY_NOTICES.md.
fn fx(uv: vec2f) -> vec4f {
  let q = rot((uv - 0.5) * u.res, -p_angle()); let amp = p_height() * px() * 0.5 * smoothstep(0.0, 0.08, u.progress);
  let ph = fract(q.x / (p_width() * px())); let tri = 1.0 - 4.0 * abs(ph - 0.5); var f = amp * tri;
  if (p_shape() > 2.5) { f = amp * sin(ph * 2.0 * PI); } else if (p_shape() > 1.5) { f = select(-amp, amp, ph < 0.5); } else if (p_shape() > 0.5) { f = amp * clamp(tri * 2.0, -1.0, 1.0); }
  let reach = 0.5 * (abs(u.res.x * sin(radians(p_angle()))) + abs(u.res.y * cos(radians(p_angle())))) + amp;
  let d = reach * u.progress * u.progress; var v = 0.0;
  if (q.y + d < f) { v = q.y + d; } else if (q.y - d >= f) { v = q.y - d; } else { return to_tex(uv); }
  return over(from_tex(rot(vec2f(q.x, v), p_angle()) / u.res + 0.5), vec4f(0.0));
}
