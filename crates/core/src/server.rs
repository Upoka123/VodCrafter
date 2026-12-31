//! Local HTTP server used by the interface: commands, change events and media streams. It binds to
//! the loopback address and requires a random key on every request.

use crate::ai::{analyze, assistant, autopilot, build, clips, folders, llm, planner, signals, style, worker};
use crate::app::App;
use crate::error::{Error, Result};
use crate::render::{effects, export, qc, text};
use crate::settings::Settings;
use crate::timeline::ops::Op;
use crate::timeline::{Source, Us};
use crate::{jobs, media, project, publish, tools, watch, youtube};
use axum::Router;
use axum::body::Body;
use axum::extract::{Path as UrlPath, Query, Request, State};
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value as Json, json};
use std::collections::HashMap;
use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tower::ServiceExt;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::services::ServeFile;

pub struct Handle {
    pub port: u16,
    pub key: String,
}

/// `ui`: folder of the built interface, served at `/` for use in a browser.
pub async fn start(app: App, port: u16, ui: Option<PathBuf>) -> Result<Handle> {
    let key = uuid::Uuid::new_v4().simple().to_string();
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    let port = listener.local_addr()?.port();
    let origins = ["http://tauri.localhost", "https://tauri.localhost", "tauri://localhost", "http://localhost:1420", "http://127.0.0.1:1420"];
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list(origins.iter().map(|o| HeaderValue::from_static(o))))
        .allow_methods([Method::GET, Method::POST])
        .allow_headers([header::CONTENT_TYPE, header::RANGE, header::HeaderName::from_static("x-key")])
        .expose_headers([header::HeaderName::from_static("x-size"), header::CONTENT_RANGE, header::CONTENT_LENGTH])
        .max_age(Duration::from_secs(3600));
    let k = key.clone();
    let mut router = Router::new()
        .route("/rpc", post(rpc))
        .route("/events", get(events))
        .route("/media/{id}", get(media_file))
        .route("/thumb/{id}", get(thumb))
        .route("/wave/{id}", get(wave))
        .route("/export/{id}", get(export_file))
        .route("/raster", post(raster))
        .route("/still/{project}", get(still))
        .route("/cover/{name}", get(cover))
        .layer(axum::middleware::from_fn(move |q: Query<HashMap<String, String>>, req: Request, next: Next| {
            let k = k.clone();
            async move {
                let given = req.headers().get("x-key").and_then(|v| v.to_str().ok()).or(q.get("k").map(|s| s.as_str()));
                if given == Some(k.as_str()) { next.run(req).await } else { StatusCode::UNAUTHORIZED.into_response() }
            }
        }))
        // The browser returns here from Google's sign-in; its one-time state takes the key's place.
        .route("/oauth/youtube", get(signed_in))
        .layer(cors)
        .with_state(app);
    let _ = youtube::PORT.set(port);
    if let Some(dir) = ui {
        router = router.fallback_service(tower_http::services::ServeDir::new(dir));
    }
    tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, router).await {
            tracing::error!("server stopped: {e}");
        }
    });
    Ok(Handle { port, key })
}

fn failure(e: Error) -> Response {
    let code = if matches!(e, Error::NotFound(_)) { StatusCode::NOT_FOUND } else { StatusCode::BAD_REQUEST };
    (code, axum::Json(e.body())).into_response()
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f).await.unwrap_or_else(|_| Err(Error::invalid("internal error; details are in the log")))
}

#[derive(Deserialize)]
struct Call {
    method: String,
    #[serde(default)]
    params: Json,
}

async fn rpc(State(app): State<App>, axum::Json(c): axum::Json<Call>) -> Response {
    match blocking(move || dispatch(&app, &c.method, c.params)).await {
        Ok(v) => axum::Json(v).into_response(),
        Err(e) => failure(e),
    }
}

