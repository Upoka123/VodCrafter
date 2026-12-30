//! Connected YouTube channels: sign-in, publishing times and uploads. The user brings an OAuth
//! client of their own Google Cloud project; tokens stay in the credential store of the system.

use crate::app::App;
use crate::db::{json as column, now};
use crate::error::{Error, Result};
use crate::jobs::{self, Ctx, Job, New};
use crate::render::export::{self, ExportSettings};
use crate::timeline::new_id;
use crate::{project, publish};
use base64::Engine;
use chrono::{DateTime, Datelike, Days, Local, NaiveTime, TimeZone};
use parking_lot::Mutex;
use rusqlite::Row;
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const SCOPES: &str = "https://www.googleapis.com/auth/youtube.upload https://www.googleapis.com/auth/youtube.readonly";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const API: &str = "https://www.googleapis.com/youtube/v3";
const UPLOAD: &str = "https://www.googleapis.com/upload/youtube/v3";
/// Multiple of 256 KB, as the upload protocol demands.
const CHUNK: usize = 8 << 20;
const MINUTE: i64 = 60_000;

/// When the videos of a channel appear.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Schedule {
    /// now = as soon as uploaded | slots = next free time | next_day = the first free time after the day of the stream
    pub when: String,
    /// "18:00", local time.
    pub times: Vec<String>,
    /// 1 = Monday … 7 = Sunday; empty = every day.
    pub days: Vec<u32>,
    /// public | unlisted | private
    pub privacy: String,
    /// Wait for the user's approval before anything is uploaded.
    pub review: bool,
    pub category: String,
    pub made_for_kids: bool,
    pub notify: bool,
}

