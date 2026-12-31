//! Persistent background jobs. Any process that opened the library can run them; the database
//! guarantees a job is claimed once and that only one job uses a given resource at a time.

use crate::app::App;
use crate::db::{json, now};
use crate::error::{Error, Result};
use crate::timeline::new_id;
use rusqlite::Row;
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const STALE_MS: i64 = 30_000;
const MAX_ATTEMPTS: i64 = 4;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub payload: Json,
    pub resource: String,
    pub status: String,
    pub progress: f64,
    pub message: String,
    pub result: Option<Json>,
    pub error: Option<String>,
    pub media_id: Option<String>,
    pub project_id: Option<String>,
    pub created_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
}

impl Job {
    fn row(r: &Row) -> rusqlite::Result<Job> {
        Ok(Job {
            id: r.get("id")?,
            kind: r.get("kind")?,
            title: r.get("title")?,
            payload: json(r, "payload")?,
            resource: r.get("resource")?,
            status: r.get("status")?,
            progress: r.get("progress")?,
            message: r.get("message")?,
            result: r.get::<_, Option<String>>("result")?.and_then(|s| serde_json::from_str(&s).ok()),
            error: r.get("error")?,
            media_id: r.get("media_id")?,
            project_id: r.get("project_id")?,
            created_at: r.get("created_at")?,
            started_at: r.get("started_at")?,
            finished_at: r.get("finished_at")?,
        })
    }
    pub fn active(&self) -> bool {
        matches!(self.status.as_str(), "queued" | "running")
    }
}

/// One running job per resource keeps an 8 GB GPU and the UI healthy.
fn resource(kind: &str) -> Result<&'static str> {
    Ok(match kind {
        "analyze" | "reference" | "export" | "proxy" => "gpu",
        "waveform" => "cpu",
        "plan" | "clip_plan" | "generate" | "package" => "llm",
        "folder" => "folder",
        "upload" => "upload",
        "download" | "setup_ai" => "net",
        "autopilot" | "clips" => "flow",
        _ => return Err(Error::Invalid(format!("unknown job kind {kind}"))),
    })
}

pub struct New<'a> {
    pub kind: &'a str,
    pub title: String,
    pub payload: Json,
    pub media: Option<&'a str>,
    pub project: Option<&'a str>,
}

/// Queues a job. An identical job that is still pending is returned instead of duplicated.
pub fn enqueue(app: &App, n: New) -> Result<Job> {
    let payload = serde_json::to_string(&n.payload)?;
    let existing = app.db.one(
        "SELECT * FROM jobs WHERE kind=?1 AND payload=?2 AND status IN ('queued','running')",
        (n.kind, &payload),
        Job::row,
    )?;
    if let Some(j) = existing {
        return Ok(j);
    }
    let id = new_id();
    app.db.exec(
        "INSERT INTO jobs(id,kind,title,payload,resource,media_id,project_id,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
        (&id, n.kind, &n.title, &payload, resource(n.kind)?, n.media, n.project, now()),
    )?;
    app.db.notify("job", &id);
    get(app, &id)
}

pub fn get(app: &App, id: &str) -> Result<Job> {
    app.db.one("SELECT * FROM jobs WHERE id=?1", [id], Job::row)?.ok_or_else(|| Error::NotFound(format!("job {id}")))
}

pub fn list(app: &App, limit: usize) -> Result<Vec<Job>> {
    app.db.all(
        "SELECT * FROM jobs ORDER BY status IN ('running','queued') DESC, created_at DESC LIMIT ?1",
        [limit as i64],
        Job::row,
    )
}

pub fn cancel(app: &App, id: &str) -> Result<()> {
    let j = get(app, id)?;
    app.db.exec("UPDATE jobs SET cancel=1 WHERE id=?1 AND status='running'", [id])?;
    app.db.exec("UPDATE jobs SET status='cancelled', finished_at=?2 WHERE id=?1 AND status='queued'", (id, now()))?;
    app.db.notify("job", id);
    // Cancelling the whole workflow also cancels the step it is waiting for.
    if matches!(j.kind.as_str(), "autopilot" | "clips") {
        for c in list(app, 200)?.iter().filter(|c| c.active() && c.id != id && c.payload["parent"] == *id) {
            cancel(app, &c.id)?;
        }
    }
    Ok(())
}

