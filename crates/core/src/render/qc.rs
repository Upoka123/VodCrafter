//! Checks timelines before rendering and finished files afterwards.

use crate::error::Result;
use crate::ff::{Ff, Probe};
use crate::media::Media;
use crate::project::LibraryContext;
use crate::timeline::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Issue {
    /// error | warning | info
    pub level: String,
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub t: Option<Us>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<Us>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clip: Option<String>,
}

fn issue(level: &str, code: &str, message: String, t: Option<Us>) -> Issue {
    Issue { level: level.into(), code: code.into(), message, t, end: None, clip: None }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Report {
    pub passed: bool,
    pub issues: Vec<Issue>,
    #[serde(default)]
    pub loudness: Option<f64>,
    #[serde(default)]
    pub true_peak: Option<f64>,
    #[serde(default)]
    pub fixes: Vec<String>,
}

pub fn clock(t: Us) -> String {
    let s = t / SEC;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// Union of the time covered by visible, non-text picture clips.
fn covered(tl: &Timeline) -> Vec<(Us, Us)> {
    let mut spans: Vec<(Us, Us)> = tl.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.hidden).flat_map(|t| &t.clips).filter(|c| !c.disabled).map(|c| (c.start, c.end())).collect();
    spans.sort();
    let mut out: Vec<(Us, Us)> = vec![];
    for s in spans {
        match out.last_mut() {
            Some(l) if s.0 <= l.1 + 2000 => l.1 = l.1.max(s.1),
            _ => out.push(s),
        }
    }
    out
}

pub fn gaps(tl: &Timeline) -> Vec<(Us, Us)> {
    let (mut at, mut out, end) = (0, vec![], tl.duration());
    for (a, b) in covered(tl) {
        if a > at + 2000 {
            out.push((at, a));
        }
        at = b;
    }
    if end > at + 2000 {
        out.push((at, end));
    }
    out
}

pub fn check_timeline(app: &crate::app::App, tl: &Timeline) -> Result<Vec<Issue>> {
    let mut out = vec![];
    if tl.duration() == 0 {
        out.push(issue("error", "empty", "The timeline is empty.".into(), None));
        return Ok(out);
    }
    if let Err(e) = ops::validate(tl, &LibraryContext::new(app)?) {
        out.push(issue("error", "invalid", e.to_string(), None));
    }
    let media: HashMap<String, Media> = crate::media::list(app, None)?.into_iter().map(|m| (m.id.clone(), m)).collect();
    for id in tl.media_ids() {
        match media.get(&id) {
            Some(m) if !m.online => out.push(issue("error", "missing_media", format!("The source file of \"{}\" is missing: {}", m.name, m.path), None)),
            _ => {}
        }
    }
    for (a, b) in gaps(tl) {
        out.push(Issue { end: Some(b), ..issue("warning", "gap", format!("No picture from {} to {}.", clock(a), clock(b)), Some(a)) });
    }
    let end = tl.duration();
    for t in &tl.tracks {
        for c in &t.clips {
            let mut add = |level: &str, code: &str, msg: String| out.push(Issue { clip: Some(c.id.clone()), ..issue(level, code, msg, Some(c.start)) });
            if let Source::Media { media: id, in_us, .. } = &c.source {
                if let Some(m) = media.get(id).filter(|m| m.duration > 0) {
                    let over = in_us + c.source_offset(c.duration) - m.duration;
                    if over > SEC / 10 {
                        add("warning", "past_source", format!("A clip at {} runs {:.1}s past the end of its source and will freeze.", clock(c.start), to_secs(over)));
                    }
                }
            }
            if let Source::Text { text, words, .. } = &c.source {
                if text.trim().is_empty() {
                    add("warning", "empty_text", format!("Empty text at {}.", clock(c.start)));
                }
                if !words.is_empty() && c.duration < SEC / 5 {
                    add("info", "short_caption", format!("The caption at {} is on screen for only {:.2}s.", clock(c.start), to_secs(c.duration)));
                }
                if words.iter().any(|w| w.t > c.duration) {
                    add("warning", "caption_timing", format!("Caption words at {} fall outside the caption.", clock(c.start)));
                }
            }
            if t.kind == TrackKind::Text && c.end() == end && covered(tl).last().is_some_and(|l| l.1 + SEC < end) {
                add("warning", "text_overhang", "Text continues after the picture ends.".into());
            }
        }
    }
    Ok(out)
}

fn intervals(log: &str, start: &str, end: &str) -> Vec<(Us, Us)> {
    let grab = |line: &str, key: &str| line.split(key).nth(1).and_then(|r| r.trim_start_matches([':', '=', ' ']).split([' ', '|']).next()).and_then(|v| v.trim().parse::<f64>().ok()).map(secs);
    let (mut out, mut open) = (vec![], None);
    for l in log.lines() {
        if let Some(a) = grab(l, start) {
            open = Some(a);
        }
        if let (Some(b), Some(a)) = (grab(l, end), open) {
            out.push((a, b));
            open = None;
        }
    }
    if let Some(a) = open {
        out.push((a, Us::MAX));
    }
    out
}

fn overlap(a: (Us, Us), list: &[(Us, Us)]) -> Us {
    list.iter().map(|b| (a.1.min(b.1) - a.0.max(b.0)).max(0)).sum()
}

/// Examines the encoded file itself: a clean encoder exit does not prove a good video.
pub fn check_render(ff: &Ff, path: &Path, tl: &Timeline, size: (u32, u32), range: (Us, Us), has_audio: bool) -> Result<Report> {
    let mut r = Report::default();
    let expect = range.1 - range.0;
    let p: Probe = match ff.probe(path) {
        Ok(p) => p,
        Err(e) => {
            r.issues.push(issue("error", "corrupt", format!("The file cannot be read: {e}"), None));
            return Ok(r);
        }
    };
    match &p.video {
        None => r.issues.push(issue("error", "no_video", "The file has no picture.".into(), None)),
        Some(v) if (v.width, v.height) != size => r.issues.push(issue("error", "size", format!("The picture is {}×{} instead of {}×{}.", v.width, v.height, size.0, size.1), None)),
        _ => {}
    }
    if (p.duration - expect).abs() > SEC / 4 {
        r.issues.push(issue("error", "duration", format!("The file is {:.2}s long instead of {:.2}s.", to_secs(p.duration), to_secs(expect)), None));
    }
    let file = path.to_string_lossy().to_string();
    // One decode pass for all picture checks; any decode error means a damaged stream.
    let log = match ff.log_output(&["-xerror", "-i", &file, "-an", "-vf", "scale=320:-2,blackdetect=d=0.4:pix_th=0.06,freezedetect=n=-62dB:d=4", "-f", "null", "-"]) {
        Ok(l) => l,
        Err(e) => {
            r.issues.push(issue("error", "corrupt", format!("The picture stream is damaged: {e}"), None));
            return Ok(r);
        }
    };
    let gaps: Vec<_> = gaps(tl).into_iter().map(|g| (g.0 - range.0, g.1 - range.0)).collect();
    // Solid and still clips are allowed to stand still.
    let static_ok: Vec<(Us, Us)> = tl
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Video)
        .flat_map(|t| &t.clips)
        .filter(|c| !matches!(c.source, Source::Media { .. }))
        .map(|c| (c.start - range.0, c.end() - range.0))
        .chain(gaps.iter().copied())
        .collect();
    for (a, b) in intervals(&log, "black_start", "black_end") {
        let b = b.min(expect);
        let intended = overlap((a, b), &static_ok) * 10 >= (b - a) * 8;
        let level = if intended { "info" } else { "warning" };
        r.issues.push(Issue { end: Some(b), ..issue(level, "black", format!("Black picture from {} for {:.1}s{}.", clock(a), to_secs(b - a), if intended { " (no clip there)" } else { "" }), Some(a)) });
    }
    for (a, b) in intervals(&log, "freeze_start", "freeze_end") {
        let b = b.min(expect);
        if overlap((a, b), &static_ok) * 10 < (b - a) * 8 {
            r.issues.push(Issue { end: Some(b), ..issue("warning", "frozen", format!("The picture stands still from {} for {:.1}s.", clock(a), to_secs(b - a)), Some(a)) });
        }
    }
    if has_audio {
        if p.audio.is_empty() {
            r.issues.push(issue("error", "no_audio", "The file has no sound.".into(), None));
        } else {
            let log = ff.log_output(&["-i", &file, "-vn", "-af", "silencedetect=n=-55dB:d=3,ebur128=peak=true:framelog=quiet", "-f", "null", "-"])?;
            for (a, b) in intervals(&log, "silence_start", "silence_end") {
                let b = b.min(expect);
                r.issues.push(Issue { end: Some(b), ..issue("warning", "silence", format!("Silence from {} for {:.1}s.", clock(a), to_secs(b - a)), Some(a)) });
            }
            let (l, tp) = parse_ebur(&log);
            r.loudness = l;
            r.true_peak = tp;
            if tp.is_some_and(|p| p > 0.3) {
                r.issues.push(issue("warning", "clipping", format!("The sound peaks at {:+.1} dBTP and may distort.", tp.unwrap()), None));
            }
            if let Some(d) = av_offset(ff, &file)?.filter(|d| d.abs() > 0.08) {
                r.issues.push(issue("error", "sync", format!("Sound and picture lengths differ by {:.0} ms.", d * 1000.0), None));
            }
        }
    }
    r.passed = !r.issues.iter().any(|i| i.level == "error");
    Ok(r)
}