async fn events(State(app): State<App>, Query(q): Query<HashMap<String, String>>) -> impl IntoResponse {
    let head = || app.db.one("SELECT coalesce(max(seq),0) FROM feed", [], |r| r.get::<_, i64>(0)).ok().flatten().unwrap_or(0);
    let since = q.get("since").and_then(|s| s.parse().ok()).unwrap_or_else(head);
    let first = futures_util::stream::iter([Ok::<_, Infallible>(Event::default().event("ready").data(since.to_string()))]);
    let rest = futures_util::stream::unfold((app, since), |(app, mut since)| async move {
        loop {
            tokio::time::sleep(Duration::from_millis(200)).await;
            let rows = app.db.all("SELECT seq, topic, ref FROM feed WHERE seq>?1 ORDER BY seq LIMIT 500", [since], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))).unwrap_or_default();
            let Some(last) = rows.last() else { continue };
            since = last.0;
            let mut seen: Vec<(String, String)> = rows.into_iter().map(|r| (r.1, r.2)).collect();
            seen.sort();
            seen.dedup();
            let _ = app.db.exec("DELETE FROM feed WHERE seq < ?1", [since - 5000]);
            return Some((Ok(Event::default().id(since.to_string()).data(json!(seen).to_string())), (app, since)));
        }
    });
    Sse::new(futures_util::StreamExt::chain(first, rest)).keep_alive(KeepAlive::default())
}

async fn file(path: PathBuf, req: Request) -> Response {
    match ServeFile::new(path).oneshot(req).await {
        Ok(r) => r.map(Body::new).into_response(),
        Err(e) => match e {},
    }
}

async fn media_file(State(app): State<App>, UrlPath(id): UrlPath<String>, Query(q): Query<HashMap<String, String>>, req: Request) -> Response {
    match blocking(move || media::get(&app, &id)).await {
        Ok(m) => {
            let p = m.proxy.filter(|p| !q.contains_key("original") && Path::new(p).is_file()).unwrap_or(m.path);
            file(p.into(), req).await
        }
        Err(e) => failure(e),
    }
}

async fn export_file(State(app): State<App>, UrlPath(id): UrlPath<String>, req: Request) -> Response {
    match blocking(move || export::list(&app)?.into_iter().find(|e| e.id == id).ok_or_else(|| Error::NotFound(id))).await {
        Ok(e) => file(e.path.into(), req).await,
        Err(e) => failure(e),
    }
}

fn cached(kind: &'static str, bytes: Vec<u8>) -> Response {
    ([(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, "private, max-age=86400")], bytes).into_response()
}

async fn thumb(State(app): State<App>, UrlPath(id): UrlPath<String>, Query(q): Query<HashMap<String, String>>) -> Response {
    let n = |k: &str, d: i64| q.get(k).and_then(|v| v.parse::<f64>().ok()).map_or(d, |v| v as i64);
    let (t, h) = (n("t", 0), n("h", 90));
    // Each miss starts a decoder; a long timeline must not start hundreds at once.
    static LIMIT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
    let _permit = LIMIT.acquire().await;
    match blocking(move || Ok(std::fs::read(media::thumbnail(&app, &id, t, h as u32)?)?)).await {
        Ok(b) => cached("image/jpeg", b),
        Err(e) => failure(e),
    }
}

/// Covers, avatars and example pictures by file name.
async fn cover(State(app): State<App>, UrlPath(name): UrlPath<String>, req: Request) -> Response {
    if !name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)) || name.contains("..") {
        return StatusCode::NOT_FOUND.into_response();
    }
    file(app.paths.covers().join(name), req).await
}

async fn signed_in(State(app): State<App>, Query(q): Query<HashMap<String, String>>) -> Response {
    let r = blocking(move || {
        let g = |k: &str| q.get(k).map(|s| s.as_str()).unwrap_or("");
        youtube::connected(&app, g("state"), g("code"), g("error"))
    })
    .await;
    let safe = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let (code, head, body) = match r {
        Ok(a) => (StatusCode::OK, "Channel connected", format!("{} is now connected to VodCrafter. You can close this page.", safe(&a.name))),
        Err(e) => (StatusCode::BAD_REQUEST, "Not connected", safe(&e.to_string())),
    };
    let page = format!("<!doctype html><meta charset=utf-8><title>VodCrafter</title><style>body{{font:16px/1.5 Segoe UI,sans-serif;background:#111;color:#eee;display:grid;place-items:center;height:100vh;margin:0}}main{{max-width:30rem;padding:2rem}}h1{{font-size:1.4rem}}</style><main><h1>{head}</h1><p>{body}</p></main>");
    (code, [(header::CONTENT_TYPE, "text/html; charset=utf-8"), (header::CACHE_CONTROL, "no-store"), (header::REFERRER_POLICY, "no-referrer")], page).into_response()
}

