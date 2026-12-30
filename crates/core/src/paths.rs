//! Where VodCrafter keeps its data. A pointer file in the OS config directory records the chosen
//! location so the desktop app, the MCP server and the CLI always share one library.

use crate::error::{Error, Result};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Paths {
    pub root: PathBuf,
}

/// Models, proxies and downloads easily need this much.
const COMFORTABLE_FREE: u64 = 30 * 1024 * 1024 * 1024;

fn pointer_file() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", "VodCrafter").map(|d| d.config_dir().join("location.txt"))
}

pub fn free_space(path: &Path) -> Option<u64> {
    let disks = sysinfo::Disks::new_with_refreshed_list().ok()?;
    let path = std::path::absolute(path).ok()?;
    disks.iter().filter(|d| path.starts_with(d.mount_point())).max_by_key(|d| d.mount_point().as_os_str().len()).map(|d| d.available_space())
}

fn default_root() -> PathBuf {
    let base = directories::ProjectDirs::from("", "", "VodCrafter").map(|d| d.data_local_dir().to_path_buf()).unwrap_or_else(|| PathBuf::from("VodCrafter"));
    if free_space(base.parent().unwrap_or(&base)).is_some_and(|f| f >= COMFORTABLE_FREE) {
        return base;
    }
    // The system drive is nearly full: prefer the roomiest fixed drive.
    let Ok(disks) = sysinfo::Disks::new_with_refreshed_list() else { return base };
    disks

        .iter()
        .filter(|d| !d.is_removable() && !d.is_read_only() && d.available_space() >= COMFORTABLE_FREE)
        .max_by_key(|d| d.available_space())
        .map(|d| d.mount_point().join("VodCrafter Library"))
        .unwrap_or(base)
}

impl Paths {
    pub fn discover() -> Result<Paths> {
        if let Some(p) = std::env::var_os("VODCRAFTER_DATA").filter(|p| !p.is_empty()) {
            return Paths::at(p.into());
        }
        let pointer = pointer_file();
        if let Some(p) = pointer.as_ref().and_then(|p| std::fs::read_to_string(p).ok()) {
            if let Ok(paths) = Paths::at(p.trim().into()) {
                return Ok(paths);
            }
        }
        let paths = Paths::at(default_root())?;
        paths.remember()?;
        Ok(paths)
    }

    pub fn at(root: PathBuf) -> Result<Paths> {
        // Uniform separators; the path is shown to the user.
        let p = Paths { root: root.components().collect() };
        for d in ["cache/proxies", "cache/frames", "cache/thumbs", "cache/waveforms", "cache/tmp", "covers", "models", "downloads", "exports", "effects", "logs", "updates"] {
            std::fs::create_dir_all(p.root.join(d))?;
        }
        Ok(p)
    }

    fn remember(&self) -> Result<()> {
        let f = pointer_file().ok_or_else(|| Error::invalid("no configuration directory on this system"))?;
        std::fs::create_dir_all(f.parent().unwrap())?;
        std::fs::write(f, self.root.to_string_lossy().as_bytes())?;
        Ok(())
    }

    /// Takes effect on the next start; existing data is not moved.
    pub fn relocate(root: PathBuf) -> Result<()> {
        Paths::at(root)?.remember()
    }

    pub fn db(&self) -> PathBuf {
        self.root.join("library.db")
    }
    pub fn proxies(&self) -> PathBuf {
        self.root.join("cache/proxies")
    }
    pub fn frames(&self, media: &str) -> PathBuf {
        self.root.join("cache/frames").join(media)
    }
    pub fn thumbs(&self, media: &str) -> PathBuf {
        self.root.join("cache/thumbs").join(media)
    }
    pub fn waveforms(&self) -> PathBuf {
        self.root.join("cache/waveforms")
    }
    pub fn tmp(&self) -> PathBuf {
        self.root.join("cache/tmp")
    }
    pub fn covers(&self) -> PathBuf {
        self.root.join("covers")
    }
    pub fn models(&self) -> PathBuf {
        self.root.join("models")
    }
    pub fn downloads(&self) -> PathBuf {
        self.root.join("downloads")
    }
    pub fn exports(&self) -> PathBuf {
        self.root.join("exports")
    }
    pub fn effects(&self) -> PathBuf {
        self.root.join("effects")
    }
    pub fn logs(&self) -> PathBuf {
        self.root.join("logs")
    }
}
