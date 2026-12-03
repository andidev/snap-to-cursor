//! Linux rules that need no Linux to run, so they are tested on every OS: where per-user data
//! lives, the owner's display name, and what an AppImage changes about launching and updating.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// The per-user data folder the app's own folder sits in: `$XDG_DATA_HOME`, or
/// `~/.local/share`. The XDG spec says a relative or empty `XDG_DATA_HOME` is ignored.
pub fn xdg_data_base(xdg_data_home: Option<&OsStr>, home: Option<&OsStr>) -> Option<PathBuf> {
    if let Some(dir) = xdg_data_home.map(Path::new).filter(|p| p.is_absolute()) {
        return Some(dir.to_path_buf());
    }
    let home = home.filter(|h| !h.is_empty())?;
    Some(Path::new(home).join(".local/share"))
}

/// The `PRETTY_HOSTNAME` of an `/etc/machine-info` file (the name the owner gave the computer),
/// with its quotes removed. `None` when absent or empty.
pub fn pretty_hostname(machine_info: &str) -> Option<String> {
    let value = machine_info
        .lines()
        .find_map(|line| line.trim().strip_prefix("PRETTY_HOSTNAME="))?
        .trim();
    let unquoted = ['"', '\'']
        .iter()
        .find_map(|q| value.strip_prefix(*q).and_then(|v| v.strip_suffix(*q)))
        .unwrap_or(value);
    (!unquoted.is_empty()).then(|| unquoted.to_string())
}

/// What to start to relaunch the app: the `.AppImage` file itself when running from one (the
/// running binary sits in a temporary mount that vanishes on exit), else the running binary.
pub fn launch_target(appimage: Option<&OsStr>, current_exe: &Path) -> PathBuf {
    match appimage.filter(|a| !a.is_empty()) {
        Some(image) => PathBuf::from(image),
        None => current_exe.to_path_buf(),
    }
}

/// Only an AppImage can replace itself; a package manager owns every other install.
pub fn self_update_allowed(appimage: Option<&OsStr>) -> bool {
    appimage.is_some_and(|a| !a.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn xdg_data_base_prefers_absolute_xdg_data_home() {
        assert_eq!(
            xdg_data_base(Some("/x/data".as_ref()), Some("/home/a".as_ref())),
            Some("/x/data".into())
        );
        assert_eq!(
            xdg_data_base(Some("rel".as_ref()), Some("/home/a".as_ref())),
            Some("/home/a/.local/share".into())
        );
        assert_eq!(
            xdg_data_base(Some("".as_ref()), Some("/home/a".as_ref())),
            Some("/home/a/.local/share".into())
        );
        assert_eq!(xdg_data_base(None, None), None);
    }
    #[test]
    fn pretty_hostname_reads_machine_info() {
        assert_eq!(
            pretty_hostname("PRETTY_HOSTNAME=\"Anders' Laptop\"\nCHASSIS=laptop\n").as_deref(),
            Some("Anders' Laptop")
        );
        assert_eq!(
            pretty_hostname("PRETTY_HOSTNAME=box\n").as_deref(),
            Some("box")
        );
        assert_eq!(pretty_hostname("PRETTY_HOSTNAME=\n"), None);
        assert_eq!(pretty_hostname(""), None);
    }
    #[test]
    fn appimage_decides_launch_and_update() {
        let exe = Path::new("/tmp/.mount_Snap123/usr/bin/snaptocursor");
        assert_eq!(
            launch_target(Some("/home/a/Apps/SnapToCursor.AppImage".as_ref()), exe),
            PathBuf::from("/home/a/Apps/SnapToCursor.AppImage")
        );
        assert_eq!(
            launch_target(None, Path::new("/usr/bin/snaptocursor")),
            PathBuf::from("/usr/bin/snaptocursor")
        );
        assert!(self_update_allowed(Some("/x.AppImage".as_ref())));
        assert!(!self_update_allowed(None));
        assert!(!self_update_allowed(Some("".as_ref())));
    }
}
