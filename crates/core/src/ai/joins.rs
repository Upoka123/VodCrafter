//! Makes the places where footage is skipped unobtrusive: sentences are finished, cuts sit in the
//! quietest spot between two words, stray frames of a neighbouring shot disappear, and jumps
//! between two pictures that look alike are marked so that they get a different framing.

use super::signals::Utt;
use crate::app::App;
use crate::error::{Error, Result};
use crate::media::Media;
use crate::timeline::{SEC, Us, to_secs};
use std::process::Stdio;

/// A stretch of footage with what is known about the join before it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Piece {
    pub a: Us,
    pub b: Us,
    /// Plays at normal speed, so its ends may be moved.
    pub free: bool,
    /// The picture before the join looks like the one after it.
    pub alike: bool,
    /// Something can be heard at the start or end, which needs a longer fade.
    pub loud_in: bool,
    pub loud_out: bool,
}

impl Piece {
    pub fn new(a: Us, b: Us, free: bool) -> Piece {
        Piece { a, b, free, alike: false, loud_in: false, loud_out: false }
    }
}

type Word = (Us, Us, String);

const MS: Us = 1000;
/// How far a cut may move to finish a sentence.
const REACH: Us = 4 * SEC;
/// Words closer together than this belong to one breath.
const BREATH: Us = 700 * MS;
/// Pause after a sentence that a cut fits into.
const ROOM: Us = 120 * MS;
const HOP: Us = 10 * MS;

fn ends_sentence(w: &Word) -> bool {
    w.2.trim_end_matches(['"', '”', '\'', ')']).ends_with(['.', '!', '?', '…'])
}

/// End of the sentence that is being spoken at `b`; `b` itself when that is too far away.
fn finish(words: &[Word], b: Us, limit: Us) -> Us {
    let Some(mut i) = words.iter().rposition(|w| (w.0 + w.1) / 2 < b) else { return b };
    // Nobody speaks here.
    if b - words[i].1 > BREATH {
        return b;
    }
    let own = words[i].1;
    // Someone who talks straight on leaves no room for a cut; the next full stop may.
    let mut first = None;
    loop {
        let Some(n) = words.get(i + 1).filter(|n| n.0 - words[i].1 <= BREATH) else { break };
        if ends_sentence(&words[i]) {
            if n.0 - words[i].1 >= ROOM {
                break;
            }
            first = first.or(Some(words[i].1.max(own)));
        }
        if n.1 - b > REACH || n.1 > limit {
            return first.unwrap_or(own.max(b.min(limit)));
        }
        i += 1;
    }
    words[i].1.max(own)
}

/// Start of the sentence that is being spoken at `a`.
fn begin(words: &[Word], a: Us, limit: Us) -> Us {
    let Some(mut i) = words.iter().position(|w| (w.0 + w.1) / 2 > a) else { return a };
    if words[i].0 - a > BREATH {
        return a;
    }
    let own = words[i].0;
    let mut first = None;
    while i > 0 && words[i].0 - words[i - 1].1 <= BREATH {
        if ends_sentence(&words[i - 1]) {
            if words[i].0 - words[i - 1].1 >= ROOM {
                break;
            }
            first = first.or(Some(words[i].0.min(own)));
        }
        if a - words[i - 1].0 > REACH || words[i - 1].0 < limit {
            return first.unwrap_or(own);
        }
        i -= 1;
    }
    words[i].0.min(own)
}

/// Loudness in dB for every 10 ms.
fn levels(app: &App, m: &Media, from: Us, to: Us) -> Result<Vec<f32>> {
    let o = app
        .ff()?
        .cmd()
        .args(["-ss", &format!("{:.3}", to_secs(from)), "-i"])
        .arg(m.file()?)
        .args(["-t", &format!("{:.3}", to_secs(to - from)), "-map", "0:a:0", "-ac", "1", "-ar", "16000", "-f", "s16le", "-"])
        .stdin(Stdio::null())
        .output()?;
    let s: Vec<f32> = o.stdout.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect();
    Ok(s.chunks_exact(160).map(|c| 10.0 * (c.iter().map(|x| x * x).sum::<f32>() / 160.0 + 1e-9).log10()).collect())
}