impl Default for Schedule {
    fn default() -> Self {
        Schedule { when: "slots".into(), times: vec!["18:00".into()], days: vec![], privacy: "public".into(), review: true, category: "24".into(), made_for_kids: false, notify: true }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AccountData {
    /// Channel id.
    pub channel: String,
    pub handle: String,
    /// File in the covers folder.
    pub avatar: String,
    pub schedule: Schedule,
}

#[derive(Debug, Clone, Serialize)]
pub struct Account {
    pub id: String,
    pub name: String,
    #[serde(flatten)]
    pub data: AccountData,
}

/// How finished videos are handed over. Empty fields follow the channel's schedule.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Plan {
    pub account: String,
    pub review: bool,
    pub when: String,
    pub privacy: String,
    /// Exact time in ms, instead of the schedule.
    pub publish_at: Option<i64>,
    /// Start of the stream the video comes from, in ms.
    pub stream: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Publication {
    pub id: String,
    pub project_id: String,
    pub account_id: String,
    /// review | queued | uploading | uploaded | failed
    pub status: String,
    pub privacy: String,
    pub publish_at: Option<i64>,
    pub video_id: Option<String>,
    pub error: Option<String>,
    pub created_at: i64,
}

fn publication(r: &Row) -> rusqlite::Result<Publication> {
    Ok(Publication {
        id: r.get("id")?, project_id: r.get("project_id")?, account_id: r.get("account_id")?, status: r.get("status")?, privacy: r.get("privacy")?,
        publish_at: r.get("publish_at")?, video_id: r.get("video_id")?, error: r.get("error")?, created_at: r.get("created_at")?,
    })
}

// ---- accounts

pub fn accounts(app: &App) -> Result<Vec<Account>> {
    app.db.all("SELECT * FROM accounts ORDER BY created_at", [], |r| Ok(Account { id: r.get("id")?, name: r.get("name")?, data: column(r, "data")? }))
}

pub fn account(app: &App, id: &str) -> Result<Account> {
    accounts(app)?.into_iter().find(|a| a.id == id).ok_or_else(|| Error::NotFound(format!("YouTube channel {id}")))
}

fn save(app: &App, a: &Account) -> Result<()> {
    app.db.exec("INSERT INTO accounts VALUES(?1,?2,?3,?4) ON CONFLICT(id) DO UPDATE SET name=?2, data=?3", (&a.id, &a.name, serde_json::to_string(&a.data)?, now()))?;
    app.db.notify("account", &a.id);
    Ok(())
}

fn clock(s: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(s.trim(), "%H:%M").ok()
}

pub fn set_schedule(app: &App, id: &str, patch: &Json) -> Result<Account> {
    let mut a = account(app, id)?;
    let mut v = serde_json::to_value(&a.data.schedule)?;
    crate::timeline::ops::merge(&mut v, patch);
    let mut s: Schedule = serde_json::from_value(v).map_err(|e| Error::Invalid(format!("invalid schedule: {e}")))?;
    let ok = ["now", "slots", "next_day"].contains(&s.when.as_str()) && ["public", "unlisted", "private"].contains(&s.privacy.as_str()) && s.days.iter().all(|d| (1..=7).contains(d)) && s.times.iter().all(|t| clock(t).is_some()) && (s.when == "now" || !s.times.is_empty());
    if !ok {
        return Err(Error::invalid("give at least one time such as 18:00"));
    }
    s.times.sort();
    s.times.dedup();
    a.data.schedule = s;
    save(app, &a)?;
    Ok(a)
}

fn secret(id: &str) -> Result<keyring::Entry> {
    keyring::Entry::new("VodCrafter YouTube", id).map_err(|e| Error::Invalid(format!("the credential store of the system is not available: {e}")))
}

/// Forgets the channel here and withdraws the permission at Google.
pub fn disconnect(app: &App, id: &str) -> Result<()> {
    let a = account(app, id)?;
    if let Ok(t) = secret(id).and_then(|s| s.get_password().map_err(|e| Error::Invalid(e.to_string()))) {
        // Without a connection the local copy is still deleted.
        let _ = app.block_on(async { http().post("https://oauth2.googleapis.com/revoke").form(&[("token", t.as_str())]).send().await });
        let _ = secret(id)?.delete_credential();
    }
    tokens().lock().remove(id);
    app.db.exec("DELETE FROM accounts WHERE id=?1", [id])?;
    let _ = std::fs::remove_file(&a.data.avatar);
    app.db.notify("account", id);
    app.db.notify("publication", "");
    Ok(())
}

// ---- sign-in

/// Port of the local server, where the browser returns to after signing in.
pub static PORT: OnceLock<u16> = OnceLock::new();

struct Pending {
    state: String,
    verifier: String,
    redirect: String,
    at: Instant,
}

fn pending() -> &'static Mutex<Vec<Pending>> {
    static P: OnceLock<Mutex<Vec<Pending>>> = OnceLock::new();
    P.get_or_init(Default::default)
}

fn tokens() -> &'static Mutex<HashMap<String, (String, Instant)>> {
    static T: OnceLock<Mutex<HashMap<String, (String, Instant)>>> = OnceLock::new();
    T.get_or_init(Default::default)
}

fn http() -> &'static reqwest::Client {
    static C: OnceLock<reqwest::Client> = OnceLock::new();
    C.get_or_init(|| reqwest::Client::builder().connect_timeout(Duration::from_secs(20)).timeout(Duration::from_secs(300)).build().unwrap_or_default())
}

fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn random() -> String {
    format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple())
}

/// Address of Google's sign-in page for connecting one more channel.
pub fn connect(app: &App) -> Result<String> {
    let s = app.settings();
    if s.youtube_client_id.is_empty() || s.youtube_client_secret.is_empty() {
        return Err(Error::Conflict("enter the client ID and secret of your Google Cloud project first".into()));
    }
    let port = PORT.get().ok_or_else(|| Error::Conflict("channels can only be connected in the app".into()))?;
    let p = Pending { state: random(), verifier: random(), redirect: format!("http://127.0.0.1:{port}/oauth/youtube"), at: Instant::now() };
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(p.verifier.as_bytes()));
    let q = [
        ("client_id", s.youtube_client_id.trim()), ("redirect_uri", &p.redirect), ("response_type", "code"), ("scope", SCOPES), ("state", &p.state),
        ("code_challenge", &challenge), ("code_challenge_method", "S256"), ("access_type", "offline"), ("prompt", "consent select_account"),
    ];
    let url = format!("https://accounts.google.com/o/oauth2/v2/auth?{}", q.iter().map(|(k, v)| format!("{k}={}", encode(v))).collect::<Vec<_>>().join("&"));
    let mut list = pending().lock();
    list.retain(|p| p.at.elapsed() < Duration::from_secs(900));
    list.push(p);
    Ok(url)
}

