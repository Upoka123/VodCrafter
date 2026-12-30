//! Bridge to the Python media-intelligence process (`python/worker.py`).

use crate::app::App;
use crate::error::{Error, Result};
use crate::ff::{Proc, drain, last_line, quiet};
use crate::jobs::Ctx;
use parking_lot::Mutex;
use serde_json::{Value as Json, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

type Pending = Arc<Mutex<Option<HashMap<u64, Sender<Json>>>>>;

/// A running worker. Calls may overlap; the process is killed when this is dropped.
#[derive(Clone)]
pub struct Worker(Arc<Inner>);

struct Inner {
    stdin: Mutex<std::process::ChildStdin>,
    pending: Pending,
    next: AtomicU64,
    proc: Mutex<Proc>,
    log: Mutex<Option<std::thread::JoinHandle<String>>>,
}

/// Folder with `worker.py`: beside the installed executable, or the repository during development.
pub fn source_dir() -> Result<PathBuf> {
    let mut c: Vec<PathBuf> = std::env::var_os("VODCRAFTER_PYTHON_DIR").into_iter().map(PathBuf::from).collect();
    if let Some(d) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        c.extend([d.join("python"), d.join("resources/python"), d.join("../lib/VodCrafter/python")]);
    }
    c.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../python"));
    c.into_iter().find(|d| d.join("worker.py").is_file()).ok_or_else(|| Error::Worker("the analysis components are missing from this installation".into()))
}

fn venv_python(venv: &Path) -> PathBuf {
    if cfg!(windows) { venv.join("Scripts/python.exe") } else { venv.join("bin/python") }
}

fn runtime_dir(app: &App) -> PathBuf {
    app.paths.root.join("runtime")
}

pub fn python(app: &App) -> Result<PathBuf> {
    let mut c = vec![venv_python(&runtime_dir(app).join("venv"))];
    if let Ok(d) = source_dir() {
        c.push(venv_python(&d.join(".venv")));
    }
    c.into_iter().find(|p| p.is_file()).ok_or_else(|| Error::Worker("the AI components are not installed yet. Open Settings and choose \"Install AI components\".".into()))
}

impl Worker {
    pub fn start(app: &App) -> Result<Worker> {
        let dir = source_dir()?;
        let mut c = Command::new(python(app)?);
        quiet(&mut c)
            .arg("-u")
            .arg(dir.join("worker.py"))
            .env("VODCRAFTER_MODELS", app.paths.models())
            .env("VODCRAFTER_FFMPEG", app.ff()?.ffmpeg)
            .env("PYTHONUTF8", "1")
            .env("TMP", app.paths.tmp())
            .env("TEMP", app.paths.tmp())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut p = Proc(c.spawn()?);
        let log = drain(p.0.stderr.take().unwrap());
        let stdin = Mutex::new(p.0.stdin.take().unwrap());
        let out = p.0.stdout.take().unwrap();
        let pending: Pending = Arc::new(Mutex::new(Some(HashMap::new())));
        let reader = pending.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(|l| l.ok()) {
                let Ok(v) = serde_json::from_str::<Json>(&line) else { continue };
                let mut g = reader.lock();
                let Some((map, id)) = g.as_mut().zip(v["id"].as_u64()) else { continue };
                let last = v.get("progress").is_none();
                if let Some(tx) = map.get(&id) {
                    let _ = tx.send(v);
                }
                if last {
                    map.remove(&id);
                }
            }
            // Dropping the senders wakes every caller with "disconnected".
            *reader.lock() = None;
        });
        Ok(Worker(Arc::new(Inner { stdin, pending, next: AtomicU64::new(1), proc: Mutex::new(p), log: Mutex::new(Some(log)) })))
    }

    /// The process-wide worker, restarted if it died.
    pub fn shared(app: &App) -> Result<Worker> {
        let mut g = app.worker.lock();
        if let Some(w) = g.as_ref().filter(|w| w.0.pending.lock().is_some()) {
            return Ok(w.clone());
        }
        let w = Worker::start(app)?;
        *g = Some(w.clone());
        Ok(w)
    }

    /// Ends the shared worker, returning all of its memory.
    pub fn stop(app: &App) {
        if let Some(w) = app.worker.lock().take() {
            w.kill();
        }
    }

    pub fn kill(&self) {
        let _ = self.0.proc.lock().0.kill();
    }

    fn send(&self, method: &str, params: Json) -> Result<Receiver<Json>> {
        let id = self.0.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = channel();
        match self.0.pending.lock().as_mut() {
            Some(m) => m.insert(id, tx),
            None => return Err(self.died()),
        };
        let line = json!({"id": id, "method": method, "params": params}).to_string() + "\n";
        self.0.stdin.lock().write_all(line.as_bytes()).map_err(|_| self.died())?;
        Ok(rx)
    }

    fn died(&self) -> Error {
        let log = self.0.log.lock().take().and_then(|h| {
            self.kill();
            h.join().ok()
        });
        Error::Worker(format!("the analysis process stopped unexpectedly: {}", last_line(log.unwrap_or_default().as_bytes())))
    }

    pub fn call(&self, method: &str, params: Json, cancel: &dyn Fn() -> bool, progress: &mut dyn FnMut(f64, &str)) -> Result<Json> {
        let rx = self.send(method, params)?;
        loop {
            match rx.recv_timeout(Duration::from_millis(300)) {
                Ok(mut v) => {
                    if let Some(p) = v["progress"].as_f64() {
                        progress(p, v["message"].as_str().unwrap_or(""));
                    } else if let Some(e) = v["error"].as_str() {
                        return Err(Error::Worker(e.into()));
                    } else {
                        return Ok(v["result"].take());
                    }
                }
                Err(RecvTimeoutError::Timeout) if cancel() => {
                    // A running model cannot be interrupted politely.
                    self.kill();
                    return Err(Error::Cancelled);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(self.died()),
            }
        }
    }

    pub fn simple(&self, method: &str, params: Json) -> Result<Json> {
        self.call(method, params, &|| false, &mut |_, _| {})
    }

    pub fn embed(&self, method: &str, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        let r = self.simple(method, json!({"texts": texts}))?;
        Ok(serde_json::from_value(r["vectors"].clone())?)
    }
}

