//! Language-model access. Everything the pipeline asks for is schema-constrained JSON; the
//! assistant's tool loop lives in `assistant.rs`.

use crate::app::App;
use crate::error::{Error, Result};
use crate::ff::{Proc, drain, last_line, quiet};
use crate::settings::Settings;
use anthropic::types::beta::messages as beta;
use base64::Engine;
use serde_json::{Value as Json, json};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    Anthropic,
    ClaudeCode,
    OpenAi,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    /// The many small passes over a recording.
    Scan,
    /// Planning and linking across the whole recording.
    Plan,
}

pub struct Ask<'a> {
    pub tier: Tier,
    pub system: &'a str,
    pub prompt: String,
    pub schema: Json,
    /// JPEG files, each introduced by its caption.
    pub images: Vec<(String, PathBuf)>,
}

const MAX_TOKENS: i64 = 32_000;
const TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// npm installs a batch shim on Windows, which cannot take multi-line arguments; the program it
/// starts is used directly.
pub fn claude_cli() -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) { &["claude.exe", "node_modules/@anthropic-ai/claude-code/bin/claude.exe"] } else { &["claude"] };
    std::env::var_os("PATH").iter().flat_map(std::env::split_paths).flat_map(|d| names.iter().map(move |n| d.join(n))).find(|p| p.is_file())
}

fn api_key(s: &Settings) -> Option<String> {
    Some(s.anthropic_api_key.clone()).filter(|k| !k.is_empty()).or_else(|| std::env::var("ANTHROPIC_API_KEY").ok().filter(|k| !k.is_empty()))
}

