/*{"id": "light_leak_cut", "name": "Light leak", "category": "Transition", "type": "transition", "passes": 1, "hint": "warm and soft, between places or days", "params": [{"id": "color", "name": "Color", "type": "color", "default": "#ff8a3c"}, {"id": "strength", "name": "Strength", "type": "number", "default": 1.2, "min": 0, "max": 3, "step": 0.01, "unit": ""}]}*/
fn fx(uv: vec2f) -> vec4f {
  let p = u.progress; let o = mix(from_tex(uv), to_tex(uv), smoothstep(0.35, 0.65, p + (noise(uv * 3.0 + u.seed) - 0.5) * 0.25)); let k = sin(PI * p) * p_strength();
  let x = uv.x + 0.25 * noise(vec2f(uv.y * 2.0, p * 3.0 + u.seed)) - (p * 1.8 - 0.4); let g = exp(-x * x * 7.0) + 0.5 * exp(-pow(x + 0.35, 2.0) * 22.0);
  let l = mix(p_color().rgb, vec3f(1.0, 0.95, 0.8), smoothstep(0.6, 1.3, g * k)) * g * k; return vec4f(1.0 - (1.0 - min(o.rgb, vec3f(1.0))) * (1.0 - clamp(l, vec3f(0.0), vec3f(1.0))), o.a);
}
