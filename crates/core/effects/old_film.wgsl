/*{"id": "old_film", "name": "Old film", "category": "Stylize", "type": "effect", "passes": 1, "hint": "for flashbacks", "params": [{"id": "amount", "name": "Amount", "type": "number", "default": 0.8, "min": 0, "max": 1, "step": 0.01, "unit": ""}, {"id": "scratches", "name": "Scratches", "type": "number", "default": 0.6, "min": 0, "max": 1, "step": 0.01, "unit": ""}, {"id": "flicker", "name": "Flicker", "type": "number", "default": 0.4, "min": 0, "max": 1, "step": 0.01, "unit": ""}, {"id": "sepia", "name": "Sepia", "type": "number", "default": 0.7, "min": 0, "max": 1, "step": 0.01, "unit": ""}]}*/
fn fx(uv: vec2f) -> vec4f {
  let f = floor(u.time * 18.0) + u.seed; let q = mirror(uv + (vec2f(hash(vec2f(f, 1.0)), hash(vec2f(f, 2.0))) - 0.5) * 0.004 * p_amount()); let o = src(q); let c = unpre(o).rgb; let l = luma(c);
  var g = mix(c, mix(vec3f(l), vec3f(l * 1.07 + 0.05, l * 0.93 + 0.03, l * 0.7), p_sepia()), p_amount()); g *= 1.0 - p_flicker() * 0.3 * hash(vec2f(f, 3.0));
  g += (hash(uv * u.res + f) - 0.5) * 0.16 * p_amount(); for (var i = 0; i < 3; i++) { let x = hash(vec2f(floor(f / 4.0), f32(i) + 5.0)); if (hash(vec2f(f, f32(i) + 9.0)) < p_scratches() * 0.6) { g += 0.35 * smoothstep(1.5, 0.0, abs(uv.x - x) * u.res.x / px()); } }
  let d = length(floor(uv * vec2f(28.0, 16.0)) + 0.5 - uv * vec2f(28.0, 16.0)); if (hash(floor(uv * vec2f(28.0, 16.0)) + f) > 1.0 - 0.012 * p_scratches()) { g *= smoothstep(0.08, 0.16, d); }
  let v = uv - 0.5; g *= 1.0 - dot(v, v) * 1.1 * p_amount(); return pre(vec4f(g, o.a));
}
