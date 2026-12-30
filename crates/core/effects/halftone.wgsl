/*{"id": "halftone", "name": "Comic dots", "category": "Stylize", "type": "effect", "passes": 1, "hint": "", "params": [{"id": "size", "name": "Dot size", "type": "number", "default": 9, "min": 3, "max": 60, "step": 0.5, "unit": "px"}, {"id": "amount", "name": "Amount", "type": "number", "default": 0.8, "min": 0, "max": 1, "step": 0.01, "unit": ""}, {"id": "colors", "name": "Color steps", "type": "number", "default": 5, "min": 2, "max": 16, "step": 1, "unit": ""}]}*/
fn fx(uv: vec2f) -> vec4f {
  let o = src(uv); let c = unpre(o).rgb; let q = rot(uv * u.res / (p_size() * px()), 45.0); let d = length(fract(q) - 0.5); let l = luma(c); let dot_ = smoothstep(-0.08, 0.08, d - (1.0 - l) * 0.72);
  let k = floor(p_colors()) - 1.0; let flat_ = floor(c * k + 0.5) / k; let sat = mix(vec3f(luma(flat_)), flat_, 1.35); return pre(vec4f(mix(c, sat * mix(0.45, 1.05, dot_), p_amount()), o.a));
}