/// Best place for a cut: quiet and close to `ideal`. Also tells whether it is still loud there.
fn quietest(level: &[f32], from: Us, ideal: Us) -> Option<(Us, bool)> {
    if level.len() < 5 {
        return None;
    }
    let soft: Vec<f32> = (0..level.len()).map(|i| { let w = &level[i.saturating_sub(2)..(i + 3).min(level.len())]; w.iter().sum::<f32>() / w.len() as f32 }).collect();
    let at = |i: usize| from + i as Us * HOP + HOP / 2;
    // Below -60 dB there is nothing to gain. A tenth of a second away costs as much as 1.5 dB.
    let cost = |i: usize| soft[i].max(-60.0) + 15.0 * to_secs((at(i) - ideal).abs()) as f32;
    let best = (0..soft.len()).min_by(|a, b| cost(*a).total_cmp(&cost(*b)))?;
    Some((at(best), soft[best] > -38.0))
}

/// Middle of the closest real pause, for places where nothing near the wanted cut is quiet.
fn pause(level: &[f32], from: Us, ideal: Us) -> Option<Us> {
    let mut best: Option<Us> = None;
    let mut i = 0;
    while i < level.len() {
        let n = level[i..].iter().take_while(|l| **l < -38.0).count();
        if n as Us * HOP >= ROOM {
            let mid = from + (i as Us + n as Us / 2) * HOP;
            if best.is_none_or(|b| (mid - ideal).abs() < (b - ideal).abs()) {
                best = Some(mid);
            }
        }
        i += n.max(1);
    }
    best
}

const W: usize = 48;
const H: usize = 27;

/// Tiny grey pictures of a stretch, 25 for every second.
fn thumbs(app: &App, m: &Media, from: Us, to: Us) -> Result<Vec<Vec<u8>>> {
    let o = app
        .ff()?
        .cmd()
        .args(["-ss", &format!("{:.3}", to_secs(from.max(0))), "-i"])
        .arg(m.file()?)
        .args(["-t", &format!("{:.3}", to_secs(to - from)), "-map", "0:v:0", "-vf", &format!("fps=25,scale={W}:{H}:flags=area,format=gray"), "-f", "rawvideo", "-"])
        .stdin(Stdio::null())
        .output()?;
    Ok(o.stdout.chunks_exact(W * H).map(|c| c.to_vec()).collect())
}

/// Mean difference of two pictures, 0-255.
fn differ(a: &[u8], b: &[u8]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x.abs_diff(*y) as f64).sum::<f64>() / a.len().max(1) as f64
}

/// Index of the first picture after a hard cut.
fn hard_cut(v: &[Vec<u8>]) -> Option<usize> {
    let d: Vec<f64> = v.windows(2).map(|w| differ(&w[0], &w[1])).collect();
    let (i, top) = d.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1))?;
    let rest = d.iter().enumerate().filter(|x| x.0 != i).map(|x| *x.1).fold(0.0, f64::max);
    (top > 18.0 && top > rest * 2.5).then_some(i + 1)
}

/// Runs `f` for every item on a few threads and keeps the order.
fn spread<T: Sync, R: Send>(list: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done = std::sync::Mutex::new((0..list.len()).map(|_| None).collect::<Vec<Option<R>>>());
    std::thread::scope(|s| {
        for _ in 0..4.min(list.len()) {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(x) = list.get(i) else { break };
                    let r = f(x);
                    done.lock().unwrap()[i] = Some(r);
                }
            });
        }
    });
    done.into_inner().unwrap().into_iter().flatten().collect()
}

/// Room to move the end or start of piece `i` without showing footage of another piece twice.
fn room(p: &[Piece], i: usize, length: Us) -> (Us, Us) {
    let others = || p.iter().enumerate().filter(move |(k, _)| *k != i).map(|(_, x)| x);
    (
        others().filter(|x| x.b <= p[i].a + 50 * MS).map(|x| x.b).max().unwrap_or(0).min(p[i].a),
        others().filter(|x| x.a >= p[i].b - 50 * MS).map(|x| x.a).min().unwrap_or(length).max(p[i].b),
    )
}

/// Whether footage is skipped between piece `i - 1` and `i`.
pub fn jumps(p: &[Piece], i: usize) -> bool {
    i == 0 || (p[i].a - p[i - 1].b).abs() > 50 * MS
}

