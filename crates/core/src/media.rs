use crate::app::App;
use crate::db::{json, now};
use crate::error::{Error, Result};
use crate::ff::{Probe, Proc, drain, last_line, quiet};
use crate::jobs::{self, Ctx, Job, New};
use crate::timeline::{SEC, Us, new_id, to_secs};
use rusqlite::Row;
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Waveform resolution: peaks per second.
pub const PEAKS_PER_SEC: i64 = 50;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Media {
    pub id: String,
    pub path: String,
    pub name: String,
    pub kind: String,
    pub role: String,
    pub probe: Probe,
    pub duration: Us,
    pub size: i64,
    pub origin: Option<String>,
    pub proxy: Option<String>,
    pub summary: Option<String>,
    pub created_at: i64,
    /// Reference folder.
    pub folder_id: Option<String>,
    /// {title, description, cover} of the page a reference came from.
    pub page: Option<Json>,
    /// The file is where it was imported from.
    pub online: bool,
    pub playable: bool,
}

impl Media {
    fn row(r: &Row) -> rusqlite::Result<Media> {
        let probe: Probe = json(r, "probe")?;
        let path: String = r.get("path")?;
        let proxy: Option<String> = r.get("proxy")?;
        Ok(Media {
            id: r.get("id")?,
            online: Path::new(&path).is_file(),
            playable: proxy.is_some() || probe.web_playable(),
            path,
            name: r.get("name")?,
            kind: r.get("kind")?,
            role: r.get("role")?,
            probe,
            duration: r.get("duration")?,
            size: r.get("size")?,
            origin: r.get("origin")?,
            proxy,
            summary: r.get("summary")?,
            created_at: r.get("created_at")?,
            folder_id: r.get("folder_id")?,
            page: r.get::<_, Option<String>>("page")?.and_then(|s| serde_json::from_str(&s).ok()),
        })
    }
    pub fn has_video(&self) -> bool {
        self.probe.video.is_some()
    }
    pub fn has_audio(&self) -> bool {
        !self.probe.audio.is_empty()
    }
    pub fn file(&self) -> Result<&Path> {
        let p = Path::new(&self.path);
        if p.is_file() { Ok(p) } else { Err(Error::NotFound(format!("source file {}", self.path))) }
    }
}

pub fn get(app: &App, id: &str) -> Result<Media> {
    app.db.one("SELECT * FROM media WHERE id=?1", [id], Media::row)?.ok_or_else(|| Error::NotFound(format!("media {id}")))
}

pub fn list(app: &App, role: Option<&str>) -> Result<Vec<Media>> {
    app.db.all("SELECT * FROM media WHERE ?1 IS NULL OR role=?1 ORDER BY created_at DESC", [role], Media::row)
}

pub fn check_role(role: &str) -> Result<()> {
    if matches!(role, "vod" | "reference" | "asset" | "cover") { Ok(()) } else { Err(Error::invalid("role must be vod, reference or asset")) }
}

pub fn import(app: &App, path: &Path, role: &str, origin: Option<&str>) -> Result<Media> {
    check_role(role)?;
    let path = std::path::absolute(path)?;
    if !path.is_file() {
        return Err(Error::NotFound(format!("file {}", path.display())));
    }
    let p = path.to_string_lossy().to_string();
    if let Some(m) = app.db.one("SELECT * FROM media WHERE path=?1 AND role=?2", (&p, role), Media::row)? {
        return Ok(m);
    }
    let probe = app.ff()?.probe(&path)?;
    let kind = match &probe.video {
        Some(v) if v.still => "image",
        Some(_) => "video",
        None => "audio",
    };
    if kind != "image" && probe.duration <= 0 {
        return Err(Error::Ffmpeg("the file has no readable duration; it may be incomplete or damaged".into()));
    }
    if matches!(role, "vod" | "reference") && kind != "video" {
        return Err(Error::invalid("a recording or reference must be a video"));
    }
    let id = new_id();
    let name = path.file_stem().map_or_else(|| "Untitled".into(), |s| s.to_string_lossy().to_string());
    app.db.exec(
        "INSERT INTO media(id,path,name,kind,role,probe,duration,size,origin,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
        (&id, &p, &name, kind, role, serde_json::to_string(&probe)?, probe.duration, std::fs::metadata(&path)?.len() as i64, origin, now()),
    )?;
    let m = get(app, &id)?;
    if m.has_audio() {
        jobs::enqueue(app, New { kind: "waveform", title: format!("Waveform · {name}"), payload: json!({"media": id}), media: Some(&id), project: None })?;
    }
    if !m.playable {
        request_proxy(app, &m)?;
    }
    app.db.notify("media", &id);
    Ok(m)
}

