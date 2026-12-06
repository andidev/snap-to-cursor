//! GStreamer on Linux: initialisation, element lookup, and the AppImage's switch to the
//! system's GStreamer.

use super::linux_rules::system_gst_plan;
use gstreamer as gst;
use std::ffi::CString;
use std::path::PathBuf;
use std::sync::OnceLock;

/// Whether a link currently pointing at `current_target` (None: no link) must be (re)made to
/// point at `want`. An existing right link is left alone: another instance may be using it.
fn link_needs_update(current_target: Option<&str>, want: &str) -> bool {
    current_target != Some(want)
}

/// Whether the private dir is ours alone: owned by `uid` with mode exactly 0700.
fn dir_is_private(uid: u32, owner: u32, mode: u32) -> bool {
    owner == uid && mode & 0o7777 == 0o700
}

/// Make (if needed) and check the private dir; None, after logging, if it isn't safe to use.
fn private_dir(path: &std::path::Path) -> Option<()> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    let made = std::fs::DirBuilder::new().mode(0o700).create(path);
    if let Err(e) = made {
        if e.kind() != std::io::ErrorKind::AlreadyExists {
            eprintln!("system gstreamer: can't make {}: {e}", path.display());
            return None;
        }
    }
    // SAFETY: getuid has no preconditions.
    let uid = unsafe { libc::getuid() };
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() && dir_is_private(uid, m.uid(), m.mode()) => Some(()),
        _ => {
            eprintln!("system gstreamer: {} isn't a private directory of ours; skipping", path.display());
            None
        }
    }
}

/// Inside an AppImage (which bundles `libgst*` but no plugins), re-exec once with the system's
/// GStreamer first on `LD_LIBRARY_PATH` and its plugin path set. Call first in `main`, before any
/// thread or WebKit starts. Any failure logs and carries on unchanged.
pub fn use_system_gstreamer() {
    let appimage = std::env::var("APPIMAGE").ok();
    let marker = std::env::var("SNAPTOCURSOR_SYSTEM_GST").ok();
    let Some(appdir) = std::env::var_os("APPDIR") else { return };
    let mut bundled: Vec<String> = std::fs::read_dir(PathBuf::from(appdir).join("usr/lib"))
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| n.starts_with("libgst") && n.ends_with(".so.0"))
                .collect()
        })
        .unwrap_or_default();
    bundled.sort();
    let base = match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(d) => PathBuf::from(d),
        // SAFETY: getuid has no preconditions.
        None => PathBuf::from(format!("/tmp/snaptocursor-gst-{}", unsafe { libc::getuid() })),
    };
    let dir_path = if std::env::var_os("XDG_RUNTIME_DIR").is_some() {
        base.join("snaptocursor-gst")
    } else {
        base
    };
    let dir = dir_path.to_string_lossy().into_owned();
    let old_ld = std::env::var("LD_LIBRARY_PATH").ok();
    let Some(plan) = system_gst_plan(
        appimage.as_deref(),
        marker.as_deref(),
        &bundled,
        &dir,
        old_ld.as_deref(),
        &|n| std::env::var_os(n).is_some(),
        &|p| std::path::Path::new(p).exists(),
    ) else {
        if appimage.is_some() && marker.is_none() && !bundled.is_empty() {
            eprintln!("system gstreamer: a bundled GStreamer library is missing on this system; using the bundled one");
        }
        return;
    };
    if private_dir(&dir_path).is_none() {
        return;
    }
    for (link, target) in &plan.links {
        let current = std::fs::read_link(link).ok();
        let current = current.as_deref().and_then(|p| p.to_str());
        if !link_needs_update(current, target) {
            continue;
        }
        let _ = std::fs::remove_file(link);
        if let Err(e) = std::os::unix::fs::symlink(target, link) {
            eprintln!("system gstreamer: can't link {link}: {e}");
            return;
        }
    }
    let saved: Vec<_> = plan.env.iter().map(|(k, _)| (*k, std::env::var_os(k))).collect();
    for (k, v) in &plan.env {
        std::env::set_var(k, v);
    }
    let args: Vec<CString> = std::env::args_os()
        .filter_map(|a| {
            use std::os::unix::ffi::OsStrExt;
            CString::new(a.as_bytes()).ok()
        })
        .collect();
    let mut argv: Vec<*const libc::c_char> = args.iter().map(|a| a.as_ptr()).collect();
    argv.push(std::ptr::null());
    let exe = CString::new("/proc/self/exe").unwrap();
    // SAFETY: `exe` and every `argv` entry are NUL-terminated and outlive the call, and `argv`
    // ends with a null pointer. execv only returns on failure.
    unsafe { libc::execv(exe.as_ptr(), argv.as_ptr()) };
    eprintln!("system gstreamer: exec failed: {}", std::io::Error::last_os_error());
    // Carry on unchanged.
    for (k, old) in saved {
        match old {
            Some(v) => std::env::set_var(k, v),
            None => std::env::remove_var(k),
        }
    }
}

/// Initialise GStreamer once; later calls return the first result.
pub fn init() -> anyhow::Result<()> {
    static INIT: OnceLock<Result<(), String>> = OnceLock::new();
    INIT.get_or_init(|| gst::init().map_err(|e| e.to_string()))
        .clone()
        .map_err(|e| anyhow::anyhow!("GStreamer didn't start: {e}"))
}

/// Whether the GStreamer registry has this element (false if GStreamer won't start).
pub fn has(element: &str) -> bool {
    init().is_ok() && gst::ElementFactory::find(element).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

#[test]    fn link_is_left_alone_when_right() {        assert!(!link_needs_update(Some("/usr/lib/a"), "/usr/lib/a"));        assert!(link_needs_update(Some("/old"), "/usr/lib/a"));        assert!(link_needs_update(None, "/usr/lib/a"));    }    #[test]    fn private_dir_must_be_ours_and_0700() {        assert!(dir_is_private(1000, 1000, 0o40700));        assert!(!dir_is_private(1000, 0, 0o40700));        assert!(!dir_is_private(1000, 1000, 0o40755));        assert!(!dir_is_private(1000, 1000, 0o41700));    }
    #[test]
    #[ignore]
    fn lx_gst_finds_the_recording_elements() {
        init().unwrap();
        for e in [
            "pipewiresrc", "vp8enc", "opusenc", "webmmux", "vp8dec", "matroskademux", "pulsesrc",
            "appsrc", "appsink", "videocrop",
        ] {
            assert!(has(e), "missing element {e}");
        }
    }
}
