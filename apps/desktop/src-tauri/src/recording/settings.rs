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
pub const DEFAULT_SHORTCUT: &str = "CmdOrCtrl+Shift+2";
#[cfg(not(target_os = "macos"))]
pub const DEFAULT_SHORTCUT: &str = "Alt+Shift+2";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecordingConfig {
    pub shortcut: String,
    /// Ignored since 0.6: everything is copied and saved.
    pub goes_to: GoesTo,
    pub format: Format,
    /// When the recording starts after the pick (the picker's toolbar cycles it).
    pub start: StartMode,
    /// The countdown's length, set in Settings: 3, 5 or 10; anything else loads as 3.
    #[serde(deserialize_with = "countdown")]
    pub countdown_s: u8,
    pub mic_device: Option<String>,
    pub last_mic_device: Option<String>,
    pub computer_audio: bool,
    pub show_clicks: bool,
    /// Where the pill was dragged to, per display (its id): the pill's top-left from the
    /// display's, in points. Takes on that display put it there unless it would cover the area.
    pub pill_at: std::collections::BTreeMap<u32, (i32, i32)>,
}

fn countdown<'de, D: Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
    Ok(match i64::deserialize(d) {
        Ok(v) if COUNTDOWNS.contains(&v) => v as u8,
        _ => DEFAULT_COUNTDOWN_S,
    })
}

/// When a recording starts once its area is picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartMode {
    /// At once.
    Now,
    /// After the countdown (`countdown_s`).
    #[default]
    Countdown,
    /// When a key is pressed on the countdown screen.
    Key,
}

/// The countdown lengths Settings offers.
const COUNTDOWNS: [i64; 3] = [3, 5, 10];
const DEFAULT_COUNTDOWN_S: u8 = 3;

impl RecordingConfig {
    /// The seconds to count down before recording: 0 unless the start is the countdown.
    pub fn countdown_secs(&self) -> u8 {
        if self.start == StartMode::Countdown {
            self.countdown_s
        } else {
            0
        }
    }

    /// The mic a take would use: `mic_device`, else `last_mic_device`, else `"default"`.
    pub fn mic_for_take(&self) -> String {
        self.mic_device
            .clone()
            .or_else(|| self.last_mic_device.clone())
            .unwrap_or_else(|| "default".to_string())
    }

    /// Whether the pick waits before recording (a countdown, or a key).
    pub fn waits(&self) -> bool {
        self.start != StartMode::Now
    }
}

impl Default for RecordingConfig {
    fn default() -> Self {
        RecordingConfig {
            shortcut: DEFAULT_SHORTCUT.to_string(),
            goes_to: GoesTo::Clipboard,
            format: Format::Mp4,
            start: StartMode::Countdown,
            countdown_s: DEFAULT_COUNTDOWN_S,
            mic_device: None,
            last_mic_device: None,
            computer_audio: false,
            show_clicks: true,
            pill_at: Default::default(),
        }
    }
}

pub struct RecordingSettings {
    cfg: Mutex<RecordingConfig>,
    tx: watch::Sender<RecordingConfig>,
    path: PathBuf,
}

/// A saved file. One from before `start` keeps its choice: its countdown switched off
/// (`"countdown": false`) is Now.
fn parse(v: serde_json::Value) -> RecordingConfig {
    let mut cfg: RecordingConfig = serde_json::from_value(v.clone()).unwrap_or_default();
    if v.get("start").is_none() && v.get("countdown") == Some(&serde_json::Value::Bool(false)) {
        cfg.start = StartMode::Now;
    }
    cfg
}

