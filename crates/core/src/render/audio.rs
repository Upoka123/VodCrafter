//! Sample-accurate mixer. FFmpeg decodes (and time-stretches, denoises, enhances) each clip as a
//! stream; levels, fades, pan, ducking and summing happen here so any number of clips works.

use crate::error::{Error, Result};
use crate::ff::{Ff, Proc, drain, last_line};
use crate::media::Media;
use crate::timeline::*;
use std::collections::HashMap;
use std::io::{BufReader, Read, Write};
use std::process::Stdio;

pub const RATE: i64 = 48_000;
const BLOCK: usize = 480; // 10 ms

fn us_to_samples(t: Us) -> i64 {
    (t as i128 * RATE as i128 / SEC as i128) as i64
}
fn samples_to_us(s: i64) -> Us {
    (s as i128 * SEC as i128 / RATE as i128) as Us
}

struct Stream {
    out: BufReader<std::process::ChildStdout>,
    errors: Option<std::thread::JoinHandle<String>>,
    _proc: Proc,
    got_any: bool,
    /// Speed ramps read ahead and interpolate; window of interleaved samples starting at `base`.
    window: Vec<f32>,
    base: i64,
}

impl Stream {
    fn open(ff: &Ff, m: &Media, clip: &Clip) -> Result<Stream> {
        let Source::Media { in_us, audio_stream, .. } = &clip.source else { return Err(Error::invalid("not a media clip")) };
        let mut af = vec![];
        if clip.denoise {
            af.push("afftdn=nr=14:nf=-32:tn=1".to_string());
        }
        if clip.voice_enhance {
            af.push("highpass=f=80,equalizer=f=250:t=q:w=1:g=-2,equalizer=f=3500:t=q:w=1:g=3,acompressor=threshold=-22dB:ratio=3:attack=8:release=120:makeup=2".into());
        }
        if let Some(mut s) = clip.constant_speed().filter(|s| *s != 1.0) {
            while s < 0.5 {
                af.push("atempo=0.5".into());
                s /= 0.5;
            }
            af.push(format!("atempo={s:.6}"));
        }
        af.push(format!("aresample={RATE}:async=1:first_pts=0"));
        let idx = (*audio_stream as usize).min(m.probe.audio.len().saturating_sub(1));
        let mut c = ff.cmd();
        c.args(["-ss", &format!("{:.6}", to_secs(*in_us)), "-vn", "-i"])
            .arg(m.file()?)
            .args(["-map", &format!("0:a:{idx}"), "-af", &af.join(","), "-ac", "2", "-ar", "48000", "-f", "f32le", "pipe:1"]);
        let mut p = Proc(c.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?);
        let errors = Some(drain(p.0.stderr.take().unwrap()));
        let out = BufReader::with_capacity(1 << 16, p.0.stdout.take().unwrap());
        Ok(Stream { out, errors, _proc: p, got_any: false, window: vec![], base: 0 })
    }

    /// Fills `buf` (interleaved stereo); returns samples read, the rest is silence.
    fn read(&mut self, buf: &mut [f32]) -> usize {
        let bytes: &mut [u8] = bytemuck::cast_slice_mut(buf);
        let mut n = 0;
        while n < bytes.len() {
            match self.out.read(&mut bytes[n..]) {
                Ok(0) | Err(_) => break,
                Ok(k) => n += k,
            }
        }
        bytes[n..].fill(0);
        self.got_any |= n > 0;
        n / 4
    }

    /// Sample frame at a fractional source position (ramped speed).
    fn at(&mut self, pos: f64) -> (f32, f32) {
        let i = pos.floor() as i64;
        while self.base + (self.window.len() as i64 / 2) < i + 2 {
            let mut more = vec![0f32; BLOCK * 8];
            self.read(&mut more);
            self.window.extend_from_slice(&more);
            if self.window.len() > BLOCK * 64 {
                let drop = (self.window.len() - BLOCK * 32) / 2;
                // Never discard what is still needed.
                let drop = drop.min((i - self.base).max(0) as usize);
                self.window.drain(..drop * 2);
                self.base += drop as i64;
            }
        }
        let k = ((i - self.base).max(0) * 2) as usize;
        let f = (pos - i as f64) as f32;
        let w = &self.window;
        (w[k] + (w[k + 2] - w[k]) * f, w[k + 1] + (w[k + 3] - w[k + 1]) * f)
    }
}

/// Clips that produce sound, honouring mute and solo.
pub fn audible<'a>(tl: &'a Timeline, media: &HashMap<String, Media>) -> Vec<(usize, &'a Clip)> {
    let solo = tl.tracks.iter().any(|t| t.solo);
    let mut out: Vec<(usize, &Clip)> = tl
        .tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| !t.muted && (!solo || t.solo))
        .flat_map(|(i, t)| t.clips.iter().map(move |c| (i, c)))
        .filter(|(_, c)| !c.muted && !c.disabled)
        .filter(|(_, c)| matches!(&c.source, Source::Media { media: m, .. } if media.get(m).is_some_and(|m| m.has_audio())))
        .collect();
    out.sort_by_key(|(_, c)| c.start);
    out
}

