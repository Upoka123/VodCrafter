use super::compositor::{Compositor, Layers};
use super::decode::Library;
use super::gpu::Readback;
use super::qc::{self, Report};
use crate::app::App;
use crate::db::now;
use crate::error::{Error, Result};
use crate::ff::{Ff, Proc, drain, last_line};
use crate::jobs::{self, Ctx, Job, New};
use crate::project;
use crate::timeline::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ExportSettings {
    /// File name without extension; empty = project name.
    pub name: String,
    /// h264 | hevc
    pub codec: String,
    /// Output height; width follows the project's aspect ratio. 0 = project size.
    pub height: u32,
    /// 0 = project frame rate.
    pub fps: f64,
    /// draft | high | master, used when `bitrate_kbps` is 0.
    pub quality: String,
    pub bitrate_kbps: u32,
    pub audio_kbps: u32,
    /// auto | nvenc | cpu
    pub encoder: String,
    /// Target integrated loudness in LUFS; null keeps the mix as it is.
    pub loudness: Option<f64>,
    /// Optional part of the timeline to render.
    pub start: Option<Us>,
    pub end: Option<Us>,
}

impl Default for ExportSettings {
    fn default() -> Self {
        ExportSettings {
            name: String::new(),
            codec: "h264".into(),
            height: 0,
            fps: 0.0,
            quality: "high".into(),
            bitrate_kbps: 0,
            audio_kbps: 320,
            encoder: "auto".into(),
            loudness: Some(-14.0),
            start: None,
            end: None,
        }
    }
}

impl ExportSettings {
    fn check(&self) -> Result<()> {
        let ok = matches!(self.codec.as_str(), "h264" | "hevc")
            && matches!(self.quality.as_str(), "draft" | "high" | "master")
            && matches!(self.encoder.as_str(), "auto" | "nvenc" | "cpu")
            && (self.height == 0 || (144..=4320).contains(&self.height))
            && (self.fps == 0.0 || (1.0..=240.0).contains(&self.fps))
            && (32..=512).contains(&self.audio_kbps)
            && self.loudness.is_none_or(|l| (-40.0..=-5.0).contains(&l));
        if ok { Ok(()) } else { Err(Error::invalid("invalid export settings")) }
    }
}

pub fn enqueue(app: &App, project: &str, s: &ExportSettings, parent: Option<&str>) -> Result<Job> {
    s.check()?;
    let p = project::get(app, project)?;
    if let Some(e) = qc::check_timeline(app, &p.timeline)?.into_iter().find(|i| i.level == "error") {
        return Err(Error::Invalid(format!("cannot export yet: {}", e.message)));
    }
    let payload = json!({"project": project, "revision": p.revision, "settings": s, "parent": parent});
    jobs::enqueue(app, New { kind: "export", title: format!("Export · {}", p.name), payload, media: p.media_id.as_deref(), project: Some(project) })
}

#[derive(Debug, Serialize)]
pub struct Export {
    pub id: String,
    pub project_id: Option<String>,
    pub name: String,
    pub path: String,
    pub settings: Json,
    pub report: Option<Json>,
    pub created_at: i64,
    pub exists: bool,
    pub size: u64,
}

pub fn list(app: &App) -> Result<Vec<Export>> {
    app.db.all("SELECT * FROM exports ORDER BY created_at DESC", [], |r| {
        let path: String = r.get("path")?;
        let meta = std::fs::metadata(&path).ok();
        Ok(Export {
            id: r.get("id")?,
            project_id: r.get("project_id")?,
            name: r.get("name")?,
            settings: crate::db::json(r, "settings")?,
            report: r.get::<_, Option<String>>("report")?.and_then(|s| serde_json::from_str(&s).ok()),
            created_at: r.get("created_at")?,
            exists: meta.is_some(),
            size: meta.map_or(0, |m| m.len()),
            path,
        })
    })
}

