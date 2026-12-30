/*{"id": "mirror", "name": "Flip / mirror", "category": "Distort", "type": "effect", "passes": 1, "hint": "", "params": [{"id": "mode", "name": "Mode", "type": "choice", "default": "flip_h", "options": ["flip_h", "flip_v", "mirror_left", "mirror_top", "kaleido"]}]}*/
fn fx(uv: vec2f) -> vec4f {
  let m = i32(p_mode()); var q = uv;
  if (m == 0) { q.x = 1.0 - q.x; } else if (m == 1) { q.y = 1.0 - q.y; } else if (m == 2) { q.x = 0.5 - abs(q.x - 0.5); } else if (m == 3) { q.y = 0.5 - abs(q.y - 0.5); } else { q = 0.5 - abs(q - 0.5); }
  return src(q);
}
