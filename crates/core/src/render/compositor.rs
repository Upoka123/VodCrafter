//! Turns a timeline and a time into a picture. `src/preview/compositor.ts` performs the same steps
//! with the same shaders in the webview.

use super::decode::Pixels;
use super::effects::{self, Registry, parse_color};
use super::gpu::*;
use crate::error::{Error, Result};
use crate::timeline::eval::{fitted_size, inverse_transform};
use crate::timeline::*;
use std::collections::HashMap;
use wgpu::TextureFormat as F;

/// Supplies the pixels of a clip. `local` may exceed the clip while a transition overlaps it.
pub trait Layers {
    fn pixels(&mut self, clip: &Clip, local: Us) -> Result<Option<Pixels>>;
}

struct Uploaded {
    version: u64,
    a: Tex,
    b: Option<Tex>,
}

pub struct Compositor {
    pub gpu: Gpu,
    pub w: u32,
    pub h: u32,
    pool: Vec<Tex>,
    used: usize,
    canvas: [Tex; 2],
    front: usize,
    blank: Tex,
    uploads: HashMap<String, Uploaded>,
    y: Tex,
    uv: Tex,
}

const CLEAR: wgpu::Color = wgpu::Color::TRANSPARENT;

/// Adjacent previous clip that a transition blends from.
pub fn previous<'a>(track: &'a Track, c: &Clip) -> Option<&'a Clip> {
    track.clips.iter().find(|p| p.id != c.id && !p.disabled && (p.end() - c.start).abs() <= 1000)
}

impl Compositor {
    pub fn new(w: u32, h: u32) -> Result<Compositor> {
        let mut gpu = Gpu::new()?;
        let full = |b: &str| format!("{}\n{b}", effects::PRELUDE);
        gpu.prepare("layer", &full(effects::LAYER), FORMAT, false)?;
        gpu.prepare("layer_over", &full(effects::LAYER), FORMAT, true)?;
        gpu.prepare("copy_over", &full(effects::COPY), FORMAT, true)?;
        gpu.prepare("blend", &full(effects::BLEND), FORMAT, false)?;
        gpu.prepare("out_y", &full(effects::OUT_Y), F::R8Unorm, false)?;
        gpu.prepare("out_uv", &full(effects::OUT_UV), F::Rg8Unorm, false)?;
        let blank = gpu.texture(1, 1, FORMAT, true);
        gpu.upload(&blank, &[0; 4], 4);
        Ok(Compositor {
            canvas: [gpu.texture(w, h, FORMAT, true), gpu.texture(w, h, FORMAT, true)],
            y: gpu.texture(w, h, F::R8Unorm, true),
            uv: gpu.texture(w / 2, h / 2, F::Rg8Unorm, true),
            gpu,
            w,
            h,
            pool: vec![],
            used: 0,
            front: 0,
            blank,
            uploads: HashMap::new(),
        })
    }

    fn scratch(&mut self) -> usize {
        if self.used == self.pool.len() {
            self.pool.push(self.gpu.texture(self.w, self.h, FORMAT, true));
        }
        self.used += 1;
        self.used - 1
    }

    /// Frees cached textures of clips that are no longer needed.
    pub fn forget(&mut self, clip: &str) {
        self.uploads.remove(clip);
    }