/// Forgets an export; the file itself is only deleted on request.
pub fn remove(app: &App, id: &str, delete_file: bool) -> Result<()> {
    let e = list(app)?.into_iter().find(|e| e.id == id).ok_or_else(|| Error::NotFound(format!("export {id}")))?;
    if delete_file && e.exists {
        std::fs::remove_file(&e.path)?;
    }
    app.db.exec("DELETE FROM exports WHERE id=?1", [id])?;
    app.db.notify("export", id);
    Ok(())
}

fn file_name(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).collect();
    let s = s.trim().trim_end_matches('.').chars().take(120).collect::<String>();
    if s.is_empty() { "video".into() } else { s }
}

fn unique(dir: &Path, name: &str) -> PathBuf {
    (1..).map(|i| dir.join(if i == 1 { format!("{name}.mp4") } else { format!("{name} ({i}).mp4") })).find(|p| !p.exists()).unwrap()
}

pub fn run(ctx: &Ctx) -> Result<Json> {
    #[derive(Deserialize)]
    struct Payload {
        project: String,
        settings: ExportSettings,
    }
    let app = &ctx.app;
    let pl: Payload = ctx.payload()?;
    let p = project::get(app, &pl.project)?;
    let s = pl.settings;
    let tl = p.timeline;
    let range = (tl.snap(s.start.unwrap_or(0).max(0)), tl.snap(s.end.unwrap_or(Us::MAX).min(tl.duration())));
    if range.1 <= range.0 {
        return Err(Error::invalid("nothing to export"));
    }
    let (w, h) = output_size(&tl, s.height);
    let fps = if s.fps > 0.0 { ((s.fps * 1000.0).round() as u32, 1000) } else { (tl.fps_num, tl.fps_den) };
    let dir = app.export_dir()?;
    let secs_total = to_secs(range.1 - range.0);
    app.require_space(&dir, (secs_total * 3e6) as u64 + (200 << 20))?;
    let out = unique(&dir, &file_name(if s.name.is_empty() { &p.name } else { &s.name }));
    let work = app.paths.tmp().join(&ctx.job.id);
    std::fs::create_dir_all(&work)?;
    let result = (|| -> Result<(PathBuf, Report)> {
        let ff = app.ff()?;
        let audio = render_audio(ctx, &ff, app, &tl, range, &s, &work)?;
        let mut encoder = pick_encoder(&ff, &s, &app.settings().encoder);
        let tmp = out.with_extension("part.mp4");
        let mut fixes = vec![];
        loop {
            let started = std::time::Instant::now();
            match render_video(ctx, &ff, app, &tl, range, (w, h), fps, &s, encoder, audio.as_ref(), &tmp) {
                Ok(()) => {}
                Err(Error::Cancelled) => {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(Error::Cancelled);
                }
                Err(e) if encoder.contains("nvenc") => {
                    tracing::warn!("{encoder} failed ({e}); retrying on the CPU");
                    fixes.push(format!("Hardware encoding failed ({e}); the CPU encoder was used."));
                    encoder = cpu_encoder(&s);
                    continue;
                }
                Err(e) => return Err(e),
            }
            tracing::info!("rendered {secs_total:.1}s in {:.1}s with {encoder}", started.elapsed().as_secs_f64());
            ctx.progress(0.95, "Checking the finished video");
            let mut report = qc::check_render(&ff, &tmp, &tl, (w, h), range, audio.is_some())?;
            // A damaged file from the hardware encoder gets one more attempt in software.
            if !report.passed && encoder.contains("nvenc") {
                fixes.push("The hardware-encoded file failed the check and was rendered again on the CPU.".into());
                encoder = cpu_encoder(&s);
                continue;
            }
            report.fixes = fixes;
            std::fs::rename(&tmp, &out)?;
            return Ok((out.clone(), report));
        }
    })();
    let _ = std::fs::remove_dir_all(&work);
    let (path, report) = result?;
    let ps = path.to_string_lossy().to_string();
    app.db.exec(
        "INSERT INTO exports(id,project_id,name,path,settings,report,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7)",
        (new_id(), &pl.project, path.file_stem().unwrap().to_string_lossy(), &ps, serde_json::to_string(&s)?, serde_json::to_string(&report)?, now()),
    )?;
    app.db.exec("UPDATE projects SET last_export=?2 WHERE id=?1", (&pl.project, &ps))?;
    app.db.notify("export", &pl.project);
    Ok(json!({"path": ps, "report": report}))
}

