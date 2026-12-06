//! Pure rules for Linux recording (no I/O, so they test anywhere).

/// What to do inside an AppImage so GStreamer is the system's.
#[derive(Debug, PartialEq)]
pub struct GstPlan {
    /// (link path in the private dir, system library it points to), one per bundled lib.
    pub links: Vec<(String, String)>,
    /// Environment variables to set before re-executing.
    pub env: Vec<(&'static str, String)>,
}

const SYSTEM_LIB_DIRS: [&str; 3] = ["/usr/lib/x86_64-linux-gnu", "/usr/lib64", "/usr/lib"];
const SCANNERS: [&str; 3] = [
    "/usr/lib/x86_64-linux-gnu/gstreamer1.0/gstreamer-1.0/gst-plugin-scanner",
    "/usr/libexec/gstreamer-1.0/gst-plugin-scanner",
    "/usr/lib/gstreamer1.0/gstreamer-1.0/gst-plugin-scanner",
];

/// What to do inside an AppImage so GStreamer is the system's: the AppImage bundles
/// `libgst*.so.0` but no plugins, and a core older than the plugins refuses them. None unless
/// `appimage` ($APPIMAGE) is set, `marker` (SNAPTOCURSOR_SYSTEM_GST) is not, `bundled` (the
/// `libgst*.so.0` names in $APPDIR/usr/lib) is non-empty, and each exists in the system lib dir
/// (the first of the usual dirs holding `libgstreamer-1.0.so.0`). `set` says whether an
/// environment variable is set, `existing` whether a path exists.
pub fn system_gst_plan(
    appimage: Option<&str>,
    marker: Option<&str>,
    bundled: &[String],
    dir: &str,
    old_ld: Option<&str>,
    set: &dyn Fn(&str) -> bool,
    existing: &dyn Fn(&str) -> bool,
) -> Option<GstPlan> {
    if appimage.is_none() || marker.is_some() || bundled.is_empty() {
        return None;
    }
    let libdir = SYSTEM_LIB_DIRS
        .iter()
        .find(|d| existing(&format!("{d}/libgstreamer-1.0.so.0")))?;
    let mut links = Vec::new();
    for lib in bundled {
        let target = format!("{libdir}/{lib}");
        if !existing(&target) {
            return None;
        }
        links.push((format!("{dir}/{lib}"), target));
    }
    let ld = match old_ld {
        Some(old) if !old.is_empty() => format!("{dir}:{old}"),
        _ => dir.to_string(),
    };
    let mut env = vec![("LD_LIBRARY_PATH", ld)];
    if !set("GST_PLUGIN_SYSTEM_PATH_1_0") {
        env.push(("GST_PLUGIN_SYSTEM_PATH_1_0", format!("{libdir}/gstreamer-1.0")));
    }
    if !set("GST_PLUGIN_SCANNER_1_0") {
        if let Some(s) = SCANNERS.iter().find(|s| existing(s)) {
            env.push(("GST_PLUGIN_SCANNER_1_0", s.to_string()));
        }
    }
    env.push(("SNAPTOCURSOR_SYSTEM_GST", "1".to_string()));
    Some(GstPlan { links, env })
}

/// The video encoder for an export.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VideoEncoder {
    /// An H.264 encoder element, for an MP4.
    H264(&'static str),
    /// No H.264 encoder: VP8, for a WebM.
    Vp8,
}

/// H.264 encoders we use, hardware first. Never `x264enc` (GPL), even when installed.
const H264_ENCODERS: [&str; 4] = ["vah264enc", "vaapih264enc", "nvh264enc", "openh264enc"];

/// The first H.264 encoder GStreamer has, else VP8.
pub fn encoder_choice(has: &dyn Fn(&str) -> bool) -> VideoEncoder {
    H264_ENCODERS
        .iter()
        .find(|e| has(e))
        .map(|e| VideoEncoder::H264(e))
        .unwrap_or(VideoEncoder::Vp8)
}

/// The audio encoder for an MP4: AAC when there is one we may use, else Opus in MP4. Never
/// `avenc_aac` (gst-libav is ffmpeg).
pub fn mp4_audio_encoder(has: &dyn Fn(&str) -> bool) -> &'static str {
    ["fdkaacenc", "voaacenc"]
        .into_iter()
        .find(|e| has(e))
        .unwrap_or("opusenc")
}

/// The bitrate property of an H.264 encoder and its value for 6 Mbit/s in that encoder's unit
/// (`openh264enc` counts bit/s, the hardware ones kbit/s).
pub fn h264_bitrate(encoder: &str) -> (&'static str, u32) {
    match encoder {
        "openh264enc" => ("bitrate", 6_000_000),
        _ => ("bitrate", 6_000),
    }
}