async fn wave(State(app): State<App>, UrlPath(id): UrlPath<String>) -> Response {
    match blocking(move || std::fs::read(media::waveform_path(&app, &id)).map_err(|_| Error::NotFound("waveform".into()))).await {
        Ok(b) => ([(header::CONTENT_TYPE, "application/octet-stream")], b).into_response(),
        Err(e) => failure(e),
    }
}

async fn still(State(app): State<App>, UrlPath(id): UrlPath<String>, Query(q): Query<HashMap<String, String>>) -> Response {
    let t: Us = q.get("t").and_then(|v| v.parse().ok()).unwrap_or(0);
    let h: u32 = q.get("h").and_then(|v| v.parse().ok()).unwrap_or(1080);
    match blocking(move || export::still(&app, &project::get(&app, &id)?.timeline, t, h.clamp(90, 2160))).await {
        Ok(b) => ([(header::CONTENT_TYPE, "image/png")], b).into_response(),
        Err(e) => failure(e),
    }
}

#[derive(Deserialize)]
struct RasterRequest {
    source: Source,
    state: i32,
    over: u32,
    w: u32,
    h: u32,
}

async fn raster(State(app): State<App>, axum::Json(r): axum::Json<RasterRequest>) -> Response {
    let res = blocking(move || {
        let x = app.fonts.raster(&r.source, r.state, r.over.clamp(1, 4), (r.w.clamp(16, 7680), r.h.clamp(16, 4320)))?;
        Ok((text::to_png(&x)?, x.w, x.h))
    })
    .await;
    match res {
        Ok((b, w, h)) => ([(header::CONTENT_TYPE, "image/png".to_string()), (header::HeaderName::from_static("x-size"), format!("{w}x{h}"))], b).into_response(),
        Err(e) => failure(e),
    }
}

fn arg<T: DeserializeOwned>(p: &Json, k: &str) -> Result<T> {
    serde_json::from_value(p[k].clone()).map_err(|e| Error::Invalid(format!("{k}: {e}")))
}

fn ok() -> Result<Json> {
    Ok(json!({}))
}