pub fn polish(app: &App, m: &Media, utts: &[Utt], p: &mut [Piece], cancelled: &(dyn Fn() -> bool + Sync)) -> Result<()> {
    let mut words: Vec<Word> = utts.iter().flat_map(|u| u.words.iter().cloned()).collect();
    words.sort_by_key(|w| w.0);
    let n = p.len();
    // Which ends sit at a jump; joins of continuous footage stay as they are.
    let ins: Vec<usize> = (0..n).filter(|i| p[*i].free && jumps(p, *i)).collect();
    let outs: Vec<usize> = (0..n).filter(|i| p[*i].free && (i + 1 == n || jumps(p, i + 1))).collect();
    for &i in &ins {
        p[i].a = begin(&words, p[i].a, room(p, i, m.duration).0);
    }
    for &i in &outs {
        p[i].b = finish(&words, p[i].b, room(p, i, m.duration).1);
    }
    // Where the finished sentences meet, nothing is skipped any more.
    for i in 1..n {
        if p[i].free && p[i - 1].free && (0..300 * MS).contains(&(p[i].a - p[i - 1].b)) {
            p[i - 1].b = p[i].a;
        }
    }
    let ins: Vec<usize> = ins.into_iter().filter(|i| jumps(p, *i)).collect();
    let outs: Vec<usize> = outs.into_iter().filter(|i| i + 1 == n || jumps(p, i + 1)).collect();
    // The transcript is a tenth of a second or two off, so the sound itself decides.
    if m.probe.audio.first().is_some() {
        let ends: Vec<(usize, bool, Us, Us, Us)> = ins.iter().map(|i| (*i, true)).chain(outs.iter().map(|i| (*i, false))).map(|(i, start)| {
            let (lo, hi) = room(p, i, m.duration);
            if start {
                let before = words.iter().filter(|w| w.1 <= p[i].a + 50 * MS).map(|w| w.1).max().unwrap_or(0);
                (i, true, (p[i].a - 700 * MS).max((lo + p[i].a) / 2).max(before - 50 * MS), p[i].a + 60 * MS, p[i].a - 90 * MS)
            } else {
                let after = words.iter().filter(|w| w.0 >= p[i].b - 50 * MS).map(|w| w.0).min().unwrap_or(m.duration);
                (i, false, p[i].b - 60 * MS, (p[i].b + 900 * MS).min((hi + p[i].b) / 2).min(after + 50 * MS), p[i].b + 160 * MS)
            }
        }).filter(|e| e.3 > e.2).collect();
        let found = spread(&ends, |e| if cancelled() { None } else { {
            let near = levels(app, m, e.2, e.3).ok().and_then(|l| quietest(&l, e.2, e.4));
            if !near.is_some_and(|n| n.1) {
                return near;
            }
            let (lo, hi) = room(p, e.0, m.duration);
            // Never more than a third of the piece, and only half of what lies between two pieces.
            let inside = (p[e.0].b - p[e.0].a) / 3;
            let (from, to) = if e.1 { ((e.4 - REACH).max((lo + p[e.0].a) / 2), e.4 + REACH.min(inside)) } else { (e.4 - REACH.min(inside), (e.4 + REACH).min((hi + p[e.0].b) / 2)) };
            if to <= from {
                return near;
            }
            levels(app, m, from, to).ok().and_then(|l| pause(&l, from, e.4)).map(|t| (t, false)).or(near)
        } });
        if cancelled() {
            return Err(Error::Cancelled);
        }
        for (e, r) in ends.iter().zip(found) {
            let Some((t, loud)) = r else { continue };
            let x = &mut p[e.0];
            if e.1 && t < x.b - SEC / 5 {
                (x.a, x.loud_in) = (t.max(0), loud);
            } else if !e.1 && t > x.a + SEC / 5 {
                (x.b, x.loud_out) = (t.min(m.duration), loud);
            }
        }
    }
    if m.probe.video.as_ref().is_none_or(|v| v.still) {
        return Ok(());
    }
    // A few frames of the shot before or after look like a flicker.
    const LOOK: Us = 440 * MS;
    let ends: Vec<(usize, bool)> = ins.iter().map(|i| (*i, true)).chain(outs.iter().map(|i| (*i, false))).collect();
    let seen = spread(&ends, |&(i, start)| {
        if cancelled() {
            return vec![];
        }
        let r = if start { thumbs(app, m, p[i].a, p[i].a + LOOK) } else { thumbs(app, m, p[i].b - LOOK, p[i].b) };
        r.unwrap_or_default()
    });
    if cancelled() {
        return Err(Error::Cancelled);
    }
    // Sound that goes on across the change of shot: stay until the next pause, so that the other
    // shot is seen properly instead of for a few frames.
    let stay = |p: &[Piece], i: usize, start: bool| -> Option<Us> {
        let (lo, hi) = room(p, i, m.duration);
        let (from, to) = if start { ((p[i].a - REACH).max((lo + p[i].a) / 2), p[i].a - SEC / 2) } else { (p[i].b + SEC / 2, (p[i].b + REACH).min((hi + p[i].b) / 2)) };
        if to - from < ROOM {
            return None;
        }
        pause(&levels(app, m, from, to).ok()?, from, if start { to } else { from })
    };
    let mut edge: Vec<(Option<&Vec<u8>>, Option<&Vec<u8>>)> = vec![(None, None); n];
    for ((i, start), v) in ends.iter().copied().zip(&seen) {
        let cut = hard_cut(v);
        if start {
            let to = cut.map(|k| p[i].a + k as Us * 40 * MS + 20 * MS);
            let spoken = |t: Us| words.iter().any(|w| w.0 < t + 60 * MS && w.1 > p[i].a);
            let k = match to {
                Some(t) if !spoken(t) && p[i].b - t > SEC / 2 => {
                    p[i].a = t;
                    cut.unwrap_or(0)
                }
                Some(_) => {
                    if let Some(t) = stay(p, i, true) {
                        p[i].a = t;
                    }
                    0
                }
                _ => 0,
            };
            edge[i].0 = v.get(k);
        } else {
            let to = cut.map(|k| p[i].b - LOOK + k as Us * 40 * MS - 60 * MS);
            let spoken = |t: Us| words.iter().any(|w| w.1 > t - 60 * MS && w.0 < p[i].b);
            edge[i].1 = match to {
                Some(t) if !spoken(t) && t - p[i].a > SEC / 2 => {
                    p[i].b = t;
                    v.get(cut.unwrap_or(1) - 1)
                }
                Some(_) => {
                    if let Some(t) = stay(p, i, false) {
                        p[i].b = t;
                    }
                    v.last()
                }
                _ => v.last(),
            };
        }
    }
    for i in 1..n {
        if let (Some(x), Some(y)) = (edge[i - 1].1, edge[i].0) {
            p[i].alike = jumps(p, i) && differ(x, y) < 32.0;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(a: i64, b: i64, t: &str) -> Word {
        (a * 100 * MS, b * 100 * MS, t.into())
    }

    #[test]
    fn sentences_are_finished() {
        let v = [w(0, 5, "We"), w(6, 10, "won."), w(12, 15, "And"), w(16, 20, "then"), w(21, 25, "left."), w(60, 65, "Later")];
        // Cut after "And": the sentence goes on to 2.5 s, or starts at 1.2 s.
        assert_eq!(finish(&v, 1500 * MS, 9 * SEC), 2500 * MS);
        assert_eq!(begin(&v, 1600 * MS, 0), 1200 * MS);
        // No pause after the first full stop, so the cut waits for the second one.
        let fast = [w(0, 5, "Stop."), w(5, 9, "Now"), w(9, 14, "go."), w(30, 35, "Later")];
        assert_eq!(finish(&fast, 500 * MS, 9 * SEC), 1400 * MS);
        assert_eq!(finish(&fast, 500 * MS, SEC), 500 * MS);
        // Not into footage that is shown elsewhere.
        assert_eq!(finish(&v, 1500 * MS, 1800 * MS), 1500 * MS);
        // Silence stays silence.
        assert_eq!(finish(&v, 4 * SEC, 9 * SEC), 4 * SEC);
        assert_eq!(begin(&v, 4 * SEC, 0), 4 * SEC);
    }

    #[test]
    fn cuts_sit_in_the_quiet() {
        let mut l = vec![-20.0f32; 60];
        l[30..40].fill(-70.0);
        let (t, loud) = quietest(&l, 0, 200 * MS).unwrap();
        assert!((300 * MS..400 * MS).contains(&t) && !loud);
        assert!(quietest(&[-20.0; 40], 0, 100 * MS).unwrap().1);
        // Gaps inside words are too short; of two pauses the closer one counts.
        let mut l = vec![-20.0f32; 300];
        l[95..100].fill(-60.0);
        l[20..40].fill(-60.0);
        l[200..220].fill(-60.0);
        assert_eq!(pause(&l, 0, SEC), Some(300 * MS));
        assert_eq!(pause(&[-20.0; 50], 0, 0), None);
    }

    #[test]
    fn stray_frames_are_found() {
        let (a, b) = (vec![10u8; W * H], vec![200u8; W * H]);
        assert_eq!(hard_cut(&[a.clone(), a.clone(), b.clone(), b]), Some(2));
        assert_eq!(hard_cut(&[a.clone(), a.clone(), a]), None);
    }
}
