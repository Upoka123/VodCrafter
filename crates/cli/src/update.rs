//! Installs a downloaded update while the desktop app is closed. The app starts a copy of this
//! program and quits; whatever happens to the installer, the app is started again afterwards.

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const INSTALL_LIMIT: Duration = Duration::from_secs(240);

/// `None` when the program did not end in time; it is stopped then.
fn wait(mut child: Child, limit: Duration) -> std::io::Result<Option<i32>> {
    let end = Instant::now() + limit;
    loop {
        if let Some(s) = child.try_wait()? {
            return Ok(Some(s.code().unwrap_or(-1)));
        }
        if Instant::now() > end {
            child.kill()?;
            child.wait()?;
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}

/// The app has quit when its program file can be opened for writing.
fn closed(app: &Path, limit: Duration) -> bool {
    let end = Instant::now() + limit;
    while Instant::now() < end {
        if std::fs::OpenOptions::new().write(true).open(app).is_ok() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    false
}

fn install(installer: &Path, app: &Path) -> Result<()> {
    if !closed(app, Duration::from_secs(30)) {
        return Err("the app did not close".into());
    }
    let dir = app.parent().ok_or("the app has no folder")?;
    let mut c = Command::new(installer);
    c.args(["/S", "/UPDATE"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // NSIS takes everything after /D= as the folder, so it is last and has no quotes.
        c.raw_arg(format!("/D={}", dir.display()));
    }
    #[cfg(not(windows))]
    c.arg(format!("/D={}", dir.display()));
    match wait(c.spawn()?, INSTALL_LIMIT)? {
        Some(0) => Ok(()),
        Some(n) => Err(format!("the installer ended with code {n}").into()),
        None => Err("the installer did not finish in time".into()),
    }
}

/// The programs of the version that works now, so that a failed update can be taken back.
struct Backup(Vec<(PathBuf, PathBuf)>);

impl Backup {
    fn new(app: &Path, dir: &Path) -> std::io::Result<Backup> {
        let mut files = vec![];
        for from in [app.to_path_buf(), app.with_file_name("vodcrafter-cli.exe")] {
            let to = dir.join(from.file_name().unwrap_or_default()).with_extension("previous");
            std::fs::copy(&from, &to)?;
            files.push((from, to));
        }
        Ok(Backup(files))
    }

    fn restore(&self) {
        for (from, to) in &self.0 {
            // A program that is still running cannot be overwritten, but it can be renamed.
            if std::fs::copy(to, from).is_err() {
                let _ = std::fs::rename(from, from.with_extension(format!("old-{}.exe", std::process::id())));
                let _ = std::fs::copy(to, from);
            }
        }
    }

    fn remove(&self) {
        for (_, to) in &self.0 {
            let _ = std::fs::remove_file(to);
        }
    }
}

fn start(app: &Path) -> Result<Child> {
    Ok(Command::new(app).current_dir(app.parent().ok_or("the app has no folder")?).spawn()?)
}

/// Whether the new version is still running, or ended properly, after its first seconds.
fn starts(app: &Path) -> bool {
    let Ok(mut c) = start(app) else { return false };
    let end = Instant::now() + Duration::from_secs(12);
    while Instant::now() < end {
        match c.try_wait() {
            Ok(Some(s)) => return s.success(),
            Ok(None) => std::thread::sleep(Duration::from_millis(200)),
            Err(_) => return true,
        }
    }
    true
}

pub fn run(installer: &Path, app: &Path, relaunch: bool) -> Result<()> {
    let result = installer.with_file_name("result.txt");
    let report = |r: &Result<()>| {
        let text = match r {
            Ok(()) => "installed".to_string(),
            Err(e) => format!("failed: {e}"),
        };
        let _ = std::fs::write(&result, text);
    };
    let tries = installer.with_file_name("tries.json");
    let before = std::fs::read_to_string(&tries).unwrap_or_default();
    let backup = Backup::new(app, installer.parent().ok_or("the installer has no folder")?);
    let mut r = match &backup {
        Ok(_) => install(installer, app),
        Err(e) => Err(format!("the present version could not be kept: {e}").into()),
    };
    let _ = std::fs::remove_file(installer);
    if let (Err(_), Ok(b)) = (&r, &backup) {
        b.restore();
    }
    report(&r);
    if relaunch {
        if r.is_err() {
            start(app)?;
        } else if !starts(app) {
            r = Err("the new version did not start, so the previous one is back".into());
            if let Ok(b) = &backup {
                b.restore();
            }
            report(&r);
            // The new version cleared the counter when it started. It must not be tried again by itself.
            if let Ok(mut t) = serde_json::from_str::<serde_json::Value>(&before) {
                t["count"] = 99.into();
                let _ = std::fs::write(&tries, t.to_string());
            }
            start(app)?;
        }
    }
    if let Ok(b) = &backup {
        b.remove();
    }
    r
}
