fn yuv(uv: vec2f) -> vec4f {
  let y = (sample_sharp(uv).r - 16.0 / 255.0) * 1.164384;
  let c = textureSampleLevel(t1, samp, uv, 0.0).rg - vec2f(128.0 / 255.0);
  return vec4f(clamp(vec3f(y + 1.792741 * c.y, y - 0.213249 * c.x - 0.532909 * c.y, y + 2.112402 * c.x), vec3f(0.0), vec3f(1.0)), 1.0);
}
// Catmull-Rom when enlarging (keeps punch-ins crisp), 2x2 supersampling when shrinking a lot.
fn sample_sharp(uv: vec2f) -> vec4f {
  let size = vec2f(textureDimensions(t0));
  let texels = vec2f(length(u.m0.xy), length(u.m1.xy)) * size;
  if (max(texels.x, texels.y) > 1.5) {
    let d = 0.25 * texels / size;
    return 0.25 * (src(uv + d) + src(uv - d) + src(uv + vec2f(d.x, -d.y)) + src(uv + vec2f(-d.x, d.y)));
  }
  if (max(texels.x, texels.y) > 0.99) { return src(uv); }
  let p = uv * size; let c = floor(p - 0.5) + 0.5; let f = p - c;
  let w0 = f * (-0.5 + f * (1.0 - 0.5 * f)); let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
  let w2 = f * (0.5 + f * (2.0 - 1.5 * f)); let w3 = f * f * (-0.5 + 0.5 * f);
  let w12 = w1 + w2; let a = (c - 1.0) / size; let b = (c + w2 / w12) / size; let d = (c + 2.0) / size;
  var r = src(vec2f(b.x, b.y)) * w12.x * w12.y;
  var w = w12.x * w12.y;
  r += src(vec2f(b.x, a.y)) * w12.x * w0.y; w += w12.x * w0.y;
  r += src(vec2f(a.x, b.y)) * w0.x * w12.y; w += w0.x * w12.y;
  r += src(vec2f(d.x, b.y)) * w3.x * w12.y; w += w3.x * w12.y;
  r += src(vec2f(b.x, d.y)) * w12.x * w3.y; w += w12.x * w3.y;
  return clamp(r / w, vec4f(0.0), vec4f(1.0));
}
@fragment fn fs(v: V) -> @location(0) vec4f {
  let uv = layer_uv(v.uv);
  let du = length(u.m0.xy); let dv = length(u.m1.xy);
  let d = min(min((uv.x - u.crop.x) / du, (1.0 - u.crop.z - uv.x) / du), min((uv.y - u.crop.y) / dv, (1.0 - u.crop.w - uv.y) / dv));
  let cover = clamp(d + 0.5, 0.0, 1.0);
  if (cover <= 0.0) { return vec4f(0.0); }
  let q = clamp(uv, vec2f(0.0), vec2f(1.0));
  var c: vec4f;
  if (u.layer.z > 0.5) { c = yuv(q); } else { c = sample_sharp(q); c = vec4f(min(c.rgb, vec3f(c.a)), c.a); }
  return c * cover * u.opacity;
}
