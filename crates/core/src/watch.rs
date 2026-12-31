//! Watches stream channels. When a stream has ended and its recording is complete, the whole
//! workflow runs by itself: download, analysis, choice of the reference folder, edit, render,
//! title and cover, and, if wanted, publishing.

use crate::ai::autopilot;
use crate::app::App;
use crate::db::{json as column, now};
use crate::error::{Error, Result};
use crate::jobs::Job;
use crate::render::export::ExportSettings;
use crate::timeline::new_id;
use crate::{media, youtube};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use std::collections::BTreeMap;
use std::time::Duration;

const EVERY: i64 = 10 * 60_000;
/// A recording that did not grow for this long belongs to a finished stream.
const SETTLED: i64 = 9 * 60_000;
/// A day-long recording, its preview copy and the finished videos.
const SPACE: u64 = 40_000_000_000;
const MIRROR: &str = "https://api.vodvod.top";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Data {
    /// Twitch name.
    pub channel: String,
    /// both | twitch | vodvod
    pub source: String,
    pub enabled: bool,
    /// Shorter streams are ignored.
    pub min_minutes: f64,
    /// Videos made from each stream.
    pub count: usize,
    /// Upright clips made from each stream.
    pub clips: usize,
    pub minutes: f64,
    pub brief: String,
    /// "auto" picks the fitting reference folder for each video.
    pub style: String,
    pub publish: Option<youtube::Plan>,
}

