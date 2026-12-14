//! Pure rules for Linux recording (no I/O, so they test anywhere).

use crate::screenshot::Rect;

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
/// `appimage` ($APPIMAGE) is set, `marker` (SNAPTOCURSOR_SYSTEM_GST) isn't `appdir` ($APPDIR,
/// which the re-exec sets it to: a self-update's new AppImage inherits the old mount's, while
/// its AppRun has reset the plugin path), `bundled` (the `libgst*.so.0` names in
/// $APPDIR/usr/lib) is non-empty, and each exists in the system lib dir (the first of the usual
/// dirs holding `libgstreamer-1.0.so.0`). `var` is an environment variable's value, `existing`
/// whether a path exists.
#[allow(clippy::too_many_arguments)]
pub fn system_gst_plan(
    appimage: Option<&str>,
    marker: Option<&str>,
    bundled: &[String],
    dir: &str,
    old_ld: Option<&str>,
    appdir: &str,
    var: &dyn Fn(&str) -> Option<String>,
    existing: &dyn Fn(&str) -> bool,
) -> Option<GstPlan> {
    if appimage.is_none() || marker == Some(appdir) || bundled.is_empty() {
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
        // A self-update's new AppImage inherits the dir in the path: once, first.
        Some(old) => std::iter::once(dir)
            .chain(old.split(':').filter(|p| !p.is_empty() && *p != dir))
            .collect::<Vec<_>>()
            .join(":"),
        None => dir.to_string(),
    };
    let mut env = vec![("LD_LIBRARY_PATH", ld)];
    let plugins = format!("{libdir}/gstreamer-1.0");
    match var("GST_PLUGIN_SYSTEM_PATH_1_0") {
        None => env.push(("GST_PLUGIN_SYSTEM_PATH_1_0", plugins)),
        // The AppImage's AppRun sets it to its own dir (with no plugins), and a set path hides
        // the system's: add them after it. A path of the owner's own stays as it is.
        Some(path) => {
            let mut parts: Vec<&str> = path.split(':').filter(|p| !p.is_empty()).collect();
            if parts.iter().all(|p| !appdir.is_empty() && p.starts_with(appdir)) {
                parts.push(&plugins);
                env.push(("GST_PLUGIN_SYSTEM_PATH_1_0", parts.join(":")));
            }
        }
    }
    if var("GST_PLUGIN_SCANNER_1_0").is_none() {
        if let Some(s) = SCANNERS.iter().find(|s| existing(s)) {
            env.push(("GST_PLUGIN_SCANNER_1_0", s.to_string()));
        }
    }
    env.push(("SNAPTOCURSOR_SYSTEM_GST", appdir.to_string()));
    Some(GstPlan { links, env })
}

/// The program the AppImage re-execs: the binary's own path (`current_exe`), so the process
/// keeps its name. Through `/proc/self/exe` it was named `exe`, in system monitors and to
/// `pgrep -x snaptocursor`. `/proc/self/exe` only when the path is unknown.
pub fn reexec_program(current_exe: Option<&str>) -> &str {
    current_exe.filter(|p| !p.is_empty()).unwrap_or("/proc/self/exe")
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

/// Extra properties an H.264 encoder needs for a constant-bitrate export (openh264enc rates
/// by quality unless told otherwise).
pub fn h264_extra_properties(encoder: &str) -> &'static [(&'static str, &'static str)] {
    match encoder {
        "openh264enc" => &[("rate-control", "bitrate")],
        _ => &[],
    }
}

/// vp8enc's thread count: `SNAPTOCURSOR_VP8_THREADS` (`env`) when it is 1..=16; else 1 under a
/// hypervisor (`cpuinfo`, the text of /proc/cpuinfo, has the `hypervisor` flag: libvpx's
/// multithreaded VP8 encoder hung a VirtualBox guest); else the cores, at most 4.
pub fn vp8_threads(env: Option<&str>, cpuinfo: &str, cores: usize) -> u32 {
    if let Some(n) = env.and_then(|v| v.trim().parse::<u32>().ok()) {
        if (1..=16).contains(&n) {
            return n;
        }
    }
    let virtual_machine = cpuinfo
        .lines()
        .filter(|l| l.starts_with("flags"))
        .any(|l| l.split_whitespace().any(|w| w == "hypervisor"));
    if virtual_machine {
        1
    } else {
        cores.clamp(1, 4) as u32
    }
}

