/*{"id": "blur_fill", "name": "Blurred background fill", "category": "Key & mask", "type": "effect", "passes": 6, "hint": "Fills the bars around a smaller picture", "params": [{"id": "blur", "name": "Blur", "type": "number", "default": 60, "min": 0, "max": 200, "step": 1, "unit": "px"}, {"id": "dim", "name": "Dim", "type": "number", "default": 0.3, "min": 0, "max": 1, "step": 0.01, "unit": ""}, {"id": "zoom", "name": "Zoom", "type": "number", "default": 1.1, "min": 1, "max": 3, "step": 0.01, "unit": ""}]}*/
fn fx(uv: vec2f) -> vec4f {
  if (u.pass_i < 0.5) {
    let k = vec2f(1.0 / length(u.m0.xy), 1.0 / length(u.m1.xy)); let sz = k * (1.0 - u.crop.xy - u.crop.zw);
    let z = max(u.res.x / sz.x, u.res.y / sz.y) * p_zoom(); let mid = (u.crop.xy + 1.0 - u.crop.zw) * 0.5;
    let l = mid + (uv - 0.5) * u.res / z / k;
    let det = u.m0.x * u.m1.y - u.m0.y * u.m1.x; let q = l - vec2f(u.m0.z, u.m1.z);
    let p = vec2f(u.m1.y * q.x - u.m0.y * q.y, -u.m1.x * q.x + u.m0.x * q.y) / det;
    let c = src(p / u.res); return vec4f(unpre(c).rgb, 1.0);
  }
  if (u.pass_i < 4.5) { let h = i32(u.pass_i) % 2 == 1; return gauss(uv, select(vec2f(0.0, 1.0), vec2f(1.0, 0.0), h) * p_blur() * px() * select(0.4, 1.0, u.pass_i < 2.5) / u.res); }
  let b = src(uv); return over(orig(uv), vec4f(b.rgb * (1.0 - p_dim()), 1.0));
}