pub fn output_size(tl: &Timeline, height: u32) -> (u32, u32) {
    if height == 0 || height == tl.height {
        return (tl.width, tl.height);
    }
    let h = height / 2 * 2;
    ((tl.width as f64 * h as f64 / tl.height as f64 / 2.0).round() as u32 * 2, h)
}

fn cpu_encoder(s: &ExportSettings) -> &'static str {
    if s.codec == "hevc" { "libx265" } else { "libx264" }
}

fn pick_encoder(ff: &Ff, s: &ExportSettings, preference: &str) -> &'static str {
    let want = if s.encoder == "auto" { preference } else { &s.encoder };
    let hw = if s.codec == "hevc" { "hevc_nvenc" } else { "h264_nvenc" };
    if want != "cpu" && ff.encoder_works(hw) { hw } else { cpu_encoder(s) }
}

/// Mixes the sound and levels it to the loudness target. Returns the file and gain filter.
fn render_audio(ctx: &Ctx, ff: &Ff, app: &App, tl: &Timeline, range: (Us, Us), s: &ExportSettings, work: &Path) -> Result<Option<(PathBuf, String)>> {
    let lib = Library::new(app, tl, (16, 16), (1, 1))?;
    if super::audio::audible(tl, &lib.media).is_empty() {
        return Ok(None);
    }
    let path = work.join("mix.f32");
    app.require_space(work, (to_secs(range.1 - range.0) * 384_000.0) as u64)?;
    let mut f = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(&path)?);
    super::audio::mix(ff, tl, &lib.media, range.0, range.1, &mut f, &mut |p| {
        ctx.progress(p * 0.12, "Mixing sound");
        ctx.check()
    })?;
    f.flush()?;
    drop(f);
    // Peaks between samples count too, and AAC adds about a decibel of its own.
    let mut filter = "aresample=192000,alimiter=limit=0.794:level=false,aresample=48000".to_string();
    if let Some(target) = s.loudness {
        let log = ff.log_output(&["-f", "f32le", "-ar", "48000", "-ac", "2", "-i", &path.to_string_lossy(), "-af", "ebur128=framelog=quiet", "-f", "null", "-"])?;
        // Near-silent mixes stay as they are instead of being amplified into noise.
        if let Some(i) = qc::parse_ebur(&log).0.filter(|i| *i > -50.0) {
            filter = format!("volume={:.2}dB,{filter}", (target - i).clamp(-30.0, 24.0));
        }
    }
    Ok(Some((path, filter)))
}

