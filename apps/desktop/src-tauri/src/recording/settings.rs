//! The recording feature's own settings (`recording.json`), separate from screenshots'.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Deserializer, Serialize};
use tokio::sync::watch;

use crate::delivery::write_atomic;
use crate::recording::model::Format;
use crate::screenshot::settings::GoesTo;

#[cfg(target_os = "macos")]
pub const DEFAULT_SHORTCUT: &str = "CmdOrCtrl+Shift+1";
#[cfg(not(target_os = "macos"))]
pub const DEFAULT_SHORTCUT: &str = "Alt+Shift+1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecordingConfig {
    pub shortcut: String,
    pub goes_to: GoesTo,
    pub format: Format,
    /// A countdown before the recording starts (the picker's toolbar toggles it).
    pub countdown: bool,
    /// The countdown's length, set in Settings: 3, 5 or 10; anything else loads as 3.
    #[serde(deserialize_with = "countdown")]
    pub countdown_s: u8,
    pub mic_device: Option<String>,
    pub last_mic_device: Option<String>,
    pub computer_audio: bool,
    pub show_clicks: bool,
}

fn countdown<'de, D: Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
    Ok(match i64::deserialize(d) {
        Ok(v) if COUNTDOWNS.contains(&v) => v as u8,
        _ => DEFAULT_COUNTDOWN_S,
    })
}

/// The countdown lengths Settings offers.
const COUNTDOWNS: [i64; 3] = [3, 5, 10];
const DEFAULT_COUNTDOWN_S: u8 = 3;

impl RecordingConfig {
    /// The seconds to count down before recording: 0 with the countdown off.
    pub fn countdown_secs(&self) -> u8 {
        if self.countdown {
            self.countdown_s
        } else {
            0
        }
    }
}

impl Default for RecordingConfig {
    fn default() -> Self {
        RecordingConfig {
            shortcut: DEFAULT_SHORTCUT.to_string(),
            goes_to: GoesTo::Clipboard,
            format: Format::Mp4,
            countdown: true,
            countdown_s: DEFAULT_COUNTDOWN_S,
            mic_device: None,
            last_mic_device: None,
            computer_audio: false,
            show_clicks: true,
        }
    }
}

pub struct RecordingSettings {
    cfg: Mutex<RecordingConfig>,
    tx: watch::Sender<RecordingConfig>,
    path: PathBuf,
}

impl RecordingSettings {
    pub fn load(path: &Path) -> Arc<RecordingSettings> {
        let cfg: RecordingConfig = std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let (tx, _rx) = watch::channel(cfg.clone());
        Arc::new(RecordingSettings {
            cfg: Mutex::new(cfg),
            tx,
            path: path.to_path_buf(),
        })
    }

    pub fn get(&self) -> RecordingConfig {
        self.cfg.lock().unwrap().clone()
    }

    pub fn subscribe(&self) -> watch::Receiver<RecordingConfig> {
        self.tx.subscribe()
    }

    pub fn update(&self, f: impl FnOnce(&mut RecordingConfig)) -> io::Result<RecordingConfig> {
        let mut guard = self.cfg.lock().unwrap();
        let mut next = guard.clone();
        f(&mut next);
        if !COUNTDOWNS.contains(&i64::from(next.countdown_s)) {
            next.countdown_s = DEFAULT_COUNTDOWN_S;
        }
        write_atomic(
            &self.path,
            &serde_json::to_vec_pretty(&next).map_err(io::Error::other)?,
        )?;
        *guard = next.clone();
        self.tx.send_replace(next.clone());
        Ok(next)
    }