/// Whether an export to `out` is an MP4 (by its extension); anything else is a WebM.
pub fn export_is_mp4(out: &std::path::Path) -> bool {
    out.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("mp4"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn libs(names: &[&str]) -> Vec<String> {
        names.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn system_gst_only_in_an_appimage() {
        let all = |_: &str| true;
        let none = |_: &str| false;
        let b = libs(&["libgstreamer-1.0.so.0"]);
        assert_eq!(system_gst_plan(None, None, &b, "/d", None, &none, &all), None);
        assert_eq!(system_gst_plan(Some("/a.AppImage"), Some("1"), &b, "/d", None, &none, &all), None);
        assert_eq!(system_gst_plan(Some("/a.AppImage"), None, &[], "/d", None, &none, &all), None);
        assert!(system_gst_plan(Some("/a.AppImage"), None, &b, "/d", None, &none, &all).is_some());
    }

    #[test]
    fn system_gst_needs_every_lib() {
        let b = libs(&["libgstreamer-1.0.so.0", "libgstvideo-1.0.so.0"]);
        let ex = |p: &str| p == "/usr/lib64/libgstreamer-1.0.so.0";
        assert_eq!(system_gst_plan(Some("x"), None, &b, "/d", None, &|_| false, &ex), None);
        // No system GStreamer at all.
        assert_eq!(system_gst_plan(Some("x"), None, &b, "/d", None, &|_| false, &|_| false), None);
    }

    #[test]
    fn system_gst_links_and_env() {
        let b = libs(&["libgstreamer-1.0.so.0", "libgstvideo-1.0.so.0"]);
        let ex = |p: &str| {
            p == "/usr/lib64/libgstreamer-1.0.so.0"
                || p == "/usr/lib64/libgstvideo-1.0.so.0"
                || p == "/usr/libexec/gstreamer-1.0/gst-plugin-scanner"
        };
        let plan = system_gst_plan(Some("x"), None, &b, "/run/u/g", Some("/old"), &|_| false, &ex).unwrap();
        assert_eq!(
            plan.links,
            vec![
                ("/run/u/g/libgstreamer-1.0.so.0".to_string(), "/usr/lib64/libgstreamer-1.0.so.0".to_string()),
                ("/run/u/g/libgstvideo-1.0.so.0".to_string(), "/usr/lib64/libgstvideo-1.0.so.0".to_string()),
            ]
        );
        assert_eq!(
            plan.env,
            vec![
                ("LD_LIBRARY_PATH", "/run/u/g:/old".to_string()),
                ("GST_PLUGIN_SYSTEM_PATH_1_0", "/usr/lib64/gstreamer-1.0".to_string()),
                ("GST_PLUGIN_SCANNER_1_0", "/usr/libexec/gstreamer-1.0/gst-plugin-scanner".to_string()),
                ("SNAPTOCURSOR_SYSTEM_GST", "1".to_string()),
            ]
        );
        let plan = system_gst_plan(Some("x"), None, &b, "/run/u/g", None, &|_| false, &ex).unwrap();
        assert_eq!(plan.env[0], ("LD_LIBRARY_PATH", "/run/u/g".to_string()));
    }

    #[test]
    fn system_gst_keeps_what_is_set() {
        let b = libs(&["libgstreamer-1.0.so.0"]);
        let ex = |p: &str| p.starts_with("/usr/lib/x86_64-linux-gnu/libgst") || p.ends_with("gst-plugin-scanner");
        let set = |n: &str| n == "GST_PLUGIN_SYSTEM_PATH_1_0" || n == "GST_PLUGIN_SCANNER_1_0";
        let plan = system_gst_plan(Some("x"), None, &b, "/d", None, &set, &ex).unwrap();
        let names: Vec<_> = plan.env.iter().map(|(k, _)| *k).collect();
        assert_eq!(names, ["LD_LIBRARY_PATH", "SNAPTOCURSOR_SYSTEM_GST"]);
    }

    #[test]
    fn encoder_choice_prefers_hardware() {
        let has = |e: &str| e == "vah264enc" || e == "openh264enc";
        assert_eq!(encoder_choice(&has), VideoEncoder::H264("vah264enc"));
        let has = |e: &str| e == "openh264enc" || e == "nvh264enc";
        assert_eq!(encoder_choice(&has), VideoEncoder::H264("nvh264enc"));
    }

    #[test]
    fn encoder_choice_without_h264_is_vp8() {
        assert_eq!(encoder_choice(&|_| false), VideoEncoder::Vp8);
        assert_eq!(encoder_choice(&|e| e == "vp8enc"), VideoEncoder::Vp8);
    }

    #[test]
    fn encoder_choice_never_x264() {
        assert_eq!(encoder_choice(&|e| e == "x264enc"), VideoEncoder::Vp8);
    }

    #[test]
    fn mp4_audio_falls_back_to_opus() {
        assert_eq!(mp4_audio_encoder(&|e| e == "avenc_aac"), "opusenc");
        assert_eq!(mp4_audio_encoder(&|e| e == "voaacenc" || e == "fdkaacenc"), "fdkaacenc");
        assert_eq!(mp4_audio_encoder(&|e| e == "voaacenc"), "voaacenc");
    }

    #[test]
    fn h264_bitrate_in_each_encoders_unit() {
        assert_eq!(h264_bitrate("openh264enc"), ("bitrate", 6_000_000));
        for e in ["vah264enc", "vaapih264enc", "nvh264enc"] {
            assert_eq!(h264_bitrate(e), ("bitrate", 6_000), "{e}");
        }
    }

    #[test]
    fn export_container_by_extension() {
        assert!(export_is_mp4(std::path::Path::new("/a/video.mp4")));
        assert!(export_is_mp4(std::path::Path::new("/a/VIDEO.MP4")));
        assert!(!export_is_mp4(std::path::Path::new("/a/video.webm")));
        assert!(!export_is_mp4(std::path::Path::new("/a/video")));
    }
}
