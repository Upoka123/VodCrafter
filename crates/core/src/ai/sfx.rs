//! A small set of synthesized sound effects, free of any licence questions.

use crate::app::App;
use crate::error::Result;
use crate::media::{self, Media};
use std::f64::consts::{PI, TAU};

/// Name, group, what it suits.
pub const SOUNDS: &[(&str, &str, &str)] = &[
    ("whoosh", "Movement", "Zooms and quick cuts"),
    ("whoosh_fast", "Movement", "A very short swipe"),
    ("whoosh_deep", "Movement", "Slow, heavy movement"),
    ("swish", "Movement", "Text or pictures flying in"),
    ("reverse", "Movement", "Swells into a cut"),
    ("tape_stop", "Movement", "Everything grinds to a halt"),
    ("scratch", "Movement", "Wait, what?"),
    ("impact", "Hits", "A strong moment"),
    ("boom", "Hits", "Deep and long, for reveals"),
    ("slam", "Hits", "Large titles landing"),
    ("punch", "Hits", "Short and dry"),
    ("glitch", "Hits", "Digital break-up"),
    ("riser", "Tension", "Builds up to a cut"),
    ("riser_long", "Tension", "Four seconds of rising tension"),
    ("drone", "Tension", "Uneasy silence"),
    ("heartbeat", "Tension", "Nervous waiting"),
    ("clock", "Tension", "Time is running out"),
    ("pop", "Funny", "Small things appearing"),
    ("boing", "Funny", "Something bounces"),
    ("bonk", "Funny", "A knock on the head"),
    ("slide_up", "Funny", "Rising whistle"),
    ("slide_down", "Funny", "Falling whistle"),
    ("fail", "Funny", "Four sad notes"),
    ("rimshot", "Funny", "After a joke"),
    ("crickets", "Funny", "Nobody laughs"),
    ("ding", "Signals", "A correct answer or a good idea"),
    ("coin", "Signals", "Money and points"),
    ("level_up", "Signals", "A win"),
    ("notify", "Signals", "A message arrives"),
    ("buzzer", "Signals", "Wrong"),
    ("click", "Signals", "A mouse click"),
    ("shutter", "Signals", "A photo or a freeze frame"),
    ("typing", "Signals", "Text being typed"),
];
pub const NAMES: &[&str] = &{
    let mut n = [""; SOUNDS.len()];
    let mut i = 0;
    while i < n.len() {
        n[i] = SOUNDS[i].0;
        i += 1;
    }
    n
};
const RATE: f64 = 48_000.0;

/// Adds simple voices into one buffer.
struct Synth {
    out: Vec<f64>,
    seed: u64,
}

impl Synth {
    fn new(seconds: f64) -> Synth {
        Synth { out: vec![0.0; (seconds * RATE) as usize], seed: 0x2545_f491_4f6c_dd1d }
    }

    /// `f` gets the time since `at` and returns pitch in Hz and loudness; `shape` turns the phase into a wave.
    fn wave(&mut self, at: f64, len: f64, shape: fn(f64) -> f64, f: impl Fn(f64) -> (f64, f64)) -> &mut Self {
        let mut phase = 0.0;
        for i in 0..(len * RATE) as usize {
            let t = i as f64 / RATE;
            let (hz, a) = f(t);
            phase = (phase + hz / RATE) % 1.0;
            if let Some(o) = self.out.get_mut((at * RATE) as usize + i) {
                // Short ramps at both ends keep voices from clicking.
                *o += shape(phase) * a * (t * 400.0).min(1.0) * ((len - t) * 200.0).min(1.0);
            }
        }
        self
    }