thread_local! {
    static LOCAL_ONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs the current job without a language model. Used when the client, being one itself, takes
/// the decisions and only needs the measurements and the assembly.
pub fn local_only(on: bool) {
    LOCAL_ONLY.with(|l| l.set(on));
}

/// The provider that will be used, or `None` when only local heuristics are available.
pub fn provider(s: &Settings) -> Option<Provider> {
    if LOCAL_ONLY.with(|l| l.get()) {
        return None;
    }
    match s.llm_provider.as_str() {
        "anthropic" => api_key(s).map(|_| Provider::Anthropic),
        "claude_code" => claude_cli().map(|_| Provider::ClaudeCode),
        "openai" => (!s.openai_model.is_empty()).then_some(Provider::OpenAi),
        "none" => None,
        _ => api_key(s).map(|_| Provider::Anthropic).or(claude_cli().map(|_| Provider::ClaudeCode)).or((!s.openai_model.is_empty()).then_some(Provider::OpenAi)),
    }
}

pub fn client(s: &Settings) -> Result<anthropic::Client> {
    let key = api_key(s).ok_or_else(|| Error::Llm("no Anthropic API key is set".into()))?;
    anthropic::Client::new(key).map_err(|e| Error::Llm(e.to_string()))
}

pub fn effort(s: &str) -> beta::BetaEffortLevel {
    use beta::BetaEffortLevel::*;
    match s {
        "low" => Low,
        "high" => High,
        "xhigh" => XHigh,
        "max" => Max,
        _ => Medium,
    }
}

/// Asks for one JSON document that satisfies `schema`.
pub fn ask(app: &App, a: &Ask, cancel: &dyn Fn() -> bool) -> Result<Json> {
    let s = app.settings();
    let p = provider(&s).ok_or_else(|| Error::Llm("no language model is configured".into()))?;
    let mut last = Error::Llm("no attempt was made".into());
    for attempt in 0..3u64 {
        if cancel() {
            return Err(Error::Cancelled);
        }
        let r = match p {
            Provider::Anthropic => ask_anthropic(app, &s, a, cancel),
            Provider::ClaudeCode => ask_claude_code(app, &s, a, cancel),
            Provider::OpenAi => ask_openai(app, &s, a, cancel),
        };
        match r.and_then(|v| shape(&v, &a.schema, "$").map(|_| v)) {
            Ok(v) => return Ok(v),
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(e) => {
                tracing::warn!("language model attempt {}: {e}", attempt + 1);
                last = e;
                if attempt < 2 {
                    pause(Duration::from_secs(2 + attempt * 8), cancel)?;
                }
            }
        }
    }
    Err(last)
}

fn pause(d: Duration, cancel: &dyn Fn() -> bool) -> Result<()> {
    let end = Instant::now() + d;
    while Instant::now() < end {
        if cancel() {
            return Err(Error::Cancelled);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Ok(())
}

/// Runs a future while polling `cancel`.
pub fn cancellable<T>(app: &App, cancel: &dyn Fn() -> bool, f: impl Future<Output = Result<T>>) -> Result<T> {
    app.block_on(async {
        tokio::pin!(f);
        let start = Instant::now();
        loop {
            tokio::select! {
                r = &mut f => return r,
                _ = tokio::time::sleep(Duration::from_millis(250)) => {
                    if cancel() { return Err(Error::Cancelled); }
                    if start.elapsed() > TIMEOUT { return Err(Error::Llm("the request timed out".into())); }
                }
            }
        }
    })
}

fn model(s: &Settings, t: Tier) -> &str {
    if t == Tier::Scan { &s.llm_scan_model } else { &s.llm_model }
}

fn scan_effort<'a>(s: &'a Settings, t: Tier) -> &'a str {
    if t == Tier::Scan { "low" } else { &s.llm_effort }
}

fn ask_anthropic(app: &App, s: &Settings, a: &Ask, cancel: &dyn Fn() -> bool) -> Result<Json> {
    use beta::*;
    let client = client(s)?;
    let mut content: Vec<BetaContentBlockParam> = vec![];
    for (caption, path) in &a.images {
        content.push(BetaContentBlockParam::text(caption.as_str()));
        content.push(BetaImageBlockParam::from_bytes(std::fs::read(path)?, BetaBase64ImageSourceMediaType::Jpeg).into());
    }
    content.push(BetaContentBlockParam::text(a.prompt.as_str()));
    // The same instructions precede every window, so they are cached.
    let system = BetaTextBlockParam::new(a.system).cache_control(BetaCacheControl::ephemeral());
    let params = MessageCreateParams::new(model(s, a.tier), [BetaMessageParam::user(content)], MAX_TOKENS)
        .system([system])
        .output_config(BetaOutputConfig::new().effort(effort(scan_effort(s, a.tier))).format(BetaJsonOutputFormat::new(a.schema.clone())))
        .add_beta("server-side-fallback-2026-07-01")
        .fallbacks(BetaFallbacksParam::Default);
    let msg = cancellable(app, cancel, async {
        let stream = client.beta().messages().create_stream(params).accumulate().await.map_err(|e| Error::Llm(e.to_string()))?;
        stream.final_message().await.map_err(|e| Error::Llm(e.to_string()))
    })?;
    match &msg.stop_reason {
        Some(BetaStopReason::EndTurn) => parse_json(&msg.text()),
        other => Err(Error::Llm(format!("the reply ended early ({other:?})"))),
    }
}

/// Environment of a nested Claude Code must not leak into the one we start.
pub fn claude_command(exe: &std::path::Path) -> Command {
    let mut c = Command::new(exe);
    for (k, _) in std::env::vars_os() {
        let k = k.to_string_lossy().to_string();
        if k == "CLAUDECODE" || k.starts_with("CLAUDE_CODE_") || k == "CLAUDE_EFFORT" {
            c.env_remove(k);
        }
    }
    quiet(&mut c);
    c
}

fn ask_claude_code(app: &App, s: &Settings, a: &Ask, cancel: &dyn Fn() -> bool) -> Result<Json> {
    let exe = claude_cli().ok_or_else(|| Error::Llm("Claude Code is not installed".into()))?;
    let mut c = claude_command(&exe);
    // No tools, no project files, no user configuration: a plain model call.
    c.args(["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--no-session-persistence", "--strict-mcp-config", "--restricted", "--tools", ""])
        .args(["--model", model(s, a.tier), "--effort", scan_effort(s, a.tier), "--json-schema", &a.schema.to_string()])
        .arg("--system-prompt")
        .arg(a.system)
        .current_dir(app.paths.tmp())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut p = Proc(c.spawn()?);
    let mut content = vec![];
    for (caption, path) in &a.images {
        content.push(json!({"type": "text", "text": caption}));
        content.push(json!({"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": b64(path)?}}));
    }
    content.push(json!({"type": "text", "text": a.prompt}));
    let msg = json!({"type": "user", "message": {"role": "user", "content": content}}).to_string() + "\n";
    let mut stdin = p.0.stdin.take().unwrap();
    let feeder = std::thread::spawn(move || {
        let _ = stdin.write_all(msg.as_bytes());
    });
    let err = drain(p.0.stderr.take().unwrap());
    let mut out = p.0.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut b = vec![];
        let _ = out.read_to_end(&mut b);
        b
    });
    let start = Instant::now();
    while p.0.try_wait()?.is_none() {
        if cancel() {
            return Err(Error::Cancelled);
        }
        if start.elapsed() > TIMEOUT {
            return Err(Error::Llm("Claude Code did not answer in time".into()));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = feeder.join();
    let out = reader.join().unwrap_or_default();
    let last = String::from_utf8_lossy(&out).lines().rev().filter_map(|l| serde_json::from_str::<Json>(l).ok()).find(|v| v["type"] == "result");
    let Some(r) = last else { return Err(Error::Llm(format!("Claude Code: {}", last_line(err.join().unwrap_or_default().as_bytes())))) };
    if r["is_error"] == true {
        return Err(Error::Llm(format!("Claude Code: {}", r["result"].as_str().unwrap_or("request failed"))));
    }
    match r.get("structured_output").filter(|v| v.is_object()) {
        Some(v) => Ok(v.clone()),
        None => parse_json(r["result"].as_str().unwrap_or("")),
    }
}

fn b64(p: &std::path::Path) -> Result<String> {
    Ok(base64::engine::general_purpose::STANDARD.encode(std::fs::read(p)?))
}

pub async fn openai_chat(s: &Settings, body: Json) -> Result<Json> {
    let url = format!("{}/chat/completions", s.openai_base_url.trim_end_matches('/'));
    let mut r = reqwest::Client::new().post(url).json(&body);
    if !s.openai_api_key.is_empty() {
        r = r.bearer_auth(&s.openai_api_key);
    }
    let fail = |e: reqwest::Error| Error::Llm(format!("{e}"));
    let resp = r.send().await.map_err(fail)?;
    let status = resp.status();
    let v: Json = resp.json().await.map_err(fail)?;
    if !status.is_success() {
        return Err(Error::Llm(format!("{status}: {}", v["error"]["message"].as_str().unwrap_or("request failed"))));
    }
    Ok(v)
}

fn ask_openai(app: &App, s: &Settings, a: &Ask, cancel: &dyn Fn() -> bool) -> Result<Json> {
    let mut content = vec![];
    for (caption, path) in &a.images {
        content.push(json!({"type": "text", "text": caption}));
        content.push(json!({"type": "image_url", "image_url": {"url": format!("data:image/jpeg;base64,{}", b64(path)?)}}));
    }
    // Local servers differ in schema support, so the schema is also spelled out.
    content.push(json!({"type": "text", "text": format!("{}\n\nReply with one JSON object matching this JSON Schema:\n{}", a.prompt, a.schema)}));
    let body = json!({
        "model": s.openai_model,
        "messages": [{"role": "system", "content": a.system}, {"role": "user", "content": if a.images.is_empty() { json!(content[0]["text"]) } else { json!(content) }}],
        "response_format": {"type": "json_schema", "json_schema": {"name": "result", "schema": a.schema, "strict": true}},
    });
    let v = cancellable(app, cancel, openai_chat(s, body))?;
    parse_json(v["choices"][0]["message"]["content"].as_str().unwrap_or(""))
}

fn parse_json(s: &str) -> Result<Json> {
    let t = s.trim();
    serde_json::from_str(t).or_else(|_| {
        let (a, b) = (t.find('{').unwrap_or(0), t.rfind('}').map_or(0, |i| i + 1));
        serde_json::from_str(t.get(a..b).unwrap_or(""))
    }).map_err(|_| Error::Llm("the reply was not valid JSON".into()))
}

/// Checks structure (types, required keys, enums) so malformed replies are retried, not stored.
pub fn shape(v: &Json, s: &Json, at: &str) -> Result<()> {
    let bad = |m: &str| Err(Error::Llm(format!("unexpected reply at {at}: {m}")));
    if let Some(e) = s["enum"].as_array() {
        if !e.contains(v) {
            return bad("value is not one of the allowed options");
        }
    }
    let ok = match s["type"].as_str() {
        Some("object") => v.is_object(),
        Some("array") => v.is_array(),
        Some("string") => v.is_string(),
        Some("integer") => v.as_f64().is_some_and(|n| n.fract() == 0.0),
        Some("number") => v.is_number(),
        Some("boolean") => v.is_boolean(),
        _ => true,
    };
    if !ok {
        return bad("wrong type");
    }
    if let Some(o) = v.as_object() {
        for r in s["required"].as_array().into_iter().flatten().filter_map(|r| r.as_str()) {
            if !o.contains_key(r) {
                return bad(&format!("missing \"{r}\""));
            }
        }
        for (k, x) in o {
            if let Some(ps) = s["properties"].get(k) {
                shape(x, ps, &format!("{at}.{k}"))?;
            }
        }
    }
    if let (Some(a), Some(items)) = (v.as_array(), s.get("items")) {
        for (i, x) in a.iter().enumerate() {
            shape(x, items, &format!("{at}[{i}]"))?;
        }
    }
    Ok(())
}

/// Object schema with every property required.
pub fn object(props: Json) -> Json {
    let req: Vec<String> = props.as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
    json!({"type": "object", "properties": props, "required": req, "additionalProperties": false})
}
pub fn array(items: Json) -> Json {
    json!({"type": "array", "items": items})
}