/// Second half of the sign-in: the browser came back with a code.
pub fn connected(app: &App, state: &str, code: &str, error: &str) -> Result<Account> {
    let p = {
        let mut l = pending().lock();
        let i = l.iter().position(|p| p.state == state && p.at.elapsed() < Duration::from_secs(900)).ok_or_else(|| Error::invalid("this sign-in has expired; start it again in VodCrafter"))?;
        l.remove(i)
    };
    if !error.is_empty() || code.is_empty() {
        return Err(Error::invalid(if error == "access_denied" { "access was not granted" } else { "Google did not complete the sign-in" }));
    }
    let s = app.settings();
    let v = token(app, &[("client_id", s.youtube_client_id.trim()), ("client_secret", s.youtube_client_secret.trim()), ("code", code), ("code_verifier", &p.verifier), ("grant_type", "authorization_code"), ("redirect_uri", &p.redirect)])?;
    let (access, refresh) = (v["access_token"].as_str().unwrap_or_default().to_string(), v["refresh_token"].as_str().unwrap_or_default().to_string());
    if refresh.is_empty() {
        return Err(Error::invalid("Google gave no lasting access; remove VodCrafter from your Google account's connections and try again"));
    }
    if !v["scope"].as_str().is_some_and(|x| SCOPES.split(' ').all(|s| x.split(' ').any(|y| y == s))) {
        return Err(Error::invalid("both permissions are needed: uploading videos and seeing the channel. Start again and tick both"));
    }
    let r = reply(app, http().get(format!("{API}/channels?part=snippet&mine=true")).bearer_auth(&access))?;
    let c = &r["items"][0];
    let Some(channel) = c["id"].as_str() else { return Err(Error::invalid("this Google account has no YouTube channel")) };
    let mut a = accounts(app)?.into_iter().find(|a| a.data.channel == channel).unwrap_or_else(|| Account { id: new_id(), name: String::new(), data: Default::default() });
    a.name = c["snippet"]["title"].as_str().unwrap_or("YouTube").into();
    a.data.channel = channel.into();
    a.data.handle = c["snippet"]["customUrl"].as_str().unwrap_or_default().into();
    let avatar = app.paths.covers().join(format!("avatar_{}.jpg", a.id));
    if let Some(u) = c["snippet"]["thumbnails"]["medium"]["url"].as_str().filter(|u| crate::media::check_url(u).is_ok()) {
        if let Ok(b) = app.block_on(async { http().get(u).send().await?.error_for_status()?.bytes().await }) {
            std::fs::write(&avatar, b)?;
            a.data.avatar = avatar.to_string_lossy().into();
        }
    }
    secret(&a.id)?.set_password(&refresh).map_err(|e| Error::Invalid(format!("the sign-in could not be stored: {e}")))?;
    remember(&a.id, &v, access);
    save(app, &a)?;
    Ok(a)
}

fn remember(id: &str, v: &Json, access: String) {
    let life = v["expires_in"].as_u64().unwrap_or(3600).saturating_sub(120);
    tokens().lock().insert(id.into(), (access, Instant::now() + Duration::from_secs(life)));
}

fn token(app: &App, form: &[(&str, &str)]) -> Result<Json> {
    let (ok, v) = app
        .block_on(async {
            let r = http().post(TOKEN_URL).form(form).send().await?;
            Ok::<_, reqwest::Error>((r.status().is_success(), r.json::<Json>().await.unwrap_or_default()))
        })
        .map_err(offline)?;
    if ok {
        return Ok(v);
    }
    Err(Error::Invalid(match v["error"].as_str().unwrap_or("") {
        "invalid_grant" => "YouTube no longer accepts the stored sign-in; connect the channel again in Settings. If this happens every week, set the Google project to \"In production\"".into(),
        "invalid_client" => "Google does not know this client ID or secret; check them in Settings".into(),
        e => format!("Google refused the sign-in: {e} {}", v["error_description"].as_str().unwrap_or("")),
    }))
}

