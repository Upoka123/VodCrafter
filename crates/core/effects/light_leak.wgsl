/*{"id": "light_leak", "name": "Light leak", "category": "Light", "type": "effect", "passes": 1, "hint": "", "params": [{"id": "amount", "name": "Amount", "type": "number", "default": 0.6, "min": 0, "max": 1.5, "step": 0.01, "unit": ""}, {"id": "speed", "name": "Speed", "type": "number", "default": 0.4, "min": 0, "max": 3, "step": 0.05, "unit": ""}, {"id": "color_a", "name": "Color A", "type": "color", "default": "#ff7a2e"}, {"id": "color_b", "name": "Color B", "type": "color", "default": "#ff3d81"}]}*/
fn fx(uv: vec2f) -> vec4f {
  let o = src(uv); let t = u.time * p_speed() + u.seed; let a = noise(vec2f(uv.y * 1.6 + t, t * 0.7)); let b = noise(vec2f(uv.y * 1.2 - t * 0.8, t * 0.5 + 9.0));
  let g = p_color_a().rgb * smoothstep(0.55 * a + 0.05, 0.0, uv.x) + p_color_b().rgb * smoothstep(1.0 - 0.5 * b, 1.05, uv.x); let l = clamp(g * p_amount(), vec3f(0.0), vec3f(1.0)); return vec4f((1.0 - (1.0 - min(o.rgb, vec3f(1.0))) * (1.0 - l)) * step(0.001, o.a), o.a);
}
