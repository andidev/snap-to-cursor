//! The recording's own keys: global shortcuts registered only while they mean something, so
//! the rest of the time they reach the other apps. Plain keys are out (you type while
//! recording): ⌃⌘ on macOS, after its screen recorder's ⌃⌘Esc; Ctrl+Alt+Shift elsewhere, since
//! Ctrl+Alt alone is AltGr on many keyboards and types characters. Esc alone is taken only in
//! a take's first seconds, to go back from a recording started by mistake.

use std::time::Duration;

use tauri_plugin_global_shortcut::{Code, Modifiers, Shortcut};

use crate::recording::session::Phase;

/// How long Esc alone goes back after a take starts.
pub const ESC_WINDOW: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// Esc, in a take's first seconds: back to the waiting screen.
    Esc,
    /// Back to the waiting screen (from it: closes).
    Back,
    Pause,
    Mic,
    Restart,
    Discard,
}

impl Key {
    pub const ALL: [Key; 6] = [Key::Esc, Key::Back, Key::Pause, Key::Mic, Key::Restart, Key::Discard];

    fn code(self) -> Code {
        match self {
            Key::Esc | Key::Back => Code::Escape,
            Key::Pause => Code::KeyP,
            Key::Mic => Code::KeyM,
            Key::Restart => Code::KeyR,
            Key::Discard => Code::Backspace,
        }
    }

    pub fn shortcut(self) -> Shortcut {
        if self == Key::Esc {
            return Shortcut::new(None, Code::Escape);
        }
        let mods = if cfg!(target_os = "macos") {
            Modifiers::CONTROL | Modifiers::SUPER
        } else {
            Modifiers::CONTROL | Modifiers::ALT | Modifiers::SHIFT
        };
        Shortcut::new(Some(mods), self.code())
    }

    /// The key as a menu accelerator.
    pub fn accelerator(self) -> &'static str {
        let mac = cfg!(target_os = "macos");
        match self {
            Key::Esc => "Escape",
            Key::Back if mac => "Ctrl+Cmd+Escape",
            Key::Back => "Ctrl+Alt+Shift+Escape",
            Key::Pause if mac => "Ctrl+Cmd+P",
            Key::Pause => "Ctrl+Alt+Shift+P",
            Key::Mic if mac => "Ctrl+Cmd+M",
            Key::Mic => "Ctrl+Alt+Shift+M",
            Key::Restart if mac => "Ctrl+Cmd+R",
            Key::Restart => "Ctrl+Alt+Shift+R",
            Key::Discard if mac => "Ctrl+Cmd+Backspace",
            Key::Discard => "Ctrl+Alt+Shift+Backspace",
        }
    }

    pub fn of(shortcut: &Shortcut) -> Option<Key> {
        Key::ALL.into_iter().find(|k| k.shortcut() == *shortcut)
    }
}

/// The keys live in `phase`: ⌃⌘Esc on the waiting screen (it closes there), all of them while
/// a take records or is paused, and Esc alone only within `esc` (the take's first seconds).
pub fn wanted(phase: Phase, esc: bool) -> Vec<Key> {
    match phase {
        Phase::Ready | Phase::Countdown => vec![Key::Back],
        Phase::Recording | Phase::Paused => Key::ALL
            .into_iter()
            .filter(|k| *k != Key::Esc || esc)
            .collect(),
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_live_only_while_they_mean_something() {
        assert!(wanted(Phase::Idle, true).is_empty());
        assert!(wanted(Phase::Editing, true).is_empty());
        assert_eq!(wanted(Phase::Countdown, true), vec![Key::Back]);
        assert_eq!(wanted(Phase::Ready, false), vec![Key::Back]);
        assert_eq!(wanted(Phase::Recording, true), Key::ALL.to_vec());
        let later = wanted(Phase::Paused, false);
        assert!(!later.contains(&Key::Esc));
        assert_eq!(later.len(), 5);
    }

    #[test]
    fn every_key_is_its_own_shortcut_and_never_a_plain_letter() {
        for k in Key::ALL {
            assert_eq!(Key::of(&k.shortcut()), Some(k));
            if k != Key::Esc {
                assert!(k.shortcut().mods.contains(Modifiers::CONTROL));
            }
            // The menu can show it.
            assert!(k.accelerator().parse::<Shortcut>().is_ok(), "{}", k.accelerator());
        }
        assert_eq!(Key::of(&Shortcut::new(None, Code::KeyP)), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_uses_control_command() {
        assert_eq!(Key::Pause.shortcut(), "Ctrl+Cmd+P".parse::<Shortcut>().unwrap());
        assert_eq!(Key::Back.shortcut(), "Control+Command+Escape".parse::<Shortcut>().unwrap());
    }
}
