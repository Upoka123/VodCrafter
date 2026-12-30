/*{"id": "confetti", "name": "Confetti", "category": "Light", "type": "effect", "passes": 1, "hint": "falls over the picture; for a win", "params": [{"id": "amount", "name": "Amount", "type": "number", "default": 0.6, "min": 0, "max": 1, "step": 0.01, "unit": ""}, {"id": "size", "name": "Size", "type": "number", "default": 22, "min": 6, "max": 80, "step": 1, "unit": "px"}, {"id": "speed", "name": "Speed", "type": "number", "default": 1, "min": 0.1, "max": 4, "step": 0.1, "unit": ""}]}*/
fn fx(uv: vec2f) -> vec4f {
  var o = src(uv); let asp = u.res.x / u.res.y;
  for (var l = 0; l < 4; l++) {
    let f = f32(l); let s = (3.2 + f * 1.2) * 22.0 / p_size(); var q = vec2f(uv.x * asp, uv.y) * s; q.y -= u.time * p_speed() * (2.6 - f * 0.35); q.x += sin(u.time * 1.3 + f * 2.0 + q.y * 0.4) * 0.35;
    let i = floor(q); let h = hash(i + f * 31.7 + u.seed); if (h > p_amount()) { continue; }
    let g = hash(i + 9.1 + f); let a = rot(fract(q) - 0.5 - (vec2f(g, hash(i + 4.4)) - 0.5) * 0.4, u.time * (90.0 + 260.0 * g) + 360.0 * g); let turn = abs(cos(u.time * (3.0 + 5.0 * g) + g * 6.0)) * 0.9 + 0.1;
    let k = smoothstep(0.02, -0.02, max(abs(a.x) - 0.17, abs(a.y) - 0.1 * turn)); let c = rgb(vec3f(hash(i + 2.7), 0.75, 1.0)) * (0.6 + 0.4 * turn); o = over(vec4f(c * k, k), o);
  }
  return o;
}