    /// Composes the frame at `t`; commands are recorded into `enc`.
    fn compose(&mut self, enc: &mut wgpu::CommandEncoder, tl: &Timeline, t: Us, reg: &Registry, layers: &mut dyn Layers) -> Result<()> {
        let active: Vec<(&Track, &Clip)> = tl
            .tracks
            .iter()
            .filter(|t| t.kind != TrackKind::Audio && !t.hidden)
            .filter_map(|tr| tr.clips.iter().find(|c| !c.disabled && c.start <= t && t < c.end()).map(|c| (tr, c)))
            .collect();
        let passes: u64 = active.iter().map(|(tr, c)| 16 + effect_passes(c, reg) + previous(tr, c).map_or(0, |p| effect_passes(p, reg))).sum();
        self.gpu.begin(passes + 8);
        self.used = 0;
        self.front = 0;
        let bg = parse_color(&tl.background).unwrap_or([0.0, 0.0, 0.0, 1.0]);
        let clear = wgpu::Color { r: bg[0] as f64, g: bg[1] as f64, b: bg[2] as f64, a: 1.0 };
        let base = Uniforms { res: [self.w as f32, self.h as f32], ..Default::default() };
        self.gpu.pass(enc, "copy_over", &base, &self.blank.view, &self.blank.view, &self.canvas[0].view, Some(clear));

        for (track, clip) in active {
            self.used = 0;
            let local = t - clip.start;
            let entering = clip.transition_in.as_ref().filter(|x| local < x.duration);
            let next_enters = || track.clips.iter().any(|n| n.transition_in.is_some() && !n.disabled && n.id != clip.id && (n.start - clip.end()).abs() <= 1000);
            let leaving = clip.transition_out.as_ref().filter(|x| clip.duration - local <= x.duration && entering.is_none() && !next_enters());
            let transition = entering.map(|x| (x, true)).or(leaving.map(|x| (x, false)));

            if let Some((x, enter)) = transition {
                let me = self.clip_texture(enc, clip, local, reg, layers)?;
                let other = match previous(track, clip).filter(|_| enter) {
                    Some(p) => self.clip_texture(enc, p, t - p.start, reg, layers)?,
                    None => None,
                };
                let spec = reg.get(&x.kind).ok_or_else(|| Error::Render(format!("unknown transition {}", x.kind)))?;
                self.gpu.prepare(&x.kind, &spec.wgsl, FORMAT, false)?;
                let d = x.duration.max(1);
                let progress = if enter { local as f32 / d as f32 } else { 1.0 - (clip.duration - local) as f32 / d as f32 };
                let u = Uniforms { progress: progress.clamp(0.0, 1.0), time: to_secs(local) as f32, duration: to_secs(d) as f32, p: effects::pack(spec, &x.params, local), ..base };
                let out = self.scratch();
                let view = |i: Option<usize>| i.map_or(&self.blank.view, |i| &self.pool[i].view);
                let (a, b) = if enter { (view(other), view(me)) } else { (view(me), &self.blank.view) };
                self.gpu.pass(enc, &x.kind, &u, a, b, &self.pool[out].view, Some(CLEAR));
                self.merge(enc, out, clip.blend, &base);
            } else if clip.effects.iter().any(|e| e.enabled) || clip.blend != Blend::Normal {
                if let Some(i) = self.clip_texture(enc, clip, local, reg, layers)? {
                    self.merge(enc, i, clip.blend, &base);
                }
            } else if let Some(u) = self.upload(clip, local, layers)? {
                let l = &self.uploads[&clip.id];
                let b = l.b.as_ref().map_or(&self.blank.view, |b| &b.view);
                self.gpu.pass(enc, "layer_over", &u, &l.a.view, b, &self.canvas[self.front].view, None);
            }
        }
        Ok(())
    }

    fn merge(&mut self, enc: &mut wgpu::CommandEncoder, layer: usize, blend: Blend, base: &Uniforms) {
        if blend == Blend::Normal {
            self.gpu.pass(enc, "copy_over", base, &self.pool[layer].view, &self.blank.view, &self.canvas[self.front].view, None);
        } else {
            let mut u = *base;
            u.layer[3] = blend as u8 as f32;
            let back = 1 - self.front;
            self.gpu.pass(enc, "blend", &u, &self.canvas[self.front].view, &self.pool[layer].view, &self.canvas[back].view, Some(CLEAR));
            self.front = back;
        }
    }

