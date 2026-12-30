fn soft(b: f32, s: f32) -> f32 {
  if (s <= 0.5) { return b - (1.0 - 2.0 * s) * b * (1.0 - b); }
  let d = select(sqrt(b), ((16.0 * b - 12.0) * b + 4.0) * b, b <= 0.25);
  return b + (2.0 * s - 1.0) * (d - b);
}
fn hard(b: vec3f, s: vec3f) -> vec3f { return select(1.0 - 2.0 * (1.0 - s) * (1.0 - b), 2.0 * s * b, b <= vec3f(0.5)); }
// t0 = backdrop, t1 = layer
@fragment fn fs(v: V) -> @location(0) vec4f {
  let b = src(v.uv); let l = orig(v.uv) * u.opacity; let s = unpre(l).rgb; let mode = i32(u.layer.w);
  var m = s;
  switch (mode) {
    case 1: { m = min(b.rgb + s, vec3f(1.0)); }
    case 2: { m = b.rgb * s; }
    case 3: { m = 1.0 - (1.0 - b.rgb) * (1.0 - s); }
    case 4: { m = hard(b.rgb, s); }
    case 5: { m = min(b.rgb, s); }
    case 6: { m = max(b.rgb, s); }
    case 7: { m = abs(b.rgb - s); }
    case 8: { m = vec3f(soft(b.r, s.r), soft(b.g, s.g), soft(b.b, s.b)); }
    default: {}
  }
  return vec4f(mix(b.rgb, m, l.a), max(b.a, l.a));
}
