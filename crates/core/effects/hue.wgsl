/*{"id": "hue", "name": "Hue shift", "category": "Color", "type": "effect", "passes": 1, "hint": "", "params": [{"id": "shift", "name": "Shift", "type": "number", "default": 30, "min": -180, "max": 180, "step": 1, "unit": "\u00b0"}]}*/
fn fx(uv: vec2f) -> vec4f { let s = unpre(src(uv)); var h = hsv(s.rgb); h.x = fract(h.x + p_shift() / 360.0 + 1.0); return pre(vec4f(rgb(h), s.a)); }