/// Raw frames the take writer lets wait in front of the encoder; past that it drops the
/// newest frame (the previous one lasts longer) rather than fill memory.
pub const TAKE_QUEUE_FRAMES: u64 = 3;

/// Whether the take writer drops an incoming frame, with `queued` raw bytes already waiting
/// for the encoder and frames of `frame` bytes.
pub fn drop_video_frame(queued: u64, frame: u64) -> bool {
    queued >= frame * TAKE_QUEUE_FRAMES
}

/// Whether an export to `out` is an MP4 (by its extension); anything else is a WebM.
pub fn export_is_mp4(out: &std::path::Path) -> bool {
    out.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("mp4"))
}

/// The clockwise turn (0, 90, 180 or 270) a video's `image-orientation` tag asks for on
/// display: how GStreamer reads a phone's rotation. A mirrored or unknown one is 0.
pub fn orientation_turn(tag: Option<&str>) -> u32 {
    match tag {
        Some("rotate-90") => 90,
        Some("rotate-180") => 180,
        Some("rotate-270") => 270,
        _ => 0,
    }
}

/// videoflip's `video-direction` that turns frames clockwise by `turn`; None for 0.
pub fn flip_direction(turn: u32) -> Option<&'static str> {
    match turn {
        90 => Some("90r"),
        180 => Some("180"),
        270 => Some("90l"),
        _ => None,
    }
}

/// The size of `w`×`h` frames once turned by `turn`.
pub fn turned_size(w: u32, h: u32, turn: u32) -> (u32, u32) {
    if turn % 180 == 90 {
        (h, w)
    } else {
        (w, h)
    }
}

/// A ScreenCast stream: its PipeWire node, and its position and size in the compositor's
/// layout when the portal says.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StreamInfo {
    pub node: u32,
    pub place: Option<(i32, i32)>,
    pub size: Option<(i32, i32)>,
}

/// The stream whose layout position equals the display's `place` origin; a single stream with
/// no position when there's one display.
pub fn pick_stream(streams: &[StreamInfo], place: (i32, i32), displays: usize) -> Option<u32> {
    if let Some(s) = streams.iter().find(|s| s.place == Some(place)) {
        return Some(s.node);
    }
    match streams {
        [only] if displays == 1 && only.place.is_none() => Some(only.node),
        _ => None,
    }
}

