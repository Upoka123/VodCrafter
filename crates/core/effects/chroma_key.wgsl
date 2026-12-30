/*{"id": "chroma_key", "name": "Chroma key", "category": "Key & mask", "type": "effect", "passes": 1, "hint": "", "params": [{"id": "key", "name": "Key color", "type": "color", "default": "#00ff00"}, {"id": "similarity", "name": "Similarity", "type": "number", "default": 0.18, "min": 0, "max": 1, "step": 0.01, "unit": ""}, {"id": "smoothness", "name": "Smoothness", "type": "number", "default": 0.08, "min": 0, "max": 0.5, "step": 0.01, "unit": ""}, {"id": "spill", "name": "Spill removal", "type": "number", "default": 0.5, "min": 0, "max": 1, "step": 0.01, "unit": ""}]}*/
fn chroma(c: vec3f) -> vec2f { let y = luma(c); return vec2f((c.b - y) / 1.8556, (c.r - y) / 1.5748); }
fn fx(uv: vec2f) -> vec4f {
  let s = unpre(src(uv)); let k = chroma(p_key().rgb); let d = distance(chroma(s.rgb), k);
  let a = smoothstep(p_similarity(), p_similarity() + p_smoothness() + 0.001, d);
  let kd = normalize(k + vec2f(1e-5)); let sp = max(dot(chroma(s.rgb), kd), 0.0) * p_spill() * (1.0 - smoothstep(0.0, 0.5, d));
  let q = chroma(s.rgb) - kd * sp; let y = luma(s.rgb);
  let r = y + q.y * 1.5748; let b = y + q.x * 1.8556; let g = (y - 0.2126 * r - 0.0722 * b) / 0.7152;
  return pre(vec4f(vec3f(r, g, b), s.a * a));
}
