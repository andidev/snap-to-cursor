//! A test tone and a level meter for the real-take tests (`lx_`, `win_`): a WAV file to play
//! into a virtual mic or the speakers, and the level of each second of what a take recorded.

use std::f64::consts::PI;
use std::path::Path;

const RATE: u32 = 48_000;
/// 440 Hz at -12 dBFS.
const AMPLITUDE: f64 = 0.251_188_643_150_958;

/// Writes `secs` seconds of a 440 Hz tone at -12 dBFS (48 kHz, stereo, 16-bit) to `path`.
pub(crate) fn tone_wav(path: &Path, secs: u32) {
    let frames = RATE as usize * secs as usize;
    let data_len = (frames * 4) as u32;
    let mut wav = Vec::with_capacity(44 + data_len as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&(RATE * 4).to_le_bytes());
    wav.extend_from_slice(&4u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..frames {
        let v = (AMPLITUDE * (2.0 * PI * 440.0 * i as f64 / RATE as f64).sin() * 32767.0).round() as i16;
        for _ in 0..2 {
            wav.extend_from_slice(&v.to_le_bytes());
        }
    }
    std::fs::write(path, wav).expect("write the tone");
}

/// The RMS level (0.0-1.0 of full scale) of each whole or partial second of interleaved `pcm`.
pub(crate) fn rms_by_second(pcm: &[i16], rate: u32, channels: u16) -> Vec<f32> {
    let per_second = rate as usize * channels as usize;
    pcm.chunks(per_second.max(1))
        .map(|second| {
            let sum: f64 = second.iter().map(|&s| (s as f64 / 32768.0).powi(2)).sum();
            (sum / second.len() as f64).sqrt() as f32
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tone_is_a_wav_at_minus_12_dbfs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tone.wav");
        tone_wav(&path, 2);
        let wav = std::fs::read(&path).unwrap();
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(wav.len(), 44 + 2 * 48_000 * 4);
        let pcm: Vec<i16> = (0..(wav.len() - 44) / 2).map(|i| i16::from_le_bytes([wav[44 + 2 * i], wav[45 + 2 * i]])).collect();
        let levels = rms_by_second(&pcm, 48_000, 2);
        assert_eq!(levels.len(), 2);
        // A sine's RMS is its peak over root 2: 0.2512 / 1.414.
        for l in levels {
            assert!((l - 0.1776).abs() < 0.005, "{l}");
        }
    }

    #[test]
    fn silence_is_zero_and_a_partial_second_counts() {
        let mut pcm = vec![0i16; 96_000];
        pcm.extend(vec![16384i16; 48_000]);
        let levels = rms_by_second(&pcm, 48_000, 2);
        assert_eq!(levels.len(), 2);
        assert_eq!(levels[0], 0.0);
        assert!((levels[1] - 0.5).abs() < 1e-4);
    }
}