#[derive(serde::Serialize)]
pub struct Status {
    pub installed: bool,
    pub source: Option<PathBuf>,
}

pub fn status(app: &App) -> Status {
    Status { installed: python(app).is_ok(), source: source_dir().ok() }
}

pub fn enqueue_setup(app: &App) -> Result<crate::jobs::Job> {
    crate::jobs::enqueue(app, crate::jobs::New { kind: "setup_ai", title: "Install AI components".into(), payload: json!({}), media: None, project: None })
}

/// Installs the Python environment into the library folder and downloads the models.
pub fn run_setup(ctx: &Ctx) -> Result<Json> {
    let app = &ctx.app;
    if python(app).is_err() {
        app.require_space(&app.paths.root, 9 << 30)?;
        let rt = runtime_dir(app);
        std::fs::create_dir_all(&rt)?;
        // Work on a copy: the installation folder is read-only.
        for f in ["pyproject.toml", "uv.lock"] {
            std::fs::copy(source_dir()?.join(f), rt.join(f))?;
        }
        let uv = find_uv(ctx, &rt)?;
        ctx.progress(0.05, "Installing AI components (about 1.5 GB)");
        let mut c = Command::new(uv);
        quiet(&mut c)
            .args(["sync", "--frozen", "--no-progress", "--python", "3.12", "--project"])
            .arg(&rt)
            .env("UV_PROJECT_ENVIRONMENT", rt.join("venv"))
            .env("UV_CACHE_DIR", rt.join("uv-cache"))
            .env("UV_PYTHON_INSTALL_DIR", rt.join("python"))
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let mut p = Proc(c.spawn()?);
        let err = drain(p.0.stderr.take().unwrap());
        let status = loop {
            if let Some(s) = p.0.try_wait()? {
                break s;
            }
            ctx.check()?;
            std::thread::sleep(Duration::from_millis(300));
        };
        if !status.success() {
            return Err(Error::Worker(format!("installation failed: {}", last_line(err.join().unwrap_or_default().as_bytes()))));
        }
        let _ = std::fs::remove_dir_all(rt.join("uv-cache"));
    }
    let w = Worker::start(app)?;
    let r = w.call("prepare", json!({"whisper": app.settings().whisper_model}), &|| ctx.cancelled(), &mut |p, m| ctx.progress(0.4 + 0.6 * p, m));
    w.kill();
    r
}

fn find_uv(ctx: &Ctx, rt: &Path) -> Result<PathBuf> {
    let name = format!("uv{}", std::env::consts::EXE_SUFFIX);
    let local = rt.join("bin").join(&name);
    if local.is_file() {
        return Ok(local);
    }
    if let Some(p) = std::env::var_os("PATH").iter().flat_map(std::env::split_paths).map(|d| d.join(&name)).find(|p| p.is_file()) {
        return Ok(p);
    }
    ctx.progress(0.01, "Downloading the installer");
    let asset = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => "uv-x86_64-pc-windows-msvc.zip",
        ("macos", "aarch64") => "uv-aarch64-apple-darwin.tar.gz",
        ("linux", "x86_64") => "uv-x86_64-unknown-linux-gnu.tar.gz",
        _ => return Err(Error::Worker("install \"uv\" manually for this platform (docs.astral.sh/uv)".into())),
    };
    let url = format!("https://github.com/astral-sh/uv/releases/latest/download/{asset}");
    let bytes = ctx.app.block_on(async { reqwest::get(&url).await?.error_for_status()?.bytes().await }).map_err(|e| Error::Worker(format!("download failed: {e}")))?;
    let dir = rt.join("bin");
    std::fs::create_dir_all(&dir)?;
    let archive = dir.join(asset);
    std::fs::write(&archive, bytes)?;
    // bsdtar ships with Windows 10+ and reads zip files too.
    let mut c = Command::new("tar");
    let ok = quiet(&mut c).arg("-xf").arg(&archive).arg("-C").arg(&dir).status()?.success();
    let _ = std::fs::remove_file(&archive);
    let nested = dir.join(asset.trim_end_matches(".tar.gz")).join(&name);
    if ok && nested.is_file() {
        std::fs::rename(&nested, &local)?;
    }
    if local.is_file() { Ok(local) } else { Err(Error::Worker("the installer could not be unpacked".into())) }
}
