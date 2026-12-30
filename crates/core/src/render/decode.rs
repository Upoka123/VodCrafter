//! Streams frames out of FFmpeg. Each reader is one process and a handful of frames, so memory use
//! does not depend on the length of the source.

use super::text::{Fonts, oversample};
use crate::error::{Error, Result};
use crate::ff::{Ff, Proc, drain, last_line};
use crate::media::Media;
use crate::render::effects::parse_color;
use crate::timeline::*;
use std::collections::HashMap;
use std::io::Read;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

#[derive(Clone)]
pub struct Pixels {
    pub w: u32,
    pub h: u32,
    pub nv12: bool,
    pub data: Arc<Vec<u8>>,
    pub version: u64,
    /// Logical size: source pixels for media, canvas pixels for rasters.
    pub display: (f64, f64),
}

struct VideoReader {
    rx: Receiver<Vec<u8>>,
    recycle: SyncSender<Vec<u8>>,
    errors: Option<std::thread::JoinHandle<String>>,
    index: i64,
    current: Option<Pixels>,
    fps: f64,
    constant: bool,
    size: (u32, u32),
    display: (f64, f64),
    /// Pictures with transparency stay RGBA; everything else is decoded as NV12.
    alpha: bool,
    _proc: Proc,
}

impl VideoReader {
    fn open(ff: &Ff, m: &Media, clip: &Clip, fps: (u32, u32), canvas: (u32, u32)) -> Result<VideoReader> {
        let Source::Media { in_us, .. } = &clip.source else { return Err(Error::invalid("not a media clip")) };
        let v = m.probe.video.as_ref().ok_or_else(|| Error::invalid("media has no picture"))?;
        // Decode at native size unless that is far more than the canvas can show.
        let zoom = match clip.props.get("scale") {
            Some(Value::Num(s)) => *s,
            Some(Value::Keyed { k }) => k.iter().map(|k| k.v).fold(1.0, f64::max),
            _ => 1.0,
        };
        let fit = (canvas.0 as f64 / v.width as f64).max(canvas.1 as f64 / v.height as f64) * zoom.max(1.0);
        let k = fit.min(1.0);
        let even = |x: f64| ((x / 2.0).round() as u32 * 2).max(2);
        let (w, h) = (even(v.width as f64 * k), even(v.height as f64 * k));
        let still = v.still;
        let constant = clip.constant_speed();
        let mut filters = vec![];
        let (num, den) = if constant.is_some() { fps } else { ((v.fps.clamp(1.0, 240.0) * 1000.0).round() as u32, 1000) };
        if let Some(s) = constant.filter(|s| *s != 1.0) {
            filters.push(format!("setpts=PTS/{s}"));
        }
        if !still {
            filters.push(format!("fps={num}/{den}:start_time=0"));
        }
        // Players read HD video without colour information as BT.709; FFmpeg alone would not.
        let matrix = if v.matrix.is_empty() && v.height.max(v.width) >= 1280 { "in_color_matrix=bt709:" } else { "" };
        let alpha = ["rgba", "bgra", "argb", "abgr", "yuva", "gbrap", "ya8", "ya16", "pal8"].iter().any(|f| v.pix_fmt.starts_with(f));
        filters.push(if alpha { format!("scale={w}:{h}:flags=bicubic,setsar=1,format=rgba") } else { format!("scale={w}:{h}:flags=bicubic:{matrix}out_color_matrix=bt709:out_range=tv,setsar=1,format=nv12") });
        let mut c = ff.cmd();
        // Hardware start-up costs more than it saves for ordinary 1080p H.264.
        if !still && (v.codec != "h264" || v.height > 1200) {
            c.args(["-hwaccel", "auto"]);
        }
        if !still && *in_us > 0 {
            c.args(["-ss", &format!("{:.6}", to_secs(*in_us))]);
        }
        c.arg("-i").arg(m.file()?).args(["-map", "0:v:0", "-an", "-sn", "-dn", "-vf", &filters.join(","), "-f", "rawvideo", "pipe:1"]);
        let mut p = Proc(c.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?);
        let errors = Some(drain(p.0.stderr.take().unwrap()));
        let mut out = p.0.stdout.take().unwrap();
        let size = if alpha { (w * h) as usize * 4 } else { (w * h) as usize * 3 / 2 };
        let (tx, rx) = sync_channel::<Vec<u8>>(6);
        let (recycle, free) = sync_channel::<Vec<u8>>(8);
        std::thread::spawn(move || {
            loop {
                let mut b = free.try_recv().unwrap_or_default();
                b.resize(size, 0);
                if out.read_exact(&mut b).is_err() {
                    break;
                }
                if alpha {
                    // Layers are premultiplied.
                    for p in b.chunks_exact_mut(4) {
                        let a = p[3] as u32;
                        for c in &mut p[..3] {
                            *c = ((*c as u32 * a + 127) / 255) as u8;
                        }
                    }
                }
                if tx.send(b).is_err() {
                    break;
                }
            }
        });
        Ok(VideoReader { rx, recycle, errors, index: -1, current: None, fps: num as f64 / den as f64, constant: constant.is_some(), size: (w, h), display: (v.width as f64, v.height as f64), alpha, _proc: p })
    }