fn access(app: &App, id: &str) -> Result<String> {
    if let Some((t, _)) = tokens().lock().get(id).filter(|(_, until)| Instant::now() < *until) {
        return Ok(t.clone());
    }
    let refresh = secret(id)?.get_password().map_err(|_| Error::invalid("the sign-in of this channel is missing on this computer; connect it again in Settings"))?;
    let s = app.settings();
    let v = token(app, &[("client_id", s.youtube_client_id.trim()), ("client_secret", s.youtube_client_secret.trim()), ("refresh_token", &refresh), ("grant_type", "refresh_token")])?;
    let t = v["access_token"].as_str().unwrap_or_default().to_string();
    remember(id, &v, t.clone());
    Ok(t)
}

fn offline(e: reqwest::Error) -> Error {
    Error::Invalid(format!("YouTube could not be reached: {}", e.without_url()))
}

/// Google's explanation in words that tell the user what to do.
fn explain(status: u16, v: &Json) -> String {
    match v["error"]["errors"][0]["reason"].as_str().unwrap_or("") {
        "quotaExceeded" | "rateLimitExceeded" | "dailyLimitExceeded" => "today's quota of your Google project is used up; try again tomorrow".into(),
        "uploadLimitExceeded" => "YouTube accepts no more videos from this channel today".into(),
        "accessNotConfigured" => "turn on the YouTube Data API v3 in your Google Cloud project".into(),
        "youtubeSignupRequired" => "this Google account has no YouTube channel".into(),
        "invalidPublishAt" => "YouTube does not accept this publishing time".into(),
        "forbidden" if v["error"]["message"].as_str().is_some_and(|m| m.contains("thumbnail")) => "YouTube only allows covers of your own after the channel is verified by phone (youtube.com/verify)".into(),
        _ => format!("YouTube answered {status}: {}", v["error"]["message"].as_str().or(v["error_description"].as_str()).unwrap_or("no reason given")),
    }
}

fn reply(app: &App, r: reqwest::RequestBuilder) -> Result<Json> {
    let (code, v) = app
        .block_on(async {
            let r = r.send().await?;
            Ok::<_, reqwest::Error>((r.status().as_u16(), r.json::<Json>().await.unwrap_or_default()))
        })
        .map_err(offline)?;
    if (200..300).contains(&code) { Ok(v) } else { Err(Error::Invalid(explain(code, &v))) }
}

// ---- publishing times

/// The next free time of a schedule after `from`, at the earliest the day after `stream`.
fn slot(s: &Schedule, taken: &[i64], from: DateTime<Local>, stream: Option<DateTime<Local>>) -> Option<i64> {
    let mut times: Vec<NaiveTime> = s.times.iter().filter_map(|t| clock(t)).collect();
    times.sort();
    let first = match (s.when.as_str(), stream) {
        ("next_day", st) => (st.unwrap_or(from).date_naive() + Days::new(1)).max(from.date_naive()),
        _ => from.date_naive(),
    };
    (0..400).map(|i| first + Days::new(i)).filter(|d| s.days.is_empty() || s.days.contains(&d.weekday().number_from_monday())).flat_map(|d| times.iter().map(move |t| d.and_time(*t))).find_map(|t| {
        // A time that the change to summer time skips does not exist that day.
        let at = Local.from_local_datetime(&t).earliest()?.timestamp_millis();
        (at > from.timestamp_millis() && !taken.iter().any(|x| (x - at).abs() < MINUTE)).then_some(at)
    })
}

