//! Locating and running FFmpeg/FFprobe.

use crate::error::{Error, Result};
use crate::timeline::{SEC, Us};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;

#[derive(Debug, Clone)]
pub struct Ff {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

/// Keeps child processes from flashing console windows in the desktop app.
pub fn quiet(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

/// Kills the process when dropped, so abandoned decoders never linger.
pub struct Proc(pub Child);
impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn exe(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

impl Ff {
    pub fn locate(configured: &str) -> Result<Ff> {
        let mut dirs: Vec<PathBuf> = vec![];
        if !configured.is_empty() {
            dirs.push(configured.into());
        }
        if let Some(d) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
            dirs.push(d.join("ffmpeg"));
            dirs.push(d);
        }
        dirs.extend(std::env::var_os("PATH").iter().flat_map(std::env::split_paths));
        dirs.iter()
            .map(|d| Ff { ffmpeg: d.join(exe("ffmpeg")), ffprobe: d.join(exe("ffprobe")) })
            .find(|f| f.ffmpeg.is_file() && f.ffprobe.is_file())
            .ok_or_else(|| Error::Ffmpeg("FFmpeg was not found. Install it or set its folder in Settings.".into()))
    }

    pub fn cmd(&self) -> Command {
        let mut c = Command::new(&self.ffmpeg);
        quiet(&mut c).args(["-hide_banner", "-nostdin", "-loglevel", "error"]);
        c
    }

    pub fn probe(&self, path: &Path) -> Result<Probe> {
        let mut c = Command::new(&self.ffprobe);
        let out = quiet(&mut c)
            .args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"])
            .arg(path)
            .output()?;
        if !out.status.success() {
            return Err(Error::Ffmpeg(format!("cannot read this file: {}", last_line(&out.stderr))));
        }
        Probe::parse(&serde_json::from_slice(&out.stdout)?)
    }

    /// Runs FFmpeg to completion, reporting progress in µs of output time. `cancel` is polled.
    pub fn run(&self, args: &[String], mut progress: impl FnMut(Us), cancel: &dyn Fn() -> bool) -> Result<()> {
        let mut c = self.cmd();
        c.args(["-progress", "pipe:1", "-stats_period", "0.5", "-y"]).args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut p = Proc(c.spawn()?);
        let err = drain(p.0.stderr.take().unwrap());
        for line in BufReader::new(p.0.stdout.take().unwrap()).lines() {
            if cancel() {
                return Err(Error::Cancelled);
            }
            if let Some(v) = line?.strip_prefix("out_time_us=").and_then(|v| v.parse::<i64>().ok()) {
                progress(v);
            }
        }
        let status = p.0.wait()?;
        let err = err.join().unwrap_or_default();
        if status.success() { Ok(()) } else { Err(Error::Ffmpeg(last_line(err.as_bytes()))) }
    }

    /// Runs an analysis filter and returns its log output.
    pub fn log_output(&self, args: &[&str]) -> Result<String> {
        let mut c = Command::new(&self.ffmpeg);
        let out = quiet(&mut c).args(["-hide_banner", "-nostdin", "-nostats"]).args(args).output()?;
        let log = String::from_utf8_lossy(&out.stderr).into_owned();
        if out.status.success() { Ok(log) } else { Err(Error::Ffmpeg(last_line(&out.stderr))) }
    }

    /// An encoder being compiled in does not mean the GPU supports it, so try it once.
    pub fn encoder_works(&self, name: &str) -> bool {
        static CACHE: OnceLock<parking_lot::Mutex<std::collections::HashMap<String, bool>>> = OnceLock::new();
        let cache = CACHE.get_or_init(Default::default);
        if let Some(v) = cache.lock().get(name) {
            return *v;
        }
        let ok = self
            .cmd()
            .args(["-f", "lavfi", "-i", "color=black:s=320x240:r=30:d=0.2", "-pix_fmt", "yuv420p", "-c:v", name, "-f", "null", "-"])
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        cache.lock().insert(name.into(), ok);
        ok
    }
}

/// Reads a pipe on its own thread, keeping only the tail.
pub fn drain(mut r: impl Read + Send + 'static) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let (mut tail, mut buf) = (Vec::new(), [0u8; 4096]);
        while let Ok(n) = r.read(&mut buf) {
            if n == 0 {
                break;
            }
            tail.extend_from_slice(&buf[..n]);
            if tail.len() > 32_768 {
                tail.drain(..16_384);
            }
        }
        String::from_utf8_lossy(&tail).into_owned()
    })
}

