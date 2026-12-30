use crate::db::Db;
use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: String,
    /// auto | anthropic | claude_code | openai | none
    pub llm_provider: String,
    pub anthropic_api_key: String,
    /// Used for planning, story linking and the assistant.
    pub llm_model: String,
    /// Used for the many small passes over the recording.
    pub llm_scan_model: String,
    pub llm_effort: String,
    pub openai_base_url: String,
    pub openai_api_key: String,
    pub openai_model: String,
    pub whisper_model: String,
    /// Empty = detect automatically.
    pub language: String,
    pub speaker_detection: bool,
    pub visual_analysis: bool,
    pub ocr: bool,
    /// Send a few key frames of important moments to the language model.
    pub vision_review: bool,
    pub encoder: String,
    pub ffmpeg_dir: String,
    pub export_dir: String,
    pub music_dir: String,
    /// OAuth client of the user's own Google Cloud project.
    pub youtube_client_id: String,
    pub youtube_client_secret: String,
    /// Install new versions without asking, when nothing is running.
    pub auto_update: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "dark".into(),
            llm_provider: "auto".into(),
            anthropic_api_key: String::new(),
            llm_model: "claude-opus-5-6".into(),
            llm_scan_model: "claude-opus-5-6".into(),
            llm_effort: "medium".into(),
            openai_base_url: "http://127.0.0.1:11434/v1".into(),
            openai_api_key: String::new(),
            openai_model: String::new(),
            whisper_model: "large-v3-turbo".into(),
            language: String::new(),
            speaker_detection: true,
            visual_analysis: true,
            ocr: true,
            vision_review: true,
            encoder: "auto".into(),
            ffmpeg_dir: String::new(),
            export_dir: String::new(),
            music_dir: String::new(),
            youtube_client_id: String::new(),
            youtube_client_secret: String::new(),
            auto_update: true,
        }
    }
}

const SECRETS: &[&str] = &["anthropic_api_key", "openai_api_key", "youtube_client_secret"];
const MASK: &str = "••••••••";

impl Settings {
    pub fn load(db: &Db) -> Settings {
        db.one("SELECT value FROM settings WHERE key='settings'", [], |r| r.get::<_, String>(0))
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    /// Settings as shown to clients: secrets are replaced by a mask.
    pub fn masked(&self) -> serde_json::Value {
        let mut v = serde_json::to_value(self).unwrap();
        for k in SECRETS {
            if v[k].as_str().is_some_and(|s| !s.is_empty()) {
                v[k] = MASK.into();
            }
        }
        v
    }

    pub fn update(db: &Db, patch: &serde_json::Value) -> Result<Settings> {
        let mut v = serde_json::to_value(Settings::load(db))?;
        let obj = patch.as_object().ok_or_else(|| Error::invalid("settings must be an object"))?;
        for (k, val) in obj {
            if v.get(k).is_none() {
                return Err(Error::Invalid(format!("unknown setting \"{k}\"")));
            }
            if val.as_str() != Some(MASK) {
                v[k] = val.clone();
            }
        }
        let s: Settings = serde_json::from_value(v).map_err(|e| Error::Invalid(format!("invalid settings: {e}")))?;
        db.exec("INSERT OR REPLACE INTO settings(key, value) VALUES('settings', ?1)", [serde_json::to_string(&s)?])?;
        db.notify("settings", "");
        Ok(s)
    }
}
