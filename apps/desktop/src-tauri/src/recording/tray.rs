//! The tray menu's recording part: what it shows in each phase ([`menu_model`], pure) and the
//! renderer that keeps the real menu in step with it, around the existing Take Screenshot item.

use std::collections::HashMap;

use tauri::menu::{Menu, MenuItem as TauriItem, MenuItemBuilder, PredefinedMenuItem};
use tauri::{AppHandle, Wry};

use crate::i18n::t;
use crate::recording::keys::Key;
use crate::recording::model::Format;
use crate::recording::session::{ExportStatus, JobId, Phase};

pub const TAKE_SCREENSHOT: &str = "take-screenshot";
pub const RECORD_SCREEN: &str = "record-screen";
pub const EDIT_LAST: &str = "edit-last-capture";
pub const HEADER: &str = "rec-header";
pub const STOP: &str = "rec-stop";
/// Pause while recording, Resume while paused.
pub const PAUSE_RESUME: &str = "rec-pause-resume";
pub const RESTART: &str = "rec-restart";
pub const DISCARD: &str = "rec-discard";
/// Turn On Microphone while the take's mic is off, Mute Microphone while it's on, Unmute
/// while muted.
pub const MIC: &str = "rec-mic";

/// What the Mic line does: the same as the pill's Mic button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MicLine {
    /// The take's mic is off (never on, didn't open, or lost): Turn On Microphone.
    TurnOn,
    /// On: Mute Microphone.
    Mute,
    /// Muted: Unmute Microphone.
    Unmute,
}
/// Throws the take away and goes back to the waiting screen.
pub const BACK: &str = "rec-back";
/// Each running export has a header line and a Cancel Export line of its own: this prefix
/// and the job's id.
pub const CANCEL_EXPORT: &str = "rec-cancel-export:";
const EXPORT_HEADER: &str = "rec-export:";
pub const SEPARATOR: &str = "rec-separator";
/// After a failed export: a header, Try again and Open in editor.
pub const FAILED_HEADER: &str = "rec-failed-header";
pub const RETRY_EXPORT: &str = "rec-retry-export";
pub const OPEN_FAILED: &str = "rec-open-failed";
/// The menu shows the Show Screenshot Editor item right after Take Screenshot.
const SHOW_SCREENSHOT_EDITOR: &str = "show-screenshot-editor";

/// One line of the menu's recording part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuItem {
    pub id: String,
    pub text: String,
    pub enabled: bool,
    /// Extra words after the text (the menu can't right-align them).
    pub accessory: Option<String>,
    /// Shows the record shortcut as its accelerator.
    pub record_accel: bool,
}

/// The menu id of job `id`'s Cancel Export line.
pub fn cancel_export_id(id: JobId) -> String {
    format!("{CANCEL_EXPORT}{id}")
}

/// The job a Cancel Export menu id belongs to.
pub fn parse_cancel_export(id: &str) -> Option<JobId> {
    id.strip_prefix(CANCEL_EXPORT)?.parse().ok()
}

fn export_header_id(id: JobId) -> String {
    format!("{EXPORT_HEADER}{id}")
}

/// What an export is called in the tray: `GIF`, or the video's container (`MP4`; `WEBM` where
/// the platform has no H.264 encoder).
pub fn format_name(format: Format) -> &'static str {
    match format {
        Format::Gif => "GIF",
        #[cfg(target_os = "linux")]
        Format::Mp4 if crate::recording::linux_gst::video_ext() == "webm" => "WEBM",
        Format::Mp4 => "MP4",
    }
}

