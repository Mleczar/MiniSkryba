use anyhow::Result;
use cpal::traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _};
use cpal::{FromSample, Sample, SampleFormat, SizedSample};
use std::sync::mpsc;

/// Downsampling do 16 kHz uśrednianiem okna (prymitywny filtr antyaliasingowy; 48k→16k = średnia z 3 próbek).
/// Dla źródeł poniżej 16 kHz (np. mikrofon 8 kHz) — interpolacja liniowa w górę.
fn downsample_16k(mono: &[f32], src_rate: u32) -> Vec<f32> {
    if src_rate == 16000 {
        return mono.to_vec();
    }
    if src_rate < 16000 {
        let step = src_rate as f64 / 16000.0;
        let out_len = (mono.len() as f64 * 16000.0 / src_rate as f64).round() as usize;
        let mut out = Vec::with_capacity(out_len);
        for i in 0..out_len {
            let pos = i as f64 * step;
            let a = pos.floor() as usize;
            if a + 1 >= mono.len() {
                break;
            }
            let frac = (pos - a as f64) as f32;
            out.push(mono[a] * (1.0 - frac) + mono[a + 1] * frac);
        }
        return out;
    }
    let ratio = src_rate as f64 / 16000.0;
    let out_len = ((mono.len() as f64) / ratio) as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let a = ((i as f64) * ratio) as usize;
        if a >= mono.len() {
            break;
        }
        let b = ((((i + 1) as f64) * ratio).ceil() as usize).clamp(a + 1, mono.len());
        let sum: f32 = mono[a..b].iter().sum();
        out.push(sum / (b - a) as f32);
    }
    out
}

/// Parametry strumienia wejściowego: częstotliwość źródła i liczba kanałów.
#[derive(Clone, Copy)]
struct InputTap {
    rate: u32,
    channels: usize,
}

/// Buduje strumień wejściowy dla konkretnego typu próbek urządzenia (f32/i16/u16/i32)
/// i konwertuje go do mono f32 (średnia kanałów) → 16 kHz.
fn build_stream<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    tap: InputTap,
    tx: mpsc::Sender<Vec<f32>>,
    err_tx: mpsc::Sender<String>,
) -> Result<cpal::Stream>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let InputTap { rate, channels } = tap;
    let capture = device.build_input_stream(
        config,
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            let frames = data.chunks(channels);
            let mut mono = Vec::with_capacity(frames.len());
            for frame in frames {
                let sum: f32 = frame.iter().map(|s| f32::from_sample(*s)).sum();
                mono.push(sum / channels as f32);
            }
            let _ = tx.send(downsample_16k(&mono, rate));
        },
        move |err| {
            let _ = err_tx.send(format!("Błąd przechwytywania dźwięku: {}", err));
        },
        None,
    )?;
    Ok(capture)
}

fn open_default_input() -> Result<(cpal::Device, cpal::SupportedStreamConfig)> {
    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .ok_or_else(|| anyhow::anyhow!("Brak mikrofonu w systemie"))?;
    let supported = device
        .default_input_config()
        .map_err(|e| anyhow::anyhow!("Mikrofon nie podał konfiguracji wejścia: {}", e))?;
    Ok((device, supported))
}

/// Otwiera strumień z domyślnego mikrofonu i wysyła PCM mono f32 16 kHz do `tx`.
/// Błędy czasu działania strumienia (np. odłączony mikrofon) idą do `err_tx`.
/// Typ próbek bierzemy z urządzenia (`sample_format()`), nie zakładamy `f32`.
pub fn start_mic_stream(tx: mpsc::Sender<Vec<f32>>, err_tx: mpsc::Sender<String>) -> Result<cpal::Stream> {
    let (device, supported) = open_default_input()?;
    let tap = InputTap {
        rate: supported.sample_rate().0,
        channels: (supported.channels() as usize).max(1),
    };
    let format = supported.sample_format();
    let stream_config: cpal::StreamConfig = supported.into();

    let stream = match format {
        SampleFormat::F32 => build_stream::<f32>(&device, &stream_config, tap, tx, err_tx)?,
        SampleFormat::I16 => build_stream::<i16>(&device, &stream_config, tap, tx, err_tx)?,
        SampleFormat::U16 => build_stream::<u16>(&device, &stream_config, tap, tx, err_tx)?,
        SampleFormat::I32 => build_stream::<i32>(&device, &stream_config, tap, tx, err_tx)?,
        other => anyhow::bail!("Nieobsługiwany format próbek mikrofonu: {:?}", other),
    };
    stream.play()?;
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downsampling_48k_to_16k_averages_windows() {
        // 6 próbek 48 kHz: [0, 3, 6] i [9, 12, 15] → średnie 3.0 i 12.0
        let input: Vec<f32> = (0..6).map(|i| (i * 3) as f32).collect();
        let out = downsample_16k(&input, 48000);
        assert_eq!(out, vec![3.0, 12.0]);
    }

    #[test]
    fn passthrough_at_16k() {
        let input = vec![0.1, 0.2, 0.3];
        assert_eq!(downsample_16k(&input, 16000), input);
    }

    #[test]
    fn upsampling_8k_to_16k_interpolates() {
        let input = vec![0.0, 1.0];
        let out = downsample_16k(&input, 8000);
        assert_eq!(out, vec![0.0, 0.5]); // pozycje 0.0 i 0.5; dalej brak próbki do interpolacji
    }
}
