//! Everything an AI client may do, as structured tools over the real application state. The same
//! registry serves the in-app assistant and external MCP clients. Times are seconds here and
//! microseconds in the documents.
//!
//! A model pays for every character it reads. Descriptions stay short with the details in
//! `reference`, lists are plain lines instead of JSON, clip ids are shortened to a unique start,
//! and several pictures come back as one contact sheet.

use crate::ai::{analyze, assistant, autopilot, build, clips, folders, llm, planner, sfx, signals, style, worker};
use crate::app::App;
use crate::error::{Error, Result};
use crate::jobs;
use crate::media;
use crate::project;
use crate::render::{export, qc, text};
use crate::settings::Settings;
use crate::{publish, watch, youtube};
use crate::timeline::ops::{Op, convert_times};
use crate::timeline::*;
use base64::Engine;
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

pub struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: fn() -> Json,
    /// Changes something.
    pub writes: bool,
    run: fn(&App, &Args) -> Result<Json>,
}

pub struct Args {
    v: Json,
    /// Recorded in the edit history.
    pub author: String,
}

impl Args {
    fn s(&self, k: &str) -> &str {
        self.v[k].as_str().unwrap_or("")
    }
    fn opt(&self, k: &str) -> Option<&str> {
        self.v[k].as_str().filter(|s| !s.is_empty())
    }
    /// An argument that only some actions require.
    fn need(&self, k: &str) -> Result<&str> {
        self.opt(k).ok_or_else(|| Error::Invalid(format!("this needs \"{k}\"")))
    }
    fn us(&self, k: &str, default: Us) -> Us {
        self.v[k].as_f64().map_or(default, secs)
    }
    fn n(&self, k: &str, default: usize) -> usize {
        self.v[k].as_u64().map_or(default, |v| v as usize)
    }
    fn f(&self, k: &str) -> f64 {
        self.v[k].as_f64().unwrap_or(0.0)
    }
    fn on(&self, k: &str) -> bool {
        self.v[k] == true
    }
}

fn schema(props: Json, required: &[&str]) -> Json {
    json!({"type": "object", "properties": props, "required": required, "additionalProperties": false})
}
fn s(d: &str) -> Json {
    typed("string", d)
}
fn num(d: &str) -> Json {
    typed("number", d)
}
fn int(d: &str) -> Json {
    typed("integer", d)
}
fn boolean(d: &str) -> Json {
    typed("boolean", d)
}
fn typed(t: &str, d: &str) -> Json {
    if d.is_empty() { json!({"type": t}) } else { json!({"type": t, "description": d}) }
}
fn one_of(v: &[&str]) -> Json {
    json!({"type": "string", "enum": v})
}
fn list_of(items: Json, d: &str) -> Json {
    if d.is_empty() { json!({"type": "array", "items": items}) } else { json!({"type": "array", "items": items, "description": d}) }
}

/// Serializes with every known time field in seconds.
fn out(v: impl serde::Serialize) -> Result<Json> {
    let mut v = serde_json::to_value(v)?;
    convert_times(&mut v, false);
    Ok(v)
}

/// Drops empty fields, which only cost tokens.
fn slim(v: &mut Json) {
    let empty = |v: &Json| v.is_null() || v.as_str() == Some("") || v.as_array().is_some_and(|a| a.is_empty()) || v.as_object().is_some_and(|o| o.is_empty());
    match v {
        Json::Object(o) => {
            o.values_mut().for_each(slim);
            o.retain(|_, v| !empty(v));
        }
        Json::Array(a) => a.iter_mut().for_each(slim),
        _ => {}
    }
}

/// A result as the model reads it.
pub fn text(v: &Json) -> String {
    v.as_str().map_or_else(|| v.to_string(), String::from)
}

fn image(bytes: &[u8], mime: &str) -> Json {
    json!({"image": base64::engine::general_purpose::STANDARD.encode(bytes), "mime": mime})
}

/// Seconds with at most one decimal; ranges widen so that no word is clipped.
fn from(t: Us) -> String {
    tidy((to_secs(t) * 10.0 + 1e-6).floor() / 10.0)
}
fn till(t: Us) -> String {
    tidy((to_secs(t) * 10.0 - 1e-6).ceil() / 10.0)
}
/// Timeline positions keep their precision.
fn at(t: Us) -> String {
    tidy((to_secs(t) * 1000.0).round() / 1000.0)
}
fn tidy(x: f64) -> String {
    format!("{}", if x == 0.0 { 0.0 } else { x })
}

fn percent(p: f64) -> String {
    format!("{:.0}%", p * 100.0)
}

/// Shortest start of the ids that still tells all of them apart.
struct Short {
    ids: Vec<String>,
    n: usize,
}

impl Short {
    fn of(tl: &Timeline) -> Short {
        let mut ids: Vec<String> = tl.tracks.iter().flat_map(|t| std::iter::once(t.id.clone()).chain(t.clips.iter().flat_map(|c| std::iter::once(c.id.clone()).chain(c.effects.iter().map(|e| e.id.clone()))))).chain(tl.markers.iter().map(|m| m.id.clone())).collect();
        ids.sort();
        ids.dedup();
        let shared = |a: &str, b: &str| a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
        let n = ids.windows(2).map(|w| shared(&w[0], &w[1]) + 1).max().unwrap_or(0).max(5);
        Short { ids, n }
    }
    fn cut<'a>(&self, id: &'a str) -> &'a str {
        id.get(..self.n).unwrap_or(id)
    }
    /// The full id for any unambiguous start of it. Unknown ids pass through, so that the
    /// operation itself can report them.
    fn full(&self, id: &str) -> Result<String> {
        if id.len() < 4 || self.ids.iter().any(|x| x == id) {
            return Ok(id.into());
        }
        let mut hit = self.ids.iter().filter(|x| x.starts_with(id));
        match (hit.next(), hit.next()) {
            (Some(_), Some(_)) => Err(Error::Conflict(format!("the id {id} is ambiguous; read the timeline again"))),
            (Some(x), None) => Ok(x.clone()),
            _ => Ok(id.into()),
        }
    }
    fn expand(&self, op: &mut Json) -> Result<()> {
        let Some(o) = op.as_object_mut() else { return Ok(()) };
        for k in ["track", "clip", "marker", "effect"] {
            // add_clip carries the new clip itself under "clip".
            if let Some(v) = o.get_mut(k).filter(|v| v.is_string()) {
                *v = self.full(v.as_str().unwrap())?.into();
            }
        }
        for v in o.get_mut("clips").and_then(|c| c.as_array_mut()).into_iter().flatten().filter(|v| v.is_string()) {
            *v = self.full(v.as_str().unwrap())?.into();
        }
        if let Some((e, p)) = o.get("target").and_then(|t| t.as_str()).and_then(|t| t.split_once('.')) {
            let t = format!("{}.{p}", self.full(e)?);
            o.insert("target".into(), t.into());
        }
        Ok(())
    }
}

