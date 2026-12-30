//! VodCrafter core: library, analysis, planning, timelines and rendering. The desktop app, the
//! MCP server and the command line are thin layers over this crate.

pub mod ai;
pub mod app;
pub mod db;
pub mod error;
pub mod ff;
pub mod jobs;
pub mod media;
pub mod paths;
pub mod project;
pub mod publish;
pub mod render;
pub mod server;
pub mod settings;
pub mod timeline;
pub mod tools;
pub mod watch;
pub mod youtube;

pub use app::App;
pub use error::{Error, Result};