/// Largest difference between the start and end of the audio and video streams, in seconds.
fn av_offset(ff: &Ff, file: &str) -> Result<Option<f64>> {
    let mut c = std::process::Command::new(&ff.ffprobe);
    let out = crate::ff::quiet(&mut c).args(["-v", "error", "-show_entries", "stream=codec_type,start_time,duration", "-of", "json", file]).output()?;
    let j: serde_json::Value = serde_json::from_slice(&out.stdout)?;
    let get = |ty: &str| {
        let s = j["streams"].as_array()?.iter().find(|s| s["codec_type"] == ty)?.clone();
        let f = |k: &str| s[k].as_str()?.parse::<f64>().ok();
        Some((f("start_time")?, f("start_time")? + f("duration")?))
    };
    Ok(match (get("video"), get("audio")) {
        (Some(v), Some(a)) => {
            let (s, e) = (a.0 - v.0, a.1 - v.1);
            Some(if s.abs() > e.abs() { s } else { e })
        }
        _ => None,
    })
}

/// Integrated loudness (LUFS) and true peak (dBTP) from an ebur128 summary.
pub fn parse_ebur(log: &str) -> (Option<f64>, Option<f64>) {
    let tail = log.rsplit("Summary:").next().unwrap_or("");
    let val = |key: &str| tail.lines().find_map(|l| l.trim().strip_prefix(key)).and_then(|r| r.split_whitespace().next()?.parse::<f64>().ok());
    (val("I:"), val("Peak:"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_filter_logs() {
        let l = "[blackdetect @ 0] black_start:1.5 black_end:2.5 black_duration:1\n[silencedetect @ 1] silence_start: 3\n[silencedetect @ 1] silence_end: 7.25 | silence_duration: 4.25\n[freezedetect] lavfi.freezedetect.freeze_start: 9";
        assert_eq!(intervals(l, "black_start", "black_end"), vec![(secs(1.5), secs(2.5))]);
        assert_eq!(intervals(l, "silence_start", "silence_end"), vec![(secs(3.0), secs(7.25))]);
        assert_eq!(intervals(l, "freeze_start", "freeze_end"), vec![(secs(9.0), Us::MAX)]);
        assert_eq!(parse_ebur("x\nSummary:\n\n  Integrated loudness:\n    I:         -14.2 LUFS\n  True peak:\n    Peak:       -1.0 dBFS"), (Some(-14.2), Some(-1.0)));
    }
}
