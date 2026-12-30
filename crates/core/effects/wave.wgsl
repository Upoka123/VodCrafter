/*{"id": "wave", "name": "Wave", "category": "Distort", "type": "effect", "passes": 1, "hint": "", "params": [{"id": "amplitude", "name": "Amplitude", "type": "number", "default": 12, "min": 0, "max": 120, "step": 1, "unit": "px"}, {"id": "wavelength", "name": "Wavelength", "type": "number", "default": 200, "min": 20, "max": 1000, "step": 1, "unit": "px"}, {"id": "speed", "name": "Speed", "type": "number", "default": 1, "min": -10, "max": 10, "step": 0.1, "unit": ""}, {"id": "vertical", "name": "Vertical", "type": "bool", "default": false}]}*/
fn fx(uv: vec2f) -> vec4f {
  let v = p_vertical() > 0.5; let x = select(uv.y * u.res.y, uv.x * u.res.x, v) / (p_wavelength() * px());
  let o = sin((x + u.time * p_speed()) * 2.0 * PI) * p_amplitude() * px(); return src(uv + select(vec2f(o, 0.0), vec2f(0.0, o), v) / u.res);
}