pub fn request_proxy(app: &App, m: &Media) -> Result<Job> {
    jobs::enqueue(app, New { kind: "proxy", title: format!("Preview copy · {}", m.name), payload: json!({"media": m.id}), media: Some(&m.id), project: None })
}

pub fn rename(app: &App, id: &str, name: &str) -> Result<()> {
    if name.trim().is_empty() {
        return Err(Error::invalid("the name cannot be empty"));
    }
    get(app, id)?;
    app.db.exec("UPDATE media SET name=?2 WHERE id=?1", (id, name.trim()))?;
    app.db.notify("media", id);
    Ok(())
}

/// Removes the library entry and derived data. The original file is only deleted if VodCrafter
/// downloaded it and the caller asks for it.
pub fn remove(app: &App, id: &str, delete_download: bool) -> Result<()> {
    let m = get(app, id)?;
    let users = crate::project::using_media(app, id)?;
    if !users.is_empty() {
        return Err(Error::Conflict(format!("still used by: {}", users.join(", "))));
    }
    app.db.exec("DELETE FROM media WHERE id=?1", [id])?;
    let _ = std::fs::remove_dir_all(app.paths.frames(id));
    let _ = std::fs::remove_dir_all(app.paths.thumbs(id));
    let _ = std::fs::remove_file(waveform_path(app, id));
    if let Some(p) = &m.proxy {
        let _ = std::fs::remove_file(p);
    }
    if delete_download && m.origin.is_some() && Path::new(&m.path).starts_with(app.paths.downloads()) {
        std::fs::remove_file(&m.path)?;
    }
    app.db.notify("media", id);
    Ok(())
}

/// Points an entry at a moved file after checking that it is the same recording.
pub fn relink(app: &App, id: &str, path: &Path) -> Result<Media> {
    let m = get(app, id)?;
    let path = std::path::absolute(path)?;
    if !path.is_file() {
        return Err(Error::NotFound(format!("file {}", path.display())));
    }
    let probe = app.ff()?.probe(&path)?;
    if (probe.duration - m.duration).abs() > SEC {
        return Err(Error::Conflict(format!("this file is {:.1}s long, the original was {:.1}s", to_secs(probe.duration), to_secs(m.duration))));
    }
    app.db.exec("UPDATE media SET path=?2 WHERE id=?1", (id, path.to_string_lossy()))?;
    app.db.notify("media", id);
    get(app, id)
}

pub fn waveform_path(app: &App, id: &str) -> PathBuf {
    app.paths.waveforms().join(format!("{id}.pk"))
}

/// Cached frame near `t`, for filmstrips and pickers.
pub fn thumbnail(app: &App, id: &str, t: Us, height: u32) -> Result<PathBuf> {
    let m = get(app, id)?;
    let height = height.clamp(36, 720) / 2 * 2;
    let t = t.clamp(0, (m.duration - SEC / 10).max(0));
    let dir = app.paths.thumbs(id);
    let out = dir.join(format!("{height}_{}.jpg", t / 100_000));
    if out.is_file() {
        return Ok(out);
    }
    std::fs::create_dir_all(&dir)?;
    let tmp = dir.join(format!("{}.jpg", new_id()));
    let mut c = app.ff()?.cmd();
    if m.kind == "video" {
        c.args(["-ss", &format!("{:.3}", to_secs(t)), "-noaccurate_seek", "-skip_frame", "nokey"]);
    }
    let o = c
        .arg("-i")
        .arg(m.file()?)
        .args(["-frames:v", "1", "-vf", &format!("scale=-2:{height}"), "-q:v", "4", "-y"])
        .arg(&tmp)
        .output()?;
    if !tmp.is_file() {
        return Err(Error::Ffmpeg(format!("no frame at {:.1}s {}", to_secs(t), last_line(&o.stderr))));
    }
    std::fs::rename(&tmp, &out)?;
    Ok(out)
}

