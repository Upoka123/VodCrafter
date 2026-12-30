/*{"id": "pixelate", "name": "Pixelate", "category": "Distort", "type": "effect", "passes": 1, "hint": "", "params": [{"id": "size", "name": "Block size", "type": "number", "default": 16, "min": 1, "max": 200, "step": 1, "unit": "px"}]}*/
fn fx(uv: vec2f) -> vec4f { let g = max(p_size() * px(), 1.0) / u.res; return src((floor(uv / g) + 0.5) * g); }
