//! GStreamer on Linux: initialisation, element lookup, and the AppImage's switch to the
//! system's GStreamer.

use super::linux_rules::system_gst_plan;
use gstreamer as gst;
use std::ffi::CString;
use std::path::PathBuf;
use std::sync::OnceLock;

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
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("snaptocursor-gst").to_string_lossy().into_owned();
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
        return;
    };
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("system gstreamer: can't make {dir}: {e}");
        return;
    }
    for (link, target) in &plan.links {
        let _ = std::fs::remove_file(link);
        if let Err(e) = std::os::unix::fs::symlink(target, link) {
            eprintln!("system gstreamer: can't link {link}: {e}");
            return;
        }
    }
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
