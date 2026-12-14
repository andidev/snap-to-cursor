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
    pub format: Format,
    pub trim: Trim,
    pub export: Export,
    pub clicks: Vec<Click>,
    pub motion: Vec<Motion>,
    /// The recorder can't see clicks (Wayland): none seen doesn't mean none happened.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub clicks_unseen: bool,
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
