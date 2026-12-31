//! Runs the real binary on recorded audio. Needs the models: UCAP_MODELS, or the installed ones.

use serde_json::Value;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn models() -> PathBuf {
    std::env::var_os("UCAP_MODELS").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var("HOME").unwrap()).join(".local/share/ucap/models"))
}

fn data(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)
}

fn spawn(lang: &str, models: PathBuf, raw: PathBuf) -> Child {
    Command::new(env!("CARGO_BIN_EXE_ucap-helper"))
        .args(["--lang", lang, "--models"]).arg(models).arg("--raw").arg(raw)
        .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap()
}

/// Every line must be valid JSON; stdin stays open until the process ends.
fn run(lang: &str, models: PathBuf, raw: PathBuf) -> (Vec<Value>, i32) {
    let mut c = spawn(lang, models, raw);
    let _stdin = c.stdin.take();
    let mut out = String::new();
    c.stdout.take().unwrap().read_to_string(&mut out).unwrap();
    (out.lines().map(|l| serde_json::from_str(l).unwrap()).collect(), c.wait().unwrap().code().unwrap())
}

fn temp(name: &str, samples: usize) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::File::create(&p).unwrap().write_all(&vec![0u8; samples * 4]).unwrap();
    p
}

#[test]
fn mixed_indonesian_english() {
    let (ev, code) = run("id", models(), data("mixed-id.f32"));
    let done = ev.last().unwrap();
    println!("{done}");
    assert_eq!(code, 0);
    assert!(ev.iter().any(|e| e["type"] == "ready"));
    assert!(ev.iter().any(|e| e["type"] == "level" && e["v"].as_f64().unwrap() > 0.3));
    assert_eq!(done["type"], "done");
    let text = done["text"].as_str().unwrap().to_lowercase();
    for w in ["tolong", "review", "bug"] {
        assert!(text.contains(w), "{w}: {text}");
    }
}

#[test]
fn english() {
    let (ev, _) = run("en", models(), data("en.f32"));
    println!("{}", ev.last().unwrap());
    assert!(ev.last().unwrap()["text"].as_str().unwrap().to_lowercase().contains("review"));
}

#[test]
fn silence_stops_with_empty_text() {
    let (ev, code) = run("id", models(), temp("silence.f32", 20 * 16000));
    assert_eq!((code, ev.last().unwrap()["reason"].as_str().unwrap(), ev.last().unwrap()["text"].as_str().unwrap()), (0, "silence", ""));
}

#[test]
fn nothing_is_invented_after_speech() {
    let mut audio = std::fs::read(data("mixed-id.f32")).unwrap();
    audio.resize(audio.len() + 17 * 64000, 0);
    let p = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("trailing.f32");
    std::fs::write(&p, audio).unwrap();
    let (ev, _) = run("id", models(), p);
    let done = ev.last().unwrap();
    assert_eq!(done["reason"], "silence");
    assert!(done["text"].as_str().unwrap().ends_with("logic-nya."), "{done}");
}

#[test]
fn missing_model_reports_error() {
    let (ev, code) = run("id", PathBuf::from("/nonexistent"), temp("short.f32", 1600));
    assert_eq!((code, ev.last().unwrap()["type"].as_str().unwrap()), (1, "error"));
}

#[test]
fn closed_stdin_ends_the_process() {
    // a FIFO nobody writes to stands in for an endless recording
    let fifo = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("endless.fifo");
    let _ = std::fs::remove_file(&fifo);
    assert!(Command::new("mkfifo").arg(&fifo).status().unwrap().success());
    let hold = std::fs::OpenOptions::new().read(true).write(true).open(&fifo).unwrap();
    let mut c = spawn("id", models(), fifo);
    std::thread::sleep(Duration::from_millis(500));
    assert!(c.try_wait().unwrap().is_none(), "exited early");
    drop(c.stdin.take());
    let t = Instant::now();
    while c.try_wait().unwrap().is_none() {
        assert!(t.elapsed() < Duration::from_secs(2), "still running");
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(hold);
}