/// Commands of the interface. Times are microseconds.
pub fn dispatch(app: &App, method: &str, p: Json) -> Result<Json> {
    let s = |k: &str| p[k].as_str().unwrap_or("");
    let id = s("id");
    let v = |x: &dyn erased::Ser| x.json();
    let full = |body: &str| format!("{}\n{body}", effects::PRELUDE);
    match method {
        "system.info" => info(app),
        "settings.get" => Ok(app.settings().masked()),
        "settings.update" => Ok(Settings::update(&app.db, &p["patch"])?.masked()),
        "effects.list" => v(&app.effects.specs.values().collect::<Vec<_>>()),
        "effects.base" => Ok(json!({"layer": full(effects::LAYER), "blend": full(effects::BLEND), "copy": full(effects::COPY)})),
        "sounds.list" => v(&crate::ai::sfx::list(app)?),
        "fonts.list" => v(&app.fonts.families()),
        "setup.start" => v(&worker::enqueue_setup(app)?),

        "media.list" => v(&media::list(app, p["role"].as_str())?),
        "media.get" => v(&media::get(app, id)?),
        "media.import" => {
            let paths: Vec<String> = arg(&p, "paths")?;
            let (mut done, mut failed) = (vec![], vec![]);
            for x in paths {
                match media::import(app, Path::new(&x), s("role"), p["origin"].as_str()) {
                    Ok(m) => done.push(m),
                    Err(e) => failed.push(json!({"path": x, "message": e.to_string()})),
                }
            }
            Ok(json!({"media": done, "failed": failed}))
        }
        "media.download" => v(&media::download(app, s("url").trim(), s("role"), s("folder"))?),
        "media.remove" => media::remove(app, id, p["delete_download"] == true).and_then(|_| ok()),
        "media.rename" => media::rename(app, id, s("name")).and_then(|_| ok()),
        "media.relink" => v(&media::relink(app, id, Path::new(s("path")))?),
        "media.proxy" => v(&media::request_proxy(app, &media::get(app, id)?)?),

        "analysis.start" => v(&analyze::enqueue(app, id, None, false)?),
        "analysis.reset" => analyze::reset(app, id, s("stage")).and_then(|_| ok()),
        "analysis.status" => v(&analyze::status(app, id)?),
        "analysis.get" => Ok(json!({"status": analyze::status(app, id)?, "events": analyze::events(app, id)?, "links": analyze::links(app, id)?, "stories": analyze::stories(app, id)?, "speakers": signals::speakers(app, id)?.into_iter().map(|(i, n, t)| json!({"idx": i, "name": n, "seconds": t})).collect::<Vec<_>>()})),
        "analysis.transcript" => v(&signals::utterances(app, id, arg(&p, "from")?, arg(&p, "to")?)?),
        "analysis.search" => v(&analyze::search(app, p["media"].as_str(), s("query"), p["limit"].as_u64().unwrap_or(40) as usize, p["words_only"] == true)?),
        "analysis.rename_speaker" => signals::rename_speaker(app, id, p["idx"].as_i64().unwrap_or(-1), s("name")).and_then(|_| ok()),

        "styles.list" => v(&style::list(app)?),
        "styles.learn" => v(&style::learn(app, id)?),
        "styles.create" => {
            let base = style::get(app, s("from"))?;
            v(&style::create(app, s("name"), &base.style, &base.sources)?)
        }
        "styles.update" => v(&style::update(app, id, p["name"].as_str(), &p["patch"])?),
        "styles.delete" => style::delete(app, id).and_then(|_| ok()),
        "styles.combine" => v(&style::combine(app, &arg::<Vec<(String, f64)>>(&p, "parts")?, s("name"))?),

        "folders.list" => v(&folders::list(app)?),
        "folders.channels" => v(&folders::find_channels(app, s("name"))?),
        "folders.get" => v(&folders::get(app, id)?),
        "folders.create" => v(&folders::create(app, s("name"), s("about"))?),
        "folders.update" => v(&folders::update(app, id, p["name"].as_str(), &p["patch"])?),
        "folders.delete" => folders::delete(app, id).and_then(|_| ok()),
        "folders.assign" => folders::assign(app, s("media"), s("folder")).and_then(|_| ok()),
        "folders.covers" => v(&folders::add_covers(app, id, &arg::<Vec<String>>(&p, "paths")?)?),
        "folders.learn" => v(&folders::learn(app, id)?),

        "package.get" => publish::view(app, s("project")),
        "package.make" => v(&publish::enqueue(app, s("project"), s("wishes"))?),
        "package.update" => publish::update(app, s("project"), &p["patch"]),
        "package.cover" => publish::cover(app, s("project"), id, &p["patch"]),
        "package.remove_cover" => publish::remove_cover(app, s("project"), id),

        "youtube.get" => youtube::overview(app),
        "youtube.connect" => Ok(json!({"url": youtube::connect(app)?})),
        "youtube.disconnect" => youtube::disconnect(app, id).and_then(|_| ok()),
        "youtube.schedule" => v(&youtube::set_schedule(app, id, &p["patch"])?),
        "youtube.next" => Ok(json!({"at": youtube::next_time(app, &arg(&p, "plan")?)?})),
        "youtube.publish" => v(&youtube::publish(app, s("project"), &arg(&p, "plan")?)?),
        "youtube.reschedule" => v(&youtube::reschedule(app, id, p["publish_at"].as_i64(), s("privacy"))?),
        "youtube.upload" => v(&youtube::upload(app, id)?),
        "youtube.remove" => youtube::remove(app, id).and_then(|_| ok()),

        "watch.list" => v(&watch::list(app)?),
        "watch.create" => v(&watch::create(app, &p["data"])?),
        "watch.update" => v(&watch::update(app, id, &p["patch"])?),
        "watch.remove" => watch::remove(app, id).and_then(|_| ok()),
        "watch.check" => v(&watch::check(app, id)?),
        "watch.begin" => v(&watch::begin(app, id, s("key"))?),

        "concepts.list" => v(&planner::list(app, p["media"].as_str())?),
        "concepts.plan" => v(&planner::enqueue(app, &serde_json::from_value(p)?)?),
        "concepts.update" => v(&planner::update(app, id, &p["patch"])?),
        "concepts.delete" => planner::delete(app, id).and_then(|_| ok()),
        "clips.start" => v(&clips::enqueue(app, &serde_json::from_value(p)?)?),
        "clips.study" => v(&clips::study(app, s("channel"), p["count"].as_u64().unwrap_or(6) as usize)?),
        "concepts.generate" => v(&build::enqueue(app, &serde_json::from_value(p)?)?),
        "autopilot.start" => v(&autopilot::enqueue(app, &serde_json::from_value(p)?)?),

        "projects.list" => v(&project::list(app)?),
        "projects.get" => v(&project::get(app, id)?),
        "projects.create" => {
            let mut tl = crate::timeline::Timeline::default();
            if p["timeline"].is_object() {
                tl = arg(&p, "timeline")?;
            }
            v(&project::create(app, s("name"), tl, p["media"].as_str(), None)?)
        }
        "projects.rename" => project::rename(app, id, s("name")).and_then(|_| ok()),
        "projects.duplicate" => v(&project::duplicate(app, id)?),
        "projects.delete" => project::delete(app, id).and_then(|_| ok()),
        "projects.edit" => v(&project::edit(app, id, s("label"), "user", &arg::<Vec<Op>>(&p, "ops")?)?),
        "projects.undo" => v(&project::undo(app, id, p["redo"] == true)?),
        "projects.history" => v(&project::history(app, id)?),
        "projects.check" => v(&qc::check_timeline(app, &project::get(app, id)?.timeline)?),
        "projects.repair" => v(&build::repair(app, id)?),

        "export.start" => v(&export::enqueue(app, id, &arg(&p, "settings")?, None)?),
        "export.list" => v(&export::list(app)?),
        "export.remove" => export::remove(app, id, p["delete_file"] == true).and_then(|_| ok()),

        "jobs.list" => v(&jobs::list(app, 100)?),
        "jobs.cancel" => jobs::cancel(app, id).and_then(|_| ok()),
        "jobs.retry" => v(&jobs::retry(app, id)?),
        "jobs.clear" => jobs::clear_finished(app).and_then(|_| ok()),

        "chat.get" => assistant::state(app, id),
        "chat.send" => assistant::send(app, id, s("text"), s("context")).and_then(|_| ok()),
        "chat.stop" => {
            assistant::stop(app, id);
            ok()
        }
        "chat.clear" => assistant::clear(app, id).and_then(|_| ok()),
        "tools.call" => tools::call(app, s("name"), p["args"].clone(), "user"),
        _ => Err(Error::NotFound(format!("command {method}"))),
    }
}

