//! Keeps the app up to date from its GitHub releases.
//!
//! Nothing here can hold up the app: every request has a time limit and runs in the background, the
//! download is checked against the built-in key, and the installer runs under a helper that starts
//! the app again whatever happens. A version that fails twice is not tried again on its own.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_updater::UpdaterExt;
use tokio::sync::Notify;
use vodcrafter_core::{App, jobs};

const PAGE: &str = "https://github.com/Upoka123/VodCrafter/releases/latest";
const EVERY: Duration = Duration::from_secs(4 * 3600);
const RETRY: Duration = Duration::from_secs(15 * 60);
const MAX_TRIES: u32 = 2;

#[derive(Clone, Default, Serialize)]
pub struct Status {
    /// idle | checking | downloading | ready | installing
    phase: &'static str,
    current: String,
    version: Option<String>,
    notes: Option<String>,
    progress: f64,
    /// Why the last check, download or installation did not work.
    error: Option<String>,
    checked_at: Option<i64>,
    /// The new version was tried often enough; only the user may start it again.
    manual: bool,
    page: &'static str,
    #[serde(skip)]
    installer: Option<PathBuf>,
}

#[derive(Default, Serialize, Deserialize)]
struct Tries {
    version: String,
    count: u32,
}

pub struct Updates {
    status: Mutex<Status>,
    wake: Notify,
    /// Missing when the library could not be opened. Updating still works then, since a newer
    /// version may be what repairs it.
    app: Option<App>,
    dir: PathBuf,
}

impl Updates {
    pub fn new(app: Option<App>) -> Updates {
        let dir = app.as_ref().map_or_else(|| std::env::temp_dir().join("vodcrafter-updates"), |a| a.paths.root.join("updates"));
        let current = env!("CARGO_PKG_VERSION").to_string();
        let result = std::fs::read_to_string(dir.join("result.txt")).ok();
        let _ = std::fs::remove_file(dir.join("result.txt"));
        let tries = read_tries(&dir);
        let mut error = None;
        if tries.version == current {
            let _ = std::fs::remove_file(dir.join("tries.json"));
        } else if let Some(r) = result.filter(|r| r.starts_with("failed")) {
            tracing::error!("update to {} {r}", tries.version);
            error = Some(format!("Version {} could not be installed: {}.", tries.version, r.trim_start_matches("failed: ")));
        }
        Updates { status: Mutex::new(Status { phase: "idle", current, error, page: PAGE, ..Default::default() }), wake: Notify::new(), app, dir }
    }

    fn set(&self, h: &AppHandle, f: impl FnOnce(&mut Status)) {
        let s = {
            let mut s = self.status.lock().unwrap();
            f(&mut s);
            s.clone()
        };
        let _ = h.emit("update", s);
    }

    fn auto(&self) -> bool {
        self.app.as_ref().is_none_or(|a| a.settings().auto_update)
    }

    fn busy(&self) -> bool {
        self.app.as_ref().and_then(|a| jobs::list(a, 50).ok()).is_some_and(|l| l.iter().any(|j| j.active()))
    }