    fn at(&mut self, clip: &Clip, local: Us) -> Result<Option<Pixels>> {
        let media_t = if self.constant { local } else { clip.source_offset(local) };
        let want = (to_secs(media_t) * self.fps + 0.01).floor() as i64;
        while self.index < want {
            match self.rx.recv() {
                Ok(b) => {
                    self.index += 1;
                    let next = Pixels { w: self.size.0, h: self.size.1, nv12: !self.alpha, data: Arc::new(b), version: self.index as u64, display: self.display };
                    if let Some(old) = self.current.replace(next) {
                        if let Ok(v) = Arc::try_unwrap(old.data) {
                            let _ = self.recycle.try_send(v);
                        }
                    }
                }
                Err(_) => {
                    // End of source: hold the last frame. No frame at all means decoding failed.
                    if self.current.is_none() {
                        let log = self.errors.take().and_then(|h| h.join().ok()).unwrap_or_default();
                        return Err(Error::Ffmpeg(format!("no picture for clip \"{}\" ({})", clip.name, last_line(log.as_bytes()))));
                    }
                    self.index = i64::MAX;
                }
            }
        }
        Ok(self.current.clone())
    }
}

/// Decoders and rasters for every clip near the playhead.
pub struct Library<'a> {
    pub ff: Ff,
    pub media: HashMap<String, Media>,
    pub fonts: &'a Fonts,
    pub fps: (u32, u32),
    pub canvas: (u32, u32),
    readers: HashMap<String, VideoReader>,
    versions: HashMap<String, (i32, Pixels)>,
}

impl<'a> Library<'a> {
    pub fn new(app: &'a crate::app::App, tl: &Timeline, canvas: (u32, u32), fps: (u32, u32)) -> Result<Library<'a>> {
        let mut media = HashMap::new();
        for id in tl.media_ids() {
            let m = crate::media::get(app, &id)?;
            m.file()?;
            media.insert(id, m);
        }
        Ok(Library { ff: app.ff()?, media, fonts: &app.fonts, fps, canvas, readers: HashMap::new(), versions: HashMap::new() })
    }

    fn picture<'m>(media: &'m HashMap<String, Media>, c: &Clip) -> Option<&'m Media> {
        match &c.source {
            Source::Media { media: id, .. } => media.get(id).filter(|m| m.has_video()),
            _ => None,
        }
    }

    /// Opens decoders shortly before they are needed.
    pub fn prefetch(&mut self, clip: &Clip) -> Result<()> {
        if !self.readers.contains_key(&clip.id) {
            if let Some(m) = Self::picture(&self.media, clip) {
                self.readers.insert(clip.id.clone(), VideoReader::open(&self.ff, m, clip, self.fps, self.canvas)?);
            }
        }
        Ok(())
    }

    pub fn close(&mut self, clip: &str) {
        self.readers.remove(clip);
        self.versions.remove(clip);
    }
    pub fn open_ids(&self) -> Vec<String> {
        self.readers.keys().chain(self.versions.keys()).cloned().collect()
    }
}

impl super::compositor::Layers for Library<'_> {
    fn pixels(&mut self, clip: &Clip, local: Us) -> Result<Option<Pixels>> {
        match &clip.source {
            Source::Media { .. } => {
                if Self::picture(&self.media, clip).is_none() {
                    return Ok(None);
                }
                self.prefetch(clip)?;
                self.readers.get_mut(&clip.id).unwrap().at(clip, local)
            }
            Source::Solid { color } => {
                let c = parse_color(color).unwrap_or([0.0, 0.0, 0.0, 1.0]);
                let b = |v: f32| (v * c[3] * 255.0).round() as u8;
                let data = Arc::new(vec![b(c[0]), b(c[1]), b(c[2]), b(1.0)]);
                Ok(Some(Pixels { w: 1, h: 1, nv12: false, data, version: 0, display: (self.canvas.0 as f64, self.canvas.1 as f64) }))
            }
            _ => {
                let state = clip.text_state(local);
                if let Some((s, p)) = self.versions.get(&clip.id) {
                    if *s == state {
                        return Ok(Some(p.clone()));
                    }
                }
                let r = self.fonts.raster(&clip.source, state, oversample(clip), self.canvas)?;
                let o = r.oversample as f64;
                let p = Pixels { w: r.w, h: r.h, nv12: false, data: Arc::new(r.data.clone()), version: (state + 1) as u64, display: (r.w as f64 / o, r.h as f64 / o) };
                self.versions.insert(clip.id.clone(), (state, p.clone()));
                Ok(Some(p))
            }
        }
    }
}