fn job_media(ctx: &Ctx) -> Result<Media> {
    get(&ctx.app, ctx.job.payload["media"].as_str().unwrap_or_default())
}

pub fn run_waveform(ctx: &Ctx) -> Result<Json> {
    const RATE: i64 = 8000;
    let m = job_media(ctx)?;
    let mut c = ctx.app.ff()?.cmd();
    c.args(["-vn", "-i"]).arg(m.file()?).args(["-map", "0:a:0", "-ac", "1", "-ar", "8000", "-f", "s16le", "pipe:1"]);
    let mut p = Proc(c.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?);
    let err = drain(p.0.stderr.take().unwrap());
    let mut input = BufReader::with_capacity(1 << 18, p.0.stdout.take().unwrap());
    let out = waveform_path(&ctx.app, &m.id);
    let tmp = out.with_extension("part");
    let mut w = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
    let mut buf = vec![0u8; (RATE / PEAKS_PER_SEC) as usize * 2];
    let mut n = 0i64;
    while input.read_exact(&mut buf).is_ok() {
        let peak = buf.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs()).max().unwrap_or(0);
        w.write_all(&[(peak >> 7).min(255) as u8])?;
        n += 1;
        if n % 5000 == 0 {
            ctx.check()?;
            ctx.progress((n * SEC / PEAKS_PER_SEC) as f64 / m.duration.max(1) as f64, "Reading audio");
        }
    }
    w.flush()?;
    drop(w);
    if n == 0 {
        return Err(Error::Ffmpeg(last_line(err.join().unwrap_or_default().as_bytes())));
    }
    std::fs::rename(tmp, out)?;
    ctx.app.db.notify("waveform", &m.id);
    Ok(json!({"peaks": n}))
}

