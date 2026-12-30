/*{"id": "glitch", "name": "Glitch", "category": "Distort", "type": "effect", "passes": 1, "hint": "", "params": [{"id": "amount", "name": "Amount", "type": "number", "default": 0.5, "min": 0, "max": 1, "step": 0.01, "unit": ""}, {"id": "speed", "name": "Speed", "type": "number", "default": 12, "min": 1, "max": 40, "step": 1, "unit": ""}, {"id": "blocks", "name": "Block size", "type": "number", "default": 40, "min": 4, "max": 200, "step": 1, "unit": "px"}]}*/
fn fx(uv: vec2f) -> vec4f {
  let t = floor(u.time * p_speed()); let row = floor(uv.y * u.res.y / (p_blocks() * px()));
  let on = step(1.0 - p_amount() * 0.6, hash(vec2f(row + u.seed, t))); let dx = (hash(vec2f(t, row)) - 0.5) * 0.15 * p_amount() * on;
  let k = 0.008 * p_amount() * (0.3 + on); let q = vec2f(uv.x + dx, uv.y); let g = src(mirror(q));
  return vec4f(src(mirror(q + vec2f(k, 0.0))).r, g.g, src(mirror(q - vec2f(k, 0.0))).b, g.a);
}