fn plan_time(app: &App, a: &Account, p: &Plan, except: &str) -> Result<Option<i64>> {
    if p.publish_at.is_some() {
        return Ok(p.publish_at);
    }
    let mut s = a.data.schedule.clone();
    if !p.when.is_empty() {
        s.when = p.when.clone();
    }
    if s.when == "now" {
        return Ok(None);
    }
    let taken = app.db.all("SELECT publish_at FROM publications WHERE account_id=?1 AND publish_at IS NOT NULL AND status<>'failed' AND id<>?2", (&a.id, except), |r| r.get::<_, i64>(0))?;
    // Room for rendering, uploading and YouTube's own processing.
    let from = Local::now() + chrono::Duration::minutes(30);
    slot(&s, &taken, from, p.stream.and_then(|t| Local.timestamp_millis_opt(t).earliest())).map(Some).ok_or_else(|| Error::invalid("the channel's schedule has no free time"))
}

/// The time a video would get now, for showing it before publishing.
pub fn next_time(app: &App, plan: &Plan) -> Result<Option<i64>> {
    plan_time(app, &account(app, &plan.account)?, plan, "")
}

// ---- publications

pub fn list(app: &App) -> Result<Vec<Publication>> {
    app.db.all("SELECT * FROM publications ORDER BY coalesce(publish_at, created_at) DESC", [], publication)
}

pub fn get(app: &App, id: &str) -> Result<Publication> {
    app.db.one("SELECT * FROM publications WHERE id=?1", [id], publication)?.ok_or_else(|| Error::NotFound(format!("publication {id}")))
}

fn set(app: &App, id: &str, status: &str, error: Option<&str>) -> Result<()> {
    app.db.exec("UPDATE publications SET status=?2, error=?3 WHERE id=?1", (id, status, error))?;
    app.db.notify("publication", id);
    Ok(())
}

/// Puts a project into the channel's queue. It is uploaded at once unless it has to be reviewed.
pub fn publish(app: &App, project: &str, plan: &Plan) -> Result<Publication> {
    let a = account(app, &plan.account)?;
    project::get(app, project)?;
    let privacy = if plan.privacy.is_empty() { a.data.schedule.privacy.clone() } else { plan.privacy.clone() };
    if !["public", "unlisted", "private"].contains(&privacy.as_str()) {
        return Err(Error::invalid("privacy is public, unlisted or private"));
    }
    if let Some(o) = list(app)?.into_iter().find(|o| o.project_id == project && o.account_id == a.id && o.status != "failed") {
        return Err(Error::Conflict(format!("this video is already {} for {}", if o.status == "uploaded" { "uploaded" } else { "planned" }, a.name)));
    }
    app.db.exec("DELETE FROM publications WHERE project_id=?1 AND account_id=?2 AND status='failed' AND video_id IS NULL", (project, &a.id))?;
    let id = new_id();
    // Only public videos can appear at a set time.
    let at = if privacy == "public" { plan_time(app, &a, plan, "")? } else { None };
    app.db.exec("INSERT INTO publications(id,project_id,account_id,status,privacy,publish_at,created_at) VALUES(?1,?2,?3,'review',?4,?5,?6)", (&id, project, &a.id, &privacy, at, now()))?;
    app.db.notify("publication", &id);
    if !(plan.review || a.data.schedule.review) {
        upload(app, &id)?;
    }
    get(app, &id)
}

/// Changes time or visibility while the video has not been uploaded.
pub fn reschedule(app: &App, id: &str, publish_at: Option<i64>, privacy: &str) -> Result<Publication> {
    let p = get(app, id)?;
    if !matches!(p.status.as_str(), "review" | "queued" | "failed") || p.video_id.is_some() {
        return Err(Error::Conflict("the video is already on YouTube; change its time in YouTube Studio".into()));
    }
    if !["public", "unlisted", "private"].contains(&privacy) {
        return Err(Error::invalid("privacy is public, unlisted or private"));
    }
    app.db.exec("UPDATE publications SET publish_at=?2, privacy=?3 WHERE id=?1", (id, publish_at.filter(|_| privacy == "public"), privacy))?;
    app.db.notify("publication", id);
    get(app, id)
}