pub fn run_proxy(ctx: &Ctx) -> Result<Json> {
    let m = job_media(ctx)?;
    let ff = ctx.app.ff()?;
    let out = ctx.app.paths.proxies().join(format!("{}.mp4", m.id));
    let tmp = out.with_extension("part.mp4");
    let dur = m.duration.max(1) as f64;
    ctx.app.require_space(&out, (to_secs(m.duration) * 2_600_000.0 / 8.0) as u64)?;
    // Short keyframe interval makes scrubbing instant.
    let base = |hw: bool| -> Vec<String> {
        let mut a: Vec<String> = vec![];
        if hw {
            a.extend(["-hwaccel", "cuda"].map(String::from));
        }
        a.extend(["-i".into(), m.path.clone()]);
        a.extend(["-map", "0:v:0", "-map", "0:a?", "-vf", "scale=-2:'min(720,ih)',format=yuv420p", "-fpsmax", "60"].map(String::from));
        a.extend(if hw { vec!["-c:v", "h264_nvenc", "-preset", "p2", "-cq", "28", "-g", "30", "-bf", "0"] } else { vec!["-c:v", "libx264", "-preset", "veryfast", "-crf", "26", "-g", "30", "-bf", "0"] }.into_iter().map(String::from));
        a.extend(["-c:a", "aac", "-b:a", "160k", "-ac", "2", "-movflags", "+faststart"].map(String::from));
        a.push(tmp.to_string_lossy().to_string());
        a
    };
    let run = |hw| ff.run(&base(hw), |t| ctx.progress(t as f64 / dur, "Creating preview copy"), &|| ctx.cancelled());
    let res = if ff.encoder_works("h264_nvenc") {
        match run(true) {
            Err(Error::Ffmpeg(e)) => {
                tracing::warn!("hardware proxy failed, using the CPU: {e}");
                run(false)
            }
            r => r,
        }
    } else {
        run(false)
    };
    if let Err(e) = res {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    std::fs::rename(&tmp, &out)?;
    ctx.app.db.exec("UPDATE media SET proxy=?2 WHERE id=?1", (&m.id, out.to_string_lossy()))?;
    ctx.app.db.notify("media", &m.id);
    Ok(json!({"proxy": out}))
}

/// Video pages and direct stream links on public sites. Addresses of this computer or the local
/// network are refused, because links can also come from an AI client.
pub fn check_url(url: &str) -> Result<()> {
    let host = url.strip_prefix("https://").and_then(|r| r.split(['/', '?', '#']).next()).unwrap_or("").to_lowercase();
    let ok = !url.contains(char::is_whitespace)
        && !host.contains(['@', ':', '['])
        && host.rsplit_once('.').is_some_and(|(name, top)| !name.is_empty() && top.len() >= 2 && top.chars().all(|c| c.is_ascii_alphabetic() || c == '-'))
        && !["local", "localhost", "internal", "lan", "home"].iter().any(|t| host.ends_with(&format!(".{t}")));
    if ok { Ok(()) } else { Err(Error::invalid("enter an https link to a video, such as a Twitch or YouTube page or a .m3u8 stream")) }
}

/// A name for a bare playlist link, whose own title would only be "index". Twitch segment
/// addresses carry the channel and the start of the stream.
fn playlist_name(url: &str, text: &str) -> String {
    for l in text.lines().filter(|l| !l.starts_with('#')) {
        for part in l.split('/') {
            let bits: Vec<&str> = part.split('_').collect();
            if let [hash, name @ .., stream, at] = bits.as_slice() {
                let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
                if let (false, true, true, true, Ok(t)) = (name.is_empty(), hash.len() >= 16, digits(stream), at.len() == 10 && digits(at), at.parse::<i64>()) {
                    return format!("{} {}", name.join("_"), utc(t));
                }
            }
        }
    }
    let rest = url.trim_start_matches("https://").split(['?', '#']).next().unwrap_or("");
    let generic = ["index", "playlist", "master", "chunked", "m3u8", "hls"];
    let parts: Vec<&str> = rest.split('/').map(|p| p.trim_end_matches(".m3u8")).filter(|p| !p.is_empty() && !generic.contains(&p.to_lowercase().as_str())).collect();
    parts.join(" ").chars().filter(|c| c.is_alphanumeric() || " ._-".contains(*c)).take(80).collect()
}

/// "2026-12-29 15.00" (UTC), safe in file names.
fn utc(t: i64) -> String {
    let (day, sec) = (t.div_euclid(86_400), t.rem_euclid(86_400));
    // Civil date from days since 1970 (Howard Hinnant's algorithm).
    let z = day + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{m:02}-{:02} {:02}.{:02}", yoe + era * 400 + i64::from(m <= 2), doy - (153 * mp + 2) / 5 + 1, sec / 3600, sec / 60 % 60)
}

fn public(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(i) => !(i.is_private() || i.is_loopback() || i.is_link_local() || i.is_unspecified() || i.is_broadcast() || i.is_multicast() || (i.octets()[0] == 100 && i.octets()[1] & 0xc0 == 64)),
        std::net::IpAddr::V6(i) => match i.to_ipv4_mapped() {
            Some(v4) => public(v4.into()),
            None => !(i.is_loopback() || i.is_unspecified() || i.is_multicast() || i.segments()[0] & 0xfe00 == 0xfc00 || i.segments()[0] & 0xffc0 == 0xfe80),
        },
    }
}

/// `check_url`, and the name must not lead to this computer or the home network.
fn check_public(url: &str) -> Result<()> {
    check_url(url)?;
    let host = url[8..].split(['/', '?', '#']).next().unwrap_or("");
    let mut all = std::net::ToSocketAddrs::to_socket_addrs(&(host, 443)).map_err(|e| Error::Invalid(format!("{host} cannot be reached: {e}")))?;
    if all.all(|a| public(a.ip())) { Ok(()) } else { Err(Error::invalid("this address leads into a private network")) }
}

/// For addresses that come from outside: every address a redirect leads to passes the same check.
fn web() -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::custom(|a| {
            if a.previous().len() < 5 && check_public(a.url().as_str()).is_ok() { a.follow() } else { a.error("the address leads somewhere that is not allowed") }
        }))
        .build()
}