impl RecordingSettings {
    pub fn load(path: &Path) -> Arc<RecordingSettings> {
        let cfg = std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .map(parse)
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

/// Marks that [`swap_old_default_shortcuts`] ran, so it runs once.
const SWAPPED_MARK: &str = ".shortcuts-swapped";

/// The screenshot and record shortcuts once their defaults swapped (screenshot on 1, video on
/// 2, from 0.6.0): a shortcut still on its old default moves to its new one, unless that
/// would put both on the same keys (the other one was set to it); then it stays.
fn swapped(shot: &str, rec: &str) -> (String, String) {
    use crate::screenshot::settings::DEFAULT_SHORTCUT as NEW_SHOT;
    // The old defaults are the other's new ones.
    let (old_shot, old_rec) = (DEFAULT_SHORTCUT, NEW_SHOT);
    let s = if shot == old_shot { NEW_SHOT } else { shot };
    let r = if rec == old_rec { DEFAULT_SHORTCUT } else { rec };
    if s == r {
        // Only one of them moved (both moving can't meet): that one stays.
        return if s != shot { (shot.into(), r.into()) } else { (s.into(), rec.into()) };
    }
    (s.into(), r.into())
}

/// Once, before either settings file loads: moves shortcuts still on the old defaults
/// (screenshot ⌘⇧2, video ⌘⇧1; Alt+Shift on Windows and Linux) to the new ones (see
/// [`swapped`]). A file without a shortcut already gets the new default.
pub fn swap_old_default_shortcuts(dir: &Path) {
    let mark = dir.join(SWAPPED_MARK);
    if mark.exists() {
        return;
    }
    let read = |name: &str| -> serde_json::Value {
        std::fs::read(dir.join(name))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .filter(serde_json::Value::is_object)
            .unwrap_or_else(|| serde_json::json!({}))
    };
    let shortcut = |v: &serde_json::Value, default: &str| {
        v.get("shortcut").and_then(|s| s.as_str()).unwrap_or(default).to_string()
    };
    let (shot_file, rec_file) = ("screenshot.json", "recording.json");
    let (mut shot_v, mut rec_v) = (read(shot_file), read(rec_file));
    let shot = shortcut(&shot_v, crate::screenshot::settings::DEFAULT_SHORTCUT);
    let rec = shortcut(&rec_v, DEFAULT_SHORTCUT);
    let (new_shot, new_rec) = swapped(&shot, &rec);
    let mut ok = true;
    for (name, v, old, new) in [(shot_file, &mut shot_v, &shot, &new_shot), (rec_file, &mut rec_v, &rec, &new_rec)] {
        if old == new {
            continue;
        }
        v["shortcut"] = serde_json::Value::String(new.clone());
        let bytes = serde_json::to_vec_pretty(v).unwrap_or_default();
        if let Err(e) = write_atomic(&dir.join(name), &bytes) {
            eprintln!("settings: could not move {name}'s shortcut to {new}: {e}");
            ok = false;
        } else {
            eprintln!("settings: {name}'s shortcut {old} is now {new} (the defaults swapped)");
        }
    }
    if ok {
        let _ = std::fs::write(mark, b"");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn old_default_shortcuts_swap_once_and_custom_ones_stay() {
        use crate::screenshot::settings::DEFAULT_SHORTCUT as SHOT;
        let rec = DEFAULT_SHORTCUT;
        // Both on the old defaults: swapped.
        assert_eq!(swapped(rec, SHOT), (SHOT.to_string(), rec.to_string()));
        // Already the new ones: unchanged.
        assert_eq!(swapped(SHOT, rec), (SHOT.to_string(), rec.to_string()));
        // A custom screenshot shortcut stays; video still moves.
        assert_eq!(swapped("CmdOrCtrl+Shift+3", SHOT), ("CmdOrCtrl+Shift+3".to_string(), rec.to_string()));
        // Video was set to the new screenshot keys: the screenshot can't move there, and stays.
        assert_eq!(swapped(rec, "Alt+Shift+9"), (SHOT.to_string(), "Alt+Shift+9".to_string()));
        let clash = swapped(rec, rec);
        assert_ne!(clash.0, clash.1);

        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("screenshot.json"), format!(r#"{{"shortcut":"{rec}","goes_to":"folder"}}"#)).unwrap();
        std::fs::write(d.path().join("recording.json"), format!(r#"{{"shortcut":"{SHOT}","countdown_s":5}}"#)).unwrap();
        swap_old_default_shortcuts(d.path());
        let shots = crate::screenshot::settings::ScreenshotSettings::load(&d.path().join("screenshot.json")).get();
        let recs = RecordingSettings::load(&d.path().join("recording.json")).get();
        assert_eq!((shots.shortcut.as_str(), recs.shortcut.as_str()), (SHOT, rec));
        // The rest of each file is kept.
        assert_eq!((shots.goes_to, recs.countdown_s), (GoesTo::Folder, 5));
        // Once: set back to the old layout on purpose, it stays.
        std::fs::write(d.path().join("screenshot.json"), format!(r#"{{"shortcut":"{rec}"}}"#)).unwrap();
        swap_old_default_shortcuts(d.path());
        let again = crate::screenshot::settings::ScreenshotSettings::load(&d.path().join("screenshot.json")).get();
        assert_eq!(again.shortcut, rec);
        // A fresh install: no files, nothing written but the mark.
        let fresh = tempfile::tempdir().unwrap();
        swap_old_default_shortcuts(fresh.path());
        assert!(!fresh.path().join("screenshot.json").exists());
        assert!(fresh.path().join(SWAPPED_MARK).exists());
    }

    use super::*;
    use crate::screenshot::settings::ScreenshotSettings;

    #[test]
    fn start_defaults_to_the_countdown() {
        let c = RecordingConfig::default();
        assert_eq!(c.start, StartMode::Countdown);
        assert_eq!(c.countdown_secs(), 3);
        assert!(c.waits());
    }

    #[test]
    fn an_older_file_keeps_its_countdown_choice() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("recording.json");
        let load = |json: &str| {
            std::fs::write(&f, json).unwrap();
            RecordingSettings::load(&f).get()
        };
        let c = load(r#"{"countdown":false}"#);
        assert_eq!((c.start, c.countdown_secs(), c.waits()), (StartMode::Now, 0, false));
        let c = load(r#"{"countdown":true,"countdown_s":5}"#);
        assert_eq!((c.start, c.countdown_secs()), (StartMode::Countdown, 5));
        // 0.4.1 had neither: the countdown, as it was on by default.
        assert_eq!(load("{}").start, StartMode::Countdown);
        let c = load(r#"{"start":"key","countdown":false}"#);
        assert_eq!((c.start, c.countdown_secs(), c.waits()), (StartMode::Key, 0, true));
        // Saved again, it says `start` and no longer `countdown`.
        let s = RecordingSettings::load(&f);
        s.update(|c| c.start = StartMode::Now).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
        assert_eq!(v["start"], "now");
        assert!(v.get("countdown").is_none());
    }

    #[test]
    fn defaults_match_spec() {
        let d = tempfile::tempdir().unwrap();
        let c = RecordingSettings::load(&d.path().join("recording.json")).get();
        assert_eq!(c.shortcut, DEFAULT_SHORTCUT);
        #[cfg(target_os = "macos")]
        assert_eq!(c.shortcut, "CmdOrCtrl+Shift+2");
        #[cfg(not(target_os = "macos"))]
        assert_eq!(c.shortcut, "Alt+Shift+2");
        assert_eq!(c.goes_to, GoesTo::Clipboard);
        assert_eq!(c.format, Format::Mp4);
        assert_eq!(c.start, StartMode::Countdown);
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
        let c = s.update(|c| c.start = StartMode::Now).unwrap();
        assert_eq!((c.countdown_s, c.countdown_secs()), (3, 0));
        // A length Settings doesn't offer is refused, the start untouched.
        let c = s.update(|c| c.countdown_s = 7).unwrap();
        assert_eq!((c.start, c.countdown_s), (StartMode::Now, 3));
    }

    #[test]
    fn computer_audio_flips_and_persists() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("recording.json");
        let s = RecordingSettings::load(&f);
        assert!(s.update(|c| c.computer_audio = !c.computer_audio).unwrap().computer_audio);
        assert!(RecordingSettings::load(&f).get().computer_audio);
        assert!(!s.update(|c| c.computer_audio = !c.computer_audio).unwrap().computer_audio);
    }

    #[test]
    fn mic_for_take_follows_the_settings() {
        let mut c = RecordingConfig::default();
        assert_eq!(c.mic_for_take(), "default");
        c.last_mic_device = Some("AirPods".into());
        assert_eq!(c.mic_for_take(), "AirPods");
        c.mic_device = Some("usb-1".into());
        assert_eq!(c.mic_for_take(), "usb-1");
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