/// Approves a reviewed video, or repeats a failed upload.
pub fn upload(app: &App, id: &str) -> Result<Job> {
    let p = get(app, id)?;
    if !matches!(p.status.as_str(), "review" | "failed") {
        return Err(Error::Conflict("this video is already on its way".into()));
    }
    let a = account(app, &p.account_id)?;
    // The planned time went by while the video waited for approval: take the next free one.
    if p.video_id.is_none() && p.publish_at.is_some_and(|t| t < now()) {
        let at = plan_time(app, &a, &Plan { when: "slots".into(), ..Default::default() }, id)?;
        app.db.exec("UPDATE publications SET publish_at=?2 WHERE id=?1", (id, at))?;
    }
    let name = project::get(app, &p.project_id)?.name;
    set(app, id, "queued", None)?;
    jobs::enqueue(app, New { kind: "upload", title: format!("Upload to {} · {name}", a.name), payload: json!({"publication": id}), media: None, project: Some(&p.project_id) })
}

/// Takes a video out of the plan. What is already on YouTube stays there.
pub fn remove(app: &App, id: &str) -> Result<()> {
    get(app, id)?;
    for j in jobs::list(app, 200)?.iter().filter(|j| j.active() && j.kind == "upload" && j.payload["publication"] == *id) {
        jobs::cancel(app, &j.id)?;
    }
    app.db.exec("DELETE FROM publications WHERE id=?1", [id])?;
    app.db.notify("publication", id);
    Ok(())
}

pub fn run_upload(ctx: &Ctx) -> Result<Json> {
    let app = &ctx.app;
    let id = ctx.job.payload["publication"].as_str().unwrap_or_default().to_string();
    let r = send(ctx, &id);
    match &r {
        Ok(v) => {
            let warn = v["warning"].as_str();
            set(app, &id, "uploaded", warn)?;
        }
        // The entry may have been removed, which is what cancelled the upload.
        Err(Error::Cancelled) => set(app, &id, "review", None)?,
        Err(e) => set(app, &id, "failed", Some(&e.to_string()))?,
    }
    r
}

fn send(ctx: &Ctx, id: &str) -> Result<Json> {
    let app = &ctx.app;
    let p = get(app, id)?;
    set(app, id, "uploading", None)?;
    let video = match p.video_id.clone() {
        Some(v) => v,
        None => {
            let file = finished(ctx, &p.project_id)?;
            let v = put_video(ctx, &p, &file)?;
            app.db.exec("UPDATE publications SET video_id=?2 WHERE id=?1", (id, &v))?;
            v
        }
    };
    ctx.progress(0.98, "Setting the cover");
    let mut warning = None;
    if let Some(c) = publish::find(app, &p.project_id)?.as_ref().and_then(|k| k.chosen()) {
        let r = std::fs::read(&c.file).map_err(Error::from).and_then(|b| {
            let t = access(app, &p.account_id)?;
            reply(app, http().post(format!("{UPLOAD}/thumbnails/set?videoId={}&uploadType=media", encode(&video))).bearer_auth(t).header("Content-Type", "image/jpeg").body(b))
        });
        if let Err(e) = r {
            warning = Some(format!("the video is uploaded, but without its cover: {e}"));
        }
    }
    Ok(json!({"video": video, "url": format!("https://youtu.be/{video}"), "warning": warning}))
}

/// The rendered file of the project as it is now, rendering it first if necessary.
fn finished(ctx: &Ctx, project: &str) -> Result<String> {
    let app = &ctx.app;
    let p = project::get(app, project)?;
    let whole = |s: &Json| s["start"].is_null() && s["end"].is_null() && s["quality"] != "draft";
    if let Some(e) = export::list(app)?.into_iter().find(|e| e.project_id.as_deref() == Some(project) && e.exists && e.created_at >= p.updated_at && whole(&e.settings)) {
        return Ok(e.path);
    }
    let j = export::enqueue(app, project, &ExportSettings::default(), None)?;
    let r = jobs::wait(ctx, &j.id, 0.0, 0.4)?;
    Ok(r["path"].as_str().unwrap_or_default().into())
}