const OPERATIONS: &str = "Times are seconds. Later tracks draw above earlier ones.
SOURCE of a clip: {type:media,media:ID,in:SECOND_IN_SOURCE} | {type:text,text,style?} | {type:shape,shape:rect|ellipse|triangle|arrow|star|ring,w,h (px),fill:#hex} | {type:solid,color:#hex}. Built-in sounds: media sound:NAME, names in reference topic=sounds.
add_clip {track?,clip:{start,duration,source,name?,props?,effects?,anim_in?:{kind:fade|pop|slide_up|slide_down|zoom,duration}},collision?:new_track|insert|overwrite}
remove_clips {clips,ripple?}   move_clips {clips,delta,track?,collision?}   duplicate_clips {clips}
trim_clip {clip,edge:start|end,to (timeline time),ripple?}   split_clips {at,clips?}   slip_clip {clip,delta}
cut_range {start,end,ripple?=true} removes a time range from all tracks   close_gaps {track}   detach_audio {clip}
set_prop {clips,prop,value}   set_keyframe {clip,target:prop or effectId.param,t (from clip start),v,e?:linear|hold|in|out|in_out|back}   remove_keyframe {clip,target,t}
  props: x,y (offset from centre as fraction of canvas) scale (1=fit) rotation (deg) opacity (0-1) crop_l,crop_t,crop_r,crop_b (0-1) volume (1=unchanged) pan (-1..1) speed (0.1-16)
update_clip {clip,patch}: name muted disabled fade_in fade_out denoise voice_enhance fit:contain|cover|stretch blend source (e.g. {source:{text:\"new\"}}); null removes a field
add_effect {clips,kind,params?,index?}   update_effect {clip,effect,patch:{enabled?,params?}}   move_effect {clip,effect,index}   remove_effect {clip,effect}
set_transition {clip,edge:start|end,kind (null removes),duration,params?}
style_text {track?|clips?,patch} restyles all texts of a track
add_track {kind:video|text|audio,name?,index?}   update_track {track,patch:{name,muted,hidden,locked,solo,volume,duck_db}}   move_track {track,index}   remove_track {track}
add_marker {t,label}   update_marker {marker,patch}   remove_marker {marker}   update_settings {patch:{width,height,fps_num,fps_den,background}}";

/// Preferences a model may change. Keys, addresses and folders stay with the user.
const PREFERENCES: &[&str] = &["theme", "llm_provider", "llm_model", "llm_scan_model", "llm_effort", "openai_model", "whisper_model", "language", "speaker_detection", "visual_analysis", "ocr", "vision_review", "encoder"];

/// Tools only open files of this computer: a network path would sign the user in at a foreign server.
/// In the app itself network drives can be chosen as usual.
fn local(path: &str) -> Result<&Path> {
    if path.trim_start().replace('/', "\\").starts_with("\\\\") { Err(Error::invalid("give the full path of a file on this computer, such as C:\\Videos\\a.mp4")) } else { Ok(Path::new(path)) }
}

/// Not offered to the assistant in the editor, which works without asking.
const EXTERNAL_ONLY: &[&str] = &["delete", "settings", "publish", "automations"];

/// The tools a client gets.
pub fn available(author: &str) -> impl Iterator<Item = &'static Tool> {
    let inside = author == "assistant";
    TOOLS.iter().filter(move |t| !inside || !EXTERNAL_ONLY.contains(&t.name))
}

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "overview",
        description: "Start here: recordings, references, assets, projects, exports and running jobs with their ids, and whether the AI components are ready.",
        schema: || schema(json!({}), &[]),
        writes: false,
        run: |app, _| Ok(overview(app)?.into()),
    },
    Tool {
        name: "manage_media",
        description: "import: add a local file without copying it (path, role). download: video page or .m3u8 link (url, role, folder for a reference) -> job. rename (media, name). relink: file moved (media, path). proxy: light copy for smooth editing (media) -> job. rename_speaker (media, speaker number, name). reanalyze: forget results from=all or only the interpretation from=events (media).\nroles: vod = long recording, reference = video to learn a style from, asset = music, image, overlay.",
        schema: || {
            schema(
                json!({"action": one_of(&["import", "download", "rename", "relink", "proxy", "rename_speaker", "reanalyze"]), "media": s(""), "path": s("Absolute path"), "url": s(""), "role": one_of(&["vod", "reference", "asset"]), "folder": s(""), "name": s(""), "speaker": int(""), "from": one_of(&["all", "events"])}),
                &["action"],
            )
        },
        writes: true,
        run: |app, a| match a.s("action") {
            "import" => {
                let m = media::import(app, local(a.need("path")?)?, a.need("role")?, None)?;
                Ok(json!({"media": m.id, "name": m.name, "duration": to_secs(m.duration)}))
            }
            "download" => started(media::download(app, a.need("url")?.trim(), a.need("role")?, a.s("folder"))?),
            "rename" => {
                media::rename(app, a.need("media")?, a.need("name")?)?;
                done()
            }
            "relink" => Ok(json!({"media": media::relink(app, a.need("media")?, local(a.need("path")?)?)?.id})),
            "proxy" => started(media::request_proxy(app, &media::get(app, a.need("media")?)?)?),
            "rename_speaker" => {
                signals::rename_speaker(app, a.need("media")?, a.v["speaker"].as_i64().ok_or_else(|| Error::invalid("this needs \"speaker\""))?, a.need("name")?)?;
                done()
            }
            _ => {
                media::get(app, a.need("media")?)?;
                analyze::reset(app, a.s("media"), a.need("from")?)?;
                done()
            }
        },
    },
    Tool {
        name: "analyze_recording",
        description: "Starts or resumes the analysis of a recording (speech, speakers, sounds, pictures, events, stories) -> job. use_llm=false measures everything locally at no model cost; read the transcript yourself then.",
        schema: || schema(json!({"media": s(""), "use_llm": boolean("Default true")}), &["media"]),
        writes: true,
        run: |app, a| started(analyze::enqueue(app, a.s("media"), None, a.v["use_llm"] == false)?),
    },
    Tool {
        name: "read_recording",
        description: "Reads an analysed recording. events: what happened (numbered). stories: storylines through those events. transcript: speech with speakers and reactions, about 9k tokens per hour, so give a range; detail=true splits it into single sentences for exact cuts; visual=true adds what the screen shows. speakers. status.",
        schema: || {
            schema(
                json!({"media": s(""), "what": one_of(&["events", "stories", "transcript", "speakers", "status"]), "start": num("From second"), "end": num("To second"), "min_importance": num("events, 0-1"), "category": one_of(analyze::CATEGORIES), "limit": int("events, default 40, most important first"), "detail": boolean(""), "visual": boolean("")}),
                &["media", "what"],
            )
        },
        writes: false,
        run: |app, a| {
            let m = media::get(app, a.s("media"))?;
            match a.s("what") {
                "events" => Ok(events(app, &m.id, a)?.into()),
                "stories" => Ok(stories(app, &m.id)?.into()),
                "transcript" => Ok(transcript(app, &m, a)?.into()),
                "speakers" => Ok(signals::speakers(app, &m.id)?.into_iter().map(|(i, n, t)| format!("{i} {} {t:.0} s\n", n.unwrap_or_else(|| "(unnamed)".into()))).collect::<String>().into()),
                _ => Ok(serde_json::to_value(analyze::status(app, &m.id)?)?),
            }
        },
    },
    Tool {
        name: "search_footage",
        description: "Finds moments by words said, meaning, on-screen text or what the picture shows. Far cheaper than reading transcripts.",
        schema: || schema(json!({"query": s(""), "media": s("Only this recording"), "limit": int("Default 12"), "words_only": boolean("Exact words only: instant, while the first full search loads models for up to half a minute")}), &["query"]),
        writes: false,
        run: |app, a| {
            let hits = analyze::search(app, a.opt("media"), a.s("query"), a.n("limit", 12).clamp(1, 100), a.on("words_only"))?;
            let mut o = String::new();
            for h in hits {
                let id = if a.opt("media").is_none() { format!("{} ", h.media) } else { String::new() };
                let _ = writeln!(o, "{id}{}-{} {}: {}", from(h.start), till(h.end), h.kind, clip_text(&h.text, 220));
            }
            Ok(if o.is_empty() { "nothing found".into() } else { o.into() })
        },
    },
    Tool {
        name: "view_frames",
        description: "Pictures of a project (exactly as exported) or of a recording (nearest key frame) at up to 12 times, as one labelled contact sheet. Several times in one call cost little more than one.",
        schema: || schema(json!({"project": s("Project id, or"), "media": s("media id"), "at": list_of(num(""), "Seconds")}), &["at"]),
        writes: false,
        run: frames,
    },
    Tool {
        name: "styles",
        description: "Editing styles. list. get (style): all fields. learn (media = reference video) -> job. create (name, from = style). update (style, patch, name?), e.g. {\"min_skip\":2,\"captions\":false}. combine (name, parts).",
        schema: || {
            schema(
                json!({"action": one_of(&["list", "get", "learn", "create", "update", "combine"]), "style": s(""), "media": s(""), "name": s(""), "from": s(""), "patch": {"type": "object"}, "parts": list_of(schema(json!({"style": s(""), "weight": num("")}), &["style", "weight"]), "")}),
                &["action"],
            )
        },
        writes: true,
        run: |app, a| match a.s("action") {
            "list" => Ok(style::list(app)?.into_iter().map(|p| format!("{} \"{}\": {}\n", p.id, p.name, p.style.description)).collect::<String>().into()),
            "get" => {
                let mut v = serde_json::to_value(style::get(app, a.need("style")?)?)?;
                // Raw measurements are long and already reflected in the other fields.
                v["style"].as_object_mut().map(|o| o.remove("measured"));
                Ok(v)
            }
            "learn" => started(style::learn(app, a.need("media")?)?),
            "create" => {
                let base = style::get(app, a.opt("from").unwrap_or(""))?;
                Ok(json!({"style": style::create(app, a.need("name")?, &base.style, &base.sources)?.id}))
            }
            "update" => {
                let nothing = json!({});
                Ok(json!({"style": style::update(app, a.need("style")?, a.opt("name"), if a.v["patch"].is_object() { &a.v["patch"] } else { &nothing })?.id}))
            }
            _ => {
                let parts: Vec<(String, f64)> = a.v["parts"].as_array().into_iter().flatten().map(|p| (p["style"].as_str().unwrap_or("").into(), p["weight"].as_f64().unwrap_or(0.0))).collect();
                Ok(json!({"style": style::combine(app, &parts, a.need("name")?)?.id}))
            }
        },
    },
    Tool {
        name: "folders",
        description: "Reference folders: one kind of video of a channel (IRL, games, reactions) with all its examples. A folder learns pacing and storytelling plus how titles, descriptions and covers are made; use it anywhere as style folder:ID. list. get. create (name, about). update (folder, patch: about, title_guide, description_guide, footer, cover_guide, look, channel = name, @handle or link of a YouTube channel whose titles, descriptions and covers are read and learned (then call learn), samples = [{title, description} or {url}] to learn titles and descriptions from without the video). Folder id \"channel\" holds titles, descriptions and covers for all videos. assign (media, folder; none = take out). add_covers (folder, paths). learn (folder) -> job; happens by itself after assign.",
        schema: || {
            schema(
                json!({"action": one_of(&["list", "get", "create", "update", "assign", "add_covers", "learn"]), "folder": s(""), "media": s(""), "name": s(""), "about": s("What belongs into it"), "patch": {"type": "object"}, "paths": list_of(s(""), "")}),
                &["action"],
            )
        },
        writes: true,
        run: |app, a| match a.s("action") {
            "list" => {
                let o: String = folders::list(app)?.iter().map(|f| format!("{} \"{}\" {} videos: {}\n", f.id, f.name, f.media.len(), f.data.about)).collect();
                Ok(if o.is_empty() { "no folders yet".into() } else { o.into() })
            }
            "get" => Ok(serde_json::to_value(folders::get(app, a.need("folder")?)?)?),
            "create" => Ok(json!({"folder": folders::create(app, a.need("name")?, a.s("about"))?.id})),
            "update" => {
                folders::update(app, a.need("folder")?, a.opt("name"), &a.v["patch"])?;
                done()
            }
            "assign" => {
                folders::assign(app, a.need("media")?, a.s("folder"))?;
                done()
            }
            "add_covers" => {
                let paths: Vec<String> = a.v["paths"].as_array().into_iter().flatten().filter_map(|p| p.as_str().map(String::from)).collect();
                for p in &paths {
                    local(p)?;
                }
                folders::add_covers(app, a.need("folder")?, &paths)?;
                done()
            }
            _ => started(folders::learn(app, a.need("folder")?)?),
        },
    },
    Tool {
        name: "plan_videos",
        description: "Lets VodCrafter's language model propose several distinct long-form videos from an analysed recording -> job, then concepts list.",
        schema: || schema(json!({"media": s(""), "count": int("1-12, default 4"), "minutes": num("Wanted length, 0 = as the material allows"), "brief": s("Wishes"), "style": s("")}), &["media"]),
        writes: true,
        run: |app, a| {
            let r = planner::Request { media: a.s("media").into(), count: a.n("count", 4), minutes: a.f("minutes"), brief: a.s("brief").into(), style: a.s("style").into(), parent: None };
            started(planner::enqueue(app, &r)?)
        },
    },
    Tool {
        name: "concepts",
        description: "Video proposals. list (media?): short. get (concept): sections with their ranges in the recording. create (media, title, synopsis, beats, hook?, ending?, minutes?, short? = upright clip): beats in viewing order, by story rather than by the clock. update (concept, patch: title, hook, synopsis, ending, target seconds, beats, cold_open [start,end], status proposed|rejected).",
        schema: || {
            let beat = schema(json!({"role": one_of(analyze::ROLES), "title": s(""), "purpose": s(""), "start": num(""), "end": num("")}), &["role", "title", "start", "end"]);
            schema(
                json!({"action": one_of(&["list", "get", "create", "update"]), "concept": s(""), "media": s(""), "title": s(""), "hook": s("Opening promise"), "synopsis": s(""), "ending": s(""), "minutes": num(""), "short": boolean(""), "beats": list_of(beat, ""), "patch": {"type": "object"}}),
                &["action"],
            )
        },
        writes: true,
        run: concepts,
    },
    Tool {
        name: "clips",
        description: "Upright clips for TikTok, Shorts and Reels. find (media, count?, seconds?, brief?, make?, render?): proposes moments -> job, then concepts list; make also builds the timelines, render also the files. make (concepts, brief?, render?): builds chosen proposals. For your own selection use concepts create with short=true, then create_timeline. rate (concept, rating good|bad|none, note?): the user's verdict; later clips learn from it. study (channel: TikTok @name or channel link, count?): downloads its most watched clips as examples. Guides, rules and layout (auto|fill|fit) are fields of folder \"clips\".",
        schema: || {
            schema(
                json!({"action": one_of(&["find", "make", "rate", "study"]), "media": s(""), "count": int("Default 8"), "seconds": num("Wanted length, 0 = as the moment needs"), "brief": s("Wishes"), "make": boolean(""), "render": boolean(""), "concepts": list_of(s(""), ""), "concept": s(""), "rating": one_of(&["good", "bad", "none"]), "note": s("Why"), "channel": s("")}),
                &["action"],
            )
        },
        writes: true,
        run: |app, a| match a.s("action") {
            "rate" => {
                let rating = match a.need("rating")? {
                    "good" => 1,
                    "bad" => -1,
                    _ => 0,
                };
                planner::update(app, a.need("concept")?, &json!({"rating": rating, "note": a.s("note")}))?;
                done()
            }
            "study" => {
                let jobs = clips::study(app, a.need("channel")?, a.n("count", 6))?;
                Ok(json!({"jobs": jobs.iter().map(|j| j.id.as_str()).collect::<Vec<_>>()}))
            }
            action => {
                let concepts: Vec<String> = if a.v["concepts"].is_null() { vec![] } else { serde_json::from_value(a.v["concepts"].clone())? };
                if action == "make" && concepts.is_empty() {
                    return Err(Error::invalid("name the concepts to make"));
                }
                let render = a.v["render"] == true;
                let media = match concepts.first() {
                    Some(c) if a.s("media").is_empty() => planner::get(app, c)?.media_id,
                    _ => a.need("media")?.into(),
                };
                let r = clips::Request { media, count: a.n("count", 8), seconds: a.f("seconds"), brief: a.s("brief").into(), make: action == "make" || render || a.v["make"] == true, concepts: if action == "make" { concepts } else { vec![] }, export: render.then(Default::default), parent: None };
                started(clips::enqueue(app, &r)?)
            }
        },
    },
    Tool {
        name: "create_timeline",
        description: "Builds a complete editable project with captions, zooms, transitions and sound -> job. Either from a concept, letting VodCrafter's model choose the cuts, or from your own cuts at no model cost: give cuts plus a concept, or cuts plus media and title. cuts are in viewing order with seconds in the recording, and need not follow the recording: put a setup next to its payoff. Cut points move by up to 4 s to finish sentences and avoid cut words; long pauses inside them are removed unless keep_pauses, and gaps shorter than the style's min_skip play on without a jump. section starts a titled part. speed 2-8 only without important speech. Use emphasis, sfx and overlay sparingly; cold_open marks an opening teaser.",
        schema: || {
            let cut = schema(
                json!({"start": num(""), "end": num(""), "section": s(""), "speed": num(""), "emphasis": one_of(build::EMPHASIS), "sfx": one_of(build::SFX), "overlay": s("Short on-screen text"), "keep_pauses": boolean(""), "cold_open": boolean("")}),
                &["start", "end"],
            );
            schema(json!({"concept": s(""), "media": s(""), "title": s(""), "cuts": list_of(cut, ""), "style": s(""), "minutes": num("Target length without cuts, 0 = as planned"), "brief": s("Wishes for the edit")}), &[])
        },
        writes: true,
        run: create_timeline,
    },
    Tool {
        name: "run_autopilot",
        description: "Everything in one job: download, analyse, plan, edit and render several videos. The least work for you; VodCrafter's own language model does the thinking.",
        schema: || schema(json!({"media": s("Media id, or"), "url": s("a link"), "count": int("1-12, default 3"), "minutes": num(""), "clips": int("Also this many upright clips, default 0"), "brief": s("Wishes"), "style": s("A style, folder:ID, or auto = the fitting reference folder for each video"), "render": boolean("Default true")}), &[]),
        writes: true,
        run: |app, a| {
            let r = autopilot::Request { media: a.s("media").into(), url: a.s("url").into(), count: a.n("count", 3), clips: a.n("clips", 0), minutes: a.f("minutes"), brief: a.s("brief").into(), style: a.s("style").into(), export: (a.v["render"] != false).then(Default::default), ..Default::default() };
            started(autopilot::enqueue(app, &r)?)
        },
    },
    Tool {
        name: "manage_project",
        description: "create: empty project (name, width?, height?, fps?). rename (project, name). duplicate (project). history (project): edits with author.",
        schema: || schema(json!({"action": one_of(&["create", "rename", "duplicate", "history"]), "project": s(""), "name": s(""), "width": int("Default 1920"), "height": int("Default 1080"), "fps": int("Default 60")}), &["action"]),
        writes: true,
        run: |app, a| match a.s("action") {
            "create" => {
                let tl = Timeline { width: a.n("width", 1920) as u32, height: a.n("height", 1080) as u32, fps_num: a.n("fps", 60) as u32, ..Default::default() };
                let p = project::create(app, a.need("name")?, tl, None, None)?;
                let ids = Short::of(&p.timeline);
                Ok(json!({"project": p.id, "tracks": p.timeline.tracks.iter().map(|t| format!("{} {}", ids.cut(&t.id), t.name)).collect::<Vec<_>>()}))
            }
            "rename" => {
                project::rename(app, a.need("project")?, a.need("name")?)?;
                done()
            }
            "duplicate" => Ok(json!({"project": project::duplicate(app, a.need("project")?)?.id})),
            _ => Ok(project::history(app, a.need("project")?)?.into_iter().take(60).map(|h| format!("{}{} ({})\n", if h.current { "> " } else { "  " }, h.label, h.author)).collect::<String>().into()),
        },
    },
    Tool {
        name: "get_timeline",
        description: "Reads a project. view=clips (default): one line per clip; long caption tracks are only counted unless you name the track. view=script: what is said and shown, best for judging story and pacing. view=full: every property as JSON; use a small range. Ids may be given back in this short form.",
        schema: || schema(json!({"project": s(""), "view": one_of(&["clips", "script", "full"]), "start": num("From second"), "end": num("To second"), "track": s(""), "limit": int("Clips per track, default 100")}), &["project"]),
        writes: false,
        run: timeline,
    },
    Tool {
        name: "edit_timeline",
        description: "Applies edits as one undoable step, all or nothing; put everything belonging together into one call. Each operation is {op, ...}. Common ones: cut_range {start,end}; trim_clip {clip,edge:start|end,to,ripple?}; split_clips {at}; move_clips {clips,delta,track?}; remove_clips {clips,ripple?}; set_prop {clips,prop:x|y|scale|rotation|opacity|volume|speed,value}; update_clip {clip,patch}; style_text {track,patch}; add_clip {track?,clip:{start,duration,source:{type:media,media,in}|{type:text,text}}}; add_effect {clips,kind,params?}; set_transition {clip,edge,kind,duration}. All others and their fields: reference topic=operations.",
        schema: || schema(json!({"project": s(""), "label": s("Name of the step in the undo history"), "operations": list_of(json!({"type": "object", "properties": {"op": {"type": "string"}}, "required": ["op"]}), "")}), &["project", "label", "operations"]),
        writes: true,
        run: |app, a| {
            let ids = Short::of(&project::get(app, a.s("project"))?.timeline);
            let mut v = a.v["operations"].clone();
            convert_times(&mut v, true);
            sfx::resolve(app, &mut v)?;
            let mut list = vec![];
            for (i, mut o) in v.as_array().cloned().into_iter().flatten().enumerate() {
                ids.expand(&mut o)?;
                let name = o["op"].as_str().unwrap_or("?").to_string();
                list.push(serde_json::from_value::<Op>(o).map_err(|e| Error::Invalid(format!("operation {} ({name}): {e}; see reference topic=operations", i + 1)))?);
            }
            let e = project::edit(app, a.s("project"), a.s("label"), &a.author, &list)?;
            let ids = Short::of(&e.timeline);
            Ok(json!({"created": e.created.iter().map(|c| ids.cut(c)).collect::<Vec<_>>(), "duration": to_secs(e.timeline.duration())}))
        },
    },
    Tool {
        name: "undo_edit",
        description: "Undoes the last edits of a project, or repeats them with redo=true.",
        schema: || schema(json!({"project": s(""), "steps": int("Default 1"), "redo": boolean("")}), &["project"]),
        writes: true,
        run: |app, a| {
            let mut labels = vec![];
            for i in 0..a.n("steps", 1).clamp(1, 100) {
                match project::undo(app, a.s("project"), a.on("redo")) {
                    Ok(e) => labels.push(e.label),
                    Err(e) if i == 0 => return Err(e),
                    Err(_) => break,
                }
            }
            Ok(json!({if a.on("redo") { "repeated" } else { "undone" }: labels}))
        },
    },
    Tool {
        name: "check_timeline",
        description: "Finds problems before rendering: gaps, missing files, empty or misplaced captions. fix=true repairs what it can, undoably.",
        schema: || schema(json!({"project": s(""), "fix": boolean("")}), &["project"]),
        writes: true,
        run: |app, a| {
            let fixed = if a.on("fix") { build::repair(app, a.s("project"))? } else { vec![] };
            let issues = qc::check_timeline(app, &project::get(app, a.s("project"))?.timeline)?;
            if issues.is_empty() && fixed.is_empty() {
                return Ok("no problems".into());
            }
            out(json!({"fixed": fixed, "issues": issues}))
        },
    },
    Tool {
        name: "reference",
        description: "Details for editing: operations (all edit operations), effects, transitions, text (fields of a text style), fonts, or the id of one effect or transition for its parameters.",
        schema: || schema(json!({"topic": s("")}), &["topic"]),
        writes: false,
        run: reference,
    },
    Tool {
        name: "export_video",
        description: "Renders a project to an MP4 in the export folder and checks the result -> job. start/end render only a part.",
        schema: || {
            schema(
                json!({"project": s(""), "name": s("File name"), "codec": one_of(&["h264", "hevc"]), "height": int("0 = project size"), "fps": num("0 = project"), "quality": one_of(&["draft", "high", "master"]), "loudness": num("LUFS, default -14"), "start": num(""), "end": num("")}),
                &["project"],
            )
        },
        writes: true,
        run: |app, a| {
            let mut v = a.v.clone();
            convert_times(&mut v, true);
            v.as_object_mut().unwrap().remove("project");
            started(export::enqueue(app, a.s("project"), &serde_json::from_value(v)?, None)?)
        },
    },
    Tool {
        name: "package",
        description: "Title, description with chapters, tags and covers of a project. make (project, wishes?): VodCrafter's model writes all of it and draws 3 covers -> job. get. update (project, patch: titles, title, body = text above the chapters, footer, chapters [{t,title}], tags, cover = id of the chosen one): also for writing it yourself at no model cost. cover (project, cover? = redraw this one, patch): at = second of the video or path = own picture; text, side left|right|center, background scene|blur|dark|color, tint, zoom, text_size, text_x, text_y, person_size, person_x, person_y, look {font,color,stroke_color,box_color,uppercase,cutout = person in front}. view_cover: see it. remove_cover.",
        schema: || schema(json!({"action": one_of(&["make", "get", "update", "cover", "view_cover", "remove_cover"]), "project": s(""), "wishes": s(""), "cover": s(""), "patch": {"type": "object"}}), &["action", "project"]),
        writes: true,
        run: |app, a| {
            let brief = |mut v: Json| {
                // The description repeats its parts, and drawing details are rarely needed.
                for c in v["covers"].as_array_mut().into_iter().flatten() {
                    *c = json!({"id": c["id"], "text": c["text"], "side": c["side"], "background": c["background"]});
                }
                for k in ["body", "footer"] {
                    v.as_object_mut().map(|o| o.remove(k));
                }
                v
            };
            let (p, c) = (a.s("project"), a.s("cover"));
            match a.s("action") {
                "make" => started(publish::enqueue(app, p, a.s("wishes"))?),
                "get" => publish::view(app, p).map(|v| if v.is_null() { "nothing written yet".into() } else { brief(v) }),
                "update" => publish::update(app, p, &a.v["patch"]).map(brief),
                "cover" => {
                    if let Some(f) = a.v["patch"]["path"].as_str() {
                        local(f)?;
                    }
                    publish::cover(app, p, c, &a.v["patch"]).map(brief)
                }
                "remove_cover" => publish::remove_cover(app, p, a.need("cover")?).map(brief),
                _ => {
                    let k = publish::find(app, p)?.ok_or_else(|| Error::NotFound("cover".into()))?;
                    let x = if c.is_empty() { k.chosen() } else { k.covers.iter().find(|x| x.id == c) }.ok_or_else(|| Error::NotFound("cover".into()))?;
                    Ok(image(&std::fs::read(&x.file)?, "image/jpeg"))
                }
            }
        },
    },
    Tool {
        name: "publish",
        description: "Uploads to the user's own YouTube channels; only when the user asked for it. channels: connected ones with their schedule. list: planned and uploaded videos. add (project, channel, at? = ISO time, privacy?): takes the channel's next free time and waits for approval unless approve=true. approve (id): uploads. set (id, at?, privacy). schedule (channel, patch: when now|slots|next_day, times [\"18:00\"], days 1-7, privacy, review). remove (id): takes it out of the plan. Channels are connected in the app.",
        schema: || schema(json!({"action": one_of(&["channels", "list", "add", "approve", "set", "schedule", "remove"]), "project": s(""), "channel": s(""), "id": s(""), "at": s(""), "privacy": one_of(&["public", "unlisted", "private"]), "approve": boolean(""), "patch": {"type": "object"}}), &["action"]),
        writes: true,
        run: |app, a| {
            let time = |t: Option<i64>| t.and_then(chrono::DateTime::from_timestamp_millis).map(|t| t.with_timezone(&chrono::Local).to_rfc3339_opts(chrono::SecondsFormat::Secs, false));
            let line = |p: &youtube::Publication| json!({"id": p.id, "project": p.project_id, "channel": p.account_id, "status": p.status, "privacy": p.privacy, "at": time(p.publish_at), "url": p.video_id.as_ref().map(|v| format!("https://youtu.be/{v}")), "problem": p.error});
            let at = a.opt("at").map(|t| chrono::DateTime::parse_from_rfc3339(t).map(|t| t.timestamp_millis()).map_err(|_| Error::invalid("at must look like 2026-12-31T18:00:00+01:00"))).transpose()?;
            match a.s("action") {
                "channels" => Ok(youtube::accounts(app)?.iter().map(|c| json!({"id": c.id, "name": c.name, "schedule": c.data.schedule})).collect::<Vec<_>>().into()),
                "list" => Ok(youtube::list(app)?.iter().take(30).map(line).collect::<Vec<_>>().into()),
                "add" => {
                    let p = youtube::publish(app, a.need("project")?, &youtube::Plan { account: a.need("channel")?.into(), review: true, privacy: a.s("privacy").into(), publish_at: at, ..Default::default() })?;
                    if a.on("approve") {
                        youtube::upload(app, &p.id)?;
                    }
                    Ok(line(&youtube::get(app, &p.id)?))
                }
                "approve" => started(youtube::upload(app, a.need("id")?)?),
                "set" => {
                    let p = youtube::get(app, a.need("id")?)?;
                    Ok(line(&youtube::reschedule(app, &p.id, at.or(p.publish_at), a.opt("privacy").unwrap_or(&p.privacy))?))
                }
                "schedule" => Ok(serde_json::to_value(youtube::set_schedule(app, a.need("channel")?, &a.v["patch"])?.data.schedule)?),
                _ => {
                    youtube::remove(app, a.need("id")?)?;
                    done()
                }
            }
        },
    },
    Tool {
        name: "automations",
        description: "Watches Twitch channels: when a stream has ended, its recording is downloaded (Twitch or vodvod), analysed, edited in the style of the fitting reference folder and packaged while the app runs. list. create (channel, patch?). update (id, patch: enabled, source both|twitch|vodvod, min_minutes, count, minutes, brief, style, publish {account,review}). check (id): look now. start (id, key of a listed recording): make its videos now. remove (id).",
        schema: || schema(json!({"action": one_of(&["list", "create", "update", "check", "start", "remove"]), "id": s(""), "channel": s(""), "key": s(""), "patch": {"type": "object"}}), &["action"]),
        writes: true,
        run: |app, a| {
            let show = |w: &watch::Watch| {
                let mut o = format!("{} {} {}{}\n", w.id, w.data.channel, serde_json::to_string(&w.data).unwrap_or_default(), w.error.as_ref().map(|e| format!(" problem: {e}")).unwrap_or_default());
                for i in w.items.iter().take(8) {
                    let _ = writeln!(o, "  {} {} {:.1} h: {}", i.key, i.status, i.duration / 3600.0, i.title);
                }
                o
            };
            match a.s("action") {
                "list" => {
                    let o: String = watch::list(app)?.iter().map(show).collect();
                    Ok(if o.is_empty() { "none".into() } else { o.into() })
                }
                "create" => {
                    let mut d = if a.v["patch"].is_object() { a.v["patch"].clone() } else { json!({}) };
                    d["channel"] = a.need("channel")?.into();
                    Ok(show(&watch::create(app, &d)?).into())
                }
                "update" => Ok(show(&watch::update(app, a.need("id")?, &a.v["patch"])?).into()),
                "check" => Ok(show(&watch::check(app, a.need("id")?)?).into()),
                "start" => started(watch::begin(app, a.need("id")?, a.need("key")?)?),
                _ => {
                    watch::remove(app, a.need("id")?)?;
                    done()
                }
            }
        },
    },
    Tool {
        name: "jobs",
        description: "Background jobs. wait (job, seconds up to 50): returns when it ends or the time is over; prefer it to repeated status calls. list. cancel, retry (job): finished work is kept. clear: forget finished ones.",
        schema: || schema(json!({"action": one_of(&["wait", "list", "cancel", "retry", "clear"]), "job": s(""), "seconds": num("Default 45")}), &["action"]),
        writes: true,
        run: |app, a| match a.s("action") {
            "list" => Ok(jobs::list(app, 25)?.iter().map(job_line).collect::<String>().into()),
            "clear" => {
                jobs::clear_finished(app)?;
                done()
            }
            "cancel" => {
                jobs::cancel(app, a.need("job")?)?;
                done()
            }
            // An upload needs the user's approval each time, which "publish" asks for.
            "retry" if jobs::get(app, a.need("job")?)?.kind == "upload" => Err(Error::Conflict("an upload is started again with the publish tool or in the app".into())),
            "retry" => started(jobs::retry(app, a.need("job")?)?),
            _ => {
                let end = std::time::Instant::now() + std::time::Duration::from_secs_f64(a.v["seconds"].as_f64().unwrap_or(45.0).clamp(0.0, 50.0));
                loop {
                    let j = jobs::get(app, a.need("job")?)?;
                    if !j.active() {
                        return Ok(json!({"status": j.status, "error": j.error, "result": j.result}));
                    }
                    if std::time::Instant::now() >= end {
                        return Ok(json!({"status": j.status, "progress": percent(j.progress), "message": j.message}));
                    }
                    std::thread::sleep(std::time::Duration::from_millis(400));
                }
            }
        },
    },
    Tool {
        name: "settings",
        description: "Reads preferences, or changes them with patch, e.g. {\"llm_scan_model\":\"claude-haiku-5-5\"} for cheaper analysis. install_ai=true installs the speech and picture models (about 6 GB) -> job. API keys and folders can only be changed in the app.",
        schema: || schema(json!({"patch": {"type": "object"}, "install_ai": boolean("")}), &[]),
        writes: true,
        run: |app, a| {
            if a.on("install_ai") {
                return started(worker::enqueue_setup(app)?);
            }
            if let Some(o) = a.v["patch"].as_object() {
                if let Some(k) = o.keys().find(|k| !PREFERENCES.contains(&k.as_str())) {
                    return Err(Error::Invalid(format!("\"{k}\" can only be changed in the app, or does not exist. Available: {}", PREFERENCES.join(", "))));
                }
                Settings::update(&app.db, &a.v["patch"])?;
            }
            let all = app.settings().masked();
            Ok(PREFERENCES.iter().map(|k| (k.to_string(), all[*k].clone())).collect::<serde_json::Map<_, _>>().into())
        },
    },
    Tool {
        name: "delete",
        description: "Permanently removes an item; this cannot be undone, so only do it when the user asked for it. media and export only leave the library unless delete_file=true, which also deletes downloaded or exported files; imported originals are never deleted.",
        schema: || schema(json!({"kind": one_of(&["media", "folder", "style", "concept", "project", "export"]), "id": s(""), "delete_file": boolean("")}), &["kind", "id"]),
        writes: true,
        run: |app, a| {
            let (id, file) = (a.s("id"), a.on("delete_file"));
            match a.s("kind") {
                "media" => media::remove(app, id, file)?,
                "folder" => folders::delete(app, id)?,
                "style" => {
                    style::get(app, id)?;
                    style::delete(app, id)?
                }
                "concept" => {
                    planner::get(app, id)?;
                    planner::delete(app, id)?
                }
                "project" => {
                    project::get(app, id)?;
                    assistant::clear(app, id)?;
                    project::delete(app, id)?
                }
                _ => export::remove(app, id, file)?,
            }
            done()
        },
    },
];

fn done() -> Result<Json> {
    Ok("done".into())
}

fn started(j: jobs::Job) -> Result<Json> {
    Ok(json!({"job": j.id}))
}

fn clip_text(t: &str, n: usize) -> String {
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() <= n { t } else { t.chars().take(n).collect::<String>() + "…" }
}

fn job_line(j: &jobs::Job) -> String {
    let tail = if j.active() { format!(" {} {}", percent(j.progress), j.message) } else { j.error.as_ref().map_or(String::new(), |e| format!(": {}", clip_text(e, 160))) };
    format!("{} {} {}{tail}\n", j.id, j.status, clip_text(&j.title, 80))
}

fn overview(app: &App) -> Result<String> {
    let mut o = String::new();
    let ai = worker::status(app).installed;
    let model = match llm::provider(&app.settings()) {
        Some(p) => format!("{p:?}"),
        None => "none (you can plan and cut yourself)".into(),
    };
    let _ = writeln!(o, "AI components: {}. Internal language model: {model}.", if ai { "ready" } else { "not installed (settings install_ai=true)" });
    let all = media::list(app, None)?;
    for (role, title) in [("vod", "Recordings"), ("reference", "References"), ("asset", "Assets")] {
        let rows: Vec<_> = all.iter().filter(|m| m.role == role).collect();
        if rows.is_empty() {
            continue;
        }
        let _ = writeln!(o, "\n{title}:");
        for m in rows.iter().take(40) {
            let _ = write!(o, "{} \"{}\" {:.0} s", m.id, clip_text(&m.name, 90), to_secs(m.duration));
            if role == "vod" {
                let st = analyze::status(app, &m.id)?;
                let _ = write!(o, ", analysis {}", st.state);
                if st.events > 0 {
                    let _ = write!(o, " ({} events, {} stories)", st.events, st.stories);
                }
            }
            if !m.online {
                o += ", FILE MISSING";
            }
            o.push('\n');
        }
        if rows.len() > 40 {
            let _ = writeln!(o, "... and {} more", rows.len() - 40);
        }
    }
    let list = project::list(app)?;
    if !list.is_empty() {
        o += "\nProjects:\n";
        for p in list.iter().take(30) {
            let _ = writeln!(o, "{} \"{}\" {:.0} s", p.id, clip_text(&p.name, 90), to_secs(p.duration));
        }
        if list.len() > 30 {
            let _ = writeln!(o, "... and {} more", list.len() - 30);
        }
    }
    let list = export::list(app)?;
    if !list.is_empty() {
        o += "\nLatest exports:\n";
        for e in list.iter().take(10) {
            let ok = e.report.as_ref().map_or("not checked", |r| if r["passed"] == true { "checked" } else { "has problems" });
            let _ = writeln!(o, "{} {}{} ({ok})", e.id, e.path, if e.exists { "" } else { " MISSING" });
        }
    }
    let active: String = jobs::list(app, 50)?.iter().filter(|j| j.active()).map(job_line).collect();
    if !active.is_empty() {
        let _ = write!(o, "\nJobs:\n{active}");
    }
    Ok(o)
}

fn events(app: &App, media: &str, a: &Args) -> Result<String> {
    let ev = analyze::events(app, media)?;
    if ev.is_empty() {
        return Ok("no events yet; analyse the recording first".into());
    }
    let (lo, hi, min) = (a.us("start", 0), a.us("end", Us::MAX), a.f("min_importance"));
    let mut hit: Vec<usize> = (0..ev.len()).filter(|i| ev[*i].end > lo && ev[*i].start < hi && ev[*i].importance >= min && a.opt("category").is_none_or(|c| c == ev[*i].category)).collect();
    let total = hit.len();
    hit.sort_by(|x, y| ev[*y].importance.total_cmp(&ev[*x].importance));
    hit.truncate(a.n("limit", 40));
    hit.sort();
    let mut o = format!("{} of {total} events: #number start-end [category importance] title: description\n", hit.len());
    for i in hit {
        let e = &ev[i];
        let _ = writeln!(o, "#{i} {}-{} [{} {:.1}] {}: {}", from(e.start), till(e.end), e.category, e.importance, e.title, clip_text(&e.description, 200));
    }
    Ok(o)
}

fn stories(app: &App, media: &str) -> Result<String> {
    let ev = analyze::events(app, media)?;
    let index: BTreeMap<&str, usize> = ev.iter().enumerate().map(|(i, e)| (e.id.as_str(), i)).collect();
    let mut o = String::new();
    for s in analyze::stories(app, media)?.iter().take(40) {
        let parts: Vec<String> = s.events.iter().filter_map(|(e, r)| index.get(e.as_str()).map(|i| format!("#{i} {}s {r}", to_secs(ev[*i].start).round()))).collect();
        let _ = writeln!(o, "{:.1} {}: {}\n  {}", s.score, s.title, clip_text(&s.summary, 400), parts.join(", "));
    }
    Ok(if o.is_empty() { "no storylines".into() } else { o })
}

fn transcript(app: &App, m: &media::Media, a: &Args) -> Result<String> {
    let lo = a.us("start", 0).max(0);
    let hi = a.us("end", Us::MAX).min(m.duration).min(lo + 5400 * SEC);
    let names = signals::speaker_names(app, &m.id)?;
    let split = a.on("detail");
    // (start, end, speaker, text); a speaker of None marks a note.
    let mut rows: Vec<(Us, Us, Option<Option<i64>>, String)> = vec![];
    for u in signals::utterances(app, &m.id, lo, hi)? {
        match rows.last_mut() {
            Some(r) if !split && r.2 == Some(u.speaker) && u.start - r.1 < SEC && u.end - r.0 < 25 * SEC => {
                r.1 = u.end;
                r.3 += " ";
                r.3 += u.text.trim();
            }
            _ => rows.push((u.start, u.end, Some(u.speaker), u.text.trim().into())),
        }
    }
    for s in signals::sounds(app, &m.id, lo, hi)? {
        if !matches!(s.label.as_str(), "music" | "speech") {
            rows.push((s.start, s.end, None, format!("<{}>", s.label)));
        }
    }
    if a.on("visual") {
        let (mut tag, mut seen) = (String::new(), String::new());
        for f in signals::frames(app, &m.id, lo, hi)? {
            let top = f.top().unwrap_or("").to_string();
            let fresh = !f.ocr.is_empty() && f.ocr != seen;
            if top != tag || fresh {
                rows.push((f.t, f.t, None, format!("<screen: {top}{}>", if fresh { format!("; text: {}", clip_text(&f.ocr, 100)) } else { String::new() })));
            }
            tag = top;
            if fresh {
                seen = f.ocr;
            }
        }
    }
    rows.sort_by_key(|r| r.0);
    let mut o = String::new();
    let mut last = None;
    for (s, e, who, t) in rows {
        let name = match who {
            Some(w) if last != Some(w) => {
                last = Some(w);
                w.and_then(|k| names.get(&k)).map_or(String::new(), |n| format!("{n}: "))
            }
            _ => String::new(),
        };
        let _ = if s == e { writeln!(o, "{} {t}", from(s)) } else { writeln!(o, "{}-{} {name}{t}", from(s), till(e)) };
    }
    if o.is_empty() {
        return Ok("nothing is said here, or this part has not been analysed".into());
    }
    if hi < m.duration.min(a.us("end", Us::MAX)) {
        let _ = writeln!(o, "(continues; next start={})", from(hi));
    }
    Ok(o)
}

fn frames(app: &App, a: &Args) -> Result<Json> {
    let times: Vec<Us> = a.v["at"].as_array().into_iter().flatten().filter_map(|t| t.as_f64()).map(secs).collect();
    if times.is_empty() || times.len() > 12 {
        return Err(Error::invalid("give 1 to 12 times"));
    }
    // Removed with everything in it when this function returns.
    struct Dir(PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let dir = Dir(app.paths.tmp().join(format!("sheet-{}", new_id())));
    std::fs::create_dir_all(&dir.0)?;
    let cols = if times.len() == 1 { 1 } else if times.len() <= 4 { 2 } else { 3 };
    let (w, h): (usize, usize) = [(960, 540), (560, 316), (400, 226)][cols - 1];
    let project = a.opt("project").map(|p| project::get(app, p)).transpose()?;
    let mut c = app.ff()?.cmd();
    for (i, t) in times.iter().enumerate() {
        let file = match &project {
            Some(p) => {
                let f = dir.0.join(format!("{i}.png"));
                std::fs::write(&f, export::still(app, &p.timeline, *t, h as u32)?)?;
                f
            }
            None => media::thumbnail(app, a.need("media")?, *t, h as u32)?,
        };
        let style = TextStyle { size: 22.0, weight: 600, bg_color: "#000000c0".into(), bg_pad: 5.0, bg_radius: 3.0, shadow_blur: 0.0, shadow_y: 0.0, ..Default::default() };
        let label = app.fonts.raster(&Source::Text { text: format!("{} s", at(*t)), style, words: vec![] }, 0, 1, (1920, 1080))?;
        let tag = dir.0.join(format!("{i}l.png"));
        std::fs::write(&tag, text::to_png(&label)?)?;
        c.arg("-i").arg(file).arg("-i").arg(tag);
    }
    let n = times.len();
    let mut f = String::new();
    for i in 0..n {
        let _ = write!(f, "[{}:v]scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:-1:-1,setsar=1[p{i}];[p{i}][{}:v]overlay=4:4[o{i}];", i * 2, i * 2 + 1);
    }
    if n == 1 {
        f.push_str("[o0]null[out]");
    } else {
        for i in 0..n {
            let _ = write!(f, "[o{i}]");
        }
        let cells: Vec<String> = (0..n).map(|i| format!("{}_{}", i % cols * w, i / cols * h)).collect();
        let _ = write!(f, "xstack=inputs={n}:layout={}:fill=black[out]", cells.join("|"));
    }
    let sheet = dir.0.join("sheet.jpg");
    let r = c.args(["-filter_complex", &f, "-map", "[out]", "-frames:v", "1", "-q:v", "4", "-y"]).arg(&sheet).output()?;
    if !sheet.is_file() {
        return Err(Error::Ffmpeg(crate::ff::last_line(&r.stderr)));
    }
    Ok(image(&std::fs::read(&sheet)?, "image/jpeg"))
}

fn concept_text(c: &planner::Concept, full: bool) -> String {
    let kind = match (c.plan.short, c.plan.rating) {
        (false, _) => "",
        (_, 1..) => "liked clip, ",
        (_, 0) => "clip, ",
        _ => "disliked clip, ",
    };
    let mut o = format!("{} \"{}\" {kind}{}, about {:.0} s of video", c.id, c.title, c.status, to_secs(c.plan.target));
    if let Some(p) = &c.project_id {
        let _ = write!(o, ", project {p}");
    }
    let _ = write!(o, "\n  {}\n", if full { c.plan.synopsis.clone() } else { clip_text(&c.plan.synopsis, 260) });
    if full {
        let _ = write!(o, "  hook: {}\n  ending: {}\n", c.plan.hook, c.plan.ending);
        if let Some((a, b)) = c.plan.cold_open {
            let _ = writeln!(o, "  cold open {}-{}", from(a), till(b));
        }
        for b in &c.plan.beats {
            let _ = writeln!(o, "  {}-{} [{}] {}{}{}", from(b.start), till(b.end), b.role, b.title, if b.purpose.is_empty() { "" } else { ": " }, b.purpose);
        }
        for (t, share) in &c.plan.overlaps {
            let _ = writeln!(o, "  shares {} of its footage with \"{t}\"", percent(*share));
        }
    }
    o
}

fn concepts(app: &App, a: &Args) -> Result<Json> {
    match a.s("action") {
        "list" => {
            let o: String = planner::list(app, a.opt("media"))?.iter().take(40).map(|c| concept_text(c, false)).collect();
            Ok(if o.is_empty() { "no concepts yet".into() } else { o.into() })
        }
        "get" => Ok(concept_text(&planner::get(app, a.need("concept")?)?, true).into()),
        "create" => {
            let mut beats = a.v["beats"].clone();
            convert_times(&mut beats, true);
            let beats: Vec<planner::Beat> = if beats.is_null() { vec![] } else { serde_json::from_value(beats)? };
            let plan = planner::Plan { hook: a.s("hook").into(), synopsis: a.need("synopsis")?.into(), ending: a.s("ending").into(), beats, short: a.v["short"] == true, folder: if a.v["short"] == true { folders::CLIPS.into() } else { String::new() }, ..Default::default() };
            Ok(json!({"concept": new_concept(app, a.need("media")?, a.need("title")?, plan, a.f("minutes"))?}))
        }
        _ => {
            let mut p = a.v["patch"].clone();
            convert_times(&mut p, true);
            if let Some(t) = p["target"].as_f64() {
                p["target"] = json!(secs(t));
            }
            if let Some([a, b]) = p["cold_open"].as_array().map(|v| v.as_slice()) {
                p["cold_open"] = json!([secs(a.as_f64().unwrap_or(0.0)), secs(b.as_f64().unwrap_or(0.0))]);
            }
            planner::update(app, a.need("concept")?, &p)?;
            done()
        }
    }
}

fn new_concept(app: &App, media: &str, title: &str, mut plan: planner::Plan, minutes: f64) -> Result<String> {
    let m = media::get(app, media)?;
    if plan.beats.is_empty() || plan.beats.iter().any(|b| b.start < 0 || b.end <= b.start || b.end > m.duration) {
        return Err(Error::invalid("every section needs a start and end inside the recording"));
    }
    let total: Us = plan.beats.iter().map(|b| b.end - b.start).sum();
    plan.target = if minutes > 0.0 { secs(minutes * 60.0).min(total) } else { total };
    Ok(planner::create(app, &m.id, title, &plan, 0.5)?.id)
}

fn create_timeline(app: &App, a: &Args) -> Result<Json> {
    let mut raw = a.v["cuts"].clone();
    convert_times(&mut raw, true);
    let (mut cuts, mut names) = (vec![], vec![]);
    for (i, mut c) in raw.as_array().cloned().into_iter().flatten().enumerate() {
        let o = c.as_object_mut().ok_or_else(|| Error::invalid("a cut must be an object"))?;
        names.push(o.remove("section").and_then(|s| s.as_str().map(|s| s.trim().to_string())).filter(|s| !s.is_empty()));
        cuts.push(serde_json::from_value::<build::Choice>(c).map_err(|e| Error::Invalid(format!("cut {}: {e}", i + 1)))?);
    }
    let concept = match a.opt("concept") {
        Some(c) => c.to_string(),
        None => {
            if cuts.is_empty() {
                return Err(Error::invalid("give a concept, or cuts with media and title"));
            }
            let title = a.need("title")?;
            let mut beats: Vec<planner::Beat> = vec![];
            for (c, name) in cuts.iter().zip(&names).filter(|(c, _)| !c.cold_open) {
                match beats.last_mut().filter(|_| name.is_none()) {
                    Some(b) => (b.start, b.end) = (b.start.min(c.start), b.end.max(c.end)),
                    None => beats.push(planner::Beat { role: "context".into(), title: name.clone().unwrap_or_else(|| title.into()), purpose: String::new(), link: String::new(), start: c.start, end: c.end, events: vec![] }),
                }
            }
            new_concept(app, a.need("media")?, title, planner::Plan { beats, ..Default::default() }, 0.0)?
        }
    };
    let r = build::Request { concept, style: a.s("style").into(), minutes: a.f("minutes"), brief: a.s("brief").into(), parent: None, local: !cuts.is_empty(), cuts };
    started(build::enqueue(app, &r)?)
}

/// A value that may be animated, in as few characters as possible.
fn value(v: &Value) -> String {
    match serde_json::to_value(v) {
        Ok(Json::Object(_)) => "(animated)".into(),
        Ok(Json::Number(n)) => tidy((n.as_f64().unwrap_or(0.0) * 1000.0).round() / 1000.0),
        Ok(v) => text(&v),
        Err(_) => "?".into(),
    }
}

fn clip_line(c: &Clip, ids: &Short, alias: &BTreeMap<String, String>) -> String {
    let mut o = format!("{} {}-{} ", ids.cut(&c.id), at(c.start), at(c.end()));
    match &c.source {
        Source::Media { media, in_us, .. } => {
            let _ = write!(o, "{}@{}", alias.get(media).map_or(media.as_str(), |a| a), at(*in_us));
        }
        Source::Text { text, .. } => {
            let _ = write!(o, "\"{}\"", clip_text(text, 120));
        }
        Source::Shape { shape, .. } => {
            let _ = write!(o, "shape {}", serde_json::to_value(shape).map(|v| self::text(&v)).unwrap_or_default());
        }
        Source::Solid { color } => {
            let _ = write!(o, "solid {color}");
        }
    }
    for (k, v) in &c.props {
        let _ = write!(o, " {k}={}", value(v));
    }
    for e in &c.effects {
        let _ = write!(o, " fx:{}({})", e.kind, ids.cut(&e.id));
    }
    if let Some(t) = &c.transition_in {
        let _ = write!(o, " in:{}", t.kind);
    }
    if let Some(t) = &c.transition_out {
        let _ = write!(o, " out:{}", t.kind);
    }
    for (k, on) in [("muted", c.muted), ("disabled", c.disabled)] {
        if on {
            let _ = write!(o, " {k}");
        }
    }
    o.push('\n');
    o
}

fn timeline(app: &App, a: &Args) -> Result<Json> {
    let p = project::get(app, a.s("project"))?;
    let tl = &p.timeline;
    let ids = Short::of(tl);
    let track = a.opt("track").map(|t| ids.full(t)).transpose()?;
    if let Some(t) = track.as_ref().filter(|t| tl.track(t).is_none()) {
        return Err(Error::NotFound(format!("track {t}")));
    }
    let (lo, hi, limit) = (a.us("start", 0), a.us("end", Us::MAX), a.n("limit", 100).max(1));
    let shown = |c: &&Clip| c.end() > lo && c.start < hi;
    if a.s("view") == "script" {
        return Ok(script(app, tl, lo, hi)?.into());
    }
    if a.s("view") == "full" {
        let tracks: Vec<Json> = tl
            .tracks
            .iter()
            .filter(|t| track.as_ref().is_none_or(|x| *x == t.id))
            .map(|t| {
                let hit: Vec<&Clip> = t.clips.iter().filter(shown).collect();
                json!({"id": t.id, "name": t.name, "clips_in_range": hit.len(), "clips": hit.into_iter().take(limit.min(40)).collect::<Vec<_>>()})
            })
            .collect();
        return out(json!({"tracks": tracks}));
    }
    let mut alias = BTreeMap::new();
    let mut o = format!("\"{}\" {} s, {}x{} {:.2} fps", p.name, at(tl.duration()), tl.width, tl.height, tl.fps());
    for (i, id) in tl.media_ids().into_iter().enumerate() {
        let short = format!("M{}", i + 1);
        let _ = write!(o, "\n{short} = {id} \"{}\"", media::get(app, &id).map_or("missing".into(), |m| clip_text(&m.name, 60)));
        alias.insert(id, short);
    }
    o.push('\n');
    for t in tl.tracks.iter().filter(|t| track.as_ref().is_none_or(|x| *x == t.id)) {
        let kind = serde_json::to_value(t.kind).map(|v| text(&v)).unwrap_or_default();
        let _ = write!(o, "\nTrack {} \"{}\" {kind}", ids.cut(&t.id), t.name);
        for (k, on) in [("muted", t.muted), ("hidden", t.hidden), ("locked", t.locked), ("solo", t.solo)] {
            if on {
                let _ = write!(o, " {k}");
            }
        }
        let hit: Vec<&Clip> = t.clips.iter().filter(shown).collect();
        if track.is_none() && kind == "text" && hit.len() > 40 {
            let _ = writeln!(o, ": {} texts, not listed (track={} lists them)", hit.len(), ids.cut(&t.id));
            continue;
        }
        let _ = writeln!(o, ": {} clips", hit.len());
        for c in hit.iter().take(limit) {
            o += &clip_line(c, &ids, &alias);
        }
        if let Some(c) = hit.get(limit) {
            let _ = writeln!(o, "({} more; next start={})", hit.len() - limit, at(c.start));
        }
    }
    let marks: Vec<String> = tl.markers.iter().filter(|m| m.t >= lo && m.t <= hi).map(|m| format!("{} {} {}", ids.cut(&m.id), at(m.t), m.label)).collect();
    if !marks.is_empty() {
        let _ = write!(o, "\nMarkers:\n{}\n", marks.join("\n"));
    }
    Ok(o.into())
}

/// The finished video as text: which words of the recordings survive, under their sections.
pub fn script(app: &App, tl: &Timeline, lo: Us, hi: Us) -> Result<String> {
    let mut clips: Vec<&Clip> = tl.tracks.iter().filter(|t| !t.muted).flat_map(|t| &t.clips).filter(|c| !c.disabled && !c.muted && c.end() > lo && c.start < hi).filter(|c| matches!(c.source, Source::Media { .. })).collect();
    clips.sort_by_key(|c| c.start);
    let mut words: BTreeMap<String, Vec<signals::Utt>> = BTreeMap::new();
    let (mut o, mut section, mut open) = (String::new(), None, false);
    for c in clips {
        let Source::Media { media, in_us, .. } = &c.source else { continue };
        if !words.contains_key(media) {
            words.insert(media.clone(), signals::utterances(app, media, 0, Us::MAX)?);
        }
        let list = &words[media];
        if list.is_empty() {
            continue;
        }
        let (a, b) = (*in_us, in_us + c.source_offset(c.duration));
        let said: Vec<&str> = list
            .iter()
            .filter(|u| u.end > a && u.start < b)
            .flat_map(|u| u.words.iter())
            // A word belongs to the clip that holds its middle.
            .filter(|w| (a..b).contains(&((w.0 + w.1) / 2)))
            .map(|w| w.2.trim())
            .collect();
        let name = c.note.as_deref().unwrap_or(&c.name);
        if section != Some(name) {
            let _ = write!(o, "{}[{}] {name}\n", if o.is_empty() { "" } else { "\n" }, at(c.start));
            (section, open) = (Some(name), false);
        }
        if said.is_empty() {
            let _ = write!(o, "{}({} s without speech)", if open { " " } else { "" }, tidy((to_secs(c.duration) * 10.0).round() / 10.0));
        } else {
            let _ = write!(o, "{}{}", if open { " | " } else { "" }, said.join(" "));
        }
        open = true;
    }
    Ok(if o.is_empty() { "no speech in this range".into() } else { format!("[second] section, then the words; | marks a cut\n{o}\n") })
}

fn reference(app: &App, a: &Args) -> Result<Json> {
    let list = |ty: &str| -> String { app.effects.specs.values().filter(|e| e.ty == ty).map(|e| format!("{} ({}){}{}\n", e.id, e.category, if e.hint.is_empty() { "" } else { ": " }, e.hint)).collect() };
    Ok(match a.s("topic") {
        "operations" => OPERATIONS.into(),
        "effects" => format!("Parameters: reference topic=ID\n{}", list("effect")).into(),
        "transitions" => format!("Parameters: reference topic=ID\n{}", list("transition")).into(),
        "sounds" => format!("Use as media \"sound:NAME\".\n{}", sfx::SOUNDS.iter().map(|(n, g, h)| format!("{n} ({g}): {h}")).collect::<Vec<_>>().join("\n")).into(),
        "fonts" => app.fonts.families().join(", ").into(),
        "text" => format!("Fields of a text style with their defaults; lengths are pixels on a 1080-line canvas. align left|center|right; reveal none|highlight|fill|words|typewriter\n{}", serde_json::to_string(&TextStyle::default())?).into(),
        id => {
            let e = app.effects.get(id).ok_or_else(|| Error::NotFound(format!("{id}; topics: operations, effects, transitions, sounds, text, fonts or an effect id")))?;
            let mut o = format!("{} ({}) {}\n", e.id, e.ty, e.hint);
            for p in &e.params {
                let range = if p.options.is_empty() { if p.max > p.min { format!(" {}..{}{}", p.min, p.max, p.unit) } else { String::new() } } else { format!(" {}", p.options.join("|")) };
                let _ = writeln!(o, "{}{range}, default {}", p.id, value(&p.default));
            }
            o.into()
        }
    })
}

/// Checks the arguments against the tool's schema and runs it.
pub fn call(app: &App, name: &str, args: Json, author: &str) -> Result<Json> {
    let t = available(author).find(|t| t.name == name).ok_or_else(|| Error::NotFound(format!("tool {name}")))?;
    let args = if args.is_null() { json!({}) } else { args };
    let sc = (t.schema)();
    llm::shape(&args, &sc, name).map_err(|e| {
        let e = e.to_string();
        Error::Invalid(format!("invalid arguments: {}", e.split_once("unexpected reply at ").map_or(e.as_str(), |x| x.1)))
    })?;
    if let Some(k) = args.as_object().and_then(|o| o.keys().find(|k| sc["properties"].get(k.as_str()).is_none())) {
        return Err(Error::Invalid(format!("{name} has no argument \"{k}\"")));
    }
    let mut v = (t.run)(app, &Args { v: args, author: author.into() })?;
    slim(&mut v);
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_ids_work_everywhere_an_id_is_expected() {
        let mut tl = Timeline::default();
        let mut c = Clip::new(Source::Solid { color: "#000000".into() }, 0, SEC);
        c.id = "abcdef012345".into();
        c.effects.push(Effect { id: "abcdeffff000".into(), ..Effect::new("blur") });
        tl.tracks[0].clips.push(c);
        let ids = Short::of(&tl);
        assert_eq!(ids.cut("abcdef012345"), "abcdef0");
        let mut op = json!({"op": "set_keyframe", "clip": "abcdef0", "target": "abcdeff.amount"});
        ids.expand(&mut op).unwrap();
        assert_eq!((op["clip"].as_str(), op["target"].as_str()), (Some("abcdef012345"), Some("abcdeffff000.amount")));
        assert!(ids.full("abcde").is_err());
        assert_eq!(ids.full("scale").unwrap(), "scale");
    }

    #[test]
    fn catalogue_is_small_and_complete() {
        let size: usize = TOOLS.iter().map(|t| t.name.len() + t.description.len() + (t.schema)().to_string().len()).sum();
        assert!(size < 19_500, "{size} characters are read at the start of every session");
        // Every operation is documented.
        for op in ["add_clip", "slip_clip", "move_effect", "close_gaps", "detach_audio", "update_marker", "update_settings", "remove_keyframe", "duplicate_clips", "move_track"] {
            assert!(OPERATIONS.contains(op), "{op}");
        }
        assert!(available("assistant").all(|t| t.name != "delete"));
        assert!(available("mcp").any(|t| t.name == "delete"));
    }

    #[test]
    fn ranges_never_clip_words() {
        assert_eq!((from(1_290_000), till(1_210_000), from(2_000_000), till(2_000_000)), ("1.2".into(), "1.3".into(), "2".into(), "2".into()));
    }
}
