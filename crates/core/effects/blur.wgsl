/*{"id": "blur", "name": "Gaussian blur", "category": "Blur", "type": "effect", "passes": 4, "hint": "", "params": [{"id": "radius", "name": "Radius", "type": "number", "default": 20, "min": 0, "max": 200, "step": 1, "unit": "px"}]}*/
fn fx(uv: vec2f) -> vec4f {
  let i = u.pass_i; let k = select(0.35, 1.0, i < 2.0);
  let d = select(vec2f(0.0, 1.0), vec2f(1.0, 0.0), i32(i) % 2 == 0);
  return gauss(uv, d * p_radius() * px() * k / u.res);
}