mod erased {
    use crate::error::Result;
    pub trait Ser {
        fn json(&self) -> Result<serde_json::Value>;
    }
    impl<T: serde::Serialize> Ser for T {
        fn json(&self) -> Result<serde_json::Value> {
            Ok(serde_json::to_value(self)?)
        }
    }
}

fn info(app: &App) -> Result<Json> {
    let set = app.settings();
    let ff = app.ff();
    let ai = worker::status(app);
    Ok(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "data_dir": app.paths.root,
        "export_dir": app.export_dir()?,
        "free_bytes": crate::paths::free_space(&app.paths.root),
        "ffmpeg": ff.as_ref().map(|f| f.ffmpeg.clone()).ok(),
        "ffmpeg_error": ff.as_ref().err().map(|e| e.to_string()),
        "nvenc": ff.as_ref().is_ok_and(|f| f.encoder_works("h264_nvenc")),
        "ai_installed": ai.installed,
        "llm": llm::provider(&set).map(|p| match p { llm::Provider::Anthropic => "anthropic", llm::Provider::ClaudeCode => "claude_code", llm::Provider::OpenAi => "openai" }),
        "claude_code": llm::claude_cli().is_some(),
        "mcp": assistant::cli_path().ok().map(|c| json!({"command": c, "args": ["mcp"]})),
    }))
}
