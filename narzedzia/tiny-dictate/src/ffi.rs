//! Cienka nakładka na tinyasr: wczytanie modeli z plików, transkrypcja wsadowa (String)
//! oraz sesja strumieniowa zamieniana na zdarzenia tekstu (Commit / Replace / Partial).

use std::fs;
use std::path::Path;
use tinyasr::{Event, Models as Engine, Options, Session as EngineSession, Transcription, Word};

/// Zdarzenie podglądu na żywo: potwierdzony kawałek tekstu albo para (otwarty, ogon).
pub enum StreamEvent {
    Commit(String),
    Replace(String),
    Partial { open: String, tail: String },
}

/// Dokleja słowa do tekstu wynikowego:
/// - token nowej linii daje akapit `\n\n` (pojedynczy `\n`, gdy tekst już kończy się nową linią);
///   kolejne tokeny nowej linii pod rząd są ignorowane,
/// - słowo z `join == false` dostaje spację z przodu, jeśli tekst już się zaczął i nie kończy się nową linią,
/// - słowo zaczynające się od `\n` nie dostaje spacji przed sobą.
fn append_words(out: &mut String, words: &[Word], started: &mut bool) {
    for w in words {
        let is_break = w.text == "\n" || w.text == "\n\n";
        if is_break {
            if out.ends_with("\n\n") {
                continue;
            }
            out.push_str(if out.ends_with('\n') { "\n" } else { "\n\n" });
            continue;
        }
        let need_space = *started && !w.join && !out.ends_with('\n') && !w.text.starts_with('\n');
        if need_space {
            out.push(' ');
        }
        out.push_str(&w.text);
        *started = true;
    }
}

/// Skleja słowa w tekst (spacje wg `Word::join`, akapity jako "\n\n").
pub fn format_words(words: &[Word], need_leading_space: bool) -> String {
    let mut text = String::new();
    let mut started = need_leading_space;
    append_words(&mut text, words, &mut started);
    text
}

fn require_file(label: &str, path: &str) -> anyhow::Result<()> {
    fs::metadata(path)
        .map(|_| ())
        .map_err(|e| anyhow::anyhow!("Nie udało się odczytać pliku {} {}: {}", label, path, e))
}

pub struct Models {
    engine: Engine,
}

impl Models {
    /// Wczytuje modele strumieniowo z plików (surowy .tzf nie leży w RAM obok sparsowanego modelu).
    pub fn load(
        asr_path: &str,
        vad_path: &str,
        para_path: Option<&str>,
        threads: usize,
    ) -> anyhow::Result<Self> {
        require_file("z modelem", asr_path)?;
        require_file("VAD", vad_path)?;
        let mut engine = Engine::load_file(asr_path, vad_path)
            .map_err(|e| anyhow::anyhow!("Nie udało się wczytać tinyasr: {}", e))?;
        if let Some(para) = para_path {
            require_file("tinypar", para)?;
            engine
                .set_para_file(Some(Path::new(para)))
                .map_err(|e| anyhow::anyhow!("Błąd inicjalizacji modelu tinypar: {}", e))?;
        }
        engine.set_threads(threads);
        Ok(Self { engine })
    }

    /// Sesja podglądu na żywo (strumień zdarzeń tekstu).
    pub fn new_session<'a>(&'a self, lang: &str, beam: usize, low_cpu: bool) -> Result<Session<'a>, String> {
        let mut opts = Options::default();
        opts.beam = beam.max(1);
        opts.low_cpu = low_cpu;
        let engine = EngineSession::new(&self.engine, lang, opts)?;
        Ok(Session {
            engine,
            committed: false,
        })
    }

    /// Pełnokontekstowa transkrypcja całego nagrania (batch po stopie).
    pub fn transcribe_pcm(&self, pcm: &[f32], lang: &str, beam: usize) -> Result<String, String> {
        let mut run = Transcription::new(&self.engine, lang, beam.max(1))?;
        run.push(pcm);
        run.finish();
        let mut text = String::new();
        let mut started = false;
        for piece in run {
            append_words(&mut text, &piece, &mut started);
        }
        Ok(text)
    }
}

/// Sesja strumieniowa ubrana w zdarzenia tekstowe (patrz [`StreamEvent`]).
pub struct Session<'a> {
    engine: EngineSession<'a>,
    /// Czy w tej sesji padło już jakieś słowo (decyduje o wiodącej spacji).
    committed: bool,
}

impl<'a> Session<'a> {
    pub fn push(&mut self, pcm: &[f32]) -> Vec<StreamEvent> {
        let raw = self.engine.push(pcm);
        self.translate(raw)
    }

    pub fn finish(&mut self) -> Vec<StreamEvent> {
        let raw = self.engine.finish();
        self.translate(raw)
    }

    fn translate(&mut self, events: Vec<Event>) -> Vec<StreamEvent> {
        let mut output = Vec::with_capacity(events.len());
        for event in events {
            match event {
                Event::Commit(words) => {
                    let text = format_words(&words, self.committed);
                    if text.is_empty() {
                        continue;
                    }
                    self.committed = true;
                    output.push(StreamEvent::Commit(text));
                }
                Event::Replace(words) => output.push(StreamEvent::Replace({
                    let text = format_words(&words, false);
                    self.committed = !text.is_empty();
                    text
                })),
                Event::Partial { open, tail } => {
                    let open_text = format_words(&open, self.committed);
                    let tail_leads = self.committed || !open_text.is_empty();
                    let tail_text = format_words(&tail, tail_leads);
                    output.push(StreamEvent::Partial {
                        open: open_text,
                        tail: tail_text,
                    });
                }
                Event::Eou { .. } => {}
            }
        }
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(text: &str, join: bool) -> Word {
        Word {
            text: text.to_string(),
            start: 0.0,
            end: 0.5,
            join,
        }
    }

    #[test]
    fn joins_words_with_spaces_and_punctuation() {
        let words = [w("Ala", false), w("ma", false), w(",", true), w("kota", false)];
        assert_eq!(format_words(&words, false), "Ala ma, kota");
    }

    #[test]
    fn leading_space_only_when_asked() {
        let words = [w("dalej", false)];
        assert_eq!(format_words(&words, false), "dalej");
        assert_eq!(format_words(&words, true), " dalej");
        let joined = [w("...", true)];
        assert_eq!(format_words(&joined, true), "...");
    }

    #[test]
    fn newline_tokens_make_paragraphs_and_collapse() {
        let words = [w("A", false), w("\n", false), w("\n", false), w("B", false)];
        assert_eq!(format_words(&words, false), "A\n\nB");
        let words = [w("A", false), w("\n", false), w("B", false)];
        assert_eq!(format_words(&words, false), "A\n\nB");
        let words = [w("\n\n", false), w("B", false)];
        assert_eq!(format_words(&words, false), "\n\nB");
    }
}