/// The area's crop inside its display's frame (frame px): (area - display.frame origin) *
/// scale, left/top rounded down to even, size even, clamped. None outside.
pub fn crop_box(area: Rect, display: Rect, frame_w: u32, frame_h: u32) -> Option<(u32, u32, u32, u32)> {
    if display.w <= 0.0 || display.h <= 0.0 {
        return None;
    }
    // One axis: (start, length) in frame px, or None when under two px of it is in the frame.
    let axis = |at: f64, len: f64, origin: f64, extent: f64, frame: u32| -> Option<(u32, u32)> {
        let scale = frame as f64 / extent;
        let start = ((at - origin) * scale).floor().max(0.0);
        let end = ((at + len - origin) * scale).round().min(frame as f64);
        if end - start < 2.0 {
            return None;
        }
        Some(((start as u32) & !1, ((end - start) as u32) & !1))
    };
    let (x, w) = axis(area.x, area.w, display.x, display.w, frame_w)?;
    let (y, h) = axis(area.y, area.h, display.y, display.h, frame_h)?;
    Some((x, y, w, h))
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
        let none = |_: &str| None;
        let b = libs(&["libgstreamer-1.0.so.0"]);
        assert_eq!(system_gst_plan(None, None, &b, "/d", None, "/app", &none, &all), None);
        assert_eq!(system_gst_plan(Some("/a.AppImage"), Some("/app"), &b, "/d", None, "/app", &none, &all), None);
        assert_eq!(system_gst_plan(Some("/a.AppImage"), None, &[], "/d", None, "/app", &none, &all), None);
        assert!(system_gst_plan(Some("/a.AppImage"), None, &b, "/d", None, "/app", &none, &all).is_some());
    }

    #[test]
    fn system_gst_needs_every_lib() {
        let b = libs(&["libgstreamer-1.0.so.0", "libgstvideo-1.0.so.0"]);
        let ex = |p: &str| p == "/usr/lib64/libgstreamer-1.0.so.0";
        assert_eq!(system_gst_plan(Some("x"), None, &b, "/d", None, "/app", &|_| None, &ex), None);
        // No system GStreamer at all.
        assert_eq!(system_gst_plan(Some("x"), None, &b, "/d", None, "/app", &|_| None, &|_| false), None);
    }

    #[test]
    fn system_gst_links_and_env() {
        let b = libs(&["libgstreamer-1.0.so.0", "libgstvideo-1.0.so.0"]);
        let ex = |p: &str| {
            p == "/usr/lib64/libgstreamer-1.0.so.0"
                || p == "/usr/lib64/libgstvideo-1.0.so.0"
                || p == "/usr/libexec/gstreamer-1.0/gst-plugin-scanner"
        };
        let plan = system_gst_plan(Some("x"), None, &b, "/run/u/g", Some("/old"), "/app", &|_| None, &ex).unwrap();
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
                ("SNAPTOCURSOR_SYSTEM_GST", "/app".to_string()),
            ]
        );
        let plan = system_gst_plan(Some("x"), None, &b, "/run/u/g", None, "/app", &|_| None, &ex).unwrap();
        assert_eq!(plan.env[0], ("LD_LIBRARY_PATH", "/run/u/g".to_string()));
    }

    #[test]
    fn system_gst_keeps_what_is_set() {
        let b = libs(&["libgstreamer-1.0.so.0"]);
        let ex = |p: &str| p.starts_with("/usr/lib/x86_64-linux-gnu/libgst") || p.ends_with("gst-plugin-scanner");
        let set = |n: &str| {
            (n == "GST_PLUGIN_SYSTEM_PATH_1_0" || n == "GST_PLUGIN_SCANNER_1_0").then(|| "/opt/gst".to_string())
        };
        let plan = system_gst_plan(Some("x"), None, &b, "/d", None, "/app", &set, &ex).unwrap();
        let names: Vec<_> = plan.env.iter().map(|(k, _)| *k).collect();
        assert_eq!(names, ["LD_LIBRARY_PATH", "SNAPTOCURSOR_SYSTEM_GST"]);
    }

    /// The AppImage's re-exec ran `/proc/self/exe`, so the app was named `exe` on the VM.
    #[test]
    fn the_reexec_keeps_the_programs_name() {
        let exe = "/tmp/.mount_X/usr/bin/snaptocursor";
        assert_eq!(reexec_program(Some(exe)), exe);
        assert_eq!(reexec_program(Some("")), "/proc/self/exe");
        assert_eq!(reexec_program(None), "/proc/self/exe");
    }

    /// After a self-update the updater starts the new AppImage from this process, so the
    /// marker came along; the new mount's AppRun had reset the plugin path, the marker stopped
    /// the re-exec, and recording was gone. A marker naming another mount re-execs.
    #[test]
    fn system_gst_reexecs_with_a_marker_from_another_appdir() {
        let b = libs(&["libgstreamer-1.0.so.0"]);
        let all = |_: &str| true;
        let none = |_: &str| None;
        // Our own re-exec: the marker names this mount.
        let a = "/tmp/.mount_A";
        assert_eq!(system_gst_plan(Some("x"), Some(a), &b, "/d", None, a, &none, &all), None);
        // A marker from another mount (or an older build's "1").
        let n = "/tmp/.mount_B";
        let old_ld = "/tmp/.mount_B/usr/lib:/d:/tmp/.mount_A/usr/lib";
        for marker in [a, "1"] {
            let plan = system_gst_plan(Some("x"), Some(marker), &b, "/d", Some(old_ld), n, &none, &all).unwrap();
            assert!(plan.env.contains(&("SNAPTOCURSOR_SYSTEM_GST", n.to_string())));
            // The private dir comes first, once.
            let ld = "/d:/tmp/.mount_B/usr/lib:/tmp/.mount_A/usr/lib".to_string();
            assert!(plan.env.contains(&("LD_LIBRARY_PATH", ld)));
        }
    }

    /// The AppImage's AppRun sets the plugin path to its own dir, which has no plugins
    /// (`$APPDIR/usr/lib/gstreamer-1.0:`): GStreamer then skipped the system's, and recording
    /// was off in the AppImage on the VM. The system's plugins go after it.
    #[test]
    fn system_gst_adds_the_system_plugins_to_the_appruns_path() {
        let b = libs(&["libgstreamer-1.0.so.0"]);
        let ex = |p: &str| p.starts_with("/usr/lib/x86_64-linux-gnu/libgst");
        let apprun = |v: &'static str| {
            move |n: &str| (n == "GST_PLUGIN_SYSTEM_PATH_1_0").then(|| v.to_string())
        };
        let path = |plan: GstPlan| {
            plan.env
                .into_iter()
                .find(|(k, _)| *k == "GST_PLUGIN_SYSTEM_PATH_1_0")
                .map(|(_, v)| v)
        };
        let var = apprun("/tmp/.mount_X/usr/lib/gstreamer-1.0:");
        let plan = system_gst_plan(Some("x"), None, &b, "/d", None, "/tmp/.mount_X", &var, &ex);
        assert_eq!(
            path(plan.unwrap()).as_deref(),
            Some("/tmp/.mount_X/usr/lib/gstreamer-1.0:/usr/lib/x86_64-linux-gnu/gstreamer-1.0")
        );
        // A path of the owner's own, outside the AppImage, stays as it is.
        let var = apprun("/opt/gst:/tmp/.mount_X/usr/lib/gstreamer-1.0");
        let plan = system_gst_plan(Some("x"), None, &b, "/d", None, "/tmp/.mount_X", &var, &ex);
        assert_eq!(path(plan.unwrap()), None);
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
    fn vp8_threads_env_then_hypervisor_then_cores() {
        let vm = "processor\t: 0\nflags\t\t: fpu vme sse2 hypervisor lahf_lm\n";
        let metal = "processor\t: 0\nflags\t\t: fpu vme sse2 lahf_lm\n";
        assert_eq!(vp8_threads(Some("6"), vm, 8), 6);
        assert_eq!(vp8_threads(Some(" 2 "), metal, 8), 2);
        // Out of range or not a number: ignored.
        assert_eq!(vp8_threads(Some("0"), metal, 8), 4);
        assert_eq!(vp8_threads(Some("17"), metal, 8), 4);
        assert_eq!(vp8_threads(Some("lots"), vm, 8), 1);
        assert_eq!(vp8_threads(None, vm, 8), 1);
        assert_eq!(vp8_threads(None, metal, 8), 4);
        assert_eq!(vp8_threads(None, metal, 2), 2);
        assert_eq!(vp8_threads(None, metal, 0), 1);
        // The word elsewhere doesn't count.
        assert_eq!(vp8_threads(None, "model name\t: hypervisor cpu\nflags\t: fpu\n", 8), 4);
    }

    #[test]
    fn take_writer_drops_frames_past_three_waiting() {
        let f = 4096 * 2304 * 4;
        assert!(!drop_video_frame(0, f));
        assert!(!drop_video_frame(2 * f, f));
        assert!(!drop_video_frame(3 * f - 1, f));
        assert!(drop_video_frame(3 * f, f));
        assert!(drop_video_frame(10 * f, f));
    }

    #[test]
    fn openh264_rates_by_bitrate() {
        assert_eq!(h264_extra_properties("openh264enc"), &[("rate-control", "bitrate")]);
        assert!(h264_extra_properties("vah264enc").is_empty());
    }

    #[test]
    fn export_container_by_extension() {
        assert!(export_is_mp4(std::path::Path::new("/a/video.mp4")));
        assert!(export_is_mp4(std::path::Path::new("/a/VIDEO.MP4")));
        assert!(!export_is_mp4(std::path::Path::new("/a/video.webm")));
        assert!(!export_is_mp4(std::path::Path::new("/a/video")));
    }

    #[test]
    fn a_phone_rotation_turns_the_frames_clockwise() {
        assert_eq!(orientation_turn(Some("rotate-90")), 90);
        assert_eq!(orientation_turn(Some("rotate-180")), 180);
        assert_eq!(orientation_turn(Some("rotate-270")), 270);
        // A screen recording has no tag; a mirror is not a phone's.
        for tag in [None, Some("rotate-0"), Some("flip-rotate-90"), Some("")] {
            assert_eq!(orientation_turn(tag), 0, "{tag:?}");
        }
        assert_eq!(flip_direction(0), None);
        assert_eq!(flip_direction(90), Some("90r"));
        assert_eq!(flip_direction(180), Some("180"));
        assert_eq!(flip_direction(270), Some("90l"));
        assert_eq!(turned_size(640, 360, 0), (640, 360));
        assert_eq!(turned_size(640, 360, 90), (360, 640));
        assert_eq!(turned_size(640, 360, 180), (640, 360));
        assert_eq!(turned_size(640, 360, 270), (360, 640));
    }

    fn stream(node: u32, place: Option<(i32, i32)>) -> StreamInfo {
        StreamInfo { node, place, size: Some((1280, 800)) }
    }

    fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn pick_stream_by_layout_place() {
        let two = [stream(41, Some((0, 0))), stream(42, Some((1280, 0)))];
        assert_eq!(pick_stream(&two, (1280, 0), 2), Some(42));
        assert_eq!(pick_stream(&two, (0, 0), 2), Some(41));
        assert_eq!(pick_stream(&two, (999, 0), 2), None);
        // One display, one stream without a position: it.
        assert_eq!(pick_stream(&[stream(7, None)], (0, 0), 1), Some(7));
        // Two displays, a stream without a position: can't tell which it is.
        assert_eq!(pick_stream(&[stream(7, None)], (0, 0), 2), None);
        assert_eq!(pick_stream(&[], (0, 0), 1), None);
    }

    #[test]
    fn crop_box_scales_and_evens() {
        let display = rect(0.0, 0.0, 1280.0, 800.0);
        assert_eq!(
            crop_box(rect(101.0, 51.0, 300.0, 201.0), display, 2560, 1600),
            Some((202, 102, 600, 402))
        );
        // Scale 1: odd left/top go down to even, odd sizes down to even.
        assert_eq!(
            crop_box(rect(101.0, 51.0, 301.0, 201.0), display, 1280, 800),
            Some((100, 50, 300, 200))
        );
        // A display not at the origin: relative to it.
        let right = rect(1280.0, 0.0, 1280.0, 800.0);
        assert_eq!(
            crop_box(rect(1280.0, 0.0, 200.0, 100.0), right, 1280, 800),
            Some((0, 0, 200, 100))
        );
        // The whole display at an odd frame size.
        assert_eq!(crop_box(display, display, 1281, 801), Some((0, 0, 1280, 800)));
    }

    #[test]
    fn crop_box_clamps_to_the_frame() {
        let display = rect(0.0, 0.0, 1280.0, 800.0);
        assert_eq!(
            crop_box(rect(-50.0, 700.0, 200.0, 200.0), display, 1280, 800),
            Some((0, 700, 150, 100))
        );
    }

    #[test]
    fn crop_box_outside_is_none() {
        let display = rect(0.0, 0.0, 1280.0, 800.0);
        assert_eq!(crop_box(rect(1300.0, 0.0, 200.0, 100.0), display, 1280, 800), None);
        assert_eq!(crop_box(rect(0.0, -200.0, 200.0, 100.0), display, 1280, 800), None);
        // Less than two pixels left: nothing to record.
        assert_eq!(crop_box(rect(1279.0, 0.0, 200.0, 100.0), display, 1280, 800), None);
        assert_eq!(crop_box(rect(0.0, 0.0, 200.0, 100.0), rect(0.0, 0.0, 0.0, 0.0), 1280, 800), None);
    }
}
