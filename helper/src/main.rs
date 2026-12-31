//! Records the microphone, recognizes speech with TinyASR, reports as JSON lines on stdout. See ../docs/protocol.md.

mod transcript;

use serde_json::{Value, json};
use std::fs::File;
use std::io::{BufRead, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio, exit};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use tinyasr::{Models, Options, Session, VadState};
use transcript::{Silence, Speech, Transcript};

const RATE: usize = tinyasr::SAMPLE_RATE as usize;
const LEVEL_SAMPLES: usize = RATE / 20;
const VAD_SAMPLES: usize = 512;
const SILENCE_SECONDS: usize = 15;
const THREADS: usize = 4;

type Recorder = Arc<Mutex<Option<Child>>>;

enum Msg {
    Audio(Vec<f32>),
    AudioEnd,
    Stop,
}

fn emit(v: Value) {
    let mut out = std::io::stdout().lock();
    // a closed pipe means the extension is gone
    if writeln!(out, "{v}").and_then(|_| out.flush()).is_err() {
        exit(0);
    }
}

fn stop_recorder(rec: &Recorder) {
    if let Some(mut child) = rec.lock().unwrap().take() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

fn fail(rec: &Recorder, message: String) -> ! {
    stop_recorder(rec);
    emit(json!({"type": "error", "message": message}));
    exit(1)
}

/// Loudness of a block on a 0..1 scale: -60 dBFS and below is 0, full scale is 1.
fn level(x: &[f32]) -> f32 {
    let rms = (x.iter().map(|s| s * s).sum::<f32>() / x.len().max(1) as f32).sqrt();
    ((20.0 * rms.max(1e-6).log10() + 60.0) / 60.0).clamp(0.0, 1.0)
}

/// Reads audio on its own thread, so speech during model loading is queued instead of lost.
fn read_audio(mut src: impl Read, tx: Sender<Msg>) {
    let mut buf = [0u8; LEVEL_SAMPLES * 4];
    loop {
        let mut n = 0;
        while n < buf.len() {
            match src.read(&mut buf[n..]) {
                Ok(0) | Err(_) => break,
                Ok(k) => n += k,
            }
        }
        let x: Vec<f32> = buf[..n].chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        if !x.is_empty() {
            emit(json!({"type": "level", "v": level(&x)}));
            if tx.send(Msg::Audio(x)).is_err() {
                return;
            }
        }
        if n < buf.len() {
            let _ = tx.send(Msg::AudioEnd);
            return;
        }
    }
}

fn read_commands(tx: Sender<Msg>, rec: Recorder) {
    for line in std::io::stdin().lock().lines() {
        match line {
            Ok(l) if l.trim() == "stop" => {
                let _ = tx.send(Msg::Stop);
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    stop_recorder(&rec);
    exit(0)
}

struct Args {
    lang: String,
    models: PathBuf,
    raw: Option<PathBuf>,
}

fn args() -> Result<Args, String> {
    let (mut lang, mut models, mut raw) = ("id".to_string(), None, None);
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        let v = it.next().ok_or_else(|| format!("{a}: missing value"))?;
        match a.as_str() {
            "--lang" => lang = v,
            "--models" => models = Some(PathBuf::from(v)),
            "--raw" => raw = Some(PathBuf::from(v)),
            _ => return Err(format!("unknown argument: {a}")),
        }
    }
    Ok(Args { lang, models: models.ok_or("--models is required")?, raw })
}

fn main() {
    let rec: Recorder = Arc::default();
    let a = args().unwrap_or_else(|e| fail(&rec, e));
    let pack = match a.lang.as_str() {
        "id" => "id-ms.tzf",
        "en" => "en-ru-uk.tzf",
        l => fail(&rec, format!("Unsupported language: {l}")),
    };

    let (tx, rx) = channel();
    match &a.raw {
        Some(p) => {
            let f = File::open(p).unwrap_or_else(|e| fail(&rec, format!("{}: {e}", p.display())));
            let tx = tx.clone();
            thread::spawn(move || read_audio(f, tx));
        }
        None => {
            let mut child = Command::new("pw-record")
                .args(["--rate", "16000", "--channels", "1", "--format", "f32", "--latency", "50ms", "--media-role", "Communication", "-"])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap_or_else(|e| fail(&rec, format!("The microphone could not be opened: {e}")));
            let out = child.stdout.take().unwrap();
            *rec.lock().unwrap() = Some(child);
            let tx = tx.clone();
            thread::spawn(move || read_audio(out, tx));
        }
    }
    {
        let rec = rec.clone();
        thread::spawn(move || read_commands(tx, rec));
    }

    let mut models = Models::load_file(a.models.join(pack), a.models.join("silero_vad.onnx"))
        .unwrap_or_else(|e| fail(&rec, format!("The model could not be loaded: {e}")));
    models.set_threads(THREADS);
    let clock = std::time::Instant::now();
    let opt = Options { clock: Some(Box::new(move || clock.elapsed().as_secs_f64())), low_cpu: true, ..Default::default() };
    let mut session = Session::new(&models, &a.lang, opt).unwrap_or_else(|e| fail(&rec, e));
    emit(json!({"type": "ready"}));

    let mut text = Transcript::default();
    let mut silence = Silence::new(SILENCE_SECONDS * RATE);
    let (vad, mut vad_state, mut vad_buf) = (load_vad(&a.models, &rec), VadState::new(), Vec::new());
    let mut heard_any = false;
    let mut speech = Speech::new(VAD_SAMPLES);

    let reason = 'run: loop {
        let mut batch = Vec::new();
        let mut ended = None;
        // take everything queued, so a slow moment is caught up in one push
        let first = rx.recv().unwrap_or(Msg::AudioEnd);
        for m in std::iter::once(first).chain(rx.try_iter()) {
            match m {
                Msg::Audio(x) => {
                    heard_any = true;
                    batch.extend(x);
                }
                Msg::AudioEnd => ended = ended.or(Some("end")),
                Msg::Stop => {
                    ended = Some("stop");
                    break;
                }
            }
        }
        let mut quiet_too_long = false;
        vad_buf.extend_from_slice(&batch);
        let whole = vad_buf.len() / VAD_SAMPLES * VAD_SAMPLES;
        for c in vad_buf[..whole].chunks_exact(VAD_SAMPLES) {
            let p = vad.chunk(&mut vad_state, c);
            // lenient for keeping words, strict for keeping the microphone open
            speech.push(p > 0.3);
            let voiced = p > 0.5;
            quiet_too_long |= silence.push(VAD_SAMPLES, voiced);
        }
        vad_buf.drain(..whole);

        if text.apply(&session.push(&batch), &speech) {
            emit(json!({"type": "text", "final": text.committed, "partial": text.partial}));
        }
        if ended == Some("stop") {
            break 'run "stop";
        }
        if quiet_too_long {
            break 'run "silence";
        }
        if let Some(r) = ended {
            break 'run r;
        }
    };

    stop_recorder(&rec);
    if reason == "end" && a.raw.is_none() && !heard_any {
        fail(&rec, "The microphone sent no sound. Check the input in Settings > Sound.".into());
    }
    text.apply(&session.finish(), &speech);
    emit(json!({"type": "done", "text": text.committed, "reason": reason}));
    // skip destructors: the stdin thread is still blocked on a read
    exit(0)
}

fn load_vad(dir: &std::path::Path, rec: &Recorder) -> tinyasr::Vad {
    let bytes = std::fs::read(dir.join("silero_vad.onnx")).unwrap_or_else(|e| fail(rec, format!("silero_vad.onnx: {e}")));
    tinyasr::Vad::from_onnx(&bytes).unwrap_or_else(|e| fail(rec, e.into()))
}
