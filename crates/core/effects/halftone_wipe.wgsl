/*{"id": "halftone_wipe", "name": "Halftone dots", "category": "Transition", "type": "transition", "passes": 1, "hint": "", "params": [{"id": "size", "name": "Dot size", "type": "number", "default": 70, "min": 10, "max": 300, "step": 2, "unit": "px"}, {"id": "angle", "name": "Direction", "type": "number", "default": 25, "min": -180, "max": 180, "step": 1, "unit": "\u00b0"}]}*/
// Ported from FilmCraft (storytold/filmcraft), Halftone Wipe; MIT OR Apache-2.0. See THIRD_PARTY_NOTICES.md.
fn fx(uv: vec2f) -> vec4f {
  let s = p_size() * px(); let c = rot((uv - 0.5) * u.res, 45.0); let cell = floor(c / s) + 0.5; let at = rot(cell * s, -45.0) / u.res;
  let d = rot(at, -p_angle()).x / (abs(cos(radians(p_angle()))) + abs(sin(radians(p_angle())))) + 0.5;
  let r = clamp(u.progress * 1.8 - d * 0.8, 0.0, 1.0) * 0.75 * s; let x = length(c - cell * s) - r;
  return mix(from_tex(uv), to_tex(uv), 1.0 - smoothstep(-1.0, 1.0, x));
}