fn video_args(encoder: &str, s: &ExportSettings, (w, h): (u32, u32), fps: f64) -> Vec<String> {
    let mut a: Vec<String> = vec!["-c:v".into(), encoder.into()];
    let hw = encoder.contains("nvenc");
    let hevc = s.codec == "hevc";
    a.extend(match (hw, s.quality.as_str()) {
        (true, "draft") => vec!["-preset", "p2", "-tune", "hq"],
        (true, "master") => vec!["-preset", "p7", "-tune", "hq", "-multipass", "fullres", "-spatial-aq", "1", "-temporal-aq", "1"],
        (true, _) => vec!["-preset", "p5", "-tune", "hq", "-spatial-aq", "1", "-temporal-aq", "1"],
        (false, "draft") => vec!["-preset", "veryfast"],
        (false, "master") => vec!["-preset", "slow"],
        (false, _) => vec!["-preset", "medium"],
    }.into_iter().map(String::from));
    if s.bitrate_kbps > 0 {
        let b = s.bitrate_kbps;
        a.extend(["-b:v".into(), format!("{b}k"), "-maxrate".into(), format!("{}k", b * 3 / 2), "-bufsize".into(), format!("{}k", b * 2)]);
    } else {
        let q = match s.quality.as_str() { "draft" => 28, "master" => 16, _ => 20 } + if hevc { 2 } else { 0 };
        if hw {
            // Constant quality, capped so grainy sources do not explode in size.
            let cap = (w as f64 * h as f64 * fps * 0.35 / 1000.0) as u32;
            a.extend(["-rc", "vbr", "-b:v", "0"].map(String::from));
            a.extend(["-cq".into(), q.to_string(), "-maxrate".into(), format!("{cap}k"), "-bufsize".into(), format!("{}k", cap * 2)]);
        } else {
            a.extend(["-crf".into(), (q - 1).to_string()]);
        }
    }
    a.extend(["-g".into(), ((fps * 2.0).round() as u32).to_string(), "-pix_fmt".into(), "yuv420p".into()]);
    if hevc {
        a.extend(["-tag:v", "hvc1"].map(String::from));
    } else {
        a.extend(["-profile:v", "high"].map(String::from));
    }
    a
}