/// Finished stages are recorded separately, so a retried job continues where it stopped.
pub fn retry(app: &App, id: &str) -> Result<Job> {
    let n = app.db.exec(
        "UPDATE jobs SET status='queued', cancel=0, attempts=0, error=NULL, message='', progress=0, finished_at=NULL WHERE id=?1 AND status IN ('failed','cancelled')",
        [id],
    )?;
    if n == 0 {
        return Err(Error::Conflict("only failed or cancelled jobs can be retried".into()));
    }
    app.db.notify("job", id);
    get(app, id)
}

pub fn clear_finished(app: &App) -> Result<()> {
    app.db.exec("DELETE FROM jobs WHERE status IN ('done','failed','cancelled')", [])?;
    app.db.notify("job", "");
    Ok(())
}

/// Handle given to running job code.
#[derive(Clone)]
pub struct Ctx {
    pub app: App,
    pub job: Arc<Job>,
    cancel: Arc<AtomicBool>,
    last: Arc<parking_lot::Mutex<Instant>>,
}

impl Ctx {
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
    pub fn check(&self) -> Result<()> {
        if self.cancelled() { Err(Error::Cancelled) } else { Ok(()) }
    }
    pub fn progress(&self, p: f64, message: impl AsRef<str>) {
        {
            let mut last = self.last.lock();
            if last.elapsed() < Duration::from_millis(250) && p < 1.0 {
                return;
            }
            *last = Instant::now();
        }
        let _ = self.app.db.exec("UPDATE jobs SET progress=?2, message=?3 WHERE id=?1", (&self.job.id, p.clamp(0.0, 1.0), message.as_ref()));
        self.app.db.notify("job", &self.job.id);
    }
    pub fn payload<T: serde::de::DeserializeOwned>(&self) -> Result<T> {
        Ok(serde_json::from_value(self.job.payload.clone())?)
    }
}

/// Long work must not be cut off by the computer going to sleep. The screen may still turn off.
fn stay_awake() {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn SetThreadExecutionState(flags: u32) -> u32;
        }
        const SYSTEM_REQUIRED: u32 = 1;
        // SAFETY: takes a flag and only resets the system's idle timer.
        unsafe { SetThreadExecutionState(SYSTEM_REQUIRED) };
    }
}

/// Starts the scheduler threads for this process.
pub fn start(app: &App) {
    let running: Arc<parking_lot::Mutex<HashMap<String, Arc<AtomicBool>>>> = Default::default();
    {
        let (app, running) = (app.clone(), running.clone());
        std::thread::Builder::new()
            .name("job-heartbeat".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_millis(500));
                    if !running.lock().is_empty() {
                        stay_awake();
                    }
                    let flags: Vec<_> = running.lock().iter().map(|(k, v)| (k.clone(), v.clone())).collect();
                    for (id, flag) in flags {
                        let c = app.db.one("UPDATE jobs SET heartbeat=?2 WHERE id=?1 RETURNING cancel", (&id, now()), |r| r.get::<_, bool>(0));
                        if matches!(c, Ok(Some(true)) | Ok(None)) {
                            flag.store(true, Ordering::Relaxed);
                        }
                    }
                }
            })
            .expect("spawn heartbeat");
    }
    let app = app.clone();
    std::thread::Builder::new()
        .name("job-scheduler".into())
        .spawn(move || {
            loop {
                match claim(&app) {
                    Ok(Some(job)) => {
                        let flag = Arc::new(AtomicBool::new(false));
                        running.lock().insert(job.id.clone(), flag.clone());
                        let (app, running) = (app.clone(), running.clone());
                        std::thread::spawn(move || {
                            let id = job.id.clone();
                            execute(app, job, flag);
                            running.lock().remove(&id);
                        });
                    }
                    Ok(None) => std::thread::sleep(Duration::from_millis(400)),
                    Err(e) => {
                        tracing::warn!("job scheduler: {e}");
                        std::thread::sleep(Duration::from_secs(2));
                    }
                }
            }
        })
        .expect("spawn scheduler");
}

