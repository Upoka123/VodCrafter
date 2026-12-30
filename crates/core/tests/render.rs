//! End-to-end checks with small generated media: import, edit, render, inspect the result.

use std::path::{Path, PathBuf};
use std::process::Command;
use vodcrafter_core::render::export::{self, ExportSettings};
use vodcrafter_core::timeline::ops::{Collision, Op, Edge};
use vodcrafter_core::timeline::*;
use vodcrafter_core::{App, jobs, media, paths::Paths, project};

pub struct Fixture {
    pub app: App,
    pub dir: PathBuf,
    _rt: tokio::runtime::Runtime,
}

pub fn fixture(name: &str) -> Fixture {
    let dir = std::env::temp_dir().join(format!("vodcrafter-test-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let app = App::open(Paths::at(dir.join("lib")).unwrap(), rt.handle().clone()).unwrap();
    jobs::start(&app);
    Fixture { app, dir, _rt: rt }
}

/// Ten seconds: second n has luma-distinct colour n and a tone that is only audible in even seconds.
fn sample(dir: &Path) -> PathBuf {
    let out = dir.join("sample.mp4");
    let colours = ["red", "lime", "blue", "yellow", "magenta", "cyan", "white", "gray", "orange", "purple"];
    let inputs: Vec<String> = colours.iter().flat_map(|c| ["-f".into(), "lavfi".into(), "-i".into(), format!("color={c}:s=640x360:r=30:d=1")]).collect();
    let concat: String = (0..10).map(|i| format!("[{i}:v]")).collect::<String>() + "concat=n=10:v=1:a=0,format=yuv420p[v]";
    let ok = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(inputs)
        .args(["-f", "lavfi", "-i", "sine=440:r=48000:d=10,volume='if(eq(mod(floor(t),2),0),1,0)':eval=frame"])
        .args(["-filter_complex", &concat, "-map", "[v]", "-map", "10:a", "-c:v", "libx264", "-g", "250", "-c:a", "aac"])
        .arg(&out)
        .status()
        .unwrap()
        .success();
    assert!(ok);
    out
}

fn wait(app: &App, id: &str) -> serde_json::Value {
    for _ in 0..1200 {
        let j = jobs::get(app, id).unwrap();
        match j.status.as_str() {
            "done" => return j.result.unwrap(),
            "failed" | "cancelled" => panic!("job {}: {:?}", j.kind, j.error),
            _ => std::thread::sleep(std::time::Duration::from_millis(100)),
        }
    }
    panic!("timeout");
}

/// Average colour of a small patch of a frame.
fn colour(file: &str, t: f64, x: u32, y: u32) -> [i32; 3] {
    let o = Command::new("ffmpeg")
        .args(["-loglevel", "error", "-ss", &t.to_string(), "-i", file, "-frames:v", "1", "-vf", &format!("crop=8:8:{x}:{y},scale=1:1:flags=area,format=rgb24"), "-f", "rawvideo", "-"])
        .output()
        .unwrap();
    [o.stdout[0] as i32, o.stdout[1] as i32, o.stdout[2] as i32]
}
fn near(a: [i32; 3], b: [i32; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 24)
}

#[test]
fn edits_render_to_the_expected_pictures_and_sound() {
    let f = fixture("render");
    let app = &f.app;
    let m = media::import(app, &sample(&f.dir), "asset", None).unwrap();
    assert_eq!(m.probe.video.as_ref().unwrap().width, 640);
    let tl = Timeline { width: 1280, height: 720, fps_num: 30, ..Default::default() };
    let p = project::create(app, "Test: a/b", tl, None, None).unwrap();
    let clip = |at: f64, from: f64, d: f64| Clip::new(Source::Media { media: m.id.clone(), in_us: secs(from), audio_stream: 0 }, secs(at), secs(d));
    let mut text = Clip::new(Source::Text { text: "HELLO".into(), style: TextStyle { size: 200.0, ..Default::default() }, words: vec![] }, secs(0.5), secs(1.0));
    text.set("y", -0.3);
    let mut pip = clip(3.0, 6.0, 1.0);
    pip.set("scale", 0.25).set("x", 0.375).set("y", -0.375);
    let ops = vec![
        Op::AddClip { track: None, clip: clip(0.0, 4.2, 1.5), collision: Collision::NewTrack }, // magenta .8s then cyan
        Op::AddClip { track: None, clip: clip(1.5, 2.0, 1.5), collision: Collision::NewTrack }, // blue, then yellow at 2.5
        Op::AddClip { track: None, clip: clip(3.0, 0.0, 2.0), collision: Collision::NewTrack }, // red, lime
        Op::AddClip { track: None, clip: text, collision: Collision::NewTrack },
        Op::AddClip { track: None, clip: pip, collision: Collision::NewTrack },
    ];
    let e = project::edit(app, &p.id, "build", "test", &ops).unwrap();
    let last = e.created[2].clone();
    let e = project::edit(app, &p.id, "invert", "test", &[
        Op::AddEffect { clips: vec![last.clone()], kind: "invert".into(), params: Default::default(), index: None },
        Op::SetTransition { clip: e.created[1].clone(), edge: Edge::Start, kind: Some("crossfade".into()), duration: secs(0.4), params: Default::default() },
    ]).unwrap();
    assert_eq!(e.timeline.duration(), secs(5.0));

    let job = export::enqueue(app, &p.id, &ExportSettings { encoder: "cpu".into(), ..Default::default() }, None).unwrap();
    let r = wait(app, &job.id);
    let file = r["path"].as_str().unwrap();
    assert!(r["report"]["passed"].as_bool().unwrap(), "{r}");
    let at = |t: f64, x: u32, y: u32| colour(file, t, x, y);
    assert!(near(at(0.3, 100, 600), [255, 0, 255]), "{:?}", at(0.3, 100, 600));
    assert!(near(at(0.75, 100, 600), [255, 0, 255]) && near(at(0.9, 100, 600), [0, 255, 255]), "cut inside a clip is frame accurate");
    assert!(near(at(2.2, 100, 600), [0, 0, 255]));
    assert!(near(at(2.6, 100, 600), [255, 255, 0]));
    let mid = at(1.7, 100, 600);
    assert!(mid[1] > 60 && mid[1] < 200, "crossfade is half way: {mid:?}");
    assert!(near(at(3.4, 100, 600), [0, 255, 255]), "inverted red: {:?}", at(3.4, 100, 600));
    assert!(near(at(3.4, 1100, 80), [255, 255, 255]), "picture in picture: {:?}", at(3.4, 1100, 80));

    // The tone plays for seconds 4 and 2 and 0 of the source: 0–0.8, 1.5–2.5, 3–4 on the timeline.
    let log = app.ff().unwrap().log_output(&["-i", file, "-af", "silencedetect=n=-40dB:d=0.3", "-f", "null", "-"]).unwrap();
    let starts: Vec<f64> = log.lines().filter_map(|l| l.split("silence_start: ").nth(1)?.trim().parse().ok()).collect();
    assert!(starts.iter().any(|s| (s - 0.8).abs() < 0.06) && starts.iter().any(|s| (s - 2.5).abs() < 0.06), "{starts:?}");

    // Undo walks back through both edits, redo returns.
    assert!(project::undo(app, &p.id, false).unwrap().timeline.clip(&last).unwrap().effects.is_empty());
    assert_eq!(project::undo(app, &p.id, false).unwrap().timeline.duration(), 0);
    assert!(project::undo(app, &p.id, false).is_err());
    project::undo(app, &p.id, true).unwrap();
    let png = export::still(app, &e.timeline, secs(1.0), 360).unwrap();
    assert_eq!(&png[1..4], b"PNG");
    std::fs::write(f.dir.join("still.png"), png).unwrap();
}
