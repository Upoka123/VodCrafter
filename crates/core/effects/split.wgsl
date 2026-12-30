/*{"id": "split", "name": "Split", "category": "Transition", "type": "transition", "passes": 1, "hint": "", "params": [{"id": "vertical", "name": "Up and down", "type": "bool", "default": false}, {"id": "gap", "name": "Shadow", "type": "number", "default": 0.5, "min": 0, "max": 1, "step": 0.01, "unit": ""}]}*/
// Ported from FilmCraft (storytold/filmcraft), Split; MIT OR Apache-2.0. See THIRD_PARTY_NOTICES.md.
fn fx(uv: vec2f) -> vec4f {
  let p = u.progress; let e = select(1.0 - pow(-2.0 * p + 2.0, 3.0) / 2.0, 4.0 * p * p * p, p < 0.5) * 0.5; let axis = select(vec2f(1.0, 0.0), vec2f(0.0, 1.0), p_vertical() > 0.5);
  let x = dot(uv, axis) - 0.5; if (abs(x) < e) { let sh = 1.0 - p_gap() * 0.7 * (1.0 - smoothstep(0.0, 0.08, e - abs(x))) * (1.0 - p); let o = to_tex(uv); return vec4f(o.rgb * sh, o.a); }
  return from_tex(uv - axis * e * sign(x));
}