/// A picture from the web as a JPEG of cover size. FFmpeg only gets to see the downloaded file.
pub fn fetch_picture(app: &App, url: &str, out: &Path) -> Result<()> {
    check_public(url)?;
    let bytes = app.block_on(async {
        let mut r = web()?.get(url).timeout(std::time::Duration::from_secs(30)).send().await?.error_for_status()?;
        let mut v = vec![];
        while let Some(c) = r.chunk().await? {
            v.extend_from_slice(&c);
            if v.len() > 20 << 20 {
                break;
            }
        }
        Ok::<_, reqwest::Error>(v)
    });
    let bytes = bytes.map_err(|e| Error::Invalid(format!("the picture could not be loaded: {e}")))?;
    let known = bytes.starts_with(&[0xff, 0xd8]) || bytes.starts_with(b"\x89PNG") || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"));
    if !known || bytes.len() > 20 << 20 {
        return Err(Error::invalid("this address is not a picture"));
    }
    let tmp = app.paths.tmp().join(format!("web_{}", new_id()));
    std::fs::write(&tmp, bytes)?;
    let r = shrink_picture(app, &tmp, out);
    let _ = std::fs::remove_file(&tmp);
    r
}

/// A picture file as a JPEG of cover size.
pub fn shrink_picture(app: &App, from: &Path, out: &Path) -> Result<()> {
    let o = app.ff()?.cmd().args(["-protocol_whitelist", "file", "-i"]).arg(from).args(["-frames:v", "1", "-vf", "scale=640:-2", "-q:v", "4", "-y"]).arg(out).output()?;
    if out.is_file() { Ok(()) } else { Err(Error::Ffmpeg(last_line(&o.stderr))) }
}

/// Title and file name template for links straight to a playlist.
fn direct_name(ctx: &Ctx, url: &str) -> Result<Option<(String, String)>> {
    let path = url.split(['?', '#']).next().unwrap_or("");
    if !path.to_lowercase().ends_with(".m3u8") {
        return Ok(None);
    }
    let text = ctx
        .app
        .block_on(async { web()?.get(url).timeout(std::time::Duration::from_secs(30)).send().await?.error_for_status()?.text().await })
        .map_err(|e| Error::Invalid(format!("the playlist could not be opened: {}", e.without_url())))?;
    if !text.trim_start().starts_with("#EXTM3U") {
        return Err(Error::invalid("this link does not lead to a video playlist"));
    }
    let name = playlist_name(url, &text);
    // Different links must never share a file, or the second download would "resume" the first.
    let tag = url.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    let file = format!("{} [{:08x}].%(ext)s", name.replace('%', "").replace(' ', "_"), tag as u32);
    Ok(Some((name, file)))
}

/// `folder`: reference folder that receives the video and learns from it.
pub fn download(app: &App, url: &str, role: &str, folder: &str) -> Result<Job> {
    check_url(url)?;
    check_role(role)?;
    let mut payload = json!({"url": url, "role": role});
    if role == "reference" && !folder.is_empty() {
        payload["folder"] = crate::ai::folders::get(app, folder)?.id.into();
    }
    jobs::enqueue(app, New { kind: "download", title: format!("Download · {url}"), payload, media: None, project: None })
}