fn claim(app: &App) -> Result<Option<Job>> {
    let t = now();
    // Jobs whose process died go back to the queue.
    app.db.exec(
        "UPDATE jobs SET status = CASE WHEN attempts >= ?2 THEN 'failed' ELSE 'queued' END,
           error = CASE WHEN attempts >= ?2 THEN 'the application stopped repeatedly while running this job' END
         WHERE status='running' AND coalesce(heartbeat,0) < ?1",
        (t - STALE_MS, MAX_ATTEMPTS),
    )?;
    let job = app.db.one(
        "UPDATE jobs SET status='running', worker=?1, heartbeat=?2, started_at=?2, attempts=attempts+1, cancel=0, error=NULL
         WHERE id = (SELECT id FROM jobs WHERE status='queued' AND resource NOT IN (SELECT resource FROM jobs WHERE status='running')
                     ORDER BY kind='waveform' DESC, created_at LIMIT 1) RETURNING *",
        (&app.instance, t),
        Job::row,
    )?;
    if let Some(j) = &job {
        app.db.notify("job", &j.id);
    }
    Ok(job)
}

fn execute(app: App, job: Job, cancel: Arc<AtomicBool>) {
    let ctx = Ctx { app: app.clone(), job: Arc::new(job), cancel, last: Arc::new(parking_lot::Mutex::new(Instant::now() - Duration::from_secs(1))) };
    let id = ctx.job.id.clone();
    tracing::info!(job = %id, kind = %ctx.job.kind, "started");
    // Every job runs in a thread of its own.
    crate::ai::llm::local_only(ctx.job.payload["local"] == true);
    let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| dispatch(&ctx)))
        .unwrap_or_else(|p| Err(Error::Invalid(format!("internal error: {}", panic_text(&p)))));
    let res = match out {
        Ok(v) => app.db.exec("UPDATE jobs SET status='done', progress=1, result=?2, finished_at=?3 WHERE id=?1", (&id, v.to_string(), now())),
        Err(Error::Cancelled) => app.db.exec("UPDATE jobs SET status='cancelled', finished_at=?2 WHERE id=?1", (&id, now())),
        Err(e) => {
            tracing::error!(job = %id, "failed: {e}");
            app.db.exec("UPDATE jobs SET status='failed', error=?2, finished_at=?3 WHERE id=?1", (&id, e.to_string(), now()))
        }
    };
    if let Err(e) = res {
        tracing::error!(job = %id, "could not record the outcome: {e}");
    }
    app.db.notify("job", &id);
}

fn panic_text(p: &Box<dyn std::any::Any + Send>) -> String {
    p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "panic".into())
}

fn dispatch(ctx: &Ctx) -> Result<Json> {
    match ctx.job.kind.as_str() {
        "download" => crate::media::run_download(ctx),
        "proxy" => crate::media::run_proxy(ctx),
        "waveform" => crate::media::run_waveform(ctx),
        "setup_ai" => crate::ai::worker::run_setup(ctx),
        "analyze" => crate::ai::analyze::run(ctx),
        "reference" => crate::ai::style::run_reference(ctx),
        "plan" => crate::ai::planner::run(ctx),
        "generate" => crate::ai::build::run(ctx),
        "clip_plan" => crate::ai::clips::find(ctx),
        "clips" => crate::ai::clips::run(ctx),
        "export" => crate::render::export::run(ctx),
        "autopilot" => crate::ai::autopilot::run(ctx),
        "folder" => crate::ai::folders::run(ctx),
        "package" => crate::publish::run(ctx),
        "upload" => crate::youtube::run_upload(ctx),
        k => Err(Error::Invalid(format!("unknown job kind {k}"))),
    }
}

/// Waits for a job from inside a workflow, mirroring its progress into `[from, to]`.
pub fn wait(ctx: &Ctx, id: &str, from: f64, to: f64) -> Result<Json> {
    loop {
        let j = get(&ctx.app, id)?;
        match j.status.as_str() {
            "done" => return Ok(j.result.unwrap_or(json!({}))),
            "failed" => return Err(Error::Invalid(format!("{}: {}", j.title, j.error.unwrap_or_default()))),
            "cancelled" => return Err(Error::Cancelled),
            _ => ctx.progress(from + (to - from) * j.progress, if j.message.is_empty() { j.title } else { j.message }),
        }
        if ctx.cancelled() {
            cancel(&ctx.app, id)?;
            return Err(Error::Cancelled);
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}
