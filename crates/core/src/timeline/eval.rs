//! Pure evaluation of a clip at a point in time. `src/lib/eval.ts` mirrors this file for the live
//! preview; `golden.json` (written by the test below) keeps the two in lockstep.

use super::model::*;

pub fn ease(e: Ease, x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    match e {
        Ease::Linear => x,
        Ease::Hold => 0.0,
        Ease::In => x * x * x,
        Ease::Out => 1.0 - (1.0 - x).powi(3),
        Ease::InOut => {
            if x < 0.5 {
                4.0 * x * x * x
            } else {
                1.0 - (-2.0 * x + 2.0).powi(3) / 2.0
            }
        }
        Ease::Back => {
            let c1 = 1.70158;
            1.0 + (c1 + 1.0) * (x - 1.0).powi(3) + c1 * (x - 1.0).powi(2)
        }
    }
}

pub fn eval_keys(k: &[Keyframe], t: Us) -> f64 {
    let Some(first) = k.first() else { return 0.0 };
    if t <= first.t {
        return first.v;
    }
    for w in k.windows(2) {
        if t < w[1].t {
            let x = (t - w[0].t) as f64 / (w[1].t - w[0].t).max(1) as f64;
            return w[0].v + (w[1].v - w[0].v) * ease(w[0].e, x);
        }
    }
    k[k.len() - 1].v
}

impl Value {
    pub fn num(&self, t: Us) -> Option<f64> {
        match self {
            Value::Num(v) => Some(*v),
            Value::Bool(b) => Some(*b as u8 as f64),
            Value::Keyed { k } => Some(eval_keys(k, t)),
            Value::Str(_) => None,
        }
    }
}

impl Clip {
    pub fn prop(&self, id: &str, t: Us) -> f64 {
        self.props
            .get(id)
            .and_then(|v| v.num(t))
            .unwrap_or_else(|| prop_spec(id).map_or(0.0, |s| s.default))
    }

    pub fn constant_speed(&self) -> Option<f64> {
        match self.props.get("speed") {
            None => Some(1.0),
            Some(Value::Num(v)) => Some(v.max(0.05)),
            _ => None,
        }
    }

    /// Source time elapsed (µs) after `t` µs of clip time, integrating any speed ramp.
    pub fn source_offset(&self, t: Us) -> Us {
        if let Some(s) = self.constant_speed() {
            return (t as f64 * s).round() as Us;
        }
        let Some(Value::Keyed { k }) = self.props.get("speed") else { return t };
        let mut points: Vec<Us> = vec![0];
        points.extend(k.iter().map(|x| x.t).filter(|x| *x > 0 && *x < t));
        points.push(t);
        let mut total = 0.0;
        for w in points.windows(2) {
            // Simpson's rule; `b - 1` avoids stepping over a hold keyframe.
            let (a, b, n) = (w[0], w[1], 8);
            if b <= a {
                continue;
            }
            let h = (b - a) as f64 / n as f64;
            let mut acc = 0.0;
            for i in 0..=n {
                let at = if i == n { b - 1 } else { a + (h * i as f64) as Us };
                let weight = if i == 0 || i == n { 1.0 } else if i % 2 == 1 { 4.0 } else { 2.0 };
                acc += weight * eval_keys(k, at).max(0.05);
            }
            total += acc * h / 3.0;
        }
        total.round() as Us
    }

    /// Placement and opacity after properties and in/out animations.
    pub fn pose(&self, t: Us) -> Pose {
        let mut p = Pose {
            x: self.prop("x", t),
            y: self.prop("y", t),
            scale: self.prop("scale", t),
            rotation: self.prop("rotation", t),
            opacity: self.prop("opacity", t).clamp(0.0, 1.0),
        };
        if let Some(a) = &self.anim_in {
            if t < a.duration {
                p.animate(a.kind, t as f64 / a.duration.max(1) as f64);
            }
        }
        if let Some(a) = &self.anim_out {
            let left = self.duration - t;
            if left < a.duration {
                p.animate(a.kind, left as f64 / a.duration.max(1) as f64);
            }
        }
        p
    }

    /// Audio gain at `t`: volume automation times the clip fades.
    pub fn gain(&self, t: Us) -> f64 {
        if self.muted || self.disabled {
            return 0.0;
        }
        let mut g = self.prop("volume", t);
        if self.fade_in > 0 && t < self.fade_in {
            g *= t as f64 / self.fade_in as f64;
        }
        let left = self.duration - t;
        if self.fade_out > 0 && left < self.fade_out {
            g *= (left as f64 / self.fade_out as f64).max(0.0);
        }
        g
    }

