/*{"id": "shake", "name": "Camera shake", "category": "Motion", "type": "effect", "passes": 1, "hint": "", "params": [{"id": "amount", "name": "Amount", "type": "number", "default": 12, "min": 0, "max": 120, "step": 1, "unit": "px"}, {"id": "speed", "name": "Speed", "type": "number", "default": 12, "min": 1, "max": 40, "step": 1, "unit": ""}, {"id": "rotation", "name": "Rotation", "type": "number", "default": 0.6, "min": 0, "max": 10, "step": 0.1, "unit": "\u00b0"}]}*/
fn fx(uv: vec2f) -> vec4f {
  let t = u.time * p_speed(); let o = (vec2f(noise(vec2f(t, u.seed)), noise(vec2f(u.seed + 7.0, t))) - 0.5) * 2.0;
  let a = (noise(vec2f(t, u.seed + 19.0)) - 0.5) * 2.0 * p_rotation();
  let z = 1.0 + 2.0 * p_amount() / 1080.0 + abs(p_rotation()) * 0.012;
  let q = rot((uv - 0.5) * u.res, a) / z / u.res + 0.5 + o * p_amount() * px() / u.res;
  return src(mirror(q));
}