    /// Uploads the clip's pixels if they changed and returns the uniforms that place it.
    fn upload(&mut self, clip: &Clip, local: Us, layers: &mut dyn Layers) -> Result<Option<Uniforms>> {
        let Some(px) = layers.pixels(clip, local)? else { return Ok(None) };
        let nv12 = px.nv12;
        let stale = self.uploads.get(&clip.id).is_none_or(|u| u.a.w != px.w || u.a.h != px.h || u.b.is_some() != nv12);
        if stale {
            let up = if nv12 {
                Uploaded { version: u64::MAX, a: self.gpu.texture(px.w, px.h, F::R8Unorm, false), b: Some(self.gpu.texture(px.w / 2, px.h / 2, F::Rg8Unorm, false)) }
            } else {
                Uploaded { version: u64::MAX, a: self.gpu.texture(px.w, px.h, FORMAT, false), b: None }
            };
            self.uploads.insert(clip.id.clone(), up);
        }
        let up = self.uploads.get_mut(&clip.id).unwrap();
        if up.version != px.version {
            up.version = px.version;
            if let Some(b) = &up.b {
                let n = (px.w * px.h) as usize;
                self.gpu.upload(&up.a, &px.data[..n], 1);
                self.gpu.upload(b, &px.data[n..n + n / 2], 2);
            } else {
                self.gpu.upload(&up.a, &px.data, 4);
            }
        }
        let canvas = (self.w as f64, self.h as f64);
        let size = match &clip.source {
            Source::Media { .. } => fitted_size(canvas, px.display, clip.fit),
            Source::Solid { .. } => canvas,
            _ => px.display,
        };
        let pose = clip.pose(local);
        let (m0, m1) = inverse_transform(canvas, size, &pose);
        let v = |m: [f64; 3]| [m[0] as f32, m[1] as f32, m[2] as f32, 0.0];
        Ok(Some(Uniforms {
            res: [self.w as f32, self.h as f32],
            time: to_secs(local) as f32,
            duration: to_secs(clip.duration) as f32,
            seed: seed(&clip.id),
            opacity: pose.opacity as f32,
            m0: v(m0),
            m1: v(m1),
            crop: ["crop_l", "crop_t", "crop_r", "crop_b"].map(|p| clip.prop(p, local) as f32),
            layer: [size.0 as f32, size.1 as f32, nv12 as u8 as f32, 0.0],
            ..Default::default()
        }))
    }

    /// Draws a clip with its effect chain into a scratch texture.
    fn clip_texture(&mut self, enc: &mut wgpu::CommandEncoder, clip: &Clip, local: Us, reg: &Registry, layers: &mut dyn Layers) -> Result<Option<usize>> {
        let Some(u) = self.upload(clip, local, layers)? else { return Ok(None) };
        let mut cur = self.scratch();
        {
            let l = &self.uploads[&clip.id];
            let b = l.b.as_ref().map_or(&self.blank.view, |b| &b.view);
            self.gpu.pass(enc, "layer", &u, &l.a.view, b, &self.pool[cur].view, Some(CLEAR));
        }
        for e in clip.effects.iter().filter(|e| e.enabled) {
            let spec = reg.get(&e.kind).ok_or_else(|| Error::Render(format!("unknown effect {}", e.kind)))?;
            self.gpu.prepare(&e.kind, &spec.wgsl, FORMAT, false)?;
            let orig = cur;
            let p = effects::pack(spec, &e.params, local);
            for i in 0..spec.passes {
                let out = self.scratch();
                self.gpu.pass(enc, &e.kind, &Uniforms { pass_i: i as f32, p, ..u }, &self.pool[cur].view, &self.pool[orig].view, &self.pool[out].view, Some(CLEAR));
                cur = out;
            }
        }
        Ok(Some(cur))
    }

    /// Renders a frame and starts copying it, as NV12, into `rb`.
    pub fn frame_nv12(&mut self, tl: &Timeline, t: Us, reg: &Registry, layers: &mut dyn Layers, rb: &Readback) -> Result<()> {
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        self.compose(&mut enc, tl, t, reg, layers)?;
        let u = Uniforms { res: [self.w as f32, self.h as f32], ..Default::default() };
        let c = &self.canvas[self.front].view;
        self.gpu.pass(&mut enc, "out_y", &u, c, &self.blank.view, &self.y.view, Some(CLEAR));
        self.gpu.pass(&mut enc, "out_uv", &u, c, &self.blank.view, &self.uv.view, Some(CLEAR));
        rb.copy(&mut enc, 0, &self.y);
        rb.copy(&mut enc, 1, &self.uv);
        self.gpu.submit(enc);
        rb.map();
        Ok(())
    }

    /// Renders a single frame as RGBA.
    pub fn frame_rgba(&mut self, tl: &Timeline, t: Us, reg: &Registry, layers: &mut dyn Layers) -> Result<Vec<u8>> {
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        self.compose(&mut enc, tl, t, reg, layers)?;
        let rb = Readback::new(&self.gpu, &[(self.w * 4, self.h)]);
        rb.copy(&mut enc, 0, &self.canvas[self.front]);
        self.gpu.submit(enc);
        rb.map();
        let mut out = vec![];
        rb.read(&self.gpu, &mut out)?;
        Ok(out)
    }
}

fn effect_passes(c: &Clip, reg: &Registry) -> u64 {
    c.effects.iter().filter_map(|e| reg.get(&e.kind)).map(|s| s.passes as u64).sum()
}

/// Stable per-clip random seed (same formula in the preview).
pub fn seed(id: &str) -> f32 {
    id.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32) % 9973) as f32 / 100.0
}
