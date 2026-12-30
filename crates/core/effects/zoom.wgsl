/*{"id": "zoom", "name": "Zoom through", "category": "Transition", "type": "transition", "passes": 1, "hint": "", "params": [{"id": "strength", "name": "Strength", "type": "number", "default": 1, "min": 0.2, "max": 3, "step": 0.01, "unit": ""}]}*/
fn fx(uv: vec2f) -> vec4f {
  let p = u.progress; var acc = vec4f(0.0); let s = p_strength(); let j = hash(uv * u.res) / 16.0;
  for (var i = 0; i < 16; i++) { let b = (f32(i) / 16.0 + j) * 0.15 * sin(p * PI) * s; let za = 1.0 / (1.0 + p * p * s * 2.0 + b); let zb = 1.0 + (1.0 - p) * (1.0 - p) * s * 0.6 - b;
    acc += mix(from_tex((uv - 0.5) * za + 0.5), to_tex(mirror((uv - 0.5) * zb + 0.5)), smoothstep(0.35, 0.65, p)); }
  return acc / 16.0;
}