/// Runs yt-dlp and hands over each output line. Returns its error output when it fails.
fn yt_dlp(ctx: &Ctx, args: &[&str], url: &str, name: Option<&str>, mut line: impl FnMut(&str)) -> Result<std::result::Result<(), String>> {
    let app = &ctx.app;
    let ff = app.ff()?;
    let mut c = Command::new(crate::ai::worker::python(app)?);
    quiet(&mut c)
        .args(["-m", "yt_dlp", "--ignore-config", "--no-playlist", "--playlist-items", "1", "--restrict-filenames", "--merge-output-format", "mp4"])
        .args(["-o", name.unwrap_or("%(title).80s [%(id)s].%(ext)s"), "-P"])
        .arg(app.paths.downloads())
        .arg("--ffmpeg-location")
        .arg(ff.ffmpeg.parent().unwrap())
        .args(args)
        .arg("--")
        .arg(url)
        .env("PYTHONIOENCODING", "utf-8")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut p = Proc(c.spawn()?);
    let err = drain(p.0.stderr.take().unwrap());
    let out = BufReader::new(p.0.stdout.take().unwrap());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || out.lines().map_while(|l| l.ok()).try_for_each(|l| tx.send(l)));
    // A stalled connection prints nothing, so cancelling cannot depend on new lines.
    loop {
        ctx.check()?;
        match rx.recv_timeout(std::time::Duration::from_millis(300)) {
            Ok(l) => line(&l),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    let ok = p.0.wait()?.success();
    let err = err.join().unwrap_or_default();
    Ok(if ok { Ok(()) } else { Err(err) })
}

/// Newest entries of a channel or playlist page as yt-dlp describes them.
pub fn listing(app: &App, url: &str, n: usize) -> Result<Vec<Json>> {
    check_public(url)?;
    let mut c = Command::new(crate::ai::worker::python(app)?);
    let o = quiet(&mut c)
        .args(["-m", "yt_dlp", "--ignore-config", "--flat-playlist", "--dump-json", "--socket-timeout", "20", "--playlist-items", &format!("1:{n}"), "--", url])
        .env("PYTHONIOENCODING", "utf-8")
        .stdin(Stdio::null())
        .output()?;
    let v: Vec<Json> = String::from_utf8_lossy(&o.stdout).lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    if v.is_empty() && !o.status.success() { Err(Error::Invalid(last_line(&o.stderr))) } else { Ok(v) }
}

/// {title, description, channel, chapters, cover} of a video page, without downloading the video.
pub fn read_page(ctx: &Ctx, url: &str, cover: &Path) -> Result<Json> {
    let app = &ctx.app;
    check_public(url)?;
    let mut page = Json::Null;
    let r = yt_dlp(ctx, &["--skip-download", "--no-warnings", "--print", "VCP %(.{title,description,thumbnail,channel,chapters})j"], url, None, |l| {
        if let Some(j) = l.strip_prefix("VCP ") {
            page = serde_json::from_str(j).unwrap_or_default();
        }
    })?;
    if !page.is_object() {
        return Err(Error::Invalid(last_line(r.err().unwrap_or_default().as_bytes())));
    }
    if let Some(e) = page["thumbnail"].as_str().and_then(|u| fetch_picture(app, u, cover).err()) {
        tracing::warn!("cover of {url}: {e}");
    }
    page["cover"] = if cover.is_file() { cover.to_string_lossy().into() } else { Json::Null };
    Ok(page)
}

/// Stores title, description and cover of the page a reference was downloaded from.
pub fn fetch_page(ctx: &Ctx, m: &Media) -> Result<()> {
    let app = &ctx.app;
    let page = read_page(ctx, m.origin.as_deref().unwrap_or(""), &app.paths.covers().join(format!("page_{}.jpg", m.id)))?;
    app.db.exec("UPDATE media SET page=?2 WHERE id=?1", (&m.id, page.to_string()))?;
    app.db.notify("media", &m.id);
    Ok(())
}

/// Recordings joined from several pieces (Twitch highlights) change their initialisation
/// data midway. yt-dlp refuses those; FFmpeg joins them, though it cannot resume.
fn download_joined(ctx: &Ctx, url: &str, name: Option<&str>) -> Result<PathBuf> {
    let app = &ctx.app;
    let (mut src, mut length, mut file) = (None, 0.0, None);
    let r = yt_dlp(ctx, &["-f", "b[vcodec^=avc1][height<=1080]/b", "--simulate", "--print", "VCU %(url)s", "--print", "VCD %(duration)s", "--print", "VCF %(filename)s"], url, name, |l| {
        if let Some(v) = l.strip_prefix("VCU ") {
            src = Some(v.trim().to_string());
        } else if let Some(v) = l.strip_prefix("VCD ") {
            length = v.trim().parse().unwrap_or(0.0);
        } else if let Some(v) = l.strip_prefix("VCF ") {
            file = Some(PathBuf::from(v.trim()));
        }
    })?;
    let (Some(src), Some(file)) = (src.filter(|s| s.starts_with("https://")), file) else {
        return Err(Error::Invalid(format!("download failed: {}", last_line(r.err().unwrap_or_default().as_bytes()))));
    };
    let file = file.with_extension("mp4");
    let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    for x in [".part", ".ytdl"] {
        let _ = std::fs::remove_file(file.with_file_name(format!("{name}{x}")));
    }
    let part = file.with_file_name(format!("{name}.joining.mp4"));
    let args = ["-y", "-protocol_whitelist", "https,tls,tcp,crypto", "-i", &src, "-c", "copy", "-movflags", "+faststart", &part.to_string_lossy()].map(String::from);
    let r = app.ff()?.run(
        &args,
        |t| {
            let f = if length > 0.0 { (t as f64 / 1e6 / length).min(1.0) } else { 0.0 };
            ctx.progress(f, format!("Downloading · {:.1}%", f * 100.0));
        },
        &|| ctx.cancelled(),
    );
    if let Err(e) = r {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    std::fs::rename(&part, &file)?;
    Ok(file)
}

pub fn run_download(ctx: &Ctx) -> Result<Json> {
    let app = &ctx.app;
    let url = ctx.job.payload["url"].as_str().unwrap_or_default().to_string();
    check_public(&url)?;
    let (mut file, mut title) = (None, None);
    let direct = direct_name(ctx, &url)?;
    let name = direct.as_ref().map(|d| d.1.as_str());
    let args = [
        "--newline", "--continue", "--retries", "20", "--fragment-retries", "50", "--concurrent-fragments", "4",
        "-f", "bv*[vcodec^=avc1][height<=1080]+ba[ext=m4a]/b[vcodec^=avc1][height<=1080]/bv*+ba/b",
        "--progress-template", "download:VCP %(progress._percent_str)s %(progress._speed_str)s",
        "--print", "before_dl:VCT %(title)s", "--print", "after_move:VCF %(filepath)s", "--no-simulate", "--no-quiet",
    ];
    let r = yt_dlp(ctx, &args, &url, name, |line| {
        if let Some(r) = line.strip_prefix("VCP ") {
            let pct = r.split('%').next().and_then(|s| s.trim().parse::<f64>().ok()).unwrap_or(0.0);
            ctx.progress(pct / 100.0, format!("Downloading · {}", r.trim()));
        } else if let Some(r) = line.strip_prefix("VCF ") {
            file = Some(PathBuf::from(r.trim()));
        } else if let Some(r) = line.strip_prefix("VCT ") {
            title = Some(r.trim().to_string());
        }
    })?;
    let file = match (r, file) {
        (Ok(()), Some(f)) => f,
        (Err(e), _) if e.contains("Initialization fragment found after media") => download_joined(ctx, &url, name)?,
        (r, _) => return Err(Error::Invalid(format!("download failed: {}", last_line(r.err().unwrap_or_default().as_bytes())))),
    };
    let m = import(app, &file, ctx.job.payload["role"].as_str().unwrap_or("vod"), Some(&url))?;
    if let Some(t) = direct.map(|d| d.0).filter(|n| !n.is_empty()).or(title) {
        app.db.exec("UPDATE media SET name=?2 WHERE id=?1", (&m.id, t))?;
        app.db.notify("media", &m.id);
    }
    if let Some(f) = ctx.job.payload["folder"].as_str() {
        // The folder may have been deleted meanwhile; the video is still useful.
        if let Err(e) = crate::ai::folders::assign(app, &m.id, f) {
            tracing::warn!("{}: {e}", m.name);
        }
    }
    Ok(json!({"media": m.id}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links() {
        for u in ["https://www.twitch.tv/videos/1", "https://youtu.be/x", "https://api.vodvod.top/m3u8/1/2/index.m3u8"] {
            assert!(check_url(u).is_ok(), "{u}");
        }
        for u in ["http://twitch.tv/x", "https://localhost/x", "https://127.0.0.1/x", "https://[::1]/x", "https://nas.local/x", "https://a.com:8080/x", "https://u@a.com/x", "file:///c:/x", "https:///x"] {
            assert!(check_url(u).is_err(), "{u}");
        }
    }

    #[test]
    fn playlists_get_a_useful_name() {
        let t = "#EXTM3U\n#EXTINF:10,\nhttps://x.net/04bd37cd5c6ad88aa1db_some_one_319992908902_1798556412/chunked/0.ts\n";
        assert_eq!(playlist_name("https://a.top/m3u8/1/2/index.m3u8", t), "some_one 2026-12-29 15.00");
        assert_eq!(playlist_name("https://a.top/m3u8/1/2/index.m3u8?x=1", "#EXTM3U\n0.ts"), "a.top 1 2");
    }
}
