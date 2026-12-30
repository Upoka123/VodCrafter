/*{"id": "posterize", "name": "Posterize", "category": "Color", "type": "effect", "passes": 1, "hint": "", "params": [{"id": "levels", "name": "Levels", "type": "number", "default": 6, "min": 2, "max": 32, "step": 1, "unit": ""}]}*/
fn fx(uv: vec2f) -> vec4f { let s = unpre(src(uv)); let n = max(p_levels(), 2.0) - 1.0; return pre(vec4f(round(s.rgb * n) / n, s.a)); }
