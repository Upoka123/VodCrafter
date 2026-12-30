/*{"id": "look", "name": "Film look", "category": "Color", "type": "effect", "passes": 1, "hint": "one-click grade for a whole clip", "params": [{"id": "look", "name": "Look", "type": "choice", "default": "teal_warm", "options": ["teal_warm", "night", "golden_dusk", "steel_blue", "hard_sun", "faded_print", "silver", "cross_process", "warm_negative", "hard_mono", "sepia", "cold_mono"]}, {"id": "amount", "name": "Amount", "type": "number", "default": 1, "min": 0, "max": 1, "step": 0.01, "unit": ""}]}*/
// Ported from FilmCraft (storytold/filmcraft), Color Grading Presets, with their values adapted to this shader; MIT OR Apache-2.0. See THIRD_PARTY_NOTICES.md.
// saturation, contrast, exposure, temperature
const BASE = array<vec4f, 12>(vec4f(1.1, 0.2, 0.0, 0.0), vec4f(0.7, 0.15, -0.9, -0.45), vec4f(1.15, 0.0, 0.0, 0.35), vec4f(0.8, 0.25, 0.0, -0.25), vec4f(1.12, 0.45, 0.0, 0.0), vec4f(0.85, -0.1, 0.0, 0.0), vec4f(0.45, 0.4, 0.05, 0.0), vec4f(1.05, 0.1, 0.0, 0.0), vec4f(1.0, 0.08, 0.05, 0.22), vec4f(0.0, 0.6, 0.0, 0.0), vec4f(0.0, 0.1, 0.0, 0.0), vec4f(0.0, 0.1, 0.0, 0.0));
const LOW = array<vec3f, 12>(vec3f(0.36, 0.52, 0.6), vec3f(0.4, 0.45, 0.62), vec3f(0.5), vec3f(0.47, 0.5, 0.54), vec3f(0.48), vec3f(0.6, 0.58, 0.58), vec3f(0.5), vec3f(0.5, 0.5, 0.6), vec3f(0.52, 0.5, 0.48), vec3f(0.44), vec3f(0.58, 0.5, 0.4), vec3f(0.42, 0.5, 0.58));
const HIGH = array<vec3f, 12>(vec3f(0.64, 0.53, 0.42), vec3f(0.5), vec3f(0.66, 0.55, 0.4), vec3f(0.5, 0.5, 0.52), vec3f(0.5), vec3f(0.5, 0.49, 0.46), vec3f(0.5), vec3f(0.54, 0.55, 0.38), vec3f(0.55, 0.51, 0.44), vec3f(0.5), vec3f(0.58, 0.52, 0.42), vec3f(0.46, 0.51, 0.56));
fn fx(uv: vec2f) -> vec4f {
  let o = src(uv); let a = unpre(o).rgb; let i = u32(p_look()); var bs = BASE; var lo = LOW; var hi = HIGH; let k = bs[i];
  var c = a * exp2(k.z); c *= vec3f(1.0 + 0.22 * k.w, 1.0, 1.0 - 0.28 * k.w); c = (c - 0.45) * (1.0 + k.y) + 0.45; let l = clamp(luma(c), 0.0, 1.0); c = mix(vec3f(l), c, k.x);
  c += (lo[i] - 0.5) * (1.0 - l) * (1.0 - l) * 0.75 + (hi[i] - 0.5) * l * 0.65; return pre(vec4f(mix(a, clamp(c, vec3f(0.0), vec3f(1.0)), p_amount()), o.a));
}
