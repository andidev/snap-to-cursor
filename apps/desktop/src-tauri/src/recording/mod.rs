//! Screen recording: the data model and (in later tasks) the recorder, session and export.

pub mod events;
pub mod model;
pub mod motion;
pub mod settings;
pub mod tap;
// Used by the Mac and Windows recorders.
#[cfg_attr(not(any(target_os = "macos", target_os = "windows")), allow(dead_code))]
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
pub mod windows;
#[cfg(target_os = "windows")]
mod windows_audio;
#[cfg(target_os = "windows")]
mod windows_capture;
#[cfg(target_os = "windows")]
pub(crate) mod windows_encode;
#[cfg(target_os = "windows")]
mod windows_hooks;
#[cfg(target_os = "windows")]
mod windows_rules;
#[cfg(target_os = "windows")]
mod windows_writer;
