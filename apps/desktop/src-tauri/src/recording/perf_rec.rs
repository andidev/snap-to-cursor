//! Recording CPU profile (Windows), only with `SNAPTOCURSOR_PERF_REC=1`: wall time per stage of
//! the frame path, averaged and printed to stderr every 5 s as `perf-rec: ...`, and the Media
//! Foundation transforms the take writer chose. Off, it costs one cached bool per call.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub enum Stage {
    /// Frame callback: CopyResource + Map of the staging texture.
    Readback,
    /// Frame callback: copy to a tight frame (`fit_frame` / downscale).
    Fit,
    /// Frame callback: the tap frame (downscale to 960 px, ≤15 fps).
    Tap,
    /// Frame callback, whole.
    Callback,
    /// Writer: click rings.
    Rings,
    /// Writer: copy into the Media Foundation buffer.
    MfBuffer,
    /// Writer: `IMFSinkWriter::WriteSample` for video.
    WriteVideo,
    /// Writer: audio pull and write.
    Audio,
    /// Frames dropped because the writer's queue was full.
    Dropped,
}
const NAMES: [&str; 9] = [
    "readback", "fit", "tap", "callback", "rings", "mfbuffer", "write_video", "audio", "dropped",
];

static SUM_NS: [AtomicU64; 9] = [const { AtomicU64::new(0) }; 9];
static COUNT: [AtomicU64; 9] = [const { AtomicU64::new(0) }; 9];
static REPORTER: AtomicBool = AtomicBool::new(false);

pub fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("SNAPTOCURSOR_PERF_REC").is_some())
}

pub fn add(stage: Stage, d: Duration) {
    if !enabled() {
        return;
    }
    SUM_NS[stage as usize].fetch_add(d.as_nanos() as u64, Ordering::Relaxed);
    COUNT[stage as usize].fetch_add(1, Ordering::Relaxed);
    if !REPORTER.swap(true, Ordering::SeqCst) {
        let _ = std::thread::Builder::new().name("perf-rec".into()).spawn(report);
    }
}

/// Runs `f`, adding its wall time to `stage`.
pub fn time<R>(stage: Stage, f: impl FnOnce() -> R) -> R {
    if !enabled() {
        return f();
    }
    let t = Instant::now();
    let r = f();
    add(stage, t.elapsed());
    r
}

fn report() {
    loop {
        std::thread::sleep(Duration::from_secs(5));
        let mut line = String::from("perf-rec:");
        for (i, name) in NAMES.iter().enumerate() {
            let n = COUNT[i].swap(0, Ordering::Relaxed);
            let ns = SUM_NS[i].swap(0, Ordering::Relaxed);
            if n > 0 {
                // per call ms, calls per second, ms of wall time per second (≈ % of one core
                // when the stage is CPU-bound)
                line += &format!(
                    " {name}={:.2}ms x{:.1}/s ({:.0}ms/s)",
                    ns as f64 / n as f64 / 1e6,
                    n as f64 / 5.0,
                    ns as f64 / 5e6
                );
            }
        }
        eprintln!("{line}");
    }
}

/// Logs the transforms (colour converter, encoder) Media Foundation put in front of `stream`.
pub fn log_transforms(writer: &windows::Win32::Media::MediaFoundation::IMFSinkWriter, stream: u32) {
    use windows::core::Interface;
    use windows::Win32::Media::MediaFoundation::{
        IMFSinkWriterEx, IMFTransform, MFT_ENUM_HARDWARE_URL_Attribute, MFT_FRIENDLY_NAME_Attribute,
        MFT_TRANSFORM_CLSID_Attribute,
    };
    if !enabled() {
        return;
    }
    let Ok(ex) = writer.cast::<IMFSinkWriterEx>() else {
        eprintln!("perf-rec: no IMFSinkWriterEx");
        return;
    };
    for i in 0..8 {
        let mut category = windows::core::GUID::zeroed();
        let mut t: Option<IMFTransform> = None;
        // SAFETY: out-parameters on a live sink writer.
        if unsafe { ex.GetTransformForStream(stream, i, Some(&mut category), &mut t) }.is_err() {
            break;
        }
        let Some(t) = t else { break };
        // SAFETY: plain attribute queries.
        let (name, clsid, hw) = unsafe {
            match t.GetAttributes() {
                Ok(a) => {
                    let mut buf = [0u16; 256];
                    let mut len = 0u32;
                    let name = a
                        .GetString(&MFT_FRIENDLY_NAME_Attribute, &mut buf, Some(&mut len))
                        .map(|()| String::from_utf16_lossy(&buf[..len as usize]))
                        .unwrap_or_else(|_| "?".into());
                    let clsid = a.GetGUID(&MFT_TRANSFORM_CLSID_Attribute).ok();
                    let hw = a.GetStringLength(&MFT_ENUM_HARDWARE_URL_Attribute).is_ok();
                    (name, clsid, hw)
                }
                Err(_) => ("(no attributes)".into(), None, false),
            }
        };
        eprintln!("perf-rec: transform {i} category {category:?} name {name:?} clsid {clsid:?} hardware {hw}");
    }
}

/// Recording experiments, a comma list in `SNAPTOCURSOR_REC_EXPERIMENT`:
/// - `copy`: frames copied rows-only (no per-pixel alpha pass, no zero-fill) into reused buffers.
/// - `d3d`: the sink writer gets a D3D11 device manager, so Media Foundation may convert colour
///   and feed the encoder on the GPU.
pub fn experiment(name: &str) -> bool {
    static ON: OnceLock<String> = OnceLock::new();
    ON.get_or_init(|| std::env::var("SNAPTOCURSOR_REC_EXPERIMENT").unwrap_or_default())
        .split(',')
        .any(|s| s.trim() == name)
}

/// A D3D11 device manager for the sink writer (`d3d`): a hardware device with video support,
/// multithread-protected as Media Foundation needs.
pub fn d3d_manager() -> anyhow::Result<windows::Win32::Media::MediaFoundation::IMFDXGIDeviceManager> {
    use windows::core::Interface;
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
    use windows::Win32::Graphics::Direct3D11::{
        D3D11CreateDevice, ID3D11Device, ID3D11Multithread, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
        D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION,
    };
    use windows::Win32::Media::MediaFoundation::MFCreateDXGIDeviceManager;
    // SAFETY: plain object creation with out-parameters.
    unsafe {
        let mut device: Option<ID3D11Device> = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            Default::default(),
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )?;
        let device = device.ok_or_else(|| anyhow::anyhow!("no D3D11 device"))?;
        let _ = device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
        let mut token = 0u32;
        let mut manager = None;
        MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
        let manager = manager.ok_or_else(|| anyhow::anyhow!("no device manager"))?;
        manager.ResetDevice(&device, token)?;
        Ok(manager)
    }
}