impl Default for Data {
    fn default() -> Self {
        Data { channel: String::new(), source: "both".into(), enabled: true, min_minutes: 30.0, count: 2, clips: 0, minutes: 0.0, brief: String::new(), style: "auto".into(), publish: None }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Item {
    pub key: String,
    pub title: String,
    pub url: String,
    pub alt: String,
    /// Seconds.
    pub duration: f64,
    pub started_at: Option<i64>,
    /// waiting | skipped | started
    pub status: String,
    pub job_id: Option<String>,
    /// When its length last changed.
    pub seen_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Watch {
    pub id: String,
    #[serde(flatten)]
    pub data: Data,
    pub checked_at: i64,
    pub error: Option<String>,
    pub items: Vec<Item>,
}

pub fn list(app: &App) -> Result<Vec<Watch>> {
    let mut v = app.db.all("SELECT * FROM watches ORDER BY created_at", [], |r| Ok(Watch { id: r.get("id")?, data: column(r, "data")?, checked_at: r.get("checked_at")?, error: r.get("error")?, items: vec![] }))?;
    for w in &mut v {
        w.items = app.db.all("SELECT * FROM watch_items WHERE watch_id=?1 ORDER BY coalesce(started_at, seen_at) DESC LIMIT 30", [&w.id], |r| {
            Ok(Item { key: r.get("key")?, title: r.get("title")?, url: r.get("url")?, alt: r.get("alt")?, duration: r.get("duration")?, started_at: r.get("started_at")?, status: r.get("status")?, job_id: r.get("job_id")?, seen_at: r.get("seen_at")? })
        })?;
    }
    Ok(v)
}

pub fn get(app: &App, id: &str) -> Result<Watch> {
    list(app)?.into_iter().find(|w| w.id == id).ok_or_else(|| Error::NotFound(format!("automation {id}")))
}

/// "https://www.twitch.tv/2okos/videos", "@2okos" and "2okos" are the same channel.
fn channel(s: &str) -> Result<String> {
    let s = s.trim().trim_start_matches("https://").trim_start_matches("www.");
    let s = ["twitch.tv/", "m.twitch.tv/", "vodvod.top/channels/", "api.vodvod.top/channels/"].iter().find_map(|p| s.strip_prefix(p)).unwrap_or(s);
    let s = s.trim_start_matches('@').split(['/', '?']).next().unwrap_or("").to_lowercase();
    if (3..=25).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') { Ok(s) } else { Err(Error::invalid("enter the name or address of a Twitch channel")) }
}

fn check_data(app: &App, d: &mut Data) -> Result<()> {
    d.channel = channel(&d.channel)?;
    if !["both", "twitch", "vodvod"].contains(&d.source.as_str()) || d.count > 12 || d.clips > 30 || d.count + d.clips == 0 || !(0.0..=600.0).contains(&d.minutes) || !(0.0..=1440.0).contains(&d.min_minutes) {
        return Err(Error::invalid("invalid automation settings"));
    }
    crate::ai::style::get(app, &d.style)?;
    if let Some(p) = &d.publish {
        youtube::account(app, &p.account)?;
    }
    Ok(())
}

/// Streams that are already online stay untouched; only new ones start the workflow.
pub fn create(app: &App, data: &Json) -> Result<Watch> {
    let mut d: Data = serde_json::from_value(data.clone()).map_err(|e| Error::Invalid(format!("invalid automation: {e}")))?;
    check_data(app, &mut d)?;
    if list(app)?.iter().any(|w| w.data.channel == d.channel) {
        return Err(Error::Conflict(format!("{} is already watched", d.channel)));
    }
    let found = recordings(app, &d)?;
    let id = new_id();
    app.db.exec("INSERT INTO watches(id,data,checked_at,created_at) VALUES(?1,?2,?3,?3)", (&id, serde_json::to_string(&d)?, now()))?;
    for i in found {
        // The newest one may still be live; it counts as new if it grows.
        put(app, &id, &i, "skipped")?;
    }
    app.db.notify("watch", &id);
    get(app, &id)
}

pub fn update(app: &App, id: &str, patch: &Json) -> Result<Watch> {
    let w = get(app, id)?;
    let mut v = serde_json::to_value(&w.data)?;
    for (k, x) in patch.as_object().into_iter().flatten() {
        v[k.as_str()] = x.clone();
    }
    let mut d: Data = serde_json::from_value(v).map_err(|e| Error::Invalid(format!("invalid automation: {e}")))?;
    check_data(app, &mut d)?;
    if d.channel != w.data.channel {
        return Err(Error::invalid("add a new automation for another channel"));
    }
    app.db.exec("UPDATE watches SET data=?2, error=NULL WHERE id=?1", (id, serde_json::to_string(&d)?))?;
    app.db.notify("watch", id);
    get(app, id)
}

pub fn remove(app: &App, id: &str) -> Result<()> {
    app.db.exec("DELETE FROM watches WHERE id=?1", [id])?;
    app.db.notify("watch", id);
    Ok(())
}

fn put(app: &App, watch: &str, i: &Item, status: &str) -> Result<()> {
    app.db.exec("INSERT INTO watch_items(watch_id,key,title,url,alt,duration,started_at,status,seen_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)", (watch, &i.key, &i.title, &i.url, &i.alt, i.duration, i.started_at, status, now()))?;
    Ok(())
}

/// Twitch thumbnails carry the stream's id and start: …_channel_319992908902_1798556412/…
fn stream_of(thumbnail: &str) -> Option<(String, i64)> {
    thumbnail.split('/').find_map(|p| {
        let mut b = p.rsplit('_');
        let (at, id) = (b.next()?, b.next()?);
        let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
        (at.len() == 10 && id.len() > 6 && digits(at) && digits(id)).then(|| Some((id.to_string(), at.parse::<i64>().ok()? * 1000)))?
    })
}

fn on_twitch(v: &[Json]) -> Vec<Item> {
    v.iter()
        .filter_map(|v| {
            let thumb = v["thumbnail"].as_str().or(v["thumbnails"][0]["url"].as_str()).unwrap_or("");
            // Twitch is still preparing this recording.
            if thumb.contains("404_processing") {
                return None;
            }
            let id = v["id"].as_str()?;
            let (key, at) = stream_of(thumb).map_or_else(|| (id.to_string(), None), |(k, t)| (k, Some(t)));
            Some(Item { key, title: v["title"].as_str().unwrap_or("Stream").into(), url: v["url"].as_str()?.into(), alt: String::new(), duration: v["duration"].as_f64()?, started_at: at.or(v["timestamp"].as_i64().map(|t| t * 1000)), status: String::new(), job_id: None, seen_at: 0 })
        })
        .collect()
}

fn on_mirror(v: &Json) -> Vec<Item> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            let m = &v["Metadata"];
            let link = v["Link"].as_str().filter(|l| l.starts_with('/'))?;
            let len = m["HlsDurationSeconds"]["Float64"].as_f64().filter(|_| m["HlsDurationSeconds"]["Valid"] == true)?;
            let at = m["StartTime"].as_str().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).map(|t| t.timestamp_millis());
            Some(Item { key: m["StreamID"].as_str()?.into(), title: m["TitleAtStart"].as_str().unwrap_or("Stream").into(), url: format!("{MIRROR}{link}"), alt: String::new(), duration: len, started_at: at, status: String::new(), job_id: None, seen_at: 0 })
        })
        .take(12)
        .collect()
}

