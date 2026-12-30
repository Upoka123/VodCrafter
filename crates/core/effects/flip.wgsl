/*{"id": "flip", "name": "Card flip", "category": "Transition", "type": "transition", "passes": 1, "hint": "", "params": [{"id": "vertical", "name": "Around the horizontal axis", "type": "bool", "default": false}, {"id": "color", "name": "Background", "type": "color", "default": "#000000"}]}*/
// Ported from FilmCraft (storytold/filmcraft), Flip; MIT OR Apache-2.0. See THIRD_PARTY_NOTICES.md.
fn fx(uv: vec2f) -> vec4f {
  let p = u.progress; let e = p * p * (3.0 - 2.0 * p); let a = e * PI; let back = a > PI * 0.5; let t = select(a, a - PI, back); let v = p_vertical() > 0.5;
  // Ray through the pixel meets a card turning around its middle; the eye is two and a half heights away.
  var q = (uv - 0.5) * vec2f(u.res.x / u.res.y, 1.0) * (1.0 + 0.35 * sin(a)); if (v) { q = q.yx; }
  let z = 2.5; let k = z / (z * cos(t) - q.x * sin(t)); var h = vec2f(q.x * k, q.y * (z + q.x * k * sin(t)) / z); if (v) { h = h.yx; }
  let at = h / vec2f(u.res.x / u.res.y, 1.0) + 0.5; let o = select(from_tex(at), to_tex(at), back) * inside(at) * step(0.0, k);
  return over(vec4f(o.rgb * (0.45 + 0.55 * abs(cos(a))), o.a), vec4f(p_color().rgb, 1.0));
}
