//! Read access to everything measured in a recording.

use crate::app::App;
use crate::db::{blob_to_vec, json};
use crate::error::Result;
use crate::timeline::{SEC, Us, to_secs};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize)]
pub struct Utt {
    pub id: i64,
    pub start: Us,
    pub end: Us,
    pub text: String,
    /// (start, end, word) in media time.
    #[serde(skip)]
    pub words: Vec<(Us, Us, String)>,
    pub speaker: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Sound {
    pub start: Us,
    pub end: Us,
    pub label: String,
    pub score: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Frame {
    pub t: Us,
    pub path: String,
    pub tags: BTreeMap<String, f64>,
    pub ocr: String,
    /// [x, y, w, h, score] as fractions of the picture.
    pub faces: Vec<[f64; 5]>,
}

impl Frame {
    pub fn top(&self) -> Option<&str> {
        self.tags.iter().max_by(|a, b| a.1.total_cmp(b.1)).map(|t| t.0.as_str())
    }
}

pub fn utterances(app: &App, media: &str, from: Us, to: Us) -> Result<Vec<Utt>> {
    app.db.all(
        "SELECT id, start, \"end\", text, words, speaker FROM utterances WHERE media_id=?1 AND \"end\">?2 AND start<?3 ORDER BY start",
        (media, from, to),
        |r| Ok(Utt { id: r.get(0)?, start: r.get(1)?, end: r.get(2)?, text: r.get(3)?, words: json(r, "words")?, speaker: r.get(5)? }),
    )
}

pub fn sounds(app: &App, media: &str, from: Us, to: Us) -> Result<Vec<Sound>> {
    app.db.all("SELECT start, \"end\", label, score FROM sounds WHERE media_id=?1 AND \"end\">?2 AND start<?3 ORDER BY start", (media, from, to), |r| {
        Ok(Sound { start: r.get(0)?, end: r.get(1)?, label: r.get(2)?, score: r.get(3)? })
    })
}

pub fn frames(app: &App, media: &str, from: Us, to: Us) -> Result<Vec<Frame>> {
    app.db.all("SELECT t, path, tags, ocr, faces FROM frames WHERE media_id=?1 AND t>=?2 AND t<?3 ORDER BY t", (media, from, to), |r| {
        Ok(Frame { t: r.get(0)?, path: r.get(1)?, tags: json(r, "tags")?, ocr: r.get(3)?, faces: json(r, "faces")? })
    })
}

/// (time, dB) samples.
pub fn loudness(app: &App, media: &str, from: Us, to: Us) -> Result<Vec<(Us, f32)>> {
    let seg = super::analyze::SEGMENT;
    let rows = app.db.all("SELECT idx, hop, data FROM loudness WHERE media_id=?1 AND idx BETWEEN ?2 AND ?3 ORDER BY idx", (media, from / seg, to / seg), |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, Vec<u8>>(2)?))
    })?;
    Ok(rows
        .into_iter()
        .flat_map(|(i, hop, b)| blob_to_vec(&b).into_iter().enumerate().map(move |(k, v)| (i * seg + k as i64 * hop, v)).collect::<Vec<_>>())
        .filter(|x| x.0 >= from && x.0 < to)
        .collect())
}

/// (number, name, seconds of speech) of everyone heard.
pub fn speakers(app: &App, media: &str) -> Result<Vec<(i64, Option<String>, f64)>> {
    app.db.all("SELECT idx, name, seconds FROM speakers WHERE media_id=?1 ORDER BY idx", [media], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
}

pub fn rename_speaker(app: &App, media: &str, idx: i64, name: &str) -> Result<()> {
    if app.db.exec("UPDATE speakers SET name=?3 WHERE media_id=?1 AND idx=?2", (media, idx, name.trim()))? == 0 {
        return Err(crate::error::Error::NotFound(format!("speaker {idx}")));
    }
    app.db.notify("analysis", media);
    Ok(())
}

pub fn speaker_names(app: &App, media: &str) -> Result<BTreeMap<i64, String>> {
    Ok(app.db.all("SELECT idx, name FROM speakers WHERE media_id=?1", [media], |r| Ok((r.get(0)?, r.get::<_, Option<String>>(1)?.unwrap_or_default())))?.into_iter().collect())
}

pub fn median(v: &mut [f32]) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f32::total_cmp);
    v[v.len() / 2]
}

/// Moments clearly louder than the surroundings.
pub fn peaks(loud: &[(Us, f32)]) -> Vec<(Us, f32)> {
    let mut v: Vec<f32> = loud.iter().map(|x| x.1).filter(|x| *x > -60.0).collect();
    let mid = median(&mut v);
    let mut out: Vec<(Us, f32)> = vec![];
    for (t, db) in loud {
        let over = db - mid;
        if over < 8.0 {
            continue;
        }
        match out.last_mut() {
            Some(l) if t - l.0 < 10 * SEC => {
                if over > l.1 {
                    *l = (*t, over);
                }
            }
            _ => out.push((*t, over)),
        }
    }
    out
}

/// Time-ordered notes on `[from, to)`: speech, sounds, picture. Times are seconds from `from`.
pub fn digest(app: &App, media: &str, from: Us, to: Us) -> Result<String> {
    let names = speaker_names(app, media)?;
    let rel = |t: Us| to_secs((t - from).max(0));
    let mut lines: Vec<(Us, String)> = vec![];
    for u in utterances(app, media, from, to)? {
        let who = u.speaker.and_then(|s| names.get(&s)).map_or(String::new(), |n| format!("{n}: "));
        lines.push((u.start, format!("[{:.0}-{:.0}] {who}{}", rel(u.start), rel(u.end), u.text)));
    }
    for s in sounds(app, media, from, to)? {
        // Background music says little about the story.
        if s.label != "music" {
            lines.push((s.start, format!("[{:.0}] <{} {:.0}s>", rel(s.start), s.label, to_secs(s.end - s.start))));
        }
    }
    for (t, over) in peaks(&loudness(app, media, from, to)?) {
        lines.push((t, format!("[{:.0}] <sudden loud moment +{over:.0} dB>", rel(t))));
    }
    let (mut tag, mut text) = (String::new(), String::new());
    for f in frames(app, media, from, to)? {
        let top = f.top().unwrap_or("").to_string();
        let new_text = !f.ocr.is_empty() && f.ocr != text;
        if top != tag || new_text {
            let ocr = if new_text { format!(" | on-screen text: {}", f.ocr.chars().take(160).collect::<String>()) } else { String::new() };
            lines.push((f.t, format!("[{:.0}] <screen: {top}{ocr}>", rel(f.t))));
        }
        tag = top;
        if new_text {
            text = f.ocr;
        }
    }
    lines.sort_by_key(|l| l.0);
    Ok(lines.into_iter().map(|l| l.1).collect::<Vec<_>>().join("\n"))
}
