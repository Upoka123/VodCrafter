@fragment fn fs(v: V) -> @location(0) vec4f {
  let c = src(v.uv).rgb; let y = luma(c);
  return vec4f(128.0 / 255.0 + (c.b - y) / 1.8556 * 224.0 / 255.0, 128.0 / 255.0 + (c.r - y) / 1.5748 * 224.0 / 255.0, 0.0, 1.0);
}