/// The newest recordings of the channel. The same stream on both sites is one entry that names
/// the other site as a second source.
fn recordings(app: &App, d: &Data) -> Result<Vec<Item>> {
    let (mut all, mut errors) = (BTreeMap::<String, Item>::new(), vec![]);
    if d.source != "vodvod" {
        match media::listing(app, &format!("https://www.twitch.tv/{}/videos?filter=archives&sort=time", d.channel), 12) {
            Ok(v) => all.extend(on_twitch(&v).into_iter().map(|i| (i.key.clone(), i))),
            Err(e) => errors.push(format!("Twitch: {e}")),
        }
    }
    if d.source != "twitch" {
        let r = app.block_on(async { reqwest::Client::new().get(format!("{MIRROR}/channels/@{}", d.channel)).timeout(Duration::from_secs(30)).send().await?.error_for_status()?.json::<Json>().await });
        match r {
            Ok(v) => {
                for i in on_mirror(&v) {
                    match all.get_mut(&i.key) {
                        Some(t) => {
                            t.alt = i.url;
                            // Whichever is still growing decides whether the stream is over.
                            t.duration = t.duration.max(i.duration);
                        }
                        None => {
                            all.insert(i.key.clone(), i);
                        }
                    }
                }
            }
            Err(e) => errors.push(format!("vodvod: {}", e.without_url())),
        }
    }
    if all.is_empty() && !errors.is_empty() {
        return Err(Error::Invalid(errors.join("; ")));
    }
    Ok(all.into_values().collect())
}

/// Looks for new recordings and starts those that are complete.
pub fn check(app: &App, id: &str) -> Result<Watch> {
    app.db.exec("UPDATE watches SET checked_at=?2 WHERE id=?1", (id, now()))?;
    let r = look(app, id);
    let error = r.as_ref().err().map(|e| e.to_string());
    app.db.exec("UPDATE watches SET error=?2 WHERE id=?1", (id, error))?;
    app.db.notify("watch", id);
    r?;
    get(app, id)
}

/// What to do with a recording that was seen before.
fn verdict(old: &Item, duration: f64, min_minutes: f64, t: i64) -> &'static str {
    let grew = (duration - old.duration).abs() > 1.0;
    match old.status.as_str() {
        "started" => "keep",
        // It was live when the automation was created.
        "skipped" => if grew && duration > old.duration + 60.0 { "wait" } else { "keep" },
        _ if grew => "wait",
        _ if t - old.seen_at < SETTLED => "keep",
        _ if duration < min_minutes * 60.0 => "skip",
        _ => "start",
    }
}

fn look(app: &App, id: &str) -> Result<()> {
    let w = get(app, id)?;
    let old: BTreeMap<&str, &Item> = w.items.iter().map(|i| (i.key.as_str(), i)).collect();
    let mut problem = Ok(());
    for i in recordings(app, &w.data)? {
        let Some(o) = old.get(i.key.as_str()) else {
            // Entries beyond the visible ones are older than everything new.
            let known = app.db.one("SELECT 1 FROM watch_items WHERE watch_id=?1 AND key=?2", (id, &i.key), |r| r.get::<_, i64>(0))?.is_some();
            if !known {
                put(app, id, &i, "waiting")?;
            }
            continue;
        };
        app.db.exec("UPDATE watch_items SET url=?3, alt=?4 WHERE watch_id=?1 AND key=?2 AND status<>'started'", (id, &i.key, &i.url, &i.alt))?;
        match verdict(o, i.duration, w.data.min_minutes, now()) {
            "wait" => {
                app.db.exec("UPDATE watch_items SET duration=?3, status='waiting', seen_at=?4 WHERE watch_id=?1 AND key=?2", (id, &i.key, i.duration, now()))?;
            }
            "skip" => {
                app.db.exec("UPDATE watch_items SET status='skipped' WHERE watch_id=?1 AND key=?2", (id, &i.key))?;
            }
            "start" => problem = problem.and(begin(app, id, &i.key).map(|_| ())),
            _ => {}
        }
    }
    problem
}

