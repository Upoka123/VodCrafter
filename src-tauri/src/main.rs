#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Desktop window of VodCrafter. Everything of substance lives in `vodcrafter-core`; this starts it
//! and tells the interface where it listens.

mod update;

use serde::Serialize;
use std::sync::Mutex;
use tauri::{Manager, State};
use tauri_plugin_opener::OpenerExt;
use vodcrafter_core::{App, jobs, paths::Paths, server, watch};

#[derive(Clone, Serialize)]
struct Connection {
    port: u16,
    key: String,
}

type Engine = Result<Connection, String>;

#[tauri::command]
fn connection(engine: State<'_, Engine>) -> Engine {
    engine.inner().clone()
}

#[tauri::command]
fn reveal(app: tauri::AppHandle, path: String) -> Result<(), String> {
    app.opener().reveal_item_in_dir(path).map_err(|e| e.to_string())
}

/// Read here because the web view would ask the user for permission first.
#[tauri::command]
fn clipboard_text() -> Result<String, String> {
    match arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
        Ok(t) => Ok(t),
        Err(arboard::Error::ContentNotAvailable) => Ok(String::new()),
        Err(e) => Err(e.to_string()),
    }
}

/// Opens a page of Google or YouTube in the user's browser.
#[tauri::command]
fn browse(app: tauri::AppHandle, url: String) -> Result<(), String> {
    let host = url.strip_prefix("https://").and_then(|r| r.split(['/', '?', '#']).next()).unwrap_or("");
    if !["accounts.google.com", "console.cloud.google.com", "studio.youtube.com", "www.youtube.com", "youtu.be", "www.twitch.tv"].contains(&host) {
        return Err("this address cannot be opened from here".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

fn log(paths: &Paths) {
    let Ok(file) = std::fs::OpenOptions::new().create(true).append(true).open(paths.logs().join("vodcrafter.log")) else { return };
    if file.metadata().is_ok_and(|m| m.len() > 20 << 20) {
        let _ = file.set_len(0);
    }
    let filter = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn,vodcrafter_core=info".into());
    let _ = tracing_subscriber::fmt().with_writer(Mutex::new(file)).with_ansi(false).with_env_filter(filter).try_init();
}

fn start() -> Result<(Connection, App), String> {
    let paths = Paths::discover().map_err(|e| e.to_string())?;
    log(&paths);
    let rt = tauri::async_runtime::handle().inner().clone();
    let app = App::open(paths, rt.clone()).map_err(|e| e.to_string())?;
    jobs::start(&app);
    watch::start(&app);
    let h = rt.block_on(server::start(app.clone(), 0, None)).map_err(|e| e.to_string())?;
    Ok((Connection { port: h.port, key: h.key }, app))
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            // Runs only in the first instance, so two windows never share one library.
            let (engine, core) = match start() {
                Ok((c, a)) => (Ok(c), Some(a)),
                Err(e) => (Err(e), None),
            };
            app.manage::<Engine>(engine);
            app.manage(update::Updates::new(core));
            update::start(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![connection, reveal, browse, clipboard_text, update::update_status, update::update_check, update::update_install, update::update_page])
        .build(tauri::generate_context!())
        .expect("the window could not be created")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                app.state::<update::Updates>().on_exit();
            }
        });
}
