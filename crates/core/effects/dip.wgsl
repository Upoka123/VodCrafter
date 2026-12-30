/*{"id": "dip", "name": "Dip to color", "category": "Transition", "type": "transition", "passes": 1, "hint": "", "params": [{"id": "color", "name": "Color", "type": "color", "default": "#000000"}]}*/
fn fx(uv: vec2f) -> vec4f { let p = u.progress; let k = p_color(); return select(mix(k, to_tex(uv), p * 2.0 - 1.0), mix(from_tex(uv), k, p * 2.0), p < 0.5); }