    /// Noise through a band-pass; `f` returns its centre in Hz, its damping and the loudness.
    fn noise(&mut self, at: f64, len: f64, f: impl Fn(f64) -> (f64, f64, f64)) -> &mut Self {
        let (mut low, mut band) = (0.0, 0.0);
        for i in 0..(len * RATE) as usize {
            self.seed ^= self.seed << 13;
            self.seed ^= self.seed >> 7;
            self.seed ^= self.seed << 17;
            let n = self.seed as f64 / u64::MAX as f64 * 2.0 - 1.0;
            let t = i as f64 / RATE;
            let (hz, q, a) = f(t);
            let k = 2.0 * (PI * hz.min(7500.0) / RATE).sin();
            low += k * band;
            let high = n - low - q * band;
            band += k * high;
            if let Some(o) = self.out.get_mut((at * RATE) as usize + i) {
                *o += band * a * ((len - t) * 200.0).min(1.0);
            }
        }
        self
    }

    /// The same level for all, without clipping.
    fn done(&mut self, peak: f64) -> Vec<f64> {
        let max = self.out.iter().fold(1e-9f64, |a, b| a.max(b.abs()));
        self.out.iter().map(|x| (x / max * 1.15).tanh() / 1.15f64.tanh() * peak).collect()
    }
}

fn sine(p: f64) -> f64 {
    (p * TAU).sin()
}
fn square(p: f64) -> f64 {
    // Rounded edges sound less harsh.
    (sine(p) * 6.0).tanh()
}
fn saw(p: f64) -> f64 {
    (1..=7).map(|n| sine(p * n as f64) / n as f64).sum::<f64>() * 0.6
}
/// Rises to 1 at the middle of `len` and falls again.
fn hill(t: f64, len: f64) -> f64 {
    (t / len * PI).sin().max(0.0)
}

