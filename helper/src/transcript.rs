//! Text and silence bookkeeping, free of audio and process concerns.

use tinyasr::{Event, Word};

/// Rebuilds the text of a session from TinyASR's events.
#[derive(Default)]
pub struct Transcript {
    pub committed: String,
    pub partial: String,
}

/// Remembers which blocks of the recording held speech.
///
/// The model can invent a phrase ("Terima kasih.") from pure silence, so a word counts only if speech was heard
/// around its time.
pub struct Speech {
    block: usize,
    voiced: Vec<bool>,
}

impl Speech {
    const MARGIN: f32 = 0.5;

    pub fn new(block: usize) -> Speech {
        Speech { block, voiced: Vec::new() }
    }

    pub fn push(&mut self, voiced: bool) {
        self.voiced.push(voiced);
    }

    pub fn covers(&self, w: &Word) -> bool {
        let at = |t: f32| (t.max(0.0) * tinyasr::SAMPLE_RATE as f32) as usize / self.block;
        let (a, b) = (at(w.start - Self::MARGIN), at(w.end + Self::MARGIN) + 1);
        self.voiced.iter().take(b).skip(a).any(|v| *v)
    }
}

fn append(out: &mut String, words: &[Word], speech: &Speech) {
    for w in words.iter().filter(|w| speech.covers(w)) {
        if !out.is_empty() && !w.join {
            out.push(' ');
        }
        out.push_str(&w.text);
    }
}

impl Transcript {
    /// Applies the events and tells whether the visible text changed.
    pub fn apply(&mut self, events: &[Event], speech: &Speech) -> bool {
        let before = (self.committed.len(), self.partial.clone());
        for e in events {
            match e {
                Event::Commit(words) => append(&mut self.committed, words, speech),
                Event::Replace(words) => {
                    self.committed.clear();
                    append(&mut self.committed, words, speech);
                }
                Event::Partial { open, tail } => {
                    self.partial.clear();
                    append(&mut self.partial, open, speech);
                    append(&mut self.partial, tail, speech);
                }
                Event::Eou { .. } => {}
            }
        }
        before != (self.committed.len(), self.partial.clone())
    }
}

/// Counts samples since speech was last heard.
pub struct Silence {
    limit: usize,
    quiet: usize,
}

impl Silence {
    pub fn new(limit: usize) -> Silence {
        Silence { limit, quiet: 0 }
    }

    /// Returns true once the silence has lasted `limit` samples.
    pub fn push(&mut self, samples: usize, voiced: bool) -> bool {
        self.quiet = if voiced { 0 } else { self.quiet + samples };
        self.quiet >= self.limit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(text: &str, join: bool) -> Word {
        Word { text: text.into(), start: 0.0, end: 0.0, join }
    }

    fn all() -> Speech {
        let mut s = Speech::new(512);
        (0..200).for_each(|_| s.push(true));
        s
    }

    #[test]
    fn words_in_silence_are_dropped() {
        // one second of speech, then silence
        let mut s = Speech::new(16000);
        [true, false, false, false, false].into_iter().for_each(|v| s.push(v));
        let at = |text: &str, start, end| Word { text: text.into(), start, end, join: false };
        let mut t = Transcript::default();
        t.apply(&[Event::Commit(vec![at("Halo.", 0.2, 0.8), at("Terima", 3.0, 3.3), at("kasih.", 3.3, 3.6)])], &s);
        assert_eq!(t.committed, "Halo.");
    }

    #[test]
    fn commit_appends_and_partial_replaces() {
        let mut t = Transcript::default();
        assert!(t.apply(&[Event::Commit(vec![w("Halo", false), w("dunia.", false)])], &all()));
        assert!(t.apply(&[Event::Partial { open: vec![w("apa", false)], tail: vec![w("ka", false)] }], &all()));
        assert_eq!((t.committed.as_str(), t.partial.as_str()), ("Halo dunia.", "apa ka"));
        assert!(t.apply(&[Event::Partial { open: vec![w("Apa", false), w("kabar?", false)], tail: vec![] }], &all()));
        assert_eq!(t.partial, "Apa kabar?");
        assert!(t.apply(&[Event::Commit(vec![w("Apa", false), w("kabar?", false)]), Event::Partial { open: vec![], tail: vec![] }], &all()));
        assert_eq!((t.committed.as_str(), t.partial.as_str()), ("Halo dunia. Apa kabar?", ""));
        assert!(!t.apply(&[Event::Eou { at: 1.0, p: 0.9 }], &all()));
    }

    #[test]
    fn joined_words_have_no_space() {
        let mut t = Transcript::default();
        t.apply(&[Event::Commit(vec![w("a", false), w("b", true)])], &all());
        assert_eq!(t.committed, "ab");
    }

    #[test]
    fn silence_limit_resets_on_speech() {
        let mut s = Silence::new(15 * 16000);
        for _ in 0..14 {
            assert!(!s.push(16000, false));
        }
        assert!(!s.push(16000, true));
        for _ in 0..14 {
            assert!(!s.push(16000, false));
        }
        assert!(s.push(16000, false));
    }
}
