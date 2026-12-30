/*{"id": "grade", "name": "Color grade (lift/gamma/gain)", "category": "Color", "type": "effect", "passes": 1, "hint": "", "params": [{"id": "lift", "name": "Shadows tint", "type": "color", "default": "#808080"}, {"id": "mid", "name": "Midtones tint", "type": "color", "default": "#808080"}, {"id": "gain", "name": "Highlights tint", "type": "color", "default": "#808080"}, {"id": "amount", "name": "Amount", "type": "number", "default": 1, "min": 0, "max": 2, "step": 0.01, "unit": ""}]}*/
fn fx(uv: vec2f) -> vec4f {
  let s = unpre(src(uv)); let l = luma(s.rgb);
  let sh = (1.0 - smoothstep(0.0, 0.5, l)); let hi = smoothstep(0.5, 1.0, l); let mi = 1.0 - sh - hi;
  let d = (p_lift().rgb - 0.5) * sh + (p_mid().rgb - 0.5) * mi + (p_gain().rgb - 0.5) * hi;
  return pre(vec4f(s.rgb + d * p_amount(), s.a));
}