fn sample(name: &str) -> Vec<f64> {
    let whoosh = |len: f64, base: f64, span: f64| Synth::new(len).noise(0.0, len, |t| (base + span * hill(t, len), 0.7, hill(t, len).powi(2))).done(0.6);
    let bell = |s: &mut Synth, at: f64, hz: f64, fall: f64, a: f64| {
        for (m, v) in [(1.0, 1.0), (2.76, 0.35), (5.4, 0.15)] {
            s.wave(at, 6.0 / fall, sine, |t| (hz * m, a * v * (-t * fall * m.sqrt()).exp()));
        }
    };
    match name {
        "whoosh" => whoosh(0.55, 400.0, 3200.0),
        "whoosh_fast" => whoosh(0.26, 900.0, 5200.0),
        "whoosh_deep" => whoosh(1.1, 120.0, 900.0),
        "swish" => Synth::new(0.34).noise(0.0, 0.34, |t| (1500.0 + 14000.0 * t, 0.35, hill(t, 0.34).powi(3))).done(0.5),
        "reverse" => Synth::new(1.3).noise(0.0, 1.3, |t| (5200.0, 1.2, (t / 1.3).powi(4))).noise(0.0, 1.3, |t| (900.0, 0.8, (t / 1.3).powi(5) * 0.7)).done(0.7),
        "tape_stop" => Synth::new(1.0).wave(0.0, 1.0, saw, |t| (330.0 * (1.0 - t).powf(1.6), (1.0 - t).sqrt() * 0.6)).wave(0.0, 1.0, saw, |t| (220.0 * (1.0 - t).powf(1.6), (1.0 - t).sqrt() * 0.6)).done(0.6),
        "scratch" => Synth::new(0.55)
            .noise(0.0, 0.2, |t| (700.0 + 9000.0 * hill(t, 0.2), 0.25, hill(t, 0.2)))
            .wave(0.0, 0.2, saw, |t| (160.0 + 900.0 * hill(t, 0.2), 0.5 * hill(t, 0.2)))
            .noise(0.24, 0.28, |t| (5200.0 - 15000.0 * t, 0.25, hill(t, 0.28)))
            .wave(0.24, 0.28, saw, |t| (900.0 - 2700.0 * t, 0.5 * hill(t, 0.28)))
            .done(0.7),
        "impact" => Synth::new(1.1).wave(0.0, 1.1, sine, |t| (45.0 + 110.0 * (-t * 22.0).exp(), (-t * 5.0).exp())).noise(0.0, 0.3, |t| (1800.0, 0.9, (-t * 45.0).exp() * 0.5)).done(0.9),
        "boom" => Synth::new(2.6).wave(0.0, 2.6, sine, |t| (34.0 + 70.0 * (-t * 9.0).exp(), (-t * 1.7).exp())).noise(0.0, 2.2, |t| (160.0, 0.8, (-t * 2.6).exp() * 0.5)).done(0.95),
        "slam" => Synth::new(0.9).wave(0.0, 0.7, sine, |t| (52.0 + 160.0 * (-t * 30.0).exp(), (-t * 7.0).exp())).noise(0.0, 0.8, |t| (420.0 + 2600.0 * (-t * 20.0).exp(), 0.6, (-t * 9.0).exp() * 0.8)).done(0.95),
        "punch" => Synth::new(0.22).wave(0.0, 0.2, sine, |t| (70.0 + 200.0 * (-t * 45.0).exp(), (-t * 18.0).exp())).noise(0.0, 0.12, |t| (900.0, 0.7, (-t * 40.0).exp() * 0.8)).done(0.9),
        "glitch" => {
            let mut s = Synth::new(0.6);
            for (i, hz) in [880.0, 140.0, 2300.0, 60.0, 1320.0, 3100.0, 220.0, 95.0].into_iter().enumerate() {
                let at = i as f64 * 0.07;
                s.wave(at, if i % 3 == 0 { 0.03 } else { 0.055 }, square, |t| (hz * (1.0 + 6.0 * t), 0.5));
                s.noise(at + 0.03, 0.03, |_| (hz * 2.0, 0.4, 0.6));
            }
            s.done(0.6)
        }
        "riser" | "riser_long" => {
            let len = if name == "riser" { 1.6 } else { 4.0 };
            Synth::new(len)
                .noise(0.0, len, |t| (500.0 + 5000.0 * (t / len).powi(2), 0.5, (t / len).powi(2)))
                .wave(0.0, len, saw, |t| (110.0 + 440.0 * (t / len).powi(2), 0.35 * (t / len).powi(2)))
                .wave(0.0, len, saw, |t| (111.5 + 446.0 * (t / len).powi(2), 0.35 * (t / len).powi(2)))
                .done(0.75)
        }
        "drone" => {
            let env = |t: f64| (t * 1.2).min(1.0) * ((6.0 - t) * 0.7).min(1.0);
            Synth::new(6.0).wave(0.0, 6.0, saw, |t| (55.0, 0.5 * env(t))).wave(0.0, 6.0, saw, |t| (58.3, 0.4 * env(t) * (0.7 + 0.3 * (t * 1.7).sin()))).noise(0.0, 6.0, |t| (300.0 + 120.0 * (t * 0.9).sin(), 0.3, 0.12 * env(t))).done(0.6)
        }
        "heartbeat" => {
            let mut s = Synth::new(3.4);
            for i in 0..4 {
                for (d, a) in [(0.0, 1.0), (0.24, 0.65)] {
                    s.wave(i as f64 * 0.85 + d, 0.22, sine, |t| (42.0 + 40.0 * (-t * 30.0).exp(), a * (-t * 14.0).exp()));
                }
            }
            s.done(0.95)
        }
        "clock" => {
            let mut s = Synth::new(4.0);
            for i in 0..8 {
                let hz = if i % 2 == 0 { 2600.0 } else { 1900.0 };
                s.noise(i as f64 * 0.5, 0.05, |t| (hz, 0.12, (-t * 90.0).exp()));
            }
            s.done(0.6)
        }
        "pop" => Synth::new(0.14).wave(0.0, 0.14, sine, |t| (420.0 + 900.0 * (-t * 60.0).exp(), (-t * 38.0).exp())).done(0.7),
        "boing" => Synth::new(0.8).wave(0.0, 0.8, saw, |t| (150.0 + 90.0 * (t * 0.8) + 55.0 * (t * 62.0).sin() * (-t * 3.0).exp(), (-t * 4.5).exp())).done(0.7),
        "bonk" => Synth::new(0.3).wave(0.0, 0.3, sine, |t| (330.0 + 240.0 * (-t * 50.0).exp(), (-t * 20.0).exp())).wave(0.0, 0.2, sine, |t| (890.0, 0.4 * (-t * 34.0).exp())).done(0.8),
        "slide_up" => Synth::new(0.7).wave(0.0, 0.7, sine, |t| (420.0 + 1500.0 * (t / 0.7).powf(1.4) + 14.0 * (t * 40.0).sin(), 0.6)).done(0.5),
        "slide_down" => Synth::new(0.9).wave(0.0, 0.9, sine, |t| (1700.0 - 1350.0 * (t / 0.9).powf(0.8) + 14.0 * (t * 40.0).sin(), 0.6 * (1.0 - t * 0.6))).done(0.5),
        "fail" => {
            let mut s = Synth::new(2.7);
            for (i, hz) in [293.7, 277.2, 261.6, 246.9].into_iter().enumerate() {
                let len = if i == 3 { 1.3 } else { 0.4 };
                s.wave(i as f64 * 0.45, len, saw, |t| (hz * (1.0 + if i == 3 { 0.03 * (t * 32.0).sin() - 0.03 * t } else { 0.0 }), 0.7 * (t * 25.0).min(1.0) * (1.0 - t / len * 0.6)));
            }
            s.done(0.6)
        }
        "rimshot" => {
            let mut s = Synth::new(1.5);
            for at in [0.0, 0.16] {
                s.wave(at, 0.16, sine, |t| (190.0 + 120.0 * (-t * 40.0).exp(), (-t * 22.0).exp())).noise(at, 0.14, |t| (2200.0, 0.9, 0.6 * (-t * 30.0).exp()));
            }
            s.wave(0.42, 0.25, sine, |t| (60.0 + 60.0 * (-t * 30.0).exp(), (-t * 14.0).exp())).noise(0.42, 1.05, |t| (6800.0, 0.9, 0.9 * (-t * 4.5).exp())).done(0.8)
        }
        "crickets" => {
            let mut s = Synth::new(3.6);
            for i in 0..4 {
                for k in 0..4 {
                    s.wave(i as f64 * 0.9 + k as f64 * 0.075, 0.055, sine, |t| (4300.0, 0.6 * hill(t, 0.055) * (0.5 + 0.5 * (t * 900.0).sin())));
                }
            }
            s.done(0.35)
        }
        "ding" => {
            let mut s = Synth::new(1.6);
            bell(&mut s, 0.0, 1318.5, 4.0, 1.0);
            s.done(0.6)
        }
        "coin" => Synth::new(0.7).wave(0.0, 0.08, square, |_| (987.8, 0.5)).wave(0.08, 0.6, square, |t| (1318.5, 0.5 * (-t * 6.0).exp())).done(0.4),
        "level_up" => {
            let mut s = Synth::new(1.4);
            for (i, hz) in [523.3, 659.3, 784.0, 1046.5].into_iter().enumerate() {
                s.wave(i as f64 * 0.1, if i == 3 { 0.9 } else { 0.12 }, square, |t| (hz, 0.4 * (-t * 3.5).exp()));
                bell(&mut s, i as f64 * 0.1, hz * 2.0, 7.0, 0.25);
            }
            s.done(0.45)
        }
        "notify" => {
            let mut s = Synth::new(1.2);
            bell(&mut s, 0.0, 880.0, 7.0, 0.9);
            bell(&mut s, 0.13, 1174.7, 6.0, 1.0);
            s.done(0.5)
        }
        "buzzer" => Synth::new(0.75).wave(0.0, 0.75, square, |_| (116.5, 0.6)).wave(0.0, 0.75, square, |_| (123.5, 0.5)).done(0.5),
        "shutter" => Synth::new(0.3).noise(0.0, 0.06, |t| (3600.0, 0.5, (-t * 70.0).exp())).noise(0.09, 0.05, |t| (1700.0, 0.4, 0.7 * (-t * 70.0).exp())).noise(0.13, 0.12, |t| (4800.0, 0.6, 0.6 * (-t * 45.0).exp())).done(0.7),
        "typing" => {
            let mut s = Synth::new(1.8);
            for (i, d) in [0.0, 0.12, 0.21, 0.36, 0.45, 0.57, 0.71, 0.8, 0.94, 1.09, 1.17, 1.32, 1.43, 1.58].into_iter().enumerate() {
                let hz = 2100.0 + (i * 7 % 5) as f64 * 420.0;
                s.noise(d, 0.04, |t| (hz, 0.3, (-t * 110.0).exp())).noise(d + 0.045, 0.03, |t| (hz * 0.6, 0.3, 0.4 * (-t * 120.0).exp()));
            }
            s.done(0.5)
        }
        // click
        _ => Synth::new(0.12).noise(0.0, 0.03, |t| (3200.0, 0.25, (-t * 160.0).exp())).noise(0.07, 0.03, |t| (2400.0, 0.25, 0.6 * (-t * 170.0).exp())).done(0.6),
    }
}