/// What YouTube is told about the video.
fn metadata(p: &Publication, s: &Schedule, title: &str, k: &publish::Package) -> Json {
    let mut status = json!({"privacyStatus": p.privacy, "selfDeclaredMadeForKids": s.made_for_kids, "embeddable": true});
    if let (Some(t), "public") = (p.publish_at.filter(|t| *t > now() + 2 * MINUTE), p.privacy.as_str()) {
        // Planned videos are private until their time comes.
        status["privacyStatus"] = "private".into();
        status["publishAt"] = chrono::DateTime::from_timestamp_millis(t).unwrap_or_default().to_rfc3339_opts(chrono::SecondsFormat::Secs, true).into();
    }
    json!({"snippet": {"title": title, "description": k.description(), "tags": k.tags, "categoryId": s.category}, "status": status})
}

fn put_video(ctx: &Ctx, p: &Publication, file: &str) -> Result<String> {
    let app = &ctx.app;
    let a = account(app, &p.account_id)?;
    let total = std::fs::metadata(file)?.len();
    let k = publish::find(app, &p.project_id)?.unwrap_or_default();
    let title = if k.title.is_empty() { project::get(app, &p.project_id)?.name.replace(['<', '>'], " ").chars().take(publish::TITLE_MAX).collect() } else { k.title.clone() };
    let body = metadata(p, &a.data.schedule, &title, &k);
    let open = || -> Result<String> {
        let t = access(app, &a.id)?;
        let r = http()
            .post(format!("{UPLOAD}/videos?uploadType=resumable&part=snippet,status&notifySubscribers={}", a.data.schedule.notify))
            .bearer_auth(t).header("X-Upload-Content-Length", total).header("X-Upload-Content-Type", "video/mp4").json(&body);
        let (code, place, v) = app
            .block_on(async {
                let r = r.send().await?;
                let place = r.headers().get("location").and_then(|l| l.to_str().ok()).map(String::from);
                Ok::<_, reqwest::Error>((r.status().as_u16(), place, r.json::<Json>().await.unwrap_or_default()))
            })
            .map_err(offline)?;
        match place {
            Some(l) if code == 200 => Ok(l),
            _ => Err(Error::Invalid(explain(code, &v))),
        }
    };
    // An upload interrupted by closing the app continues where it stopped.
    let keep = |s: &str| app.db.exec("UPDATE jobs SET result=?2 WHERE id=?1", (&ctx.job.id, json!({"session": s, "file": file, "size": total}).to_string()));
    let old = ctx.job.result.as_ref().filter(|r| r["file"] == file && r["size"] == total).and_then(|r| r["session"].as_str()).map(String::from);
    let mut resume = old.is_some();
    let mut session = match old {
        Some(s) => s,
        None => {
            let s = open()?;
            keep(&s)?;
            s
        }
    };
    let mut f = std::fs::File::open(file)?;
    let (mut at, mut failures) = (0u64, 0u32);
    let started = Instant::now();
    let mut sent = 0u64;
    loop {
        ctx.check()?;
        let req = if resume {
            http().put(&session).header("Content-Range", format!("bytes */{total}")).header("Content-Length", 0)
        } else {
            let n = (total - at).min(CHUNK as u64);
            let mut buf = vec![0; n as usize];
            f.seek(SeekFrom::Start(at))?;
            f.read_exact(&mut buf)?;
            sent += n;
            http().put(&session).header("Content-Range", format!("bytes {at}-{}/{total}", at + n - 1)).header("Content-Type", "video/mp4").body(buf)
        };
        let r = app.block_on(async {
            let r = req.send().await?;
            let range = r.headers().get("range").and_then(|v| v.to_str().ok()?.rsplit('-').next()?.parse::<u64>().ok());
            Ok::<_, reqwest::Error>((r.status().as_u16(), range, r.json::<Json>().await.unwrap_or_default()))
        });
        match r {
            Ok((200 | 201, _, v)) => return v["id"].as_str().map(String::from).ok_or_else(|| Error::invalid("YouTube gave no id for the uploaded video")),
            Ok((308, range, _)) => {
                at = range.map_or(0, |r| r + 1);
                (resume, failures) = (false, 0);
                let speed = sent as f64 / started.elapsed().as_secs_f64().max(0.1);
                let left = if sent > 0 { format!(" · {:.0} min left", ((total - at) as f64 / speed / 60.0).ceil()) } else { String::new() };
                ctx.progress(0.4 + 0.57 * at as f64 / total.max(1) as f64, format!("Uploading · {:.0}%{left}", at as f64 * 100.0 / total.max(1) as f64));
            }
            // The session is gone: begin again.
            Ok((404 | 410, _, _)) if failures < 5 => {
                session = open()?;
                keep(&session)?;
                (at, resume) = (0, false);
                failures += 1;
            }
            Ok((code, _, v)) if !(500..600).contains(&code) && code != 429 => return Err(Error::Invalid(explain(code, &v))),
            other => {
                failures += 1;
                if failures > 10 {
                    return Err(match other {
                        Err(e) => offline(e),
                        Ok((code, _, v)) => Error::Invalid(explain(code, &v)),
                    });
                }
                ctx.progress(0.4 + 0.57 * at as f64 / total.max(1) as f64, "The connection was interrupted; trying again");
                let until = Instant::now() + Duration::from_secs(1 << failures.min(6));
                while Instant::now() < until {
                    ctx.check()?;
                    std::thread::sleep(Duration::from_millis(300));
                }
                resume = true;
            }
        }
    }
}

