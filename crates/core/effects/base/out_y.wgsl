@fragment fn fs(v: V) -> @location(0) vec4f { return vec4f(16.0 / 255.0 + luma(src(v.uv).rgb) * 219.0 / 255.0, 0.0, 0.0, 1.0); }
