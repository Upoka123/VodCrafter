/*{"id": "stripes", "name": "Stripe sweep", "category": "Transition", "type": "transition", "passes": 1, "hint": "", "params": [{"id": "count", "name": "Stripes", "type": "number", "default": 9, "min": 2, "max": 60, "step": 1, "unit": ""}, {"id": "stagger", "name": "Stagger", "type": "number", "default": 0.5, "min": 0, "max": 1, "step": 0.01, "unit": ""}, {"id": "angle", "name": "Angle", "type": "number", "default": 0, "min": -180, "max": 180, "step": 1, "unit": "\u00b0"}, {"id": "reverse", "name": "Reverse order", "type": "bool", "default": false}]}*/
// Ported from EffectCraft (storytold/effectcraft), CC Line Sweep; MIT OR Apache-2.0. See THIRD_PARTY_NOTICES.md.
fn fx(uv: vec2f) -> vec4f {
  let a = radians(p_angle()); let q = rot((uv - 0.5) * u.res, -p_angle()) / vec2f(abs(u.res.x * cos(a)) + abs(u.res.y * sin(a)), abs(u.res.x * sin(a)) + abs(u.res.y * cos(a))) + 0.5;
  let c = floor(p_count()); var k = clamp(floor(q.y * c), 0.0, c - 1.0) / max(c - 1.0, 1.0); if (p_reverse() > 0.5) { k = 1.0 - k; }
  let s = p_stagger(); let t = clamp((u.progress * (1.0 + s) - k * s), 0.0, 1.0); let e = t * t * (3.0 - 2.0 * t);
  return mix(from_tex(uv), to_tex(uv), smoothstep(-0.5, 0.5, (e * 1.01 - 0.005 - q.x) * u.res.x));
}
