/*{"id": "burn", "name": "Film burn", "category": "Transition", "type": "transition", "passes": 1, "hint": "", "params": [{"id": "color", "name": "Edge color", "type": "color", "default": "#ff6a1a"}, {"id": "scale", "name": "Scale", "type": "number", "default": 4, "min": 1, "max": 20, "step": 0.5, "unit": ""}]}*/
fn fx(uv: vec2f) -> vec4f {
  let q = uv * vec2f(u.res.x / u.res.y, 1.0) * p_scale() + u.seed; let h = noise(q) * 0.55 + noise(q * 2.3) * 0.3 + noise(q * 5.1) * 0.15; let d = h - (u.progress * 1.25 - 0.12);
  let a = from_tex(uv); let o = mix(to_tex(uv), a, step(0.0, d)); let e = exp(-abs(d) * 26.0) * smoothstep(0.0, 0.1, u.progress) * (1.0 - smoothstep(0.9, 1.0, u.progress));
  let dark = mix(1.0, 0.15, step(0.0, d) * exp(-d * 9.0) * smoothstep(0.0, 0.1, u.progress)); return vec4f(o.rgb * dark + (p_color().rgb + vec3f(0.6) * e) * e, max(o.a, e));
}
