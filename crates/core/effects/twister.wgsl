/*{"id": "twister", "name": "Twister", "category": "Transition", "type": "transition", "passes": 1, "hint": "", "params": [{"id": "angle", "name": "Angle", "type": "number", "default": 0, "min": -180, "max": 180, "step": 1, "unit": "\u00b0"}, {"id": "shade", "name": "Shading", "type": "bool", "default": true}]}*/
// Ported from EffectCraft (storytold/effectcraft), CC Twister; MIT OR Apache-2.0. See THIRD_PARTY_NOTICES.md.
fn fx(uv: vec2f) -> vec4f {
  let q = rot((uv - 0.5) * u.res, -p_angle()); let half = 0.5 * (abs(u.res.x * cos(radians(p_angle()))) + abs(u.res.y * sin(radians(p_angle()))));
  let s = clamp(q.x / half * 0.5 + 0.5, 0.0, 1.0); let k = cos(PI * clamp(u.progress * 2.0 - s, 0.0, 1.0));
  if (abs(k) < 1e-3) { return vec4f(0.0, 0.0, 0.0, 1.0); }
  // The back is the new picture, mirrored so that it reads correctly once turned.
  let at = rot(vec2f(q.x, q.y / abs(k)), p_angle()) / u.res + 0.5; let l = mix(1.0, 0.35 + 0.65 * abs(k), p_shade());
  let o = select(to_tex(at), from_tex(at), k > 0.0) * inside(at);
  return over(vec4f(o.rgb * l, o.a), vec4f(0.0, 0.0, 0.0, 1.0));
}
