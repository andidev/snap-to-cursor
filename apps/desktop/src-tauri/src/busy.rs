//! One busy check: whether anything the owner started is under way, so an update installed
//! by itself never restarts the app in the middle of it. Each signal is read lock-free or
//! under its owner's lock (see [`gather`] for how long that can take); the rule itself
//! ([`blocks`]) is pure.

use std::sync::Arc;

use tauri::{AppHandle, Manager};

use crate::commands::SettingsState;
use crate::recording::session::Phase;
use crate::recording::ui::Recording;

/// What is under way now, one field per signal.
#[derive(Default, Clone, Copy, Debug)]
pub struct Busy {
    /// A recording is set up, counting down (the start-key wait included), running or paused.
    pub recording: bool,
    /// A screenshot or video picker is open.
    pub picker: bool,
    /// A screenshot or video editor is open.
    pub editor: bool,
    /// A recording's export is running.
    pub export: bool,
    /// An agent's request waits for a capture.
    pub agent_waiting: bool,
    /// A phone is uploading a capture, or one is being saved.
    pub phone_upload: bool,
    /// A phone's pairing request waits for an answer.
    pub pairing: bool,
    /// Settings or Connect a Phone is open.
    pub window: bool,
}

/// The quiet moment an update would restart at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    /// Just launched, with no keyboard or mouse input since.
    Launch,
    /// No input for a while.
    Idle,
    /// Woken from sleep, with no input since.
    Wake,
}

/// Whether `b` keeps an update from restarting the app at `moment`. An open Settings or
/// Connect a Phone window is left open and forgotten after a long idle, so it doesn't wait
/// then.
pub fn blocks(b: &Busy, moment: Moment) -> bool {
    let Busy {
        recording,
        picker,
        editor,
        export,
        agent_waiting,
        phone_upload,
        pairing,
        window,
    } = *b;
    recording
        || picker
        || editor
        || export
        || agent_waiting
        || phone_upload
        || pairing
        || (window && moment != Moment::Idle)
}

/// Reads every signal now. A missing managed state counts as not busy for that signal.
///
/// It can block: the screenshot session's lock is held across a pick's PNG encode, disk write
/// and clipboard work (a few hundred ms), and on macOS a window's `is_visible` waits on the main
/// thread. Call it off the main thread, and off any thread the main thread waits on.
pub fn gather(app: &AppHandle) -> Busy {
    let rec = app
        .try_state::<Arc<Recording>>()
        .map(|r| r.inner().session.clone());
    let settings = app
        .try_state::<Arc<SettingsState>>()
        .map(|s| s.inner().clone());
    Busy {
        // A Video pick on its way to the recording counts from before the picker ends.
        recording: crate::recording::ui::holds_paste(app)
            || crate::recording::ui::starting_from_pick(),
        picker: crate::screenshot::ui::picker_open(),
        // A stopped take is Editing, and a screenshot pick is under way, a moment before the
        // editor window is built (the picker's overlays are already hidden): both count.
        editor: crate::app::editor_open()
            || rec
                .as_ref()
                .is_some_and(|s| s.current_phase() == Phase::Editing)
            || app
                .try_state::<Arc<crate::screenshot::session::Session>>()
                .is_some_and(|s| s.active()),
        export: rec.as_ref().is_some_and(|s| s.exports_running()),
        agent_waiting: settings
            .as_ref()
            .is_some_and(|s| !s.queue.pending().is_empty()),
        phone_upload: settings
            .as_ref()
            .and_then(|s| s.phone_service.as_ref())
            .is_some_and(|p| p.uploads().busy()),
        pairing: settings
            .as_ref()
            .is_some_and(|s| s.pair_requests.pending().is_some()),
        window: crate::app::settings_or_pair_open(app),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOMENTS: [Moment; 3] = [Moment::Launch, Moment::Idle, Moment::Wake];

    /// `Busy` with only the field `set` sets.
    fn only(set: fn(&mut Busy)) -> Busy {
        let mut b = Busy::default();
        set(&mut b);
        b
    }

    #[test]
    fn nothing_running_is_quiet() {
        for m in MOMENTS {
            assert!(!blocks(&Busy::default(), m), "{m:?}");
        }
    }

    #[test]
    fn each_signal_blocks() {
        type Signal = (&'static str, fn(&mut Busy));
        let signals: [Signal; 7] = [
            ("recording", |b| b.recording = true),
            ("picker", |b| b.picker = true),
            ("editor", |b| b.editor = true),
            ("export", |b| b.export = true),
            ("agent_waiting", |b| b.agent_waiting = true),
            ("phone_upload", |b| b.phone_upload = true),
            ("pairing", |b| b.pairing = true),
        ];
        for (name, set) in signals {
            for m in MOMENTS {
                assert!(blocks(&only(set), m), "{name} at {m:?}");
            }
        }
        for m in [Moment::Launch, Moment::Wake] {
            assert!(blocks(&only(|b| b.window = true), m), "window at {m:?}");
        }
    }

    #[test]
    fn an_open_settings_window_waits_except_when_idle() {
        let window = only(|b| b.window = true);
        assert!(blocks(&window, Moment::Launch));
        assert!(blocks(&window, Moment::Wake));
        assert!(!blocks(&window, Moment::Idle));
        // Anything else still blocks at Idle with the window open.
        let both = Busy {
            window: true,
            recording: true,
            ..Busy::default()
        };
        assert!(blocks(&both, Moment::Idle));
    }
}
