/*{"id": "flash_cut", "name": "Flash", "category": "Transition", "type": "transition", "passes": 1, "hint": "", "params": [{"id": "color", "name": "Color", "type": "color", "default": "#ffffff"}]}*/
fn fx(uv: vec2f) -> vec4f { let p = u.progress; let k = select(pow(1.0 - (p - 0.3) / 0.7, 2.0), p / 0.3, p < 0.3); return mix(select(to_tex(uv), from_tex(uv), p < 0.3), p_color(), k); }