/// `m:ss` (and `h:mm:ss` past an hour).
pub fn fmt_elapsed(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// The recording part of the menu, Take Screenshot included (it stays where it is).
/// `exports`: the exports running, oldest first, each with a header and its own Cancel Export
/// after the recording lines. `failed`: the last export failed, and nothing has been opened or
/// exported since. `mic`: while recording, the Mic line (`None`: no Mic line).
pub fn menu_model(
    phase: Phase,
    supported: bool,
    elapsed_ms: u64,
    exports: &[ExportStatus],
    failed: bool,
    mic: Option<MicLine>,
) -> Vec<MenuItem> {
    let item = |id: &str, text: &str, enabled| MenuItem {
        id: id.to_string(),
        text: text.to_string(),
        enabled,
        accessory: None,
        record_accel: false,
    };
    let separator = item(SEPARATOR, "", false);
    let take_screenshot = item(TAKE_SCREENSHOT, &t("tray-take-screenshot", &[]), true);
    // Greyed while a recording or its editor is open.
    let idle = phase == Phase::Idle;
    let record_screen = MenuItem {
        // Shown on Record Screen below macOS 15.
        accessory: (!supported).then(|| t("rec-menu-needs-macos-15", &[])),
        record_accel: supported,
        ..item(RECORD_SCREEN, &t("rec-menu-record-screen", &[]), supported && idle)
    };
    let edit_last = item(EDIT_LAST, &t("rec-menu-edit-last", &[]), idle);
    let export_lines = || {
        exports.iter().flat_map(|e| {
            [
                item(
                    &export_header_id(e.id),
                    &t(
                        "rec-menu-making",
                        &[
                            ("format", format_name(e.format).into()),
                            ("percent", i64::from(e.pct).into()),
                        ],
                    ),
                    false,
                ),
                item(
                    &cancel_export_id(e.id),
                    &t("rec-menu-cancel-export", &[]),
                    true,
                ),
            ]
        })
    };
    let with_exports = |mut lines: Vec<MenuItem>| {
        lines.extend(export_lines());
        lines
    };
    match phase {
        Phase::Recording | Phase::Paused => vec![
            item(
                HEADER,
                &t("rec-menu-recording", &[("elapsed", fmt_elapsed(elapsed_ms).into())]),
                false,
            ),
            MenuItem {
                record_accel: true,
                ..item(STOP, &t("rec-menu-stop", &[]), true)
            },
            item(
                PAUSE_RESUME,
                &if phase == Phase::Paused {
                    t("rec-menu-resume", &[])
                } else {
                    t("rec-menu-pause", &[])
                },
                true,
            ),
        ]
        .into_iter()
        .chain(mic.map(|line| {
            let key = match line {
                MicLine::TurnOn => "rec-menu-mic-on",
                MicLine::Mute => "rec-menu-mute",
                MicLine::Unmute => "rec-menu-unmute",
            };
            item(MIC, &t(key, &[]), true)
        }))
        .chain([
            item(RESTART, &t("rec-menu-restart", &[]), true),
            item(DISCARD, &t("rec-menu-discard", &[]), true),
            item(BACK, &t("rec-menu-back", &[]), true),
        ])
        .chain(export_lines())
        .chain([separator, take_screenshot])
        .collect(),
        Phase::Idle if failed => with_exports(vec![
            item(FAILED_HEADER, &t("rec-menu-save-failed", &[]), false),
            item(RETRY_EXPORT, &t("rec-menu-try-again", &[]), true),
            item(OPEN_FAILED, &t("rec-menu-open-in-editor", &[]), true),
        ])
        .into_iter()
        .chain([separator, take_screenshot, record_screen, edit_last])
        .collect(),
        _ if !exports.is_empty() => export_lines()
            .chain([separator, take_screenshot, record_screen, edit_last])
            .collect(),
        _ => vec![take_screenshot, record_screen, edit_last],
    }
}

/// The text a menu line shows.
fn label(item: &MenuItem) -> String {
    match &item.accessory {
        Some(a) => format!("{} \u{2014} {a}", item.text),
        None => item.text.clone(),
    }
}

/// The real menu's recording part. Take Screenshot belongs to the app's menu; the other lines
/// are made here once and moved in and out as the phase changes.
pub struct TrayMenu {
    app: AppHandle,
    menu: Menu<Wry>,
    /// The fixed lines, and the export lines made as jobs come (dropped when they leave).
    items: HashMap<String, TauriItem<Wry>>,
    separator: PredefinedMenuItem<Wry>,
    /// The ids in the menu now, Take Screenshot left out.
    shown: Vec<String>,
    /// The model last rendered: the ticker renders four times a second.
    last: Vec<MenuItem>,
}

impl TrayMenu {
    pub fn new(app: &AppHandle, menu: Menu<Wry>, record_shortcut: &str) -> tauri::Result<Self> {
        let mut items = HashMap::new();
        for id in [
            RECORD_SCREEN,
            EDIT_LAST,
            HEADER,
            STOP,
            PAUSE_RESUME,
            RESTART,
            DISCARD,
            MIC,
            BACK,
            FAILED_HEADER,
            RETRY_EXPORT,
            OPEN_FAILED,
        ] {
            let b = MenuItemBuilder::with_id(id, id);
            // The recording keys ([`crate::recording::keys`]) next to their lines.
            let key = match id {
                PAUSE_RESUME => Some(Key::Pause),
                MIC => Some(Key::Mic),
                RESTART => Some(Key::Restart),
                DISCARD => Some(Key::Discard),
                BACK => Some(Key::Back),
                _ => None,
            };
            let item = if let Some(k) = key {
                MenuItemBuilder::with_id(id, id)
                    .accelerator(k.accelerator())
                    .build(app)
                    .or_else(|_| b.build(app))?
            } else if matches!(id, RECORD_SCREEN | STOP) {
                // A shortcut the menu can't show leaves the item without one.
                MenuItemBuilder::with_id(id, id)
                    .accelerator(record_shortcut)
                    .build(app)
                    .or_else(|_| b.build(app))?
            } else {
                b.build(app)?
            };
            items.insert(id.to_string(), item);
        }
        Ok(TrayMenu {
            app: app.clone(),
            menu,
            items,
            separator: PredefinedMenuItem::separator(app)?,
            shown: vec![],
            last: vec![],
        })
    }

    /// Shows `accelerator` on Record Screen and Stop (a changed record shortcut). Call it off
    /// the main thread, under the menu lock as [`TrayMenu::render`] is: the item setters
    /// marshal to the main thread and wait for it, so the main thread must never hold that lock.
    pub fn set_shortcut(&self, accelerator: &str) -> tauri::Result<()> {
        let mut result = Ok(());
        for id in [RECORD_SCREEN, STOP] {
            if let Some(item) = self.items.get(id) {
                if let Err(e) = item.set_accelerator(Some(accelerator)) {
                    result = result.and(Err(e));
                }
            }
        }
        result
    }

    /// Puts `model` in the menu: moves lines in and out only when the set changed, and sets
    /// every line's text and state.
    pub fn render(&mut self, model: &[MenuItem]) {
        if self.last == model {
            return;
        }
        let ids: Vec<String> = model
            .iter()
            .map(|i| i.id.clone())
            .filter(|id| id != TAKE_SCREENSHOT)
            .collect();
        if ids != self.shown {
            for id in std::mem::take(&mut self.shown) {
                if id == SEPARATOR {
                    let _ = self.menu.remove(&self.separator);
                } else if let Some(item) = self.items.get(&id) {
                    let _ = self.menu.remove(item);
                }
                // An export's lines go with its job.
                if id.starts_with(EXPORT_HEADER) || id.starts_with(CANCEL_EXPORT) {
                    self.items.remove(&id);
                }
            }
            for m in model {
                if !self.items.contains_key(&m.id) && self.is_export_line(&m.id) {
                    match MenuItemBuilder::with_id(m.id.clone(), label(m)).build(&self.app) {
                        Ok(item) => {
                            self.items.insert(m.id.clone(), item);
                        }
                        Err(e) => eprintln!("recording: the menu can't make {}: {e}", m.id),
                    }
                }
            }
            self.insert(model);
            self.shown = ids;
        }
        for m in model {
            if self.last.contains(m) {
                continue;
            }
            if let Some(item) = self.items.get(&m.id) {
                let _ = item.set_text(label(m));
                let _ = item.set_enabled(m.enabled);
            }
        }
        self.last = model.to_vec();
    }

    fn is_export_line(&self, id: &str) -> bool {
        id.starts_with(EXPORT_HEADER) || id.starts_with(CANCEL_EXPORT)
    }

    /// Lines before Take Screenshot go just above it, the rest just below it (after Show
    /// Screenshot Editor when that is there).
    fn insert(&self, model: &[MenuItem]) {
        let pos = |id: &str| {
            self.menu
                .items()
                .ok()
                .and_then(|items| items.iter().position(|i| i.id() == id))
        };
        let Some(split) = model.iter().position(|m| m.id == TAKE_SCREENSHOT) else {
            return;
        };
        let Some(mut at) = pos(TAKE_SCREENSHOT) else {
            return;
        };
        for m in &model[..split] {
            self.insert_at(&m.id, at);
            at += 1;
        }
        at += 1;
        if pos(SHOW_SCREENSHOT_EDITOR) == Some(at) {
            at += 1;
        }
        for m in &model[split + 1..] {
            self.insert_at(&m.id, at);
            at += 1;
        }
    }

    fn insert_at(&self, id: &str, at: usize) {
        let r = if id == SEPARATOR {
            self.menu.insert(&self.separator, at)
        } else if let Some(item) = self.items.get(id) {
            self.menu.insert(item, at)
        } else {
            return;
        };
        if let Err(e) = r {
            eprintln!("recording: the menu can't show {id}: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(model: &[MenuItem]) -> Vec<&str> {
        model.iter().map(|i| i.id.as_str()).collect()
    }

    fn find<'a>(model: &'a [MenuItem], id: &str) -> &'a MenuItem {
        model.iter().find(|i| i.id == id).expect(id)
    }

    #[test]
    fn menu_items_for_phase() {
        // Idle on macOS 15: Record Screen enabled, with the shortcut.
        let idle = menu_model(Phase::Idle, true, 0, &[], false, None);
        assert_eq!(ids(&idle), [TAKE_SCREENSHOT, RECORD_SCREEN, EDIT_LAST]);
        let record = find(&idle, RECORD_SCREEN);
        assert_eq!(record.text, "Record Screen");
        assert!(record.enabled && record.record_accel);
        assert_eq!(record.accessory, None);
        assert_eq!(find(&idle, EDIT_LAST).text, "Edit Last Capture");
        assert!(find(&idle, EDIT_LAST).enabled);

        // Idle on macOS 14: greyed, saying why.
        let old = menu_model(Phase::Idle, false, 0, &[], false, None);
        let record = find(&old, RECORD_SCREEN);
        assert!(!record.enabled);
        assert_eq!(record.accessory.as_deref(), Some("Needs macOS 15"));
        assert_eq!(label(record), "Record Screen \u{2014} Needs macOS 15");

        // Recording: the header with the time, Stop, Pause, Restart, Discard, Back to Area; Take
        // Screenshot still works.
        let rec = menu_model(Phase::Recording, true, 42_900, &[], false, None);
        assert_eq!(
            ids(&rec),
            [
                HEADER,
                STOP,
                PAUSE_RESUME,
                RESTART,
                DISCARD,
                BACK,
                SEPARATOR,
                TAKE_SCREENSHOT
            ]
        );
        assert_eq!(find(&rec, BACK).text, "Back to Area");
        // A take with the mic: Mute Microphone after Pause, Unmute while muted.
        let with_mic = menu_model(Phase::Recording, true, 0, &[], false, Some(MicLine::Mute));
        assert_eq!(ids(&with_mic)[3], MIC);
        assert_eq!(find(&with_mic, MIC).text, "Mute Microphone");
        let muted = menu_model(Phase::Paused, true, 0, &[], false, Some(MicLine::Unmute));
        assert_eq!(find(&muted, MIC).text, "Unmute Microphone");
        // A take whose mic is off: Turn On Microphone, in the same place.
        let off = menu_model(Phase::Recording, true, 0, &[], false, Some(MicLine::TurnOn));
        assert_eq!(ids(&off)[3], MIC);
        assert_eq!(find(&off, MIC).text, "Turn On Microphone");
        assert!(find(&off, MIC).enabled);
        let header = find(&rec, HEADER);
        assert_eq!(header.text, "Recording · 0:42");
        assert!(!header.enabled);
        let stop = find(&rec, STOP);
        assert_eq!(stop.text, "Stop Recording");
        assert!(stop.enabled && stop.record_accel);
        assert_eq!(find(&rec, PAUSE_RESUME).text, "Pause");
        assert_eq!(find(&rec, RESTART).text, "Restart");
        assert_eq!(find(&rec, DISCARD).text, "Discard");
        assert!(find(&rec, TAKE_SCREENSHOT).enabled);
        let paused = menu_model(Phase::Paused, true, 61_000, &[], false, None);
        assert_eq!(find(&paused, PAUSE_RESUME).text, "Resume");
        assert_eq!(find(&paused, HEADER).text, "Recording · 1:01");

        // Ready, countdown and the editor: a recording is open, so both are greyed.
        for phase in [Phase::Ready, Phase::Countdown, Phase::Editing] {
            let m = menu_model(phase, true, 0, &[], false, None);
            assert_eq!(
                ids(&m),
                [TAKE_SCREENSHOT, RECORD_SCREEN, EDIT_LAST],
                "{phase:?}"
            );
            assert!(!find(&m, RECORD_SCREEN).enabled, "{phase:?}");
            assert!(!find(&m, EDIT_LAST).enabled, "{phase:?}");
            assert!(find(&m, TAKE_SCREENSHOT).enabled, "{phase:?}");
        }
    }

    #[test]
    fn a_failed_export_offers_try_again_and_the_editor() {
        let m = menu_model(Phase::Idle, true, 0, &[], true, None);
        assert_eq!(
            ids(&m),
            [
                FAILED_HEADER,
                RETRY_EXPORT,
                OPEN_FAILED,
                SEPARATOR,
                TAKE_SCREENSHOT,
                RECORD_SCREEN,
                EDIT_LAST
            ]
        );
        assert_eq!(find(&m, FAILED_HEADER).text, "Couldn't save the recording");
        assert!(!find(&m, FAILED_HEADER).enabled);
        assert_eq!(find(&m, RETRY_EXPORT).text, "Try again");
        assert_eq!(find(&m, OPEN_FAILED).text, "Open in editor");
        assert!(find(&m, RETRY_EXPORT).enabled && find(&m, OPEN_FAILED).enabled);
        // Gone once anything opens or exports.
        for phase in [Phase::Ready, Phase::Recording, Phase::Editing] {
            let m = menu_model(phase, true, 0, &[], true, None);
            assert!(!ids(&m).contains(&RETRY_EXPORT), "{phase:?}");
        }
    }

    fn export(id: JobId, format: Format, pct: u8) -> ExportStatus {
        ExportStatus {
            id,
            format,
            pct,
            dir: format!("/takes/{id}").into(),
            display: None,
        }
    }

    #[test]
    fn exports_get_a_header_and_cancel_each() {
        let jobs = [export(1, Format::Gif, 37), export(2, Format::Mp4, 12)];
        let m = menu_model(Phase::Idle, true, 0, &jobs, false, None);
        assert_eq!(
            ids(&m),
            [
                "rec-export:1",
                "rec-cancel-export:1",
                "rec-export:2",
                "rec-cancel-export:2",
                SEPARATOR,
                TAKE_SCREENSHOT,
                RECORD_SCREEN,
                EDIT_LAST
            ]
        );
        assert_eq!(m[0].text, "Making GIF · 37%");
        // MP4 is WEBM where the platform has no H.264 encoder.
        assert_eq!(
            m[2].text,
            format!("Making {} · 12%", format_name(Format::Mp4))
        );
        assert!(!m[0].enabled && !m[2].enabled);
        for (n, id) in [(1, 1), (3, 2)] {
            assert_eq!(m[n].id, cancel_export_id(id));
            assert_eq!(m[n].text, "Cancel Export");
            assert!(m[n].enabled);
        }
        assert!(find(&m, RECORD_SCREEN).enabled);
    }

    #[test]
    fn recording_menu_keeps_exports() {
        let jobs = [export(3, Format::Gif, 50)];
        let m = menu_model(Phase::Recording, true, 5_000, &jobs, false, None);
        assert_eq!(m[0].id, HEADER);
        assert_eq!(m[1].id, STOP);
        let back = m.iter().position(|i| i.id == BACK).unwrap();
        assert_eq!(m[back + 1].text, "Making GIF · 50%");
        assert_eq!(m[back + 2].id, cancel_export_id(3));
        assert_eq!(m.last().unwrap().id, TAKE_SCREENSHOT);
    }

    #[test]
    fn exports_sit_beside_a_failure() {
        let jobs = [export(4, Format::Mp4, 1)];
        let m = menu_model(Phase::Idle, true, 0, &jobs, true, None);
        assert!(ids(&m).contains(&RETRY_EXPORT));
        assert!(ids(&m).contains(&"rec-cancel-export:4"));
    }

    #[test]
    fn cancel_id_round_trips() {
        assert_eq!(parse_cancel_export(&cancel_export_id(7)), Some(7));
        assert_eq!(parse_cancel_export("rec-cancel-export:x"), None);
        assert_eq!(parse_cancel_export(RETRY_EXPORT), None);
    }

    #[test]
    fn elapsed_reads_as_minutes_and_seconds() {
        assert_eq!(fmt_elapsed(0), "0:00");
        assert_eq!(fmt_elapsed(9_999), "0:09");
        assert_eq!(fmt_elapsed(605_000), "10:05");
        assert_eq!(fmt_elapsed(3_723_000), "1:02:03");
    }
}