/// Runs the workflow for one recording, now.
pub fn begin(app: &App, id: &str, key: &str) -> Result<Job> {
    let w = get(app, id)?;
    let i = w.items.iter().find(|i| i.key == key).ok_or_else(|| Error::NotFound("recording".into()))?;
    app.require_space(&app.paths.downloads(), SPACE)?;
    let day = i.started_at.and_then(chrono::DateTime::from_timestamp_millis).map(|t| t.with_timezone(&chrono::Local).format(" · %Y-%m-%d").to_string()).unwrap_or_default();
    let d = w.data;
    let r = autopilot::Request {
        url: i.url.clone(), alt: i.alt.clone(), title: format!("{}{day}", i.title), count: d.count, clips: d.clips, minutes: d.minutes, brief: d.brief, style: d.style, export: Some(ExportSettings::default()), package: true,
        publish: d.publish.map(|p| youtube::Plan { stream: i.started_at, ..p }), ..Default::default()
    };
    let j = autopilot::enqueue(app, &r)?;
    app.db.exec("UPDATE watch_items SET status='started', job_id=?3 WHERE watch_id=?1 AND key=?2", (id, key, &j.id))?;
    app.db.notify("watch", id);
    Ok(j)
}

/// Checks all channels in the background. Several processes may do this; each check is claimed.
pub fn start(app: &App) {
    let app = app.clone();
    std::thread::Builder::new()
        .name("watcher".into())
        .spawn(move || {
            loop {
                let due = app.db.all("SELECT id, checked_at FROM watches WHERE checked_at < ?1 AND json_extract(data,'$.enabled')", [now() - EVERY], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))).unwrap_or_default();
                for (id, at) in due {
                    if app.db.exec("UPDATE watches SET checked_at=?3 WHERE id=?1 AND checked_at=?2", (&id, at, now())).is_ok_and(|n| n == 1) {
                        if let Err(e) = check(&app, &id) {
                            tracing::warn!("automation {id}: {e}");
                        }
                    }
                }
                std::thread::sleep(Duration::from_secs(20));
            }
        })
        .expect("spawn watcher");
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn channels_are_recognised() {
        for s in ["2okos", "@2okos", "https://www.twitch.tv/2okos/videos?x=1", "https://api.vodvod.top/channels/@2okos", "twitch.tv/2Okos"] {
            assert_eq!(channel(s).unwrap(), "2okos", "{s}");
        }
        assert!(channel("https://example.com/x").is_err() && channel("").is_err());
    }

    #[test]
    fn both_sites_describe_the_same_stream() {
        let t = on_twitch(&[json!({"id": "v1", "title": "A", "url": "https://www.twitch.tv/videos/1", "duration": 60, "thumbnails": [{"url": "https://x/cf_vods/y/04bd_2okos_319992908902_1798556412//thumb/t.jpg"}]}), json!({"id": "v2", "url": "u", "duration": 1, "thumbnail": "https://x/404_processing_90x60.png"})]);
        let m = on_mirror(&json!([{"Link": "/m3u8/319992908902/1798556412/index.m3u8", "Metadata": {"StartTime": "2026-12-29T15:00:12Z", "StreamID": "319992908902", "TitleAtStart": "A", "HlsDurationSeconds": {"Float64": 6273.3, "Valid": true}}}]));
        assert_eq!((t.len(), t[0].key.as_str(), t[0].started_at), (1, m[0].key.as_str(), m[0].started_at));
    }

    #[test]
    fn only_finished_new_streams_start() {
        let i = |status: &str, seen: i64| Item { key: "k".into(), title: String::new(), url: String::new(), alt: String::new(), duration: 7200.0, started_at: None, status: status.into(), job_id: None, seen_at: seen };
        assert_eq!(verdict(&i("waiting", 0), 7800.0, 30.0, SETTLED * 2), "wait");
        assert_eq!(verdict(&i("waiting", 0), 7200.0, 30.0, 60_000), "keep");
        assert_eq!(verdict(&i("waiting", 0), 7200.0, 30.0, SETTLED), "start");
        assert_eq!(verdict(&i("waiting", 0), 7200.0, 180.0, SETTLED), "skip");
        assert_eq!(verdict(&i("skipped", 0), 7200.0, 30.0, SETTLED * 9), "keep");
        assert_eq!(verdict(&i("skipped", 0), 9000.0, 30.0, SETTLED), "wait");
        assert_eq!(verdict(&i("started", 0), 9000.0, 30.0, SETTLED), "keep");
    }
}
