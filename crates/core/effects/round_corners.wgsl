/*{"id": "round_corners", "name": "Rounded corners", "category": "Key & mask", "type": "effect", "passes": 1, "hint": "Great for face-cam boxes", "params": [{"id": "radius", "name": "Radius", "type": "number", "default": 40, "min": 0, "max": 540, "step": 1, "unit": "px"}, {"id": "border", "name": "Border", "type": "number", "default": 0, "min": 0, "max": 40, "step": 0.5, "unit": "px"}, {"id": "color", "name": "Border color", "type": "color", "default": "#ffffff"}]}*/
fn fx(uv: vec2f) -> vec4f {
  let s = src(uv); let k = vec2f(1.0 / length(u.m0.xy), 1.0 / length(u.m1.xy));
  let lo = u.crop.xy; let hi = 1.0 - u.crop.zw; let c = (lo + hi) * 0.5; let h = (hi - lo) * 0.5 * k;
  let r = min(p_radius() * px(), min(h.x, h.y)); let e = abs((layer_uv(uv) - c) * k) - h + r;
  let d = length(max(e, vec2f(0.0))) + min(max(e.x, e.y), 0.0) - r; let a = clamp(0.5 - d, 0.0, 1.0);
  let bw = p_border() * px(); let m = clamp(d + bw + 0.5, 0.0, 1.0) * step(0.01, bw);
  return mix(s, vec4f(p_color().rgb, 1.0) * u.opacity, m) * a;
}
