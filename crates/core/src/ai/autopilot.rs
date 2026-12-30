//! The whole workflow in one job: recording in, finished videos out.

use super::{analyze, build, planner, style};
use crate::app::App;
use crate::error::{Error, Result};
use crate::jobs::{self, Ctx, Job, New};
use crate::{media, publish, youtube};
use crate::render::export::{self, ExportSettings};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Request {
    /// A recording in the library, or `url` to download first.
    pub media: String,
    pub url: String,
    /// Used when `url` cannot be downloaded.
    pub alt: String,
    /// Name for the downloaded recording.
    pub title: String,
    pub count: usize,
    pub minutes: f64,
    pub brief: String,
    pub style: String,
    /// Null stops after creating the projects.
    pub export: Option<ExportSettings>,
    /// Write title, description and covers.
    pub package: bool,
    /// Hand the finished videos to a connected channel.
    pub publish: Option<youtube::Plan>,
}

impl Default for Request {
    fn default() -> Self {
        Request { media: String::new(), url: String::new(), alt: String::new(), title: String::new(), count: 3, minutes: 0.0, brief: String::new(), style: String::new(), export: Some(Default::default()), package: true, publish: None }
    }
}

/// Progress that survives a restart of the application.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct State {
    media: String,
    concepts: Vec<String>,
    projects: BTreeMap<String, String>,
    exports: BTreeMap<String, Json>,
    packages: Vec<String>,
    publications: BTreeMap<String, String>,
    problems: Vec<String>,
}

pub fn enqueue(app: &App, r: &Request) -> Result<Job> {
    super::worker::python(app)?;
    style::get(app, &r.style)?;
    if !(1..=12).contains(&r.count) {
        return Err(Error::invalid("choose between 1 and 12 videos"));
    }
    let name = if r.media.is_empty() {
        media::check_url(&r.url)?;
        r.url.clone()
    } else {
        media::get(app, &r.media)?.name
    };
    jobs::enqueue(app, New { kind: "autopilot", title: format!("Autopilot · {name}"), payload: serde_json::to_value(r)?, media: Some(&r.media).filter(|m| !m.is_empty()).map(|m| m.as_str()), project: None })
}

pub fn run(ctx: &Ctx) -> Result<Json> {
    let app = &ctx.app;
    let req: Request = ctx.payload()?;
    let parent = Some(ctx.job.id.clone());
    let mut st: State = ctx.job.result.clone().and_then(|r| serde_json::from_value(r).ok()).unwrap_or_default();
    let save = |s: &State| app.db.exec("UPDATE jobs SET result=?2 WHERE id=?1", (&ctx.job.id, serde_json::to_string(s)?));
    if st.media.is_empty() {
        st.media = if req.media.is_empty() {
            let get = |u: &str| jobs::wait(ctx, &media::download(app, u, "vod", "")?.id, 0.0, 0.1);
            let r = match get(&req.url) {
                Err(e) if !req.alt.is_empty() && !matches!(e, Error::Cancelled) => get(&req.alt).map_err(|b| Error::Invalid(format!("{e}; {b}")))?,
                r => r?,
            };
            let id = r["media"].as_str().unwrap_or_default().to_string();
            if !req.title.is_empty() {
                media::rename(app, &id, &req.title)?;
            }
            id
        } else {
            req.media.clone()
        };
        save(&st)?;
    }
    if analyze::status(app, &st.media)?.state != "done" {
        let j = analyze::enqueue(app, &st.media, parent.as_deref(), false)?;
        jobs::wait(ctx, &j.id, 0.1, 0.55)?;
    }
    if st.concepts.is_empty() {
        let j = planner::enqueue(app, &planner::Request { media: st.media.clone(), count: req.count, minutes: req.minutes, brief: req.brief.clone(), style: req.style.clone(), parent: parent.clone() })?;
        let r = jobs::wait(ctx, &j.id, 0.55, 0.6)?;
        st.concepts = serde_json::from_value(r["concepts"].clone())?;
        save(&st)?;
    }
    let n = st.concepts.len().max(1) as f64;
    for (i, c) in st.concepts.clone().into_iter().enumerate() {
        let at = |x: f64| 0.6 + 0.4 * (i as f64 + x) / n;
        // One video that cannot be finished must not cost the others.
        let one = |st: &mut State| -> Result<()> {
            if !st.projects.contains_key(&c) {
                let j = build::enqueue(app, &build::Request { concept: c.clone(), style: req.style.clone(), parent: parent.clone(), ..Default::default() })?;
                let r = jobs::wait(ctx, &j.id, at(0.0), at(0.4))?;
                st.projects.insert(c.clone(), r["project"].as_str().unwrap_or_default().into());
                save(st)?;
            }
            if let (Some(s), false) = (&req.export, st.exports.contains_key(&c)) {
                let p = st.projects[&c].clone();
                let j = export::enqueue(app, &p, s, parent.as_deref())?;
                let mut r = jobs::wait(ctx, &j.id, at(0.4), at(0.9))?;
                // Quality control: repair what the check of the finished file found, then render again.
                if r["report"]["passed"] == false && !build::repair(app, &p)?.is_empty() {
                    let j = export::enqueue(app, &p, s, parent.as_deref())?;
                    r = jobs::wait(ctx, &j.id, at(0.9), at(1.0))?;
                }
                st.exports.insert(c.clone(), json!({"path": r["path"], "passed": r["report"]["passed"], "issues": r["report"]["issues"]}));
                save(st)?;
            }
            let p = st.projects[&c].clone();
            if req.package && !st.packages.contains(&c) && super::llm::provider(&app.settings()).is_some() {
                let j = publish::enqueue(app, &p, "")?;
                jobs::wait(ctx, &j.id, at(0.95), at(1.0))?;
                st.packages.push(c.clone());
                save(st)?;
            }
            if let (Some(plan), false) = (&req.publish, st.publications.contains_key(&c)) {
                // Nothing leaves the computer unseen when the check found a real problem.
                let passed = st.exports.get(&c).is_none_or(|e| e["passed"] != false);
                let plan = youtube::Plan { review: plan.review || !passed || !st.packages.contains(&c), ..plan.clone() };
                st.publications.insert(c.clone(), youtube::publish(app, &p, &plan)?.id);
                save(st)?;
            }
            Ok(())
        };
        match one(&mut st) {
            Ok(()) => {}
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(e) => st.problems.push(e.to_string()),
        }
    }
    if st.projects.is_empty() {
        return Err(Error::Invalid(st.problems.join("; ")));
    }
    Ok(serde_json::to_value(&st)?)
}
