//! Validated edit operations. The UI, the assistant, the MCP server and the automatic editor all
//! change timelines through [`apply`]; a batch either applies completely or not at all.

use super::model::*;
use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

pub const MIN_CLIP: Us = 10_000;

/// What the operations need to know about source media and the effect registry.
pub trait Context {
    /// Duration of the media, `Some(0)` for stills (unbounded), `None` if it does not exist.
    fn media_duration(&self, id: &str) -> Option<Us>;
    fn has_audio(&self, id: &str) -> bool;
    fn has_video(&self, id: &str) -> bool;
    /// `Err` with the known kinds when an effect/transition kind or parameter does not exist.
    fn check_effect(&self, kind: &str, transition: bool, params: &std::collections::BTreeMap<String, Value>) -> Result<()>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Edge {
    Start,
    End,
}

/// What happens when a clip lands on occupied space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Collision {
    /// Use a free compatible track, creating one if necessary. Never destroys content.
    #[default]
    NewTrack,
    /// Push later clips on the track to the right.
    Insert,
    /// Replace whatever is underneath.
    Overwrite,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    AddTrack { kind: TrackKind, #[serde(default)] name: Option<String>, #[serde(default)] index: Option<usize>, #[serde(default)] id: Option<String> },
    RemoveTrack { track: String },
    MoveTrack { track: String, index: usize },
    UpdateTrack { track: String, patch: Json },
    AddClip { #[serde(default)] track: Option<String>, clip: Clip, #[serde(default)] collision: Collision },
    RemoveClips { clips: Vec<String>, #[serde(default)] ripple: bool },
    MoveClips { clips: Vec<String>, #[serde(default)] delta: Us, #[serde(default)] track: Option<String>, #[serde(default)] collision: Collision },
    DuplicateClips { clips: Vec<String> },
    TrimClip { clip: String, edge: Edge, to: Us, #[serde(default)] ripple: bool },
    SplitClips { at: Us, #[serde(default)] clips: Option<Vec<String>> },
    /// Slip the source under a clip without moving it.
    SlipClip { clip: String, delta: Us },
    UpdateClip { clip: String, patch: Json },
    SetProp { clips: Vec<String>, prop: String, value: Option<Value> },
    /// `target` is a clip property, or `effect_id.param`. `t` is relative to the clip start.
    SetKeyframe { clip: String, target: String, t: Us, v: f64, #[serde(default)] e: Ease },
    RemoveKeyframe { clip: String, target: String, t: Us },
    AddEffect { clips: Vec<String>, kind: String, #[serde(default)] params: std::collections::BTreeMap<String, Value>, #[serde(default)] index: Option<usize> },
    UpdateEffect { clip: String, effect: String, patch: Json },
    RemoveEffect { clip: String, effect: String },
    MoveEffect { clip: String, effect: String, index: usize },
    /// `kind: null` removes the transition.
    SetTransition { clip: String, edge: Edge, kind: Option<String>, #[serde(default = "half_second")] duration: Us, #[serde(default)] params: std::collections::BTreeMap<String, Value> },
    /// Merge-patches the style of text clips (all on a track, or the given ones).
    StyleText { #[serde(default)] track: Option<String>, #[serde(default)] clips: Option<Vec<String>>, patch: Json },
    /// Removes a time range from every unlocked track; `ripple` closes the hole.
    CutRange { start: Us, end: Us, #[serde(default = "yes")] ripple: bool },
    CloseGaps { track: String },
    DetachAudio { clip: String },
    AddMarker { t: Us, #[serde(default)] label: String, #[serde(default)] color: Option<String> },
    UpdateMarker { marker: String, patch: Json },
    RemoveMarker { marker: String },
    UpdateSettings { patch: Json },
}

fn half_second() -> Us {
    SEC / 2
}
fn yes() -> bool {
    true
}

/// Applies a batch atomically and returns the ids of clips/tracks/effects it created.
pub fn apply(tl: &mut Timeline, ops: &[Op], ctx: &dyn Context) -> Result<Vec<String>> {
    let mut next = tl.clone();
    let mut created = vec![];
    for (i, op) in ops.iter().enumerate() {
        apply_one(&mut next, op, ctx, &mut created).map_err(|e| match (ops.len(), e) {
            (1, e) => e,
            (_, e) => Error::Invalid(format!("operation {} failed, nothing was changed: {e}", i + 1)),
        })?;
    }
    validate(&next, ctx)?;
    *tl = next;
    Ok(created)
}

fn track_mut<'a>(tl: &'a mut Timeline, id: &str) -> Result<&'a mut Track> {
    tl.tracks.iter_mut().find(|t| t.id == id).ok_or_else(|| Error::NotFound(format!("track {id}")))
}

fn unlocked(t: &Track) -> Result<()> {
    if t.locked { Err(Error::Conflict(format!("track \"{}\" is locked", t.name))) } else { Ok(()) }
}

fn locate(tl: &Timeline, id: &str) -> Result<(usize, usize)> {
    let pos = tl.find_clip(id).ok_or_else(|| Error::NotFound(format!("clip {id}")))?;
    unlocked(&tl.tracks[pos.0])?;
    Ok(pos)
}

fn clip_mut<'a>(tl: &'a mut Timeline, id: &str) -> Result<&'a mut Clip> {
    let (t, c) = locate(tl, id)?;
    Ok(&mut tl.tracks[t].clips[c])
}

/// RFC 7386 merge patch.
pub fn merge(target: &mut Json, patch: &Json) {
    match (target, patch) {
        (Json::Object(t), Json::Object(p)) => {
            for (k, v) in p {
                if v.is_null() {
                    t.remove(k);
                } else {
                    merge(t.entry(k.clone()).or_insert(Json::Null), v);
                }
            }
        }
        (t, p) => *t = p.clone(),
    }
}

fn patched<T: Serialize + serde::de::DeserializeOwned>(value: &T, patch: &Json, forbid: &[&str]) -> Result<T> {
    let Some(obj) = patch.as_object() else { return Err(Error::invalid("patch must be an object")) };
    if let Some(k) = forbid.iter().find(|k| obj.contains_key(**k)) {
        return Err(Error::Invalid(format!("\"{k}\" cannot be changed with a patch; use the dedicated operation")));
    }
    let mut json = serde_json::to_value(value)?;
    // Unknown keys would silently vanish on deserialisation, so report them.
    let before = json.clone();
    merge(&mut json, patch);
    let next: T = serde_json::from_value(json).map_err(|e| Error::Invalid(format!("invalid patch: {e}")))?;
    let after = serde_json::to_value(&next)?;
    if after == before && !obj.is_empty() {
        let mut probe = before.clone();
        merge(&mut probe, patch);
        if probe != before {
            let ignored: Vec<_> = obj.keys().filter(|k| probe.get(*k) != after.get(*k)).cloned().collect();
            let defaults_only = ignored.iter().all(|k| {
                matches!(obj[k], Json::Bool(false)) || obj[k].as_f64() == Some(0.0) || obj[k].as_f64() == Some(1.0)
                    || matches!(obj[k].as_str(), Some("normal" | "contain")) || obj[k].as_array().is_some_and(|a| a.is_empty())
                    || obj[k].as_object().is_some_and(|a| a.is_empty())
            });
            if !defaults_only {
                return Err(Error::Invalid(format!("unknown field(s): {}", ignored.join(", "))));
            }
        }
    }
    Ok(next)
}

/// Removes `by` µs from the head of a clip, keeping content and animation in place.
fn cut_head(c: &mut Clip, by: Us) {
    let skip = c.source_offset(by);
    if let Source::Media { in_us, .. } = &mut c.source {
        *in_us += skip;
    }
    shift_local(c, -by);
    c.start += by;
    c.duration -= by;
}

fn shift_local(c: &mut Clip, d: Us) {
    let shift = |v: &mut Value| {
        if let Value::Keyed { k } = v {
            k.iter_mut().for_each(|k| k.t += d);
        }
    };
    c.props.values_mut().for_each(shift);
    c.effects.iter_mut().flat_map(|e| e.params.values_mut()).for_each(shift);
    if let Source::Text { words, .. } = &mut c.source {
        words.iter_mut().for_each(|w| w.t += d);
    }
}

fn fresh_ids(c: &mut Clip) {
    c.id = new_id();
    c.effects.iter_mut().for_each(|e| e.id = new_id());
}

/// Splits at timeline time `at`; returns the right half.
pub fn split(c: &mut Clip, at: Us) -> Option<Clip> {
    if at < c.start + MIN_CLIP || at > c.end() - MIN_CLIP {
        return None;
    }
    let mut right = c.clone();
    fresh_ids(&mut right);
    let local = at - c.start;
    cut_head(&mut right, local);
    right.transition_in = None;
    right.anim_in = None;
    right.fade_in = 0;
    c.duration = local;
    c.transition_out = None;
    c.anim_out = None;
    c.fade_out = 0;
    // Captions divide their words between the halves.
    if let (Source::Text { words: lw, text: lt, .. }, Source::Text { words: rw, text: rt, .. }) = (&mut c.source, &mut right.source) {
        if !lw.is_empty() {
            let keep = lw.iter().filter(|w| w.t + w.d / 2 < local).count();
            if keep > 0 && keep < lw.len() {
                lw.truncate(keep);
                rw.drain(..keep);
                let join = |w: &[Word]| w.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
                *lt = join(lw);
                *rt = join(rw);
            }
        }
    }
    Some(right)
}

fn clear_space(track: &mut Track, start: Us, end: Us) {
    let mut out = vec![];
    for mut c in std::mem::take(&mut track.clips) {
        if c.end() <= start || c.start >= end {
            out.push(c);
            continue;
        }
        if c.end() > end {
            if c.start < start {
                if let Some(right) = split(&mut c, end) {
                    out.push(right);
                }
            } else if c.end() - end >= MIN_CLIP {
                let by = end - c.start;
                cut_head(&mut c, by);
                c.transition_in = None;
                out.push(c);
                continue;
            }
        }
        if c.start < start && start - c.start >= MIN_CLIP {
            c.duration = start - c.start;
            c.transition_out = None;
            out.push(c);
        }
    }
    track.clips = out;
    track.sort();
}

fn place(tl: &mut Timeline, track: usize, clip: Clip, collision: Collision) -> usize {
    let (start, end) = (clip.start, clip.end());
    let target = match collision {
        _ if tl.tracks[track].is_free(start, end, &[]) => track,
        Collision::Overwrite => {
            clear_space(&mut tl.tracks[track], start, end);
            track
        }
        Collision::Insert => {
            // Insert before the clip whose middle is after the drop point, never inside one.
            let t = &mut tl.tracks[track];
            let at = t.clips.iter().find(|c| c.end() > start).map_or(start, |c| {
                if start > c.start + c.duration / 2 { c.end() } else { c.start }
            });
            let mut clip = clip;
            clip.start = at;
            let d = clip.duration;
            t.clips.iter_mut().filter(|c| c.start >= at).for_each(|c| c.start += d);
            t.clips.push(clip);
            t.sort();
            return track;
        }
        Collision::NewTrack => {
            let kind = tl.tracks[track].kind;
            let free = |t: &Track| t.kind == kind && !t.locked && t.is_free(start, end, &[]);
            match (track + 1..tl.tracks.len()).chain((0..track).rev()).find(|i| free(&tl.tracks[*i])) {
                // Above for picture so the dropped clip stays visible.
                Some(i) if i > track || kind == TrackKind::Audio => i,
                _ => {
                    let n = tl.tracks.iter().filter(|t| t.kind == kind).count() + 1;
                    let name = match kind {
                        TrackKind::Video => format!("Video {n}"),
                        TrackKind::Text => format!("Text {n}"),
                        TrackKind::Audio => format!("Audio {n}"),
                    };
                    tl.tracks.insert(track + 1, Track::new(kind, &name));
                    track + 1
                }
            }
        }
    };
    tl.tracks[target].clips.push(clip);
    tl.tracks[target].sort();
    target
}

fn ripple_after(track: &mut Track, from: Us, by: Us) {
    track.clips.iter_mut().filter(|c| c.start >= from).for_each(|c| c.start -= by);
}

fn param_mut<'a>(c: &'a mut Clip, target: &str) -> Result<&'a mut Value> {
    if let Some((eid, param)) = target.split_once('.') {
        let e = c.effects.iter_mut().find(|e| e.id == eid).ok_or_else(|| Error::NotFound(format!("effect {eid}")))?;
        return Ok(e.params.entry(param.into()).or_insert(Value::Keyed { k: vec![] }));
    }
    prop_spec(target).ok_or_else(|| unknown_prop(target))?;
    Ok(c.props.entry(target.into()).or_insert(Value::Keyed { k: vec![] }))
}

fn unknown_prop(p: &str) -> Error {
    Error::Invalid(format!("unknown property \"{p}\"; available: {}", PROPS.iter().map(|p| p.id).collect::<Vec<_>>().join(", ")))
}

fn clamp_prop(id: &str, v: Value) -> Result<Value> {
    let s = prop_spec(id).ok_or_else(|| unknown_prop(id))?;
    Ok(match v {
        Value::Num(n) if n.is_finite() => Value::Num(n.clamp(s.min, s.max)),
        Value::Keyed { mut k } => {
            k.sort_by_key(|k| k.t);
            k.iter_mut().for_each(|k| k.v = k.v.clamp(s.min, s.max));
            Value::Keyed { k }
        }
        _ => return Err(Error::Invalid(format!("{id} must be a number or keyframes"))),
    })
}

/// Longest duration the clip can have given how much source is left after its in-point.
pub fn max_duration(c: &Clip, ctx: &dyn Context) -> Option<Us> {
    let Source::Media { media, in_us, .. } = &c.source else { return None };
    let total = ctx.media_duration(media).filter(|d| *d > 0)?;
    let left = (total - in_us).max(0);
    if let Some(s) = c.constant_speed() {
        return Some((left as f64 / s) as Us);
    }
    let (mut lo, mut hi) = (0, left.saturating_mul(20));
    while hi - lo > 1000 {
        let mid = (lo + hi) / 2;
        if c.source_offset(mid) <= left { lo = mid } else { hi = mid }
    }
    Some(lo)
}

fn apply_one(tl: &mut Timeline, op: &Op, ctx: &dyn Context, created: &mut Vec<String>) -> Result<()> {
    match op {
        Op::AddTrack { kind, name, index, id } => {
            let n = tl.tracks.iter().filter(|t| t.kind == *kind).count() + 1;
            let label = match kind { TrackKind::Video => "Video", TrackKind::Text => "Text", TrackKind::Audio => "Audio" };
            let mut t = Track::new(*kind, name.as_deref().unwrap_or(&format!("{label} {n}")));
            if let Some(id) = id {
                t.id = id.clone();
            }
            created.push(t.id.clone());
            let at = index.unwrap_or(tl.tracks.len()).min(tl.tracks.len());
            tl.tracks.insert(at, t);
        }
        Op::RemoveTrack { track } => {
            unlocked(track_mut(tl, track)?)?;
            tl.tracks.retain(|t| t.id != *track);
        }
        Op::MoveTrack { track, index } => {
            let from = tl.tracks.iter().position(|t| t.id == *track).ok_or_else(|| Error::NotFound(format!("track {track}")))?;
            let t = tl.tracks.remove(from);
            tl.tracks.insert((*index).min(tl.tracks.len()), t);
        }
        Op::UpdateTrack { track, patch } => {
            let t = track_mut(tl, track)?;
            let clips = std::mem::take(&mut t.clips);
            let next = patched(t, patch, &["id", "kind", "clips"]);
            t.clips = clips;
            let mut next = next?;
            next.clips = std::mem::take(&mut t.clips);
            next.volume = next.volume.clamp(0.0, 8.0);
            next.duck_db = next.duck_db.clamp(0.0, 40.0);
            *t = next;
        }
        Op::AddClip { track, clip, collision } => {
            let mut clip = clip.clone();
            if tl.clip(&clip.id).is_some() || clip.id.is_empty() {
                clip.id = new_id();
            }
            clip.start = tl.snap(clip.start.max(0));
            if let Source::Media { media, in_us, .. } = &mut clip.source {
                if ctx.media_duration(media).is_none() {
                    return Err(Error::NotFound(format!("media {media}")));
                }
                *in_us = (*in_us).max(0);
            }
            if let Some(max) = max_duration(&clip, ctx) {
                clip.duration = clip.duration.min(max);
            }
            if clip.duration < MIN_CLIP {
                return Err(Error::invalid("clip is empty or lies outside its source media"));
            }
            for (k, v) in std::mem::take(&mut clip.props) {
                let v = clamp_prop(&k, v)?;
                clip.props.insert(k, v);
            }
            let ti = match track {
                Some(id) => tl.tracks.iter().position(|t| t.id == *id).ok_or_else(|| Error::NotFound(format!("track {id}")))?,
                None => {
                    let audio_only = matches!(&clip.source, Source::Media { media, .. } if !ctx.has_video(media));
                    let want = match &clip.source {
                        _ if audio_only => TrackKind::Audio,
                        Source::Text { .. } | Source::Shape { .. } => TrackKind::Text,
                        _ => TrackKind::Video,
                    };
                    match tl.tracks.iter().position(|t| t.kind == want && !t.locked) {
                        Some(i) => i,
                        None => {
                            tl.tracks.push(Track::new(want, match want { TrackKind::Audio => "Audio 1", TrackKind::Text => "Text 1", TrackKind::Video => "Video 1" }));
                            tl.tracks.len() - 1
                        }
                    }
                }
            };
            unlocked(&tl.tracks[ti])?;
            if !tl.tracks[ti].accepts(&clip.source) {
                return Err(Error::Invalid(format!("this kind of clip cannot go on track \"{}\"", tl.tracks[ti].name)));
            }
            if tl.tracks[ti].kind == TrackKind::Audio {
                if let Source::Media { media, .. } = &clip.source {
                    if !ctx.has_audio(media) {
                        return Err(Error::invalid("this media has no audio"));
                    }
                }
            }
            created.push(clip.id.clone());
            place(tl, ti, clip, *collision);
        }
        Op::RemoveClips { clips, ripple } => {
            for id in clips {
                let (t, c) = locate(tl, id)?;
                let gone = tl.tracks[t].clips.remove(c);
                if *ripple {
                    ripple_after(&mut tl.tracks[t], gone.end(), gone.duration);
                }
            }
        }
        Op::MoveClips { clips, delta, track, collision } => {
            let mut moving = vec![];
            for id in clips {
                let (t, _) = locate(tl, id)?;
                moving.push((t, tl.clip(id).unwrap().clone()));
            }
            let earliest = moving.iter().map(|(_, c)| c.start).min().ok_or_else(|| Error::invalid("no clips given"))?;
            let delta = tl.snap((earliest + delta).max(0)) - earliest;
            // A target track shifts the whole selection by the same number of rows.
            let row_shift = match track {
                None => 0,
                Some(id) => {
                    let to = tl.tracks.iter().position(|t| t.id == *id).ok_or_else(|| Error::NotFound(format!("track {id}")))?;
                    to as i64 - moving[0].0 as i64
                }
            };
            for t in &mut tl.tracks {
                t.clips.retain(|c| !clips.contains(&c.id));
            }
            let ids: Vec<String> = tl.tracks.iter().map(|t| t.id.clone()).collect();
            moving.sort_by_key(|(_, c)| c.start);
            for (from, mut c) in moving {
                c.start += delta;
                let to = (from as i64 + row_shift).clamp(0, ids.len() as i64 - 1) as usize;
                let mut ti = tl.tracks.iter().position(|t| t.id == ids[to]).unwrap();
                if !tl.tracks[ti].accepts(&c.source) || tl.tracks[ti].locked {
                    ti = tl.tracks.iter().position(|t| t.id == ids[from]).unwrap();
                }
                place(tl, ti, c, *collision);
            }
        }
        Op::DuplicateClips { clips } => {
            let sel: Vec<_> = clips.iter().map(|id| locate(tl, id).map(|p| (p.0, tl.clip(id).unwrap().clone()))).collect::<Result<_>>()?;
            let (a, b) = (sel.iter().map(|s| s.1.start).min().unwrap_or(0), sel.iter().map(|s| s.1.end()).max().unwrap_or(0));
            let ids: Vec<String> = sel.iter().map(|s| tl.tracks[s.0].id.clone()).collect();
            for ((_, mut c), tid) in sel.into_iter().zip(ids) {
                fresh_ids(&mut c);
                c.start += b - a;
                created.push(c.id.clone());
                let ti = tl.tracks.iter().position(|t| t.id == tid).unwrap();
                place(tl, ti, c, Collision::Insert);
            }
        }
        Op::TrimClip { clip, edge, to, ripple } => {
            let to = tl.snap(*to);
            let (ti, ci) = locate(tl, clip)?;
            let prev_end = if ci > 0 { tl.tracks[ti].clips[ci - 1].end() } else { 0 };
            let next_start = tl.tracks[ti].clips.get(ci + 1).map(|c| c.start);
            let c = &mut tl.tracks[ti].clips[ci];
            let old = c.clone();
            match edge {
                Edge::Start => {
                    let mut lo = if *ripple { 0 } else { prev_end };
                    if let Source::Media { media, in_us, .. } = &c.source {
                        if ctx.media_duration(media).unwrap_or(0) > 0 {
                            lo = lo.max(c.start - (*in_us as f64 / c.prop("speed", 0).max(0.05)) as Us);
                        }
                    }
                    let to = to.clamp(lo.min(c.end() - MIN_CLIP), c.end() - MIN_CLIP);
                    let by = to - c.start;
                    if by >= 0 {
                        cut_head(c, by);
                    } else {
                        // Extending backwards runs at the clip's initial speed.
                        let s = c.prop("speed", 0).max(0.05);
                        if let Source::Media { in_us, .. } = &mut c.source {
                            *in_us = (*in_us + (by as f64 * s) as Us).max(0);
                        }
                        shift_local(c, -by);
                        c.start = to;
                        c.duration -= by;
                    }
                    if *ripple {
                        let d = old.start - c.start;
                        c.start = old.start;
                        let end = old.end();
                        tl.tracks[ti].clips.iter_mut().filter(|x| x.start >= end && x.id != old.id).for_each(|x| x.start += d);
                    }
                }
                Edge::End => {
                    let mut hi = if *ripple { Us::MAX } else { next_start.unwrap_or(Us::MAX) };
                    if let Some(max) = max_duration(c, ctx) {
                        hi = hi.min(c.start + max);
                    }
                    c.duration = to.clamp(c.start + MIN_CLIP, hi.max(c.start + MIN_CLIP)) - c.start;
                    if *ripple {
                        let d = c.duration - old.duration;
                        tl.tracks[ti].clips.iter_mut().filter(|x| x.start >= old.end() && x.id != old.id).for_each(|x| x.start += d);
                    }
                }
            }
        }
        Op::SplitClips { at, clips } => {
            let at = tl.snap(*at);
            let mut any = false;
            for t in tl.tracks.iter_mut().filter(|t| !t.locked) {
                let mut new = vec![];
                for c in t.clips.iter_mut().filter(|c| clips.as_ref().is_none_or(|ids| ids.contains(&c.id))) {
                    if let Some(r) = split(c, at) {
                        created.push(r.id.clone());
                        new.push(r);
                        any = true;
                    }
                }
                t.clips.extend(new);
                t.sort();
            }
            if !any {
                return Err(Error::invalid("no clip to split at this position"));
            }
        }
        Op::SlipClip { clip, delta } => {
            let c = clip_mut(tl, clip)?;
            let used = c.source_offset(c.duration);
            let Source::Media { media, in_us, .. } = &mut c.source else { return Err(Error::invalid("only media clips can be slipped")) };
            let max = ctx.media_duration(media).filter(|d| *d > 0).map_or(Us::MAX, |d| (d - used).max(0));
            *in_us = (*in_us + delta).clamp(0, max);
        }
        Op::UpdateClip { clip, patch } => {
            let c = clip_mut(tl, clip)?;
            let mut next: Clip = patched(c, patch, &["id", "start", "duration"])?;
            for (k, v) in std::mem::take(&mut next.props) {
                let v = clamp_prop(&k, v)?;
                next.props.insert(k, v);
            }
            if std::mem::discriminant(&next.source) != std::mem::discriminant(&c.source) {
                return Err(Error::invalid("the source type of a clip cannot be changed"));
            }
            // Editing caption text keeps word timing by spreading it across the new words.
            if let (Source::Text { text: old, .. }, Source::Text { text, words, .. }) = (&c.source, &mut next.source) {
                if old != text && !words.is_empty() && patch.pointer("/source/words").is_none() {
                    *words = retime_words(text, words, c.duration);
                }
            }
            if let Some(max) = max_duration(&next, ctx) {
                next.duration = next.duration.min(max.max(MIN_CLIP));
            }
            *c = next;
        }
        Op::SetProp { clips, prop, value } => {
            prop_spec(prop).ok_or_else(|| unknown_prop(prop))?;
            for id in clips {
                let (ti, ci) = locate(tl, id)?;
                let next_start = tl.tracks[ti].clips.get(ci + 1).map(|c| c.start);
                let c = &mut tl.tracks[ti].clips[ci];
                let consumed = c.source_offset(c.duration);
                match value {
                    None => { c.props.remove(prop); }
                    Some(v) => { c.props.insert(prop.clone(), clamp_prop(prop, v.clone())?); }
                }
                if prop == "speed" {
                    // Constant speed changes keep the same content, so the clip gets longer or shorter.
                    if let Some(s) = c.constant_speed() {
                        c.duration = ((consumed as f64 / s) as Us).max(MIN_CLIP);
                    }
                    if let Some(max) = max_duration(c, ctx) {
                        c.duration = c.duration.min(max.max(MIN_CLIP));
                    }
                    let end = c.end();
                    if let Some(over) = next_start.map(|n| end - n).filter(|o| *o > 0) {
                        tl.tracks[ti].clips[ci + 1..].iter_mut().for_each(|c| c.start += over);
                    }
                }
            }
        }
        Op::SetKeyframe { clip, target, t, v, e } => {
            let c = clip_mut(tl, clip)?;
            let t = (*t).clamp(0, c.duration);
            let mut v = *v;
            if let Some(s) = prop_spec(target) {
                v = v.clamp(s.min, s.max);
            }
            let p = param_mut(c, target)?;
            let mut k = match std::mem::replace(p, Value::Num(0.0)) {
                Value::Keyed { k } => k,
                _ => vec![],
            };
            k.retain(|x| (x.t - t).abs() > 1000);
            k.push(Keyframe { t, v, e: *e });
            k.sort_by_key(|k| k.t);
            *p = Value::Keyed { k };
        }
        Op::RemoveKeyframe { clip, target, t } => {
            let c = clip_mut(tl, clip)?;
            let p = param_mut(c, target)?;
            if let Value::Keyed { k } = p {
                let last = k.first().map(|k| k.v);
                k.retain(|x| (x.t - t).abs() > 1000);
                if k.is_empty() {
                    *p = Value::Num(last.unwrap_or(0.0));
                }
            }
        }
        Op::AddEffect { clips, kind, params, index } => {
            ctx.check_effect(kind, false, params)?;
            for id in clips {
                let c = clip_mut(tl, id)?;
                let e = Effect { id: new_id(), kind: kind.clone(), enabled: true, params: params.clone() };
                created.push(e.id.clone());
                let at = index.unwrap_or(c.effects.len()).min(c.effects.len());
                c.effects.insert(at, e);
            }
        }
        Op::UpdateEffect { clip, effect, patch } => {
            let c = clip_mut(tl, clip)?;
            let e = c.effects.iter_mut().find(|e| e.id == *effect).ok_or_else(|| Error::NotFound(format!("effect {effect}")))?;
            let next = patched(e, patch, &["id", "kind"])?;
            ctx.check_effect(&next.kind, false, &next.params)?;
            *e = next;
        }
        Op::RemoveEffect { clip, effect } => {
            let c = clip_mut(tl, clip)?;
            let n = c.effects.len();
            c.effects.retain(|e| e.id != *effect);
            if c.effects.len() == n {
                return Err(Error::NotFound(format!("effect {effect}")));
            }
        }
        Op::MoveEffect { clip, effect, index } => {
            let c = clip_mut(tl, clip)?;
            let i = c.effects.iter().position(|e| e.id == *effect).ok_or_else(|| Error::NotFound(format!("effect {effect}")))?;
            let e = c.effects.remove(i);
            c.effects.insert((*index).min(c.effects.len()), e);
        }
        Op::SetTransition { clip, edge, kind, duration, params } => {
            let value = match kind {
                None => None,
                Some(k) => {
                    ctx.check_effect(k, true, params)?;
                    Some(Transition { kind: k.clone(), duration: (*duration).clamp(20_000, 5 * SEC), params: params.clone() })
                }
            };
            let c = clip_mut(tl, clip)?;
            let value = value.map(|mut t| { t.duration = t.duration.min(c.duration); t });
            match edge {
                Edge::Start => c.transition_in = value,
                Edge::End => c.transition_out = value,
            }
        }
        Op::StyleText { track, clips, patch } => {
            let mut n = 0;
            for t in tl.tracks.iter_mut().filter(|t| !t.locked && track.as_ref().is_none_or(|id| *id == t.id)) {
                for c in t.clips.iter_mut().filter(|c| clips.as_ref().is_none_or(|ids| ids.contains(&c.id))) {
                    if let Source::Text { style, words, .. } = &mut c.source {
                        // Without an explicit target only captions change, not titles.
                        if track.is_none() && clips.is_none() && words.is_empty() {
                            continue;
                        }
                        *style = patched(style, patch, &[])?;
                        n += 1;
                    }
                }
            }
            if n == 0 {
                return Err(Error::invalid("no text clips matched"));
            }
        }
        Op::CutRange { start, end, ripple } => {
            let (a, b) = (tl.snap((*start).max(0)), tl.snap(*end));
            if b <= a {
                return Err(Error::invalid("the range is empty"));
            }
            for t in tl.tracks.iter_mut().filter(|t| !t.locked) {
                clear_space(t, a, b);
                if *ripple {
                    ripple_after(t, b, b - a);
                }
            }
            if *ripple {
                tl.markers.retain(|m| m.t < a || m.t >= b);
                tl.markers.iter_mut().filter(|m| m.t >= b).for_each(|m| m.t -= b - a);
            }
        }
        Op::CloseGaps { track } => {
            let t = track_mut(tl, track)?;
            unlocked(t)?;
            let mut at = 0;
            for c in &mut t.clips {
                c.start = at;
                at = c.end();
            }
        }
        Op::DetachAudio { clip } => {
            let (ti, ci) = locate(tl, clip)?;
            let c = &mut tl.tracks[ti].clips[ci];
            let Source::Media { media, .. } = &c.source else { return Err(Error::invalid("this clip has no audio")) };
            if !ctx.has_audio(media) || tl.tracks[ti].kind != TrackKind::Video {
                return Err(Error::invalid("this clip has no audio to detach"));
            }
            let c = &mut tl.tracks[ti].clips[ci];
            let mut a = c.clone();
            c.muted = true;
            fresh_ids(&mut a);
            a.effects.clear();
            a.transition_in = None;
            a.transition_out = None;
            a.anim_in = None;
            a.anim_out = None;
            a.props.retain(|k, _| matches!(k.as_str(), "volume" | "pan" | "speed"));
            created.push(a.id.clone());
            let at = match tl.tracks.iter().position(|t| t.kind == TrackKind::Audio && !t.locked) {
                Some(i) => i,
                None => {
                    tl.tracks.push(Track::new(TrackKind::Audio, "Audio 1"));
                    tl.tracks.len() - 1
                }
            };
            place(tl, at, a, Collision::NewTrack);
        }
        Op::AddMarker { t, label, color } => {
            let m = Marker { id: new_id(), t: (*t).max(0), label: label.clone(), color: color.clone() };
            created.push(m.id.clone());
            tl.markers.push(m);
            tl.markers.sort_by_key(|m| m.t);
        }
        Op::UpdateMarker { marker, patch } => {
            let m = tl.markers.iter_mut().find(|m| m.id == *marker).ok_or_else(|| Error::NotFound(format!("marker {marker}")))?;
            *m = patched(m, patch, &["id"])?;
            tl.markers.sort_by_key(|m| m.t);
        }
        Op::RemoveMarker { marker } => tl.markers.retain(|m| m.id != *marker),
        Op::UpdateSettings { patch } => {
            let bare = Timeline { tracks: vec![], markers: vec![], ..tl.clone() };
            let next = patched(&bare, patch, &["tracks", "markers"])?;
            if !(16..=7680).contains(&next.width) || !(16..=7680).contains(&next.height) || next.width % 2 == 1 || next.height % 2 == 1 {
                return Err(Error::invalid("width and height must be even and between 16 and 7680"));
            }
            if next.fps_den == 0 || !(1.0..=240.0).contains(&next.fps()) {
                return Err(Error::invalid("frame rate must be between 1 and 240"));
            }
            *tl = Timeline { tracks: std::mem::take(&mut tl.tracks), markers: std::mem::take(&mut tl.markers), ..next };
        }
    }
    Ok(())
}

fn retime_words(text: &str, old: &[Word], duration: Us) -> Vec<Word> {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    if tokens.len() == old.len() {
        return tokens.iter().zip(old).map(|(t, w)| Word { text: t.to_string(), ..w.clone() }).collect();
    }
    let (a, b) = (old[0].t.max(0), old.last().map_or(duration, |w| w.t + w.d).min(duration));
    let total: usize = tokens.iter().map(|t| t.chars().count() + 1).sum::<usize>().max(1);
    let mut at = a;
    tokens
        .iter()
        .map(|t| {
            let d = (b - a) * (t.chars().count() as i64 + 1) / total as i64;
            let w = Word { t: at, d, text: t.to_string() };
            at += d;
            w
        })
        .collect()
}

/// Structural invariants every stored timeline satisfies.
pub fn validate(tl: &Timeline, ctx: &dyn Context) -> Result<()> {
    let mut ids = std::collections::HashSet::new();
    for t in &tl.tracks {
        if !ids.insert(&t.id) {
            return Err(Error::Invalid(format!("duplicate track id {}", t.id)));
        }
        for (i, c) in t.clips.iter().enumerate() {
            if !ids.insert(&c.id) {
                return Err(Error::Invalid(format!("duplicate clip id {}", c.id)));
            }
            if c.start < 0 || c.duration < MIN_CLIP {
                return Err(Error::Invalid(format!("clip {} has an invalid position", c.id)));
            }
            // Frame snapping can leave a sub-frame overlap; anything larger is a real one.
            if i > 0 && t.clips[i - 1].end() > c.start + 1000 {
                return Err(Error::Conflict(format!("clips {} and {} overlap on \"{}\"", t.clips[i - 1].id, c.id, t.name)));
            }
            if !t.accepts(&c.source) {
                return Err(Error::Invalid(format!("clip {} does not belong on \"{}\"", c.id, t.name)));
            }
            if let Source::Media { media, .. } = &c.source {
                if ctx.media_duration(media).is_none() {
                    return Err(Error::NotFound(format!("media {media}")));
                }
            }
            for e in &c.effects {
                ctx.check_effect(&e.kind, false, &e.params)?;
            }
            for tr in [&c.transition_in, &c.transition_out].into_iter().flatten() {
                ctx.check_effect(&tr.kind, true, &tr.params)?;
            }
        }
    }
    Ok(())
}

const TIME_KEYS: &[&str] = &["start", "duration", "in", "t", "d", "at", "to", "end", "delta", "fade_in", "fade_out"];

/// Tools speak seconds, the document speaks microseconds. Converts the known time fields.
pub fn convert_times(v: &mut Json, to_us: bool) {
    match v {
        Json::Object(o) => {
            for (k, v) in o.iter_mut() {
                if TIME_KEYS.contains(&k.as_str()) {
                    if let Some(n) = v.as_f64() {
                        *v = if to_us { Json::from(secs(n)) } else { Json::from((n / 1000.0).round() / 1000.0) };
                        continue;
                    }
                }
                convert_times(v, to_us);
            }
        }
        Json::Array(a) => a.iter_mut().for_each(|v| convert_times(v, to_us)),
        _ => {}
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub struct Fake;
    impl Context for Fake {
        fn media_duration(&self, id: &str) -> Option<Us> {
            (id == "m").then_some(100 * SEC)
        }
        fn has_audio(&self, _: &str) -> bool {
            true
        }
        fn has_video(&self, _: &str) -> bool {
            true
        }
        fn check_effect(&self, kind: &str, _: bool, _: &std::collections::BTreeMap<String, Value>) -> Result<()> {
            if kind == "nope" { Err(Error::invalid("unknown")) } else { Ok(()) }
        }
    }

    fn media(at: f64, dur: f64, src: f64) -> Clip {
        Clip::new(Source::Media { media: "m".into(), in_us: secs(src), audio_stream: 0 }, secs(at), secs(dur))
    }
    fn setup() -> (Timeline, Vec<String>) {
        let mut tl = Timeline::default();
        let v = Some(tl.tracks[0].id.clone());
        let ids = apply(&mut tl, &[
            Op::AddClip { track: v.clone(), clip: media(0.0, 10.0, 20.0), collision: Collision::NewTrack },
            Op::AddClip { track: v, clip: media(10.0, 5.0, 50.0), collision: Collision::NewTrack },
        ], &Fake).unwrap();
        (tl, ids)
    }
    fn src_in(c: &Clip) -> Us {
        match &c.source { Source::Media { in_us, .. } => *in_us, _ => panic!() }
    }

    #[test]
    fn split_preserves_source_timestamps_and_animation() {
        let (mut tl, ids) = setup();
        apply(&mut tl, &[
            Op::SetKeyframe { clip: ids[0].clone(), target: "scale".into(), t: 0, v: 1.0, e: Ease::Linear },
            Op::SetKeyframe { clip: ids[0].clone(), target: "scale".into(), t: secs(10.0), v: 2.0, e: Ease::Linear },
        ], &Fake).unwrap();
        let new = apply(&mut tl, &[Op::SplitClips { at: secs(4.0), clips: None }], &Fake).unwrap();
        let r = tl.clip(&new[0]).unwrap();
        assert_eq!((r.start, r.duration, src_in(r)), (secs(4.0), secs(6.0), secs(24.0)));
        assert!((r.prop("scale", 0) - 1.4).abs() < 1e-6);
        assert_eq!(tl.clip(&ids[0]).unwrap().duration, secs(4.0));
    }

    #[test]
    fn trim_respects_neighbours_and_source_bounds() {
        let (mut tl, ids) = setup();
        apply(&mut tl, &[Op::TrimClip { clip: ids[0].clone(), edge: Edge::End, to: secs(30.0), ripple: false }], &Fake).unwrap();
        assert_eq!(tl.clip(&ids[0]).unwrap().duration, secs(10.0));
        apply(&mut tl, &[Op::TrimClip { clip: ids[1].clone(), edge: Edge::End, to: secs(500.0), ripple: false }], &Fake).unwrap();
        assert_eq!(tl.clip(&ids[1]).unwrap().duration, secs(50.0));
        apply(&mut tl, &[Op::TrimClip { clip: ids[0].clone(), edge: Edge::Start, to: secs(2.0), ripple: true }], &Fake).unwrap();
        let (a, b) = (tl.clip(&ids[0]).unwrap(), tl.clip(&ids[1]).unwrap());
        assert_eq!((a.start, a.duration, src_in(a), b.start), (0, secs(8.0), secs(22.0), secs(8.0)));
    }

    #[test]
    fn collisions() {
        let (mut tl, ids) = setup();
        let v = Some(tl.tracks[0].id.clone());
        let add = |c| Op::AddClip { track: v.clone(), clip: media(8.0, 4.0, 0.0), collision: c };
        let mut a = tl.clone();
        apply(&mut a, &[add(Collision::NewTrack)], &Fake).unwrap();
        assert_eq!(a.tracks.len(), tl.tracks.len() + 1);
        let mut b = tl.clone();
        apply(&mut b, &[add(Collision::Overwrite)], &Fake).unwrap();
        assert_eq!(b.clip(&ids[0]).unwrap().duration, secs(8.0));
        assert_eq!((b.clip(&ids[1]).unwrap().start, src_in(b.clip(&ids[1]).unwrap())), (secs(12.0), secs(52.0)));
        apply(&mut tl, &[add(Collision::Insert)], &Fake).unwrap();
        assert_eq!(tl.clip(&ids[1]).unwrap().start, secs(14.0));
    }

    #[test]
    fn cut_range_ripples_and_batches_are_atomic() {
        let (mut tl, ids) = setup();
        apply(&mut tl, &[Op::CutRange { start: secs(3.0), end: secs(5.0), ripple: true }], &Fake).unwrap();
        assert_eq!(tl.duration(), secs(13.0));
        assert_eq!(tl.tracks[0].clips.len(), 3);
        assert_eq!(src_in(&tl.tracks[0].clips[1]), secs(25.0));
        let before = tl.clone();
        assert!(apply(&mut tl, &[
            Op::RemoveClips { clips: vec![ids[0].clone()], ripple: false },
            Op::AddEffect { clips: vec![ids[1].clone()], kind: "nope".into(), params: Default::default(), index: None },
        ], &Fake).is_err());
        assert_eq!(tl, before);
    }

    #[test]
    fn speed_keeps_content_and_patch_rejects_unknown() {
        let (mut tl, ids) = setup();
        apply(&mut tl, &[Op::SetProp { clips: vec![ids[0].clone()], prop: "speed".into(), value: Some(0.5.into()) }], &Fake).unwrap();
        assert_eq!(tl.clip(&ids[0]).unwrap().duration, secs(20.0));
        assert_eq!(tl.clip(&ids[1]).unwrap().start, secs(20.0));
        let bad = Op::UpdateClip { clip: ids[0].clone(), patch: serde_json::json!({"colour": "red"}) };
        assert!(apply(&mut tl, &[bad], &Fake).is_err());
        let ok = Op::UpdateClip { clip: ids[0].clone(), patch: serde_json::json!({"muted": true, "props": {"x": 0.2}}) };
        apply(&mut tl, &[ok], &Fake).unwrap();
        assert!(tl.clip(&ids[0]).unwrap().muted);
    }
}
