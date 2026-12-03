//! Linux paste delivery: a stub until the clipboard and paste keys are built. Nothing is
//! written, so a capture is never reported as copied when it was not.

use std::path::PathBuf;

use super::{
    Delivery, DeliveryMode, DeliveryResult, NotificationStatus, PasteInput, PermissionPane,
    Permissions,
};

pub struct LinuxDelivery;

impl LinuxDelivery {
    pub fn new(_overrides_file: PathBuf) -> Self {
        LinuxDelivery
    }

    /// The debug dry-run hook; there is nothing to skip yet.
    pub fn set_dry_run(&self, _on: bool) {}
}

impl Delivery for LinuxDelivery {
    fn paste(&self, _cap: &PasteInput) -> DeliveryResult {
        DeliveryResult::failed_os(
            DeliveryMode::Paste,
            "Paste isn't built for Linux yet. Use Save to folder.".into(),
        )
    }
}

pub struct LinuxPermissions;

impl Permissions for LinuxPermissions {
    /// Linux has no Accessibility permission to ask for.
    fn accessibility(&self) -> bool {
        true
    }

    fn notifications(&self) -> NotificationStatus {
        NotificationStatus::NotDetermined
    }

    fn prompt_accessibility(&self) {}

    fn open_settings(&self, _which: PermissionPane) {}
}