    /// Mic off <-> the last device used; with none used yet, on with "default".
    pub fn toggle_mic(&self) -> io::Result<RecordingConfig> {
        self.update(|c| match c.mic_device.take() {
            Some(d) => c.last_mic_device = Some(d),
            None => {
                c.mic_device = Some(
                    c.last_mic_device
                        .clone()
                        .unwrap_or_else(|| "default".into()),
                )
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screenshot::settings::ScreenshotSettings;

    #[test]
    fn defaults_match_spec() {
        let d = tempfile::tempdir().unwrap();
        let c = RecordingSettings::load(&d.path().join("recording.json")).get();
        assert_eq!(c.shortcut, DEFAULT_SHORTCUT);
        #[cfg(target_os = "macos")]
        assert_eq!(c.shortcut, "CmdOrCtrl+Shift+1");
        #[cfg(not(target_os = "macos"))]
        assert_eq!(c.shortcut, "Alt+Shift+1");
        assert_eq!(c.goes_to, GoesTo::Clipboard);
        assert_eq!(c.format, Format::Mp4);
        assert!(c.countdown);
        assert_eq!(c.countdown_s, 3);
        assert_eq!(c.countdown_secs(), 3);
        assert_eq!((c.mic_device, c.last_mic_device), (None, None));
        assert!(!c.computer_audio);
        assert!(c.show_clicks);
    }

    #[test]
    fn older_file_takes_defaults_for_missing_fields() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("recording.json");
        std::fs::write(&f, br#"{"format":"gif"}"#).unwrap();
        let c = RecordingSettings::load(&f).get();
        assert_eq!(c.format, Format::Gif);
        assert!(c.show_clicks);
        std::fs::write(&f, b"garbage").unwrap();
        assert_eq!(
            RecordingSettings::load(&f).get(),
            RecordingConfig::default()
        );
    }

    #[test]
    fn a_countdown_length_settings_doesnt_offer_loads_as_3() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("recording.json");
        std::fs::write(&f, br#"{"countdown_s":4,"format":"gif"}"#).unwrap();
        let c = RecordingSettings::load(&f).get();
        assert_eq!(c.countdown_s, 3);
        assert_eq!(c.format, Format::Gif);
        // 0 was "off" before the countdown had its own switch.
        std::fs::write(&f, br#"{"countdown_s":0}"#).unwrap();
        assert_eq!(RecordingSettings::load(&f).get().countdown_s, 3);
        std::fs::write(&f, br#"{"countdown_s":10}"#).unwrap();
        assert_eq!(RecordingSettings::load(&f).get().countdown_s, 10);
    }

    #[test]
    fn the_countdown_switched_off_counts_no_seconds() {
        let d = tempfile::tempdir().unwrap();
        let s = RecordingSettings::load(&d.path().join("recording.json"));
        let c = s.update(|c| c.countdown = false).unwrap();
        assert_eq!((c.countdown_s, c.countdown_secs()), (3, 0));
        // A length Settings doesn't offer is refused, the switch untouched.
        let c = s.update(|c| c.countdown_s = 7).unwrap();
        assert_eq!((c.countdown, c.countdown_s), (false, 3));
    }

    #[test]
    fn toggle_mic_restores_last_device() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("recording.json");
        let s = RecordingSettings::load(&f);
        s.update(|c| c.mic_device = Some("AirPods".into())).unwrap();
        let off = s.toggle_mic().unwrap();
        assert_eq!(off.mic_device, None);
        assert_eq!(off.last_mic_device.as_deref(), Some("AirPods"));
        let on = s.toggle_mic().unwrap();
        assert_eq!(on.mic_device.as_deref(), Some("AirPods"));
        assert_eq!(
            RecordingSettings::load(&f).get().mic_device.as_deref(),
            Some("AirPods")
        );

        let s2 = RecordingSettings::load(&d.path().join("other.json"));
        assert_eq!(
            s2.toggle_mic().unwrap().mic_device.as_deref(),
            Some("default")
        );
    }

    #[test]
    fn settings_are_separate_from_screenshots() {
        let d = tempfile::tempdir().unwrap();
        let shot = d.path().join("screenshot.json");
        let ss = ScreenshotSettings::load(&shot);
        ss.set_goes_to(GoesTo::Folder).unwrap();
        let before = std::fs::read(&shot).unwrap();
        let rs = RecordingSettings::load(&d.path().join("recording.json"));
        rs.update(|c| c.goes_to = GoesTo::Folder).unwrap();
        rs.toggle_mic().unwrap();
        assert_eq!(std::fs::read(&shot).unwrap(), before);
        assert!(d.path().join("recording.json").exists());
    }
}
