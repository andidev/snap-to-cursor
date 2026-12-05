//! Screen recording: the data model and (in later tasks) the recorder, session and export.

pub mod events;
pub mod model;
pub mod motion;
pub mod settings;
pub mod tap;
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