#[allow(clippy::too_many_arguments)]
fn render_video(ctx: &Ctx, ff: &Ff, app: &App, tl: &Timeline, range: (Us, Us), (w, h): (u32, u32), fps: (u32, u32), s: &ExportSettings, encoder: &str, audio: Option<&(PathBuf, String)>, out: &Path) -> Result<()> {
    let rate = fps.0 as f64 / fps.1 as f64;
    let mut c = ff.cmd();
    c.args(["-f", "rawvideo", "-pix_fmt", "nv12", "-s", &format!("{w}x{h}"), "-r", &format!("{}/{}", fps.0, fps.1), "-color_range", "tv", "-colorspace", "bt709", "-thread_queue_size", "64", "-i", "pipe:0"]);
    if let Some((a, filter)) = audio {
        c.args(["-f", "f32le", "-ar", "48000", "-ac", "2", "-i"]).arg(a);
        c.args(["-map", "0:v", "-map", "1:a", "-af", filter, "-c:a", "aac", "-b:a", &format!("{}k", s.audio_kbps), "-ar", "48000"]);
    }
    c.args(video_args(encoder, s, (w, h), rate))
        .args(["-color_range", "tv", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-movflags", "+faststart", "-y"])
        .arg(out);
    let mut enc = Proc(c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn()?);
    let errors = drain(enc.0.stderr.take().unwrap());
    let mut stdin = enc.0.stdin.take().unwrap();
    // The encoder is fed from its own thread so it overlaps with decoding and compositing.
    let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<u8>>(4);
    let (free_tx, free) = std::sync::mpsc::sync_channel::<Vec<u8>>(8);
    let writer = std::thread::spawn(move || {
        for b in rx {
            if stdin.write_all(&b).is_err() {
                return false;
            }
            let _ = free_tx.try_send(b);
        }
        true
    });

    let mut comp = Compositor::new(w, h)?;
    let mut lib = Library::new(app, tl, (w, h), fps)?;
    let frames = ((to_secs(range.1 - range.0) * rate).round() as i64).max(1);
    let time = |i: i64| range.0 + (i as i128 * SEC as i128 * fps.1 as i128 / fps.0 as i128) as Us;
    let mut pictures: Vec<&Clip> = tl.tracks.iter().filter(|t| t.kind != TrackKind::Audio && !t.hidden).flat_map(|t| &t.clips).filter(|c| !c.disabled && c.end() > range.0 && c.start < range.1).collect();
    pictures.sort_by_key(|c| c.start);
    let mut upcoming = 0;
    let mut ring: VecDeque<Readback> = (0..3).map(|_| Readback::new(&comp.gpu, &[(w, h), (w, h / 2)])).collect();
    let mut flight: VecDeque<Readback> = VecDeque::new();
    let started = std::time::Instant::now();
    let deliver = |rb: Readback, comp: &Compositor, ring: &mut VecDeque<Readback>| -> Result<bool> {
        let mut b = free.try_recv().unwrap_or_default();
        rb.read(&comp.gpu, &mut b)?;
        ring.push_back(rb);
        Ok(tx.send(b).is_ok())
    };
    let mut alive = true;
    for i in 0..frames {
        let t = time(i);
        // Open decoders ahead of their clip so process start-up never stalls the render.
        while upcoming < pictures.len() && pictures[upcoming].start < t + 3 * SEC / 2 {
            if pictures[upcoming].start > range.0 {
                lib.prefetch(pictures[upcoming])?;
            }
            upcoming += 1;
        }
        if i % 30 == 0 {
            ctx.check()?;
            for id in lib.open_ids() {
                // Keep clips a while longer: the next clip's transition may still show them.
                if tl.clip(&id).is_none_or(|c| c.end() + 5 * SEC + SEC / 2 < t) {
                    lib.close(&id);
                    comp.forget(&id);
                }
            }
            let speed = i as f64 / started.elapsed().as_secs_f64().max(0.001);
            let left = ((frames - i) as f64 / speed.max(0.1)) as i64;
            ctx.progress(0.12 + 0.83 * i as f64 / frames as f64, format!("Rendering · {speed:.0} fps · {} left", qc::clock(left * SEC)));
        }
        let rb = match ring.pop_front() {
            Some(r) => r,
            None => {
                alive = deliver(flight.pop_front().unwrap(), &comp, &mut ring)?;
                ring.pop_front().unwrap()
            }
        };
        if !alive {
            break;
        }
        comp.frame_nv12(tl, t, &app.effects, &mut lib as &mut dyn Layers, &rb)?;
        flight.push_back(rb);
    }
    while let Some(rb) = flight.pop_front().filter(|_| alive) {
        alive = deliver(rb, &comp, &mut ring)?;
    }
    let _ = deliver;
    drop(tx);
    let wrote = writer.join().unwrap_or(false);
    let status = enc.0.wait()?;
    let log = errors.join().unwrap_or_default();
    if status.success() && wrote { Ok(()) } else { Err(Error::Ffmpeg(last_line(log.as_bytes()))) }
}

/// One finished frame, for the assistant and for posters. PNG bytes.
pub fn still(app: &App, tl: &Timeline, t: Us, height: u32) -> Result<Vec<u8>> {
    let (w, h) = output_size(tl, height.clamp(90, 2160));
    let mut comp = Compositor::new(w, h)?;
    // Decode only what is visible: start each reader at the requested time.
    let mut lib = Library::new(app, tl, (w, h), (tl.fps_num, tl.fps_den))?;
    let mut shifted = tl.clone();
    for tr in &mut shifted.tracks {
        tr.clips.retain(|c| c.start - SEC <= t && t < c.end() + 6 * SEC);
    }
    let mut layers = StillLayers { lib: &mut lib };
    let rgba = comp.frame_rgba(&shifted, t, &app.effects, &mut layers)?;
    super::text::encode_png(w, h, &rgba)
}

/// Seeks straight to the wanted frame instead of decoding from the clip's start.
struct StillLayers<'a, 'b> {
    lib: &'a mut Library<'b>,
}

impl Layers for StillLayers<'_, '_> {
    fn pixels(&mut self, clip: &Clip, local: Us) -> Result<Option<super::decode::Pixels>> {
        if let Source::Media { in_us, .. } = &clip.source {
            let mut c = clip.clone();
            c.props.remove("speed");
            let total = self.lib.media.values().find(|m| matches!(&clip.source, Source::Media { media, .. } if *media == m.id)).map_or(0, |m| m.duration);
            let at = in_us + clip.source_offset(local);
            if let Source::Media { in_us, .. } = &mut c.source {
                *in_us = if total > 0 { at.min(total - SEC / 10).max(0) } else { 0 };
            }
            return self.lib.pixels(&c, 0);
        }
        self.lib.pixels(clip, local)
    }
}