pub fn last_line(b: &[u8]) -> String {
    let s = String::from_utf8_lossy(b);
    let lines: Vec<&str> = s.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(2)..].join(" | ")
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Probe {
    pub container: String,
    pub duration: Us,
    pub bit_rate: u64,
    pub video: Option<VideoStream>,
    pub audio: Vec<AudioStream>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoStream {
    pub codec: String,
    /// Display size, after rotation.
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub pix_fmt: String,
    /// Colour matrix named by the file; empty when it says nothing.
    pub matrix: String,
    pub still: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioStream {
    pub codec: String,
    pub channels: u32,
    pub sample_rate: u32,
    pub title: String,
    pub language: String,
}

impl Probe {
    fn parse(j: &serde_json::Value) -> Result<Probe> {
        let num = |v: &serde_json::Value| v.as_str().and_then(|s| s.parse::<f64>().ok()).or(v.as_f64());
        let ratio = |v: &serde_json::Value| {
            let (a, b) = v.as_str()?.split_once('/')?;
            let (a, b) = (a.parse::<f64>().ok()?, b.parse::<f64>().ok()?);
            (b > 0.0 && a > 0.0).then_some(a / b)
        };
        let f = &j["format"];
        let mut p = Probe {
            container: f["format_name"].as_str().unwrap_or("").into(),
            duration: (num(&f["duration"]).unwrap_or(0.0) * SEC as f64) as Us,
            bit_rate: num(&f["bit_rate"]).unwrap_or(0.0) as u64,
            ..Default::default()
        };
        for s in j["streams"].as_array().into_iter().flatten() {
            let codec = s["codec_name"].as_str().unwrap_or("").to_string();
            match s["codec_type"].as_str() {
                Some("video") if p.video.is_none() && s["disposition"]["attached_pic"] != 1 => {
                    let (mut w, mut h) = (s["width"].as_u64().unwrap_or(0) as u32, s["height"].as_u64().unwrap_or(0) as u32);
                    if let Some(sar) = s["sample_aspect_ratio"].as_str().and_then(|v| v.split_once(':')) {
                        if let (Ok(a), Ok(b)) = (sar.0.parse::<f64>(), sar.1.parse::<f64>()) {
                            if a > 0.0 && b > 0.0 && a != b {
                                w = (w as f64 * a / b).round() as u32;
                            }
                        }
                    }
                    let rot = s["side_data_list"].as_array().into_iter().flatten().find_map(|d| d["rotation"].as_f64()).unwrap_or(0.0);
                    if (rot.abs() as i64) % 180 == 90 {
                        std::mem::swap(&mut w, &mut h);
                    }
                    let still = p.container.contains("image2") || p.container.ends_with("_pipe") || matches!(codec.as_str(), "png" | "mjpeg" | "webp" | "bmp") && p.duration < SEC / 5;
                    p.video = Some(VideoStream {
                        codec,
                        width: w,
                        height: h,
                        fps: ratio(&s["avg_frame_rate"]).or_else(|| ratio(&s["r_frame_rate"])).unwrap_or(30.0),
                        pix_fmt: s["pix_fmt"].as_str().unwrap_or("").into(),
                        matrix: s["color_space"].as_str().filter(|m| *m != "unknown").unwrap_or("").into(),
                        still,
                    });
                }
                Some("audio") => p.audio.push(AudioStream {
                    codec,
                    channels: s["channels"].as_u64().unwrap_or(2) as u32,
                    sample_rate: num(&s["sample_rate"]).unwrap_or(48000.0) as u32,
                    title: s["tags"]["title"].as_str().unwrap_or("").into(),
                    language: s["tags"]["language"].as_str().unwrap_or("").into(),
                }),
                _ => {}
            }
        }
        if p.video.is_none() && p.audio.is_empty() {
            return Err(Error::Ffmpeg("the file contains no video or audio".into()));
        }
        if p.video.as_ref().is_some_and(|v| v.still) {
            p.duration = 0;
        }
        Ok(p)
    }

    /// Whether the webview can play the original directly.
    pub fn web_playable(&self) -> bool {
        let container = self.container.contains("mp4") || self.container.contains("webm");
        let video = self.video.as_ref().is_none_or(|v| match v.codec.as_str() {
            "h264" => v.pix_fmt.starts_with("yuv420p") || v.pix_fmt.starts_with("yuvj420p"),
            "vp8" | "vp9" | "av1" => true,
            _ => v.still,
        } && !v.pix_fmt.contains("10"));
        let audio = self.audio.first().is_none_or(|a| matches!(a.codec.as_str(), "aac" | "mp3" | "opus" | "vorbis" | "flac"));
        let audio_file = self.video.is_none() && ["mp3", "wav", "ogg", "flac", "aac"].iter().any(|c| self.container.contains(c));
        (container || audio_file || self.video.as_ref().is_some_and(|v| v.still)) && video && (audio || audio_file)
    }
}
