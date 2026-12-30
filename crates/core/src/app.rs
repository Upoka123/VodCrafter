use crate::db::Db;
use crate::error::{Error, Result};
use crate::ff::Ff;
use crate::paths::Paths;
use crate::render::effects::Registry;
use crate::settings::Settings;
use parking_lot::Mutex;
use std::sync::Arc;

/// Shared application state. Cheap to clone; one per process.
#[derive(Clone)]
pub struct App(Arc<Inner>);

pub struct Inner {
    pub paths: Paths,
    pub db: Db,
    pub effects: Registry,
    pub rt: tokio::runtime::Handle,
    pub fonts: crate::render::text::Fonts,
    pub worker: Mutex<Option<crate::ai::worker::Worker>>,
    pub chats: crate::ai::assistant::Chats,
    /// Identifies this process as the owner of running jobs.
    pub instance: String,
}

impl std::ops::Deref for App {
    type Target = Inner;
    fn deref(&self) -> &Inner {
        &self.0
    }
}

impl App {
    pub fn open(paths: Paths, rt: tokio::runtime::Handle) -> Result<App> {
        let db = Db::open(&paths.db())?;
        let effects = Registry::load(&paths.effects());
        Ok(App(Arc::new(Inner {
            paths,
            db,
            effects,
            rt,
            fonts: Default::default(),
            worker: Mutex::new(None),
            chats: Default::default(),
            instance: crate::timeline::new_id(),
        })))
    }

    pub fn settings(&self) -> Settings {
        Settings::load(&self.db)
    }
    pub fn ff(&self) -> Result<Ff> {
        Ff::locate(&self.settings().ffmpeg_dir)
    }
    pub fn export_dir(&self) -> Result<std::path::PathBuf> {
        let s = self.settings();
        let d = if s.export_dir.is_empty() { self.paths.exports() } else { s.export_dir.into() };
        std::fs::create_dir_all(&d)?;
        Ok(d)
    }
    /// Blocks on a future from a plain (non-runtime) thread.
    pub fn block_on<F: Future>(&self, f: F) -> F::Output {
        self.rt.block_on(f)
    }
    pub fn require_space(&self, dir: &std::path::Path, bytes: u64) -> Result<()> {
        match crate::paths::free_space(dir) {
            Some(free) if free < bytes => Err(Error::Conflict(format!(
                "not enough disk space in {}: {:.1} GB free, about {:.1} GB needed",
                dir.display(),
                free as f64 / 1e9,
                bytes as f64 / 1e9
            ))),
            _ => Ok(()),
        }
    }
}
