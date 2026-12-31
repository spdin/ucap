//! Records the microphone, recognizes speech with TinyASR, reports as JSON lines on stdout. See ../docs/protocol.md.

mod mic;
#[cfg_attr(target_os = "linux", allow(dead_code))]
mod resample;
mod transcript;

use mic::Microphone;
use serde_json::{Value, json};
use std::fs::File;
use std::io::{BufRead, Read, Write};
use std::path::PathBuf;
use std::process::exit;
use std::sync::mpsc::{Sender, channel};
use std::thread;
use tinyasr::{Models, Options, Session, VadState};
use transcript::{Silence, Speech, Transcript};

const RATE: usize = tinyasr::SAMPLE_RATE as usize;
const LEVEL_SAMPLES: usize = RATE / 20;
const VAD_SAMPLES: usize = 512;
const SILENCE_SECONDS: usize = 15;
const THREADS: usize = 4;

static MICROPHONE: Microphone = Microphone::new();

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

/// Reports the outcome and exits. Holding stdout keeps the audio thread from adding a line after the last one.
fn finish(v: Value, code: i32) -> ! {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{v}").and_then(|_| out.flush());
    exit(code)
}

fn fail(message: String) -> ! {
    MICROPHONE.stop();
    finish(json!({"type": "error", "message": message}), 1)
}

/// Loudness of a block on a 0..1 scale: -60 dBFS and below is 0, full scale is 1.
fn level(x: &[f32]) -> f32 {
    let rms = (x.iter().map(|s| s * s).sum::<f32>() / x.len().max(1) as f32).sqrt();
    ((20.0 * rms.max(1e-6).log10() + 60.0) / 60.0).clamp(0.0, 1.0)
}

/// Cuts audio into blocks, reports their loudness and queues them. Runs beside the recognizer, so speech during model
/// loading is kept.
pub struct Blocks {
    buf: Vec<f32>,
    tx: Sender<Msg>,
}

impl Blocks {
    fn push(&mut self, x: &[f32]) {
        self.buf.extend_from_slice(x);
        while self.buf.len() >= LEVEL_SAMPLES {
            let rest = self.buf.split_off(LEVEL_SAMPLES);
            self.send(rest);
        }
    }

    fn send(&mut self, rest: Vec<f32>) {
        let block = std::mem::replace(&mut self.buf, rest);
        emit(json!({"type": "level", "v": level(&block)}));
        let _ = self.tx.send(Msg::Audio(block));
    }

    fn end(mut self) {
        if !self.buf.is_empty() {
            self.send(Vec::new());
        }
        let _ = self.tx.send(Msg::AudioEnd);
    }

    /// Takes f32le samples until the source ends.
    fn read(mut self, mut src: impl Read) {
        let mut bytes = Vec::new();
        let mut chunk = [0u8; LEVEL_SAMPLES * 4];
        while let Ok(n @ 1..) = src.read(&mut chunk) {
            bytes.extend_from_slice(&chunk[..n]);
            let whole = bytes.len() / 4 * 4;
            let x: Vec<f32> = bytes.drain(..whole).as_slice().chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
            self.push(&x);
        }
        self.end();
    }
}

fn read_commands(tx: Sender<Msg>) {
    for line in std::io::stdin().lock().lines() {
        match line {
            Ok(l) if l.trim() == "stop" => {
                let _ = tx.send(Msg::Stop);
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    MICROPHONE.stop();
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
    let a = args().unwrap_or_else(|e| fail(e));
    let pack = match a.lang.as_str() {
        "id" => "id-ms.tzf",
        "en" => "en-ru-uk.tzf",
        l => fail(format!("Unsupported language: {l}")),
    };

    let (tx, rx) = channel();
    let blocks = Blocks { buf: Vec::new(), tx: tx.clone() };
    match &a.raw {
        Some(p) => {
            let f = File::open(p).unwrap_or_else(|e| fail(format!("{}: {e}", p.display())));
            thread::spawn(move || blocks.read(f));
        }
        None => MICROPHONE.start(blocks),
    }
    thread::spawn(move || read_commands(tx));

    let mut models = Models::load_file(a.models.join(pack), a.models.join("silero_vad.onnx"))
        .unwrap_or_else(|e| fail(format!("The model could not be loaded: {e}")));
    models.set_threads(THREADS);
    let clock = std::time::Instant::now();
    let opt = Options { clock: Some(Box::new(move || clock.elapsed().as_secs_f64())), low_cpu: true, ..Default::default() };
    let mut session = Session::new(&models, &a.lang, opt).unwrap_or_else(|e| fail(e));
    emit(json!({"type": "ready"}));

    let mut text = Transcript::default();
    let mut silence = Silence::new(SILENCE_SECONDS * RATE);
    let (vad, mut vad_state, mut vad_buf) = (load_vad(&a.models), VadState::new(), Vec::new());
    let (mut heard_any, mut muted) = (false, true);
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
                    muted &= x.iter().all(|s| *s == 0.0);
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

    MICROPHONE.stop();
    if reason == "end" && a.raw.is_none() && !heard_any {
        fail("The microphone sent no sound. Check the input in your sound settings.".into());
    }
    // a real microphone always has some noise; exact zeros mean the system holds the sound back
    if reason == "silence" && a.raw.is_none() && muted {
        fail("The microphone is silent. Check that it is not muted and that Ucap may use it.".into());
    }
    text.apply(&session.finish(), &speech);
    finish(json!({"type": "done", "text": text.committed, "reason": reason}), 0)
}

fn load_vad(dir: &std::path::Path) -> tinyasr::Vad {
    let bytes = std::fs::read(dir.join("silero_vad.onnx")).unwrap_or_else(|e| fail(format!("silero_vad.onnx: {e}")));
    tinyasr::Vad::from_onnx(&bytes).unwrap_or_else(|e| fail(e.into()))
}
