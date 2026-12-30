/*{"id": "mono", "name": "Black & white", "category": "Color", "type": "effect", "passes": 1, "hint": "", "params": [{"id": "amount", "name": "Amount", "type": "number", "default": 1, "min": 0, "max": 1, "step": 0.01, "unit": ""}]}*/
fn fx(uv: vec2f) -> vec4f { let s = src(uv); return vec4f(mix(s.rgb, vec3f(luma(s.rgb)), p_amount()), s.a); }