    /// Starts the helper that installs the new version once this process has ended.
    fn hand_over(&self, relaunch: bool) -> Result<(), String> {
        let (installer, version) = {
            let s = self.status.lock().unwrap();
            (s.installer.clone().ok_or("no update has been downloaded")?, s.version.clone().unwrap_or_default())
        };
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let t = read_tries(&self.dir);
        let count = if t.version == version { t.count + 1 } else { 1 };
        std::fs::write(self.dir.join("tries.json"), serde_json::to_vec(&Tries { version, count }).unwrap_or_default()).map_err(|e| e.to_string())?;
        // A copy, because the installer replaces the original.
        let helper = self.dir.join(format!("helper-{}.exe", std::process::id()));
        std::fs::copy(exe.with_file_name("vodcrafter-cli.exe"), &helper).map_err(|e| format!("the update helper is missing: {e}"))?;
        let mut c = Command::new(&helper);
        c.arg("install-update").arg(&installer).arg(&exe).current_dir(&self.dir);
        if relaunch {
            c.arg("--relaunch");
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        c.spawn().map_err(|e| e.to_string())?;
        Ok(())
    }

    /// The user closes the app: a waiting update is installed without starting it again.
    pub fn on_exit(&self) {
        let ready = {
            let s = self.status.lock().unwrap();
            s.phase == "ready" && !s.manual
        };
        if ready && self.auto() && !self.busy() {
            if let Err(e) = self.hand_over(false) {
                tracing::error!("update: {e}");
            }
        }
    }
}

fn read_tries(dir: &Path) -> Tries {
    std::fs::read(dir.join("tries.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Installers and helpers of earlier updates; one that is still running simply stays.
fn tidy(dir: &Path, keep: Option<&Path>) {
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = f.path();
        if p.extension().is_some_and(|e| e == "exe" || e == "part") && Some(p.as_path()) != keep {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// `Ok(None)` when this is the newest version.
async fn fetch(h: &AppHandle, u: &Updates) -> Result<Option<(PathBuf, u32)>, String> {
    let updater = h
        .updater_builder()
        .configure_client(|c| c.connect_timeout(Duration::from_secs(15)).read_timeout(Duration::from_secs(30)))
        .build()
        .map_err(|e| e.to_string())?;
    let found = tokio::time::timeout(Duration::from_secs(40), updater.check()).await.map_err(|_| "GitHub did not answer in time")?;
    let Some(update) = found.map_err(|e| e.to_string())? else { return Ok(None) };
    let tries = read_tries(&u.dir);
    let count = if tries.version == update.version { tries.count } else { 0 };
    std::fs::create_dir_all(&u.dir).map_err(|e| e.to_string())?;
    // The version comes from outside and becomes part of a file name.
    let name: String = update.version.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-')).collect();
    let file = u.dir.join(format!("VodCrafter-{name}-setup.exe"));
    if std::fs::read(&file).is_ok_and(|b| update.verify(&b).is_ok()) {
        u.set(h, |s| (s.version, s.notes) = (Some(update.version.clone()), update.body.clone()));
        return Ok(Some((file, count)));
    }
    u.set(h, |s| {
        s.phase = "downloading";
        s.progress = 0.0;
        (s.version, s.notes) = (Some(update.version.clone()), update.body.clone());
    });
    let (mut done, mut shown) = (0u64, 0.0);
    let bytes = tokio::time::timeout(
        Duration::from_secs(3600),
        update.download(
            |n, total| {
                done += n as u64;
                let p = total.filter(|t| *t > 0).map_or(0.0, |t| done as f64 / t as f64);
                if p - shown >= 0.02 {
                    shown = p;
                    u.set(h, |s| s.progress = p);
                }
            },
            || {},
        ),
    )
    .await
    .map_err(|_| "the download took too long")?
    .map_err(|e| e.to_string())?;
    // Written under another name first, so a half written file is never taken for an installer.
    let part = file.with_extension("part");
    std::fs::write(&part, &bytes).and_then(|_| std::fs::rename(&part, &file)).map_err(|e| e.to_string())?;
    Ok(Some((file, count)))
}

async fn look(h: &AppHandle, u: &Updates) -> bool {
    if matches!(u.status.lock().unwrap().phase, "installing") {
        return true;
    }
    u.set(h, |s| s.phase = "checking");
    let r = fetch(h, u).await;
    let ok = r.is_ok();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    if let Ok(found) = &r {
        tidy(&u.dir, found.as_ref().map(|f| f.0.as_path()));
    }
    u.set(h, |s| {
        s.checked_at = Some(now);
        match r {
            Ok(None) => (s.phase, s.version, s.notes, s.installer, s.error, s.manual) = ("idle", None, None, None, None, false),
            Ok(Some((file, count))) => {
                (s.phase, s.installer, s.manual) = ("ready", Some(file), count >= MAX_TRIES);
                if count == 0 {
                    s.error = None;
                }
            }
            Err(e) => {
                tracing::warn!("update check: {e}");
                // An update that is already here stays usable without a connection.
                s.phase = if s.installer.is_some() { "ready" } else { "idle" };
                s.error = Some(e);
            }
        }
    });
    ok
}

pub fn start(h: &AppHandle) {
    let h = h.clone();
    tauri::async_runtime::spawn(async move {
        let u = h.state::<Updates>();
        tokio::time::sleep(Duration::from_secs(3)).await;
        let mut asked = false;
        loop {
            let ok = if asked || (u.auto() && !cfg!(debug_assertions)) { look(&h, &u).await } else { true };
            asked = tokio::time::timeout(if ok { EVERY } else { RETRY }, u.wake.notified()).await.is_ok();
        }
    });
}

#[tauri::command]
pub fn update_status(u: State<'_, Updates>) -> Status {
    u.status.lock().unwrap().clone()
}

#[tauri::command]
pub fn update_check(u: State<'_, Updates>) {
    u.wake.notify_one();
}

/// Closes the app, installs and starts the new version. `asked` is false when the app decides itself;
/// returns whether it goes ahead.
#[tauri::command]
pub fn update_install(h: AppHandle, u: State<'_, Updates>, asked: bool) -> Result<bool, String> {
    let (phase, manual) = {
        let s = u.status.lock().unwrap();
        (s.phase, s.manual)
    };
    if phase != "ready" || (!asked && (manual || !u.auto() || u.busy())) {
        return Ok(false);
    }
    if let Err(e) = u.hand_over(true) {
        u.set(&h, |s| (s.error, s.manual) = (Some(e.clone()), true));
        return Err(e);
    }
    u.set(&h, |s| s.phase = "installing");
    h.exit(0);
    Ok(true)
}

#[tauri::command]
pub fn update_page(h: AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    h.opener().open_url(PAGE, None::<&str>).map_err(|e| e.to_string())
}