/// All sounds as library assets, with the names shown to users.
pub fn list(app: &App) -> Result<Vec<serde_json::Value>> {
    SOUNDS.iter().map(|(id, group, hint)| {
        let m = get(app, id)?;
        let name = id.replace('_', " ");
        Ok(serde_json::json!({"id": id, "name": format!("{}{}", name[..1].to_uppercase(), &name[1..]), "group": group, "hint": hint, "media": m.id, "duration": m.duration}))
    }).collect()
}

/// Lets an edit name a sound as `sound:NAME` wherever a media id stands.
pub fn resolve(app: &App, v: &mut serde_json::Value) -> Result<()> {
    match v {
        serde_json::Value::String(s) => {
            if let Some(n) = s.strip_prefix("sound:").filter(|n| NAMES.contains(n)) {
                *s = get(app, n)?.id;
            }
        }
        serde_json::Value::Array(a) => for x in a { resolve(app, x)? },
        serde_json::Value::Object(o) => for (k, x) in o { if k != "text" && k != "name" { resolve(app, x)? } },
        _ => {}
    }
    Ok(())
}

/// The effect as a library asset, created on first use.
pub fn get(app: &App, name: &str) -> Result<Media> {
    let dir = app.paths.root.join("sounds/2");
    let path = dir.join(format!("{name}.wav"));
    if !path.is_file() {
        std::fs::create_dir_all(&dir)?;
        let pcm: Vec<u8> = sample(name).iter().flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()).collect();
        let mut w = Vec::with_capacity(pcm.len() + 44);
        w.extend(b"RIFF");
        w.extend((36 + pcm.len() as u32).to_le_bytes());
        w.extend(b"WAVEfmt ");
        w.extend(16u32.to_le_bytes());
        w.extend(1u16.to_le_bytes());
        w.extend(1u16.to_le_bytes());
        w.extend((RATE as u32).to_le_bytes());
        w.extend((RATE as u32 * 2).to_le_bytes());
        w.extend(2u16.to_le_bytes());
        w.extend(16u16.to_le_bytes());
        w.extend(b"data");
        w.extend((pcm.len() as u32).to_le_bytes());
        w.extend(pcm);
        std::fs::write(&path, w)?;
    }
    media::import(app, &path, "asset", Some("builtin"))
}

#[cfg(test)]
#[test]
fn effects_are_audible_and_do_not_clip() {
    for n in NAMES {
        let s = sample(n);
        let peak = s.iter().fold(0.0f64, |a, b| a.max(b.abs()));
        assert!(peak > 0.05 && peak <= 1.0 && s.iter().all(|x| x.is_finite()), "{n}: {peak}");
    }
}