    /// Discrete raster state of a text clip: which word is active, or how much is revealed.
    /// The rasteriser caches one bitmap per state.
    pub fn text_state(&self, t: Us) -> i32 {
        let Source::Text { text, style, words } = &self.source else { return -1 };
        match style.reveal {
            Reveal::None => -1,
            Reveal::Typewriter => {
                let n = text.chars().count() as f64;
                let span = (self.duration as f64 * 0.6).min(n * 45_000.0).max(1.0);
                ((t as f64 / span * n).ceil() as i32).clamp(0, n as i32)
            }
            _ => words.iter().rposition(|w| w.t <= t).map_or(-1, |i| i as i32),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct Pose {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    pub rotation: f64,
    pub opacity: f64,
}

impl Pose {
    fn animate(&mut self, kind: AnimKind, x: f64) {
        let e = ease(Ease::Out, x);
        self.opacity *= e;
        match kind {
            AnimKind::Fade => {}
            AnimKind::Pop => self.scale *= 0.6 + 0.4 * ease(Ease::Back, x),
            AnimKind::SlideUp => self.y += 0.08 * (1.0 - e),
            AnimKind::SlideDown => self.y -= 0.08 * (1.0 - e),
            AnimKind::SlideLeft => self.x += 0.08 * (1.0 - e),
            AnimKind::SlideRight => self.x -= 0.08 * (1.0 - e),
            AnimKind::Zoom => self.scale *= 1.0 + 0.5 * (1.0 - e),
            AnimKind::Spin => self.rotation -= 90.0 * (1.0 - e),
        }
    }
}

/// Affine map from canvas pixels to layer uv, as two rows `[a, b, c]`: `u = a*x + b*y + c`.
/// `base` is the layer size in canvas pixels at scale 1.
pub fn inverse_transform(canvas: (f64, f64), base: (f64, f64), p: &Pose) -> ([f64; 3], [f64; 3]) {
    let (w, h) = ((base.0 * p.scale).max(1e-6), (base.1 * p.scale).max(1e-6));
    let (cx, cy) = (canvas.0 * (0.5 + p.x), canvas.1 * (0.5 + p.y));
    let (s, c) = p.rotation.to_radians().sin_cos();
    (
        [c / w, s / w, 0.5 - (c * cx + s * cy) / w],
        [-s / h, c / h, 0.5 - (-s * cx + c * cy) / h],
    )
}

pub fn fitted_size(canvas: (f64, f64), src: (f64, f64), fit: Fit) -> (f64, f64) {
    let (sx, sy) = (canvas.0 / src.0.max(1.0), canvas.1 / src.1.max(1.0));
    let s = match fit {
        Fit::Contain => sx.min(sy),
        Fit::Cover => sx.max(sy),
        Fit::Stretch => return canvas,
    };
    (src.0 * s, src.1 * s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyframes_and_ramps() {
        let mut c = Clip::new(Source::Solid { color: "#fff".into() }, 0, 4 * SEC);
        c.set("speed", vec![kf(0, 1.0, Ease::Linear), kf(2 * SEC, 3.0, Ease::Linear)]);
        // average speed 2 over 2s, then 3x for 1s
        assert!((c.source_offset(2 * SEC) - 4 * SEC).abs() < 50);
        assert!((c.source_offset(3 * SEC) - 7 * SEC).abs() < 50);
        c.set("scale", vec![kf(0, 1.0, Ease::Hold), kf(SEC, 2.0, Ease::Linear)]);
        assert_eq!(c.prop("scale", SEC - 1), 1.0);
        assert_eq!(c.prop("scale", SEC), 2.0);
    }

    #[test]
    fn transform_maps_centre_and_corners() {
        let p = Pose { x: 0.0, y: 0.0, scale: 1.0, rotation: 0.0, opacity: 1.0 };
        let (u, v) = inverse_transform((1920.0, 1080.0), (1920.0, 1080.0), &p);
        let at = |x: f64, y: f64| (u[0] * x + u[1] * y + u[2], v[0] * x + v[1] * y + v[2]);
        assert_eq!(at(960.0, 540.0), (0.5, 0.5));
        assert!(at(0.0, 0.0).0.abs() < 1e-9 && (at(1920.0, 1080.0).1 - 1.0).abs() < 1e-9);
    }

    /// Writes reference values that the TypeScript evaluator is tested against.
    #[test]
    fn write_golden_vectors() {
        let mut c = Clip::new(
            Source::Text {
                text: "hello there world".into(),
                style: TextStyle { reveal: Reveal::Highlight, ..Default::default() },
                words: vec![
                    Word { t: 100_000, d: 300_000, text: "hello".into() },
                    Word { t: 500_000, d: 300_000, text: "there".into() },
                    Word { t: 1_200_000, d: 300_000, text: "world".into() },
                ],
            },
            0,
            3 * SEC,
        );
        c.id = "golden".into();
        c.fade_in = 400_000;
        c.fade_out = 700_000;
        c.anim_in = Some(Anim { kind: AnimKind::Pop, duration: 350_000 });
        c.anim_out = Some(Anim { kind: AnimKind::SlideDown, duration: 500_000 });
        c.set("x", vec![kf(0, -0.5, Ease::InOut), kf(SEC, 0.25, Ease::Back), kf(2 * SEC, 0.0, Ease::Linear)]);
        c.set("speed", vec![kf(200_000, 1.0, Ease::In), kf(1_400_000, 4.0, Ease::Hold), kf(2 * SEC, 0.5, Ease::Out)]);
        c.set("volume", 0.8);
        c.set("rotation", 30.0);
        let samples: Vec<_> = (0..=30)
            .map(|i| {
                let t = i * 100_000;
                let pose = c.pose(t);
                let m = inverse_transform((1920.0, 1080.0), fitted_size((1920.0, 1080.0), (800.0, 600.0), Fit::Cover), &pose);
                serde_json::json!({"t": t, "pose": pose, "gain": c.gain(t), "source": c.source_offset(t), "text_state": c.text_state(t), "m": [m.0, m.1]})
            })
            .collect();
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../src/lib/golden.json");
        if let Some(dir) = std::path::Path::new(path).parent() {
            std::fs::create_dir_all(dir).unwrap();
        }
        let doc = serde_json::json!({"clip": c, "samples": samples});
        std::fs::write(path, serde_json::to_string_pretty(&doc).unwrap()).unwrap();
    }
}
