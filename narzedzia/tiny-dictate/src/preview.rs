//! Podgląd tekstu na żywo: sesja strumieniowa tinyasr w wątku tła.
//!
//! Wątek czyta chunki PCM z `chunk_rx`, pcha do sesji i wysyła na `ui_tx`
//! parę (potwierdzone, przygaszone). Finał i tak idzie batchem `transcribe_pcm` z `ui.rs`.

use crate::ffi::{Models, StreamEvent};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

/// Ile ostatnich znaków potwierdzonego tekstu trzymamy do rysowania podglądu
/// (rysujemy max 2 linie, więc dłuższy ogon jest zbędny).
pub const KEEP_CHARS: usize = 400;

/// Ostatnie `max_chars` znaków tekstu.
pub fn tail_chars(s: &str, max_chars: usize) -> String {
    let n = s.chars().count();
    if n <= max_chars {
        s.to_string()
    } else {
        s.chars().skip(n - max_chars).collect()
    }
}

pub fn spawn_preview(
    models: Arc<Models>,
    langs: String,
    chunk_rx: Receiver<Vec<f32>>,
    ui_tx: mpsc::Sender<(String, String)>,
    beam: usize,
    low_cpu: bool,
) {
    thread::spawn(move || {
        let lang = langs
            .split(',')
            .map(|s| s.trim())
            .find(|s| !s.is_empty())
            .unwrap_or("")
            .to_string();
        let Ok(mut session) = models.new_session(&lang, beam, low_cpu) else {
            return;
        };
        let mut confirmed = String::new();
        let mut open = String::new();
        let mut tail = String::new();
        loop {
            match chunk_rx.recv_timeout(Duration::from_millis(200)) {
                Ok(chunk) => {
                    if chunk.is_empty() {
                        continue;
                    }
                    if apply_preview_events(&mut confirmed, &mut open, &mut tail, session.push(&chunk)) {
                        if confirmed.chars().count() > KEEP_CHARS {
                            confirmed = tail_chars(&confirmed, KEEP_CHARS);
                        }
                        let _ = ui_tx.send((confirmed.clone(), format!("{}{}", open, tail)));
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    });
}

fn apply_preview_events(
    confirmed: &mut String,
    open: &mut String,
    tail: &mut String,
    events: Vec<StreamEvent>,
) -> bool {
    let mut changed = false;
    for ev in events {
        match ev {
            StreamEvent::Commit(t) => {
                confirmed.push_str(&t);
                open.clear();
                tail.clear();
                changed = true;
            }
            StreamEvent::Replace(t) => {
                *confirmed = t;
                open.clear();
                tail.clear();
                changed = true;
            }
            StreamEvent::Partial { open: o, tail: t } => {
                *open = o;
                *tail = t;
                changed = true;
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tail_chars_keeps_last_n() {
        assert_eq!(tail_chars("abc", 5), "abc");
        assert_eq!(tail_chars("abcdef", 3), "def");
        assert_eq!(tail_chars("zażółć gęślą", 4), "ęślą");
    }

    #[test]
    fn preview_events_commit_replace_partial() {
        let (mut c, mut o, mut t) = (String::new(), String::new(), String::new());
        assert!(apply_preview_events(
            &mut c,
            &mut o,
            &mut t,
            vec![
                StreamEvent::Commit("Ala ".into()),
                StreamEvent::Partial { open: "ma ".into(), tail: "ko".into() },
            ]
        ));
        assert_eq!((c.as_str(), o.as_str(), t.as_str()), ("Ala ", "ma ", "ko"));
        assert!(apply_preview_events(&mut c, &mut o, &mut t, vec![StreamEvent::Replace("Nowy tekst".into())]));
        assert_eq!((c.as_str(), o.as_str(), t.as_str()), ("Nowy tekst", "", ""));
        assert!(!apply_preview_events(&mut c, &mut o, &mut t, vec![]));
    }
}