/// Everything the interface shows about a project's publishing at once.
pub fn overview(app: &App) -> Result<Json> {
    let s = app.settings();
    Ok(json!({"accounts": accounts(app)?, "publications": list(app)?, "ready": !s.youtube_client_id.is_empty() && !s.youtube_client_secret.is_empty()}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(d: u32, h: u32, m: u32) -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 12, d, h, m, 0).unwrap()
    }

    #[test]
    fn free_times_are_found() {
        let mut s = Schedule::default();
        // 14 December 2026 is a Monday.
        assert_eq!(slot(&s, &[], at(14, 12, 0), None), Some(at(14, 18, 0).timestamp_millis()));
        assert_eq!(slot(&s, &[], at(14, 18, 1), None), Some(at(15, 18, 0).timestamp_millis()));
        assert_eq!(slot(&s, &[at(14, 18, 0).timestamp_millis()], at(14, 12, 0), None), Some(at(15, 18, 0).timestamp_millis()));
        s.when = "next_day".into();
        assert_eq!(slot(&s, &[], at(14, 12, 0), Some(at(14, 9, 0))), Some(at(15, 18, 0).timestamp_millis()));
        // An old stream is published at the next time, not in the past.
        assert_eq!(slot(&s, &[], at(14, 12, 0), Some(at(3, 9, 0))), Some(at(14, 18, 0).timestamp_millis()));
        s.days = vec![6, 7];
        s.times = vec!["20:00".into(), "10:30".into()];
        assert_eq!(slot(&s, &[], at(14, 12, 0), None), Some(at(19, 10, 30).timestamp_millis()));
        s.times.clear();
        assert_eq!(slot(&s, &[], at(14, 12, 0), None), None);
    }

    #[test]
    fn planned_videos_stay_private_until_their_time() {
        let mut p = Publication { id: "a".into(), project_id: "p".into(), account_id: "c".into(), status: "queued".into(), privacy: "public".into(), publish_at: Some(now() + 3_600_000), video_id: None, error: None, created_at: 0 };
        let m = metadata(&p, &Schedule::default(), "T", &Default::default());
        assert_eq!(m["status"]["privacyStatus"], "private");
        assert!(m["status"]["publishAt"].as_str().unwrap().ends_with('Z'));
        p.publish_at = Some(now() - 1000);
        let m = metadata(&p, &Schedule::default(), "T", &Default::default());
        assert!(m["status"]["privacyStatus"] == "public" && m["status"]["publishAt"].is_null());
    }
}
