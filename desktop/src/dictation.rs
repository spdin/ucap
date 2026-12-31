//! Runs ucap-helper and keeps the dictated text. The same behavior as extension/dictation.js.

use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Idle,
    Loading,
    Recording,
    Finishing,
    Error,
}

struct Run {
    child: Child,
    stdin: Option<ChildStdin>,
    events: Receiver<Option<Value>>, // None: the output ended
}

impl Drop for Run {
    fn drop(&mut self) {
        // the helper exits, and releases the microphone, when its stdin closes
        self.stdin = None;
        let _ = self.child.wait();
    }
}

pub struct Dictation {
    command: Box<dyn Fn(&str) -> Command>,
    wake: Arc<dyn Fn() + Send + Sync>,
    run: Option<Run>,
    before: String,
    committed: String,
    partial: String,
    pub state: State,
    pub message: String,
    pub timed_out: bool,
}

impl Dictation {
    /// `command` starts the helper for a language; `wake` is called from another thread when `poll` has news.
    pub fn new(command: impl Fn(&str) -> Command + 'static, wake: impl Fn() + Send + Sync + 'static) -> Dictation {
        Dictation {
            command: Box::new(command),
            wake: Arc::new(wake),
            run: None,
            before: String::new(),
            committed: String::new(),
            partial: String::new(),
            state: State::Idle,
            message: String::new(),
            timed_out: false,
        }
    }

    pub fn active(&self) -> bool {
        self.run.is_some()
    }

    pub fn text(&self) -> String {
        [&self.before, &self.committed, &self.partial].into_iter().filter(|p| !p.is_empty()).map(String::as_str).collect::<Vec<_>>().join(" ")
    }

    /// Starts recording; new text goes after what is already there.
    pub fn start(&mut self, lang: &str) {
        if self.active() {
            return;
        }
        self.before = self.text();
        self.committed.clear();
        self.partial.clear();
        self.message.clear();
        self.timed_out = false;
        let spawned = (self.command)(lang).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
        let mut child = match spawned {
            Ok(child) => child,
            Err(e) => {
                self.state = State::Error;
                self.message = format!("The dictation helper could not be started: {e}");
                return;
            }
        };
        let out = BufReader::new(child.stdout.take().unwrap());
        let (tx, events) = channel();
        let wake = self.wake.clone();
        std::thread::spawn(move || {
            for line in out.lines().map_while(Result::ok) {
                // skip a broken line
                if let Ok(v) = serde_json::from_str(&line) {
                    let _ = tx.send(Some(v));
                    wake();
                }
            }
            let _ = tx.send(None);
            wake();
        });
        self.run = Some(Run { stdin: child.stdin.take(), child, events });
        self.state = State::Loading;
    }

    /// Ends the recording; the final text is there once `active` turns false.
    pub fn stop(&mut self) {
        if let Some(run) = &mut self.run
            && self.state != State::Finishing
        {
            self.state = State::Finishing;
            if let Some(stdin) = &mut run.stdin {
                // if the helper is already gone, the end of its output reports it
                let _ = stdin.write_all(b"stop\n").and_then(|_| stdin.flush());
            }
        }
    }

    /// Takes in what the helper reported and returns the new loudness levels.
    pub fn poll(&mut self) -> Vec<f32> {
        let mut levels = Vec::new();
        while let Some(event) = self.run.as_ref().and_then(|r| r.events.try_recv().ok()) {
            let Some(e) = event else {
                self.end(State::Error, "The dictation helper stopped unexpectedly.");
                break;
            };
            let field = |k: &str| e[k].as_str().unwrap_or_default().to_string();
            match e["type"].as_str().unwrap_or_default() {
                "level" => levels.push(e["v"].as_f64().unwrap_or(0.0) as f32),
                "ready" if self.state == State::Loading => self.state = State::Recording,
                "text" => (self.committed, self.partial) = (field("final"), field("partial")),
                "done" => {
                    self.committed = field("text");
                    self.partial.clear();
                    self.timed_out = e["reason"] == "silence";
                    self.end(State::Idle, "");
                }
                "error" => self.end(State::Error, &field("message")),
                _ => {}
            }
        }
        levels
    }

    fn end(&mut self, state: State, message: &str) {
        self.run = None;
        self.state = state;
        self.message = message.into();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    const FAKE: &str = r#"echo '{"type":"level","v":0.5}'; echo '{"type":"ready"}'; echo '{"type":"text","final":"One.","partial":"tw"}'
while read -r c; do echo '{"type":"done","text":"One. Two.","reason":"stop"}'; exit; done"#;

    fn dictation(script: &'static str) -> Dictation {
        let command = move |_: &str| {
            let mut c = Command::new("bash");
            c.args(["-c", script]);
            c
        };
        Dictation::new(command, || {})
    }

    fn until(d: &mut Dictation, done: impl Fn(&Dictation) -> bool) -> Vec<f32> {
        let (t, mut levels) = (Instant::now(), Vec::new());
        while !done(d) {
            assert!(t.elapsed() < Duration::from_secs(5), "timeout in {:?}: {}", d.state, d.text());
            levels.extend(d.poll());
            std::thread::sleep(Duration::from_millis(5));
        }
        levels
    }

    #[test]
    fn stop_gives_the_final_text_and_continuing_appends() {
        let mut d = dictation(FAKE);
        d.start("id");
        assert_eq!(d.state, State::Loading);
        assert_eq!(until(&mut d, |d| d.text() == "One. tw"), [0.5]);
        assert_eq!(d.state, State::Recording);
        d.stop();
        d.stop();
        until(&mut d, |d| !d.active());
        assert_eq!((d.state, d.text().as_str()), (State::Idle, "One. Two."));
        d.start("id");
        until(&mut d, |d| d.text() == "One. Two. One. tw");
    }

    #[test]
    fn dropping_ends_the_helper() {
        let mut d = dictation(FAKE);
        d.start("id");
        let pid = d.run.as_ref().unwrap().child.id();
        drop(d);
        assert!(!std::path::Path::new(&format!("/proc/{pid}")).exists());
    }

    #[test]
    fn a_crash_keeps_the_text() {
        let mut d = dictation(r#"echo '{"type":"text","final":"Important.","partial":""}'; echo broken; kill -9 $$"#);
        d.start("id");
        until(&mut d, |d| !d.active());
        assert_eq!((d.state, d.text().as_str()), (State::Error, "Important."));
    }

    #[test]
    fn a_missing_helper_is_an_error() {
        let mut d = Dictation::new(|_| Command::new("/nonexistent/helper"), || {});
        d.start("id");
        assert_eq!(d.state, State::Error);
    }
}
