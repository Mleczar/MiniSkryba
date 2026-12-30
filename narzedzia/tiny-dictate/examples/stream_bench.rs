//! Benchmark: batch (`transcribe_pcm`) vs sesja strumieniowa (podgląd) na pliku WAV.
//! Użycie: cargo build --release --example stream_bench && ./target/release/examples/stream_bench.exe <wav 16 kHz mono s16>
//! (Aplikacja sama nie dekoduje plików — ten przykładowy czytnik obsługuje tylko surowy PCM.)
use std::time::Instant;
use miniskryba::ffi::{Models, StreamEvent};

fn read_wav_16k_mono(path: &str) -> anyhow::Result<Vec<f32>> {
    let b = std::fs::read(path)?;
    let mut off = 12usize;
    let (mut sr, mut ch) = (0u32, 0usize);
    while off + 8 <= b.len() {
        let id = &b[off..off + 4];
        let sz = u32::from_le_bytes([b[off + 4], b[off + 5], b[off + 6], b[off + 7]]) as usize;
        if id == b"fmt " {
            ch = u16::from_le_bytes([b[off + 10], b[off + 11]]) as usize;
            sr = u32::from_le_bytes([b[off + 12], b[off + 13], b[off + 14], b[off + 15]]);
        } else if id == b"data" {
            let data = &b[off + 8..(off + 8 + sz).min(b.len())];
            anyhow::ensure!(sr == 16000 && ch == 1, "wymagane 16 kHz mono s16");
            let pcm = data
                .chunks_exact(2)
                .map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0)
                .collect();
            return Ok(pcm);
        }
        off += 8 + sz + (sz & 1);
    }
    anyhow::bail!("brak chunku data");
}

fn main() -> anyhow::Result<()> {
    let wav = std::env::args().nth(1).unwrap_or_else(|| "test.wav".into());
    // Modele: katalog z env MINISKRYBA_MODELS albo domyślnie out/aplikacja/models/ (ścieżka względna do miejsca uruchomienia)
    let dir = std::env::var("MINISKRYBA_MODELS").unwrap_or_else(|_| "out/aplikacja/models/".into());
    let dir = dir.trim_end_matches('/').to_string();
    let models = Models::load(
        &format!("{dir}/pl-cs-sk.tzf"),
        &format!("{dir}/silero_vad.onnx"),
        Some(&format!("{dir}/tinypar.tpar")),
        8,
    )?;
    let pcm = read_wav_16k_mono(&wav)?;
    let secs = pcm.len() as f32 / 16000.0;

    let t0 = Instant::now();
    let text = models.transcribe_pcm(&pcm, "pl", 4).map_err(|e| anyhow::anyhow!(e))?;
    let batch = t0.elapsed().as_secs_f32();

    let t1 = Instant::now();
    let mut s = models.new_session("pl", 4, false).map_err(|e| anyhow::anyhow!(e))?;
    let (mut commits, mut partials, mut replaces) = (0, 0, 0);
    for ch in pcm.chunks(1600) {
        for ev in s.push(ch) {
            match ev {
                StreamEvent::Commit(_) => commits += 1,
                StreamEvent::Partial { .. } => partials += 1,
                StreamEvent::Replace(_) => replaces += 1,
            }
        }
    }
    for ev in s.finish() {
        if let StreamEvent::Replace(_) = ev {
            replaces += 1;
        }
    }
    let stream = t1.elapsed().as_secs_f32();

    println!(
        "audio={:.1}s batch={:.3}s ({:.0}x) stream_cpu={:.3}s ({:.1}% of a core in real time) commits={} partials={} replaces={} chars={} words={}",
        secs,
        batch,
        secs / batch,
        stream,
        100.0 * stream / secs,
        commits,
        partials,
        replaces,
        text.chars().count(),
        text.split_whitespace().count()
    );
    Ok(())
}
