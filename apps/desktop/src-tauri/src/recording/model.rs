//! The `media` block of a recording's record: what was captured, how, and the export state.
//! Times are in take time (ms); pixels are recording pixels.

use serde::{Deserialize, Serialize};

use crate::screenshot::Rect;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Display { id: u32 },
    Area { display: u32, rect: Rect },
    Window { id: u32, title: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Audio {
    None,
    Mic,
    Computer,
    Both,
}

impl Audio {
    /// The audio of a take that had the mic and/or computer audio on.
    pub fn of(mic: bool, computer: bool) -> Audio {
        match (mic, computer) {
            (true, true) => Audio::Both,
            (true, false) => Audio::Mic,
            (false, true) => Audio::Computer,
            (false, false) => Audio::None,
        }
    }

    pub fn has_mic(self) -> bool {
        matches!(self, Audio::Mic | Audio::Both)
    }

    pub fn has_computer(self) -> bool {
        matches!(self, Audio::Computer | Audio::Both)
    }

    /// The same audio with computer audio left out.
    pub fn without_computer(self) -> Audio {
        match self {
            Audio::Computer => Audio::None,
            Audio::Both => Audio::Mic,
            a => a,
        }
    }

    /// The same audio with the mic left out.
    pub fn without_mic(self) -> Audio {
        match self {
            Audio::Mic => Audio::None,
            Audio::Both => Audio::Computer,
            a => a,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Mp4,
    Gif,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Export {
    Pending,
    Ready,
    Failed { reason: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Click {
    pub t_ms: u64,
    pub x: u32,
    pub y: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Motion {
    pub start_ms: u64,
    pub end_ms: u64,
    /// x, y, width, height
    pub rect: (u32, u32, u32, u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trim {
    pub start_ms: u64,
    pub end_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Media {
    pub source: Source,
    pub duration_ms: u64,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub audio: Audio,
    /// When the mic was lost (take time): the recording went on without it from there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mic_stopped_ms: Option<u64>,
    /// Take time the mic first came on during the take; `None` = from the start (or never:
    /// `audio` says which). Old records read as from the start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mic_started_ms: Option<u64>,
    /// Take time computer audio first came on during the take; as `mic_started_ms`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub computer_started_ms: Option<u64>,
    pub format: Format,
    pub trim: Trim,
    pub export: Export,
    pub clicks: Vec<Click>,
    pub motion: Vec<Motion>,
    /// The recorder can't see clicks (Wayland): none seen doesn't mean none happened.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub clicks_unseen: bool,
    /// Which sources the owner muted in the editor (whole take). Only a take that recorded
    /// both sources, with both sidecars beside it, can be muted.
    #[serde(default, skip_serializing_if = "Muted::is_none")]
    pub muted: Muted,
    /// A video opened from a card's Edit: the file it was opened from. Its exports (Try again
    /// too, after a restart) are saved beside that file, and it can't become a GIF.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opened_from: Option<std::path::PathBuf>,
    /// Opened from a file and not exported since: the folder only holds a link to (or a copy
    /// of) the file, so Esc, or the next launch, removes it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub scratch: bool,
    /// Picked with ⌥ and exported without the editor: its Done card (after Try again too)
    /// offers Edit.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skipped_editor: bool,
}

/// The sources muted for a whole take.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Muted {
    #[serde(default)]
    pub mic: bool,
    #[serde(default)]
    pub computer: bool,
}

impl Muted {
    pub fn is_none(&self) -> bool {
        !self.mic && !self.computer
    }
}

impl Media {
    /// What is muted of the sources the take has: a muted flag for a source it never had is
    /// a stray, not a mute.
    pub fn effective_muted(&self) -> Muted {
        Muted {
            mic: self.muted.mic && matches!(self.audio, Audio::Mic | Audio::Both),
            computer: self.muted.computer && matches!(self.audio, Audio::Computer | Audio::Both),
        }
    }
}

#[cfg(test)]
mod muted_tests {
    use super::*;

    fn media() -> Media {
        Media {
            source: Source::Display { id: 1 },
            duration_ms: 1000,
            width: 10,
            height: 10,
            fps: 30,
            audio: Audio::Both,
            mic_stopped_ms: None,
            mic_started_ms: None,
            computer_started_ms: None,
            format: Format::Mp4,
            trim: Trim {
                start_ms: 0,
                end_ms: 1000,
            },
            export: Export::Pending,
            clicks: vec![],
            motion: vec![],
            clicks_unseen: false,
            muted: Muted::default(),
            opened_from: None,
            scratch: false,
            skipped_editor: false,
        }
    }

    #[test]
    fn media_without_started_times_reads_as_from_the_start() {
        let json = serde_json::to_value(media()).unwrap();
        assert!(json.get("mic_started_ms").is_none() && json.get("computer_started_ms").is_none());
        let mut m = media();
        m.mic_started_ms = Some(2_000);
        let back: Media = serde_json::from_value(serde_json::to_value(&m).unwrap()).unwrap();
        assert_eq!(back.mic_started_ms, Some(2_000));
    }

    #[test]
    fn audio_of_names_both_sources() {
        assert_eq!(Audio::of(true, true), Audio::Both);
        assert_eq!(Audio::of(false, true), Audio::Computer);
        assert!(Audio::Both.has_mic() && !Audio::Computer.has_mic());
        assert!(Audio::Both.has_computer() && !Audio::Mic.has_computer());
        assert_eq!(Audio::Both.without_computer(), Audio::Mic);
    }

    #[test]
    fn media_without_muted_reads_as_none() {
        let json = serde_json::to_value(media()).unwrap();
        assert!(json.get("muted").is_none());
        let m: Media = serde_json::from_value(json).unwrap();
        assert_eq!(m.muted, Muted::default());
        assert!(m.muted.is_none());
        let mut muted = media();
        muted.muted.mic = true;
        let json = serde_json::to_value(&muted).unwrap();
        assert_eq!(json["muted"]["mic"], true);
        assert_eq!(serde_json::from_value::<Media>(json).unwrap(), muted);
    }

    #[test]
    fn effective_mutes_are_of_the_takes_own_sources() {
        let mut m = media();
        m.muted = Muted {
            mic: true,
            computer: true,
        };
        assert_eq!(m.effective_muted(), m.muted);
        m.audio = Audio::Mic;
        assert_eq!(
            m.effective_muted(),
            Muted {
                mic: true,
                computer: false
            }
        );
        m.audio = Audio::Computer;
        assert_eq!(
            m.effective_muted(),
            Muted {
                mic: false,
                computer: true
            }
        );
        m.audio = Audio::None;
        assert!(m.effective_muted().is_none());
    }
}
