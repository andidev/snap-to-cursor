//! Screen recording: the data model and (in later tasks) the recorder, session and export.

pub mod events;
pub mod model;
pub mod motion;
pub mod settings;
pub mod tap;
// Used by the Mac recorder; the Windows one comes in a later task.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod capture_rules;
pub mod contact;
pub mod deliver;
pub mod frames;
pub mod gif;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "macos")]
mod macos_export;
#[cfg(target_os = "macos")]
mod macos_rules;
#[cfg(target_os = "macos")]
mod macos_stream;
pub mod recorder;
pub mod serve;
pub mod session;
pub mod tray;
pub mod ui;
#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub(crate) mod windows_encode;
#[cfg(target_os = "windows")]
mod windows_rules;
#[cfg(target_os = "windows")]
mod windows_audio;
