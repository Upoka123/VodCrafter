/*{"id": "crossfade", "name": "Crossfade", "category": "Transition", "type": "transition", "passes": 1, "hint": "", "params": []}*/
fn fx(uv: vec2f) -> vec4f { return mix(from_tex(uv), to_tex(uv), u.progress); }