/// Mixes `[from, to)` to raw interleaved f32 stereo.
pub fn mix(ff: &Ff, tl: &Timeline, media: &HashMap<String, Media>, from: Us, to: Us, out: &mut dyn Write, progress: &mut dyn FnMut(f64) -> Result<()>) -> Result<()> {
    let clips = audible(tl, media);
    let (start, end) = (us_to_samples(from), us_to_samples(to));
    let mut next = 0;
    let mut open: Vec<(usize, &Clip, Stream, i64)> = vec![];
    let ducking = tl.tracks.iter().any(|t| t.duck_db > 0.0);
    let mut env = 0f32;
    let mut duck_gain = vec![1f32; tl.tracks.len()];
    let mut pos = start;
    let mut buf = vec![0f32; BLOCK * 2];
    let mut blocks = 0u64;
    while pos < end {
        let n = BLOCK.min((end - pos) as usize);
        let block_end = pos + n as i64;
        while next < clips.len() && us_to_samples(clips[next].1.start) < block_end {
            let (ti, c) = clips[next];
            next += 1;
            if us_to_samples(c.end()) <= pos {
                continue;
            }
            let Source::Media { media: id, .. } = &c.source else { continue };
            // When mixing starts inside a clip, open it at the matching source position.
            let late = (samples_to_us(pos) - c.start).max(0);
            let mut from_here = c.clone();
            let mut skip = 0;
            if late > 0 && c.constant_speed().is_some() {
                if let Source::Media { in_us, .. } = &mut from_here.source {
                    *in_us += c.source_offset(late);
                }
                skip = us_to_samples(late);
            }
            open.push((ti, c, Stream::open(ff, &media[id], &from_here)?, skip));
        }
        let mut main = vec![0f32; n * 2];
        let mut ducked: Vec<(usize, Vec<f32>)> = vec![];
        for (ti, c, s, _) in &mut open {
            let t0 = us_to_samples(c.start);
            let (a, b) = (t0.max(pos), us_to_samples(c.end()).min(block_end));
            if b <= a {
                continue;
            }
            let count = (b - a) as usize;
            let b2 = &mut buf[..count * 2];
            if c.constant_speed().is_some() {
                s.read(b2);
            } else {
                let (o0, o1) = (c.source_offset(samples_to_us(a - t0)), c.source_offset(samples_to_us(b - t0)));
                let (p0, p1) = (o0 as f64 * RATE as f64 / SEC as f64, o1 as f64 * RATE as f64 / SEC as f64);
                for i in 0..count {
                    let (l, r) = s.at(p0 + (p1 - p0) * i as f64 / count as f64);
                    b2[i * 2] = l;
                    b2[i * 2 + 1] = r;
                }
            }
            let track = &tl.tracks[*ti];
            let (la, lb) = (samples_to_us(a - t0), samples_to_us(b - t0));
            let (g0, g1) = ((c.gain(la) * track.volume) as f32, (c.gain(lb.min(c.duration - 1)) * track.volume) as f32);
            let pan = c.prop("pan", la) as f32;
            let (pl, pr) = ((1.0 - pan).min(1.0), (1.0 + pan).min(1.0));
            let len = us_to_samples(c.duration);
            let dst = if track.duck_db > 0.0 {
                if !ducked.iter().any(|d| d.0 == *ti) {
                    ducked.push((*ti, vec![0f32; n * 2]));
                }
                &mut ducked.iter_mut().find(|d| d.0 == *ti).unwrap().1
            } else {
                &mut main
            };
            let shift = (a - pos) as usize;
            for i in 0..count {
                // 4 ms ramps at the clip edges remove clicks at hard cuts.
                let at = a - t0 + i as i64;
                let edge = (at.min(len - at) as f32 / 192.0).min(1.0);
                let g = (g0 + (g1 - g0) * i as f32 / count as f32) * edge;
                dst[(shift + i) * 2] += b2[i * 2] * g * pl;
                dst[(shift + i) * 2 + 1] += b2[i * 2 + 1] * g * pr;
            }
        }
        if ducking {
            let rms = (main.iter().map(|x| x * x).sum::<f32>() / main.len() as f32).sqrt();
            // Fast attack, slow release; full ducking above about -36 dBFS.
            env = if rms > env { env + (rms - env) * 0.35 } else { env + (rms - env) * 0.02 };
            let amount = ((env - 0.006) / 0.012).clamp(0.0, 1.0);
            for (ti, d) in &ducked {
                let target = 10f32.powf(-(tl.tracks[*ti].duck_db as f32) * amount / 20.0);
                let g0 = duck_gain[*ti];
                let g1 = g0 + (target - g0) * 0.12;
                duck_gain[*ti] = g1;
                for i in 0..n {
                    let g = g0 + (g1 - g0) * i as f32 / n as f32;
                    main[i * 2] += d[i * 2] * g;
                    main[i * 2 + 1] += d[i * 2 + 1] * g;
                }
            }
        }
        out.write_all(bytemuck::cast_slice(&main))?;
        pos = block_end;
        let mut i = 0;
        while i < open.len() {
            if us_to_samples(open[i].1.end()) <= pos {
                let (_, c, mut s, _) = open.swap_remove(i);
                if !s.got_any {
                    let log = s.errors.take().map(|h| {
                        let _ = s._proc.0.kill();
                        h.join().unwrap_or_default()
                    });
                    tracing::warn!("no sound from clip \"{}\": {}", c.name, last_line(log.unwrap_or_default().as_bytes()));
                }
            } else {
                i += 1;
            }
        }
        blocks += 1;
        if blocks % 100 == 0 {
            progress((pos - start) as f64 / (end - start).max(1) as f64)?;
        }
    }
    Ok(())
}
