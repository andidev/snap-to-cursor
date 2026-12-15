//! The Windows recorder's audio: the microphone and computer audio, captured in shared mode as
//! float 48 kHz stereo (Windows converts and resamples) and mixed by the take clock into 16-bit
//! PCM, plus the mic device list and the privacy (consent) check.
//!
//! Computer audio is every app but this one (process loopback, Windows 11): what a call plays
//! is recorded whichever output device it picked, a headset included, and our own sounds are
//! left out, as on macOS. Before Windows 11 it is loopback on every active output device: on
//! the default one only, a call playing to a headset that isn't the default was lost.

use std::collections::HashMap;
use std::mem::ManuallyDrop;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context};
use windows::core::{implement, w, Interface, Ref, GUID, HRESULT, HSTRING, PCWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{ERROR_SUCCESS, E_FAIL, E_POINTER};
use windows::Win32::Media::Audio::{
    eCapture, eConsole, eRender, ActivateAudioInterfaceAsync, IActivateAudioInterfaceAsyncOperation,
    IActivateAudioInterfaceCompletionHandler, IActivateAudioInterfaceCompletionHandler_Impl,
    IAudioCaptureClient, IAudioClient, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_E_DEVICE_INVALIDATED, AUDCLNT_E_SERVICE_NOT_RUNNING,
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_LOOPBACK,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, AUDIOCLIENT_ACTIVATION_PARAMS,
    AUDIOCLIENT_ACTIVATION_PARAMS_0, AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
    AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS, DEVICE_STATE_ACTIVE, DigitalAudioDisplayDevice,
    PKEY_AudioEndpoint_FormFactor, Speakers,
    PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE, VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
    WAVEFORMATEX, WAVEFORMATEXTENSIBLE, WAVEFORMATEXTENSIBLE_0,
};
use windows::Win32::System::Com::StructuredStorage::{
    PropVariantClear, PropVariantToStringAlloc, PROPVARIANT,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoTaskMemFree, IAgileObject, IAgileObject_Impl, BLOB, CLSCTX_ALL, STGM_READ,
};
use windows::Win32::System::Variant::{VT_BLOB, VT_UI4};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};

use crate::platform::Com;
use crate::recording::recorder::{Opened, Permission};
use crate::recording::capture_rules::{frames_due, Mixer, Split, MIX_RATE};
use crate::recording::windows_rules::consent;

const CONSENT_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";
/// `WAVE_FORMAT_EXTENSIBLE`.
const FORMAT_EXTENSIBLE: u16 = 0xFFFE;
/// `KSDATAFORMAT_SUBTYPE_IEEE_FLOAT`.
const SUBTYPE_FLOAT: GUID = GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);
/// `SPEAKER_FRONT_LEFT | SPEAKER_FRONT_RIGHT`.
const STEREO_MASK: u32 = 0x3;
/// The shared-mode buffer (100 ns units): 200 ms, well over the 10 ms poll.
const BUFFER_HNS: i64 = 2_000_000;
const POLL: Duration = Duration::from_millis(10);
/// How often computer audio follows the output devices that come and go (and re-opens after a
/// loss).
const LOOPBACK_CHECK: Duration = Duration::from_secs(1);
/// The most process-loopback activation may take before the device loopback is used instead.
const ACTIVATE_TIMEOUT: Duration = Duration::from_secs(5);
/// `WAVE_FORMAT_PCM`.
const FORMAT_PCM: u16 = 1;
/// Failed mic reads in a row (about 0.5 s of polls) before it counts as lost.
const MIC_MAX_FAILURES: u32 = 50;
const LOOPBACK: usize = 0;
const MIC: usize = 1;

/// Active capture endpoints as (endpoint id, friendly name).
pub fn mic_devices() -> Vec<(String, String)> {
    let Ok(_com) = Com::init() else {
        return Vec::new();
    };
    // SAFETY: COM is initialised for this thread; every interface is used while it is alive,
    // and the CoTaskMem strings are copied and then freed.
    unsafe {
        let devices =
            enumerator().and_then(|e| e.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE));
        let Ok(devices) = devices else {
            return Vec::new();
        };
        let count = devices.GetCount().unwrap_or(0);
        (0..count)
            .filter_map(|i| {
                let device = devices.Item(i).ok()?;
                let id = device_id(&device)?;
                let name = friendly_name(&device).unwrap_or_else(|| id.clone());
                Some((id, name))
            })
            .collect()
    }
}

/// The default output device is speakers (a laptop's, external ones or a display's), not
/// headphones or a headset: by its endpoint form factor.
pub fn output_is_speakers() -> bool {
    let Ok(_com) = Com::init() else {
        return false;
    };
    // SAFETY: COM is initialised for this thread; the property value is read for its u32 when
    // it is one and then cleared.
    unsafe {
        let Ok(device) = enumerator().and_then(|e| e.GetDefaultAudioEndpoint(eRender, eConsole))
        else {
            return false;
        };
        let Ok(store) = device.OpenPropertyStore(STGM_READ) else {
            return false;
        };
        let Ok(mut value) = store.GetValue(&PKEY_AudioEndpoint_FormFactor) else {
            return false;
        };
        let form = (value.Anonymous.Anonymous.vt == VT_UI4)
            .then(|| value.Anonymous.Anonymous.Anonymous.ulVal);
        let _ = PropVariantClear(&mut value);
        form.is_some_and(|f| f == Speakers.0 as u32 || f == DigitalAudioDisplayDevice.0 as u32)
    }
}

/// The microphone privacy setting for desktop apps, from the HKCU consent store.
pub fn mic_permission() -> Permission {
    let non_packaged = format!(r"{CONSENT_KEY}\NonPackaged");
    consent(
        reg_value(CONSENT_KEY).as_deref(),
        reg_value(&non_packaged).as_deref(),
    )
}

/// The REG_SZ `Value` under `HKCU\<subkey>`.
fn reg_value(subkey: &str) -> Option<String> {
    let mut buf = [0u16; 64];
    let mut len = (buf.len() * 2) as u32;
    // SAFETY: the buffer and its byte length are valid for the call.
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(subkey),
            w!("Value"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut len),
        )
    };
    if r != ERROR_SUCCESS {
        return None;
    }
    let chars = &buf[..(len as usize / 2).min(buf.len())];
    let end = chars.iter().position(|c| *c == 0).unwrap_or(chars.len());
    Some(String::from_utf16_lossy(&chars[..end]))
}

unsafe fn enumerator() -> windows::core::Result<IMMDeviceEnumerator> {
    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
}

unsafe fn device_id(device: &IMMDevice) -> Option<String> {
    let p = device.GetId().ok()?;
    let id = p.to_string().ok();
    CoTaskMemFree(Some(p.0 as _));
    id.filter(|id| !id.is_empty())
}

unsafe fn friendly_name(device: &IMMDevice) -> Option<String> {
    let store = device.OpenPropertyStore(STGM_READ).ok()?;
    let mut value = store.GetValue(&PKEY_Device_FriendlyName).ok()?;
    let name = PropVariantToStringAlloc(&value).ok().map(|p| {
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s
    });
    let _ = PropVariantClear(&mut value);
    name.flatten().filter(|n| !n.is_empty())
}

/// One opened WASAPI capture stream.
struct Stream {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    /// Its samples are 16-bit PCM (process loopback that took no float), else float.
    pcm16: bool,
}

/// Float 48 kHz stereo, the mix's own format.
fn float_format() -> WAVEFORMATEXTENSIBLE {
    WAVEFORMATEXTENSIBLE {
            Format: WAVEFORMATEX {
                wFormatTag: FORMAT_EXTENSIBLE,
                nChannels: 2,
                nSamplesPerSec: MIX_RATE as u32,
                nAvgBytesPerSec: MIX_RATE as u32 * 8,
                nBlockAlign: 8,
                wBitsPerSample: 32,
                cbSize: (size_of::<WAVEFORMATEXTENSIBLE>() - size_of::<WAVEFORMATEX>()) as u16,
            },
            Samples: WAVEFORMATEXTENSIBLE_0 { wValidBitsPerSample: 32 },
            dwChannelMask: STEREO_MASK,
            SubFormat: SUBTYPE_FLOAT,
    }
}

impl Stream {
    /// Opens `device` for capture (a render endpoint with `loopback`) as float 48 kHz stereo.
    unsafe fn open(device: &IMMDevice, loopback: bool) -> windows::core::Result<Stream> {
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        let mut flags =
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        if loopback {
            flags |= AUDCLNT_STREAMFLAGS_LOOPBACK;
        }
        let format = float_format();
        Stream::start(client, flags, &format as *const WAVEFORMATEXTENSIBLE as *const WAVEFORMATEX, false)
    }

    /// Every app's sound but this process tree's, whichever output device it plays on
    /// (process loopback, Windows 11 and later: build 20348). The virtual device takes only
    /// the LOOPBACK flag, so it is asked for float 48 kHz stereo and, if it won't, 16-bit.
    unsafe fn open_apps() -> windows::core::Result<Stream> {
        let client = activate_apps_loopback()?;
        let format = float_format();
        let float = client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK,
            BUFFER_HNS,
            0,
            &format as *const WAVEFORMATEXTENSIBLE as *const WAVEFORMATEX,
            None,
        );
        if float.is_ok() {
            return Stream::started(client, false);
        }
        // An IAudioClient initialises once: a failed try needs a new one.
        let client = activate_apps_loopback()?;
        let pcm = WAVEFORMATEX {
            wFormatTag: FORMAT_PCM,
            nChannels: 2,
            nSamplesPerSec: MIX_RATE as u32,
            nAvgBytesPerSec: MIX_RATE as u32 * 4,
            nBlockAlign: 4,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        Stream::start(client, AUDCLNT_STREAMFLAGS_LOOPBACK, &pcm, true)
    }

    unsafe fn start(
        client: IAudioClient,
        flags: u32,
        format: *const WAVEFORMATEX,
        pcm16: bool,
    ) -> windows::core::Result<Stream> {
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, BUFFER_HNS, 0, format, None)?;
        Stream::started(client, pcm16)
    }

    unsafe fn started(client: IAudioClient, pcm16: bool) -> windows::core::Result<Stream> {
        let capture: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        Ok(Stream { client, capture, pcm16 })
    }

    /// Appends every waiting packet to `out` (interleaved stereo); silent packets as zeros.
    unsafe fn read(&self, out: &mut Vec<f32>) -> windows::core::Result<()> {
        loop {
            if self.capture.GetNextPacketSize()? == 0 {
                return Ok(());
            }
            let mut data = null_mut();
            let mut frames = 0u32;
            let mut flags = 0u32;
            self.capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
            if frames == 0 {
                // AUDCLNT_S_BUFFER_EMPTY: nothing to release.
                return Ok(());
            }
            let samples = frames as usize * 2;
            if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                out.resize(out.len() + samples, 0.0);
            } else if self.pcm16 {
                let pcm = std::slice::from_raw_parts(data as *const i16, samples);
                out.extend(pcm.iter().map(|s| *s as f32 / 32768.0));
            } else {
                out.extend_from_slice(std::slice::from_raw_parts(data as *const f32, samples));
            }
            self.capture.ReleaseBuffer(frames)?;
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: the client is alive; stopping a stopped or invalidated stream only fails.
        let _ = unsafe { self.client.Stop() };
    }
}

/// Tells the activating thread that process-loopback activation finished. Agile: Windows calls
/// it on a thread of its own.
#[implement(IActivateAudioInterfaceCompletionHandler, IAgileObject)]
struct Activated(Mutex<Option<mpsc::Sender<()>>>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Activated_Impl {
    fn ActivateCompleted(
        &self,
        _operation: Ref<IActivateAudioInterfaceAsyncOperation>,
    ) -> windows::core::Result<()> {
        if let Some(done) = self.0.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = done.send(());
        }
        Ok(())
    }
}

impl IAgileObject_Impl for Activated_Impl {}

/// An IAudioClient on the process-loopback virtual device, set to every process but ours and
/// its children (the WebView2 pages, whose sounds are ours too). Fails before Windows 11.
unsafe fn activate_apps_loopback() -> windows::core::Result<IAudioClient> {
    let mut params = Box::new(AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: std::process::id(),
                ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
            },
        },
    });
    // A VT_BLOB borrowing `params`. The windows crate's PROPVARIANT clears itself on drop, which
    // would CoTaskMemFree the borrowed pointer and corrupt the heap, so it is never dropped.
    let mut prop = Box::new(ManuallyDrop::new(PROPVARIANT::default()));
    {
        let inner = &mut *prop.Anonymous.Anonymous;
        inner.vt = VT_BLOB;
        inner.Anonymous.blob = BLOB {
            cbSize: size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
            pBlobData: &mut *params as *mut AUDIOCLIENT_ACTIVATION_PARAMS as *mut u8,
        };
    }
    let (done, finished) = mpsc::channel();
    let handler: IActivateAudioInterfaceCompletionHandler =
        Activated(Mutex::new(Some(done))).into();
    let operation = ActivateAudioInterfaceAsync(
        VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
        &IAudioClient::IID,
        Some(&**prop),
        &handler,
    )?;
    if finished.recv_timeout(ACTIVATE_TIMEOUT).is_err() {
        // Windows may still read the parameters after we give up: leak them rather than free.
        Box::leak(prop);
        Box::leak(params);
        return Err(E_FAIL.into());
    }
    let mut result = HRESULT(0);
    let mut activated = None;
    operation.GetActivateResult(&mut result, &mut activated)?;
    result.ok()?;
    activated.ok_or_else(|| windows::core::Error::from(E_POINTER))?.cast()
}

/// Where computer audio comes from.
enum Computer {
    /// Every app but this one, one stream (Windows 11).
    Apps(Stream),
    /// Loopback on every active output device, each its own mixer source; by endpoint id.
    Devices(HashMap<String, (Stream, usize)>),
}

/// Every active output device's id.
unsafe fn render_endpoints(
    enumerator: &IMMDeviceEnumerator,
) -> windows::core::Result<Vec<(String, IMMDevice)>> {
    let devices = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
    let count = devices.GetCount()?;
    Ok((0..count)
        .filter_map(|i| {
            let device = devices.Item(i).ok()?;
            Some((device_id(&device)?, device))
        })
        .collect())
}

/// Opens loopback on the output devices `open` lacks and drops those that went away. Each device
/// keeps its mixer source (`sources`, by id) across a re-plug, so sources only grow with new
/// devices.
unsafe fn follow_devices(
    enumerator: &IMMDeviceEnumerator,
    open: &mut HashMap<String, (Stream, usize)>,
    sources: &mut HashMap<String, usize>,
    shared: &Shared,
) {
    let Ok(active) = render_endpoints(enumerator) else { return };
    open.retain(|id, (_, source)| {
        let keep = active.iter().any(|(a, _)| a == id);
        if !keep {
            eprintln!("snaptocursor: output device gone; computer audio no longer records it");
            shared.mixer.lock().unwrap_or_else(|e| e.into_inner()).clear_source(*source);
        }
        keep
    });
    for (id, device) in active {
        if open.contains_key(&id) {
            continue;
        }
        match Stream::open(&device, true) {
            Ok(stream) => {
                let source = *sources.entry(id.clone()).or_insert_with(|| {
                    shared.mixer.lock().unwrap_or_else(|e| e.into_inner()).add_source()
                });
                open.insert(id, (stream, source));
            }
            Err(e) => eprintln!("snaptocursor: computer audio on an output device not opened: {e}"),
        }
    }
}

struct Shared {
    mixer: Mutex<Mixer>,
    stop: AtomicBool,
    drop_mic: AtomicBool,
    mic_lost: AtomicBool,
    /// The mic was on at some point (a mic lost later still counts).
    had_mic: AtomicBool,
    /// Computer audio was on at some point.
    had_computer: AtomicBool,
}

/// What the capture thread is told, between polls. Each command carries its reply, which the
/// capture thread answers itself once the source has opened or failed to.
pub enum AudioCmd {
    /// Turns the mic on from this device ("default" or an endpoint id).
    OpenMic(String, Sender<anyhow::Result<()>>),
    /// Turns computer audio on.
    OpenComputer(Sender<anyhow::Result<()>>),
}

/// Captures the mic and/or computer audio on its own thread (COM MTA, polled every 10 ms) and
/// hands out the mix by the take clock.
pub struct AudioCapture {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    /// Commands for the capture thread.
    cmds: Sender<AudioCmd>,
    /// Frames handed out so far; follows take time, so it stands still while paused.
    emitted: u64,
}

impl AudioCapture {
    /// `mic`: None off, "default" the default capture endpoint, else an endpoint id. Shared
    /// mode with AUTOCONVERTPCM to float 48 kHz stereo. `loopback`: computer audio, every app
    /// but this one, or before Windows 11 every output device. Fails only when the capture
    /// thread can't run (COM, the device enumerator): a source that can't open (E_ACCESSDENIED
    /// from privacy settings, a missing id, no output device to loop back) is logged and left
    /// off (`opened()` says which did), and the rest records. A source left off can be turned
    /// on later with `add_mic` / `add_computer`.
    pub fn start(mic: Option<&str>, loopback: bool) -> anyhow::Result<AudioCapture> {
        Self::start_with(mic, loopback, true)
    }

    /// Like `start`, but computer audio is every output device's loopback, this process's
    /// sounds included: for tests that play what they listen for.
    #[cfg(test)]
    pub(crate) fn start_device_loopback(mic: Option<&str>) -> anyhow::Result<AudioCapture> {
        Self::start_with(mic, true, false)
    }

    /// `apps`: computer audio from every app but this one where Windows has it; false, every
    /// output device's loopback.
    fn start_with(mic: Option<&str>, loopback: bool, apps: bool) -> anyhow::Result<AudioCapture> {
        let shared = Arc::new(Shared {
            mixer: Mutex::new(Mixer::new(2)),
            stop: AtomicBool::new(false),
            drop_mic: AtomicBool::new(false),
            mic_lost: AtomicBool::new(false),
            had_mic: AtomicBool::new(false),
            had_computer: AtomicBool::new(false),
        });
        let (tx, rx) = mpsc::channel();
        let (cmds, cmd_rx) = mpsc::channel();
        let mic = mic.map(str::to_owned);
        let thread_shared = shared.clone();
        let thread = std::thread::Builder::new()
            .name("audio-capture".into())
            .spawn(move || capture_thread(mic, loopback, apps, thread_shared, tx, cmd_rx))
            .context("audio capture thread")?;
        match rx.recv() {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                let _ = thread.join();
                return Err(e);
            }
            Err(_) => {
                let _ = thread.join();
                return Err(anyhow!("audio capture thread ended"));
            }
        };
        Ok(AudioCapture {
            shared,
            thread: Some(thread),
            cmds,
            emitted: 0,
        })
    }

    /// Each source that was on at any point of the capture (a mic lost later still counts).
    pub fn opened(&self) -> Opened {
        Opened {
            mic: self.shared.had_mic.load(Ordering::Relaxed),
            computer: self.shared.had_computer.load(Ordering::Relaxed),
        }
    }

    /// Turns the mic on from `id` ("default" or an endpoint id) from now on; the capture
    /// thread answers on `reply` once it has opened or failed to (without waiting here). A lost
    /// mic is no longer lost from now: one turned on is reported anew if it goes away.
    pub fn add_mic(&mut self, id: &str, reply: Sender<anyhow::Result<()>>) {
        // Cleared here, not only once it opens: the writer reports a loss again from now on,
        // and an earlier loss must not be taken for this mic's.
        self.shared.mic_lost.store(false, Ordering::Relaxed);
        self.command(AudioCmd::OpenMic(id.to_string(), reply));
    }

    /// Turns computer audio on from now on, answered on `reply` as `add_mic` is.
    pub fn add_computer(&mut self, reply: Sender<anyhow::Result<()>>) {
        self.command(AudioCmd::OpenComputer(reply));
    }

    fn command(&self, cmd: AudioCmd) {
        if let Err(mpsc::SendError(cmd)) = self.cmds.send(cmd) {
            let (AudioCmd::OpenMic(_, reply) | AudioCmd::OpenComputer(reply)) = cmd;
            let _ = reply.send(Err(anyhow!("the audio capture ended")));
        }
    }

    /// The mixed PCM due by take time `t_ms`, with the mic and computer audio apart
    /// (interleaved stereo i16, 48 kHz): exactly the frames since the last call, silence where
    /// a source had nothing. While paused, drains and drops what was captured and returns
    /// nothing.
    pub fn pull(&mut self, t_ms: u64, paused: bool) -> Split {
        let mut mixer = self.shared.mixer.lock().unwrap_or_else(|e| e.into_inner());
        if paused {
            mixer.clear();
            return Split::default();
        }
        let n = frames_due(t_ms, self.emitted);
        self.emitted += n as u64;
        mixer.take_split(n, MIC)
    }

    /// The mic went away while recording (AUDCLNT_E_DEVICE_INVALIDATED: unplugged or
    /// disabled; AUDCLNT_E_SERVICE_NOT_RUNNING; or ~0.5 s of failed reads in a row); the take
    /// goes on with its silence.
    pub fn mic_lost(&self) -> bool {
        self.shared.mic_lost.load(Ordering::Relaxed)
    }

    /// Mutes or unmutes the mic: while muted its samples are dropped and the mix has silence
    /// in their place; computer audio goes on.
    pub fn set_mic_muted(&mut self, muted: bool) {
        self.shared.mixer.lock().unwrap_or_else(|e| e.into_inner()).set_muted(MIC, muted);
    }

    /// Mutes or unmutes computer audio (every output device's loopback): while muted its
    /// samples are dropped and the mix has silence in their place; the mic goes on.
    pub fn set_computer_audio_muted(&mut self, muted: bool) {
        self.shared.mixer.lock().unwrap_or_else(|e| e.into_inner()).set_others_muted(MIC, muted);
    }

    /// Stops capturing the mic and drops what it had queued; computer audio goes on.
    pub fn drop_mic(&mut self) {
        self.shared.drop_mic.store(true, Ordering::Relaxed);
        self.shared.mixer.lock().unwrap_or_else(|e| e.into_inner()).clear_source(MIC);
    }
}

impl Drop for AudioCapture {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Every app's sound but this process tree's (`apps`), or an error: the device loopback is
/// to be used.
unsafe fn open_apps(apps: bool) -> windows::core::Result<Stream> {
    if apps {
        Stream::open_apps()
    } else {
        Err(windows::core::Error::new(E_FAIL, "device loopback asked for"))
    }
}

/// Computer audio: every app but this one where Windows has it (`apps`), else every active
/// output device's loopback. None when no stream opened.
unsafe fn open_computer(
    enumerator: &IMMDeviceEnumerator,
    apps: bool,
    device_sources: &mut HashMap<String, usize>,
    shared: &Shared,
) -> Option<Computer> {
    match open_apps(apps) {
        Ok(s) => Some(Computer::Apps(s)),
        Err(e) => {
            eprintln!(
                "snaptocursor: computer audio from every app not available ({e}); \
                 recording every output device instead"
            );
            let mut open = HashMap::new();
            follow_devices(enumerator, &mut open, device_sources, shared);
            if open.is_empty() {
                eprintln!("snaptocursor: computer audio (loopback): no output device could be opened");
                return None;
            }
            Some(Computer::Devices(open))
        }
    }
}

/// The mic `id`: "default" the default capture endpoint, else an endpoint id.
unsafe fn open_mic(enumerator: &IMMDeviceEnumerator, id: &str) -> windows::core::Result<Stream> {
    let device = if id == "default" {
        enumerator.GetDefaultAudioEndpoint(eCapture, eConsole)
    } else {
        enumerator.GetDevice(PCWSTR(HSTRING::from(id).as_ptr()))
    }?;
    Stream::open(&device, false)
}

/// Answers a command with what its open gave. An opened source is counted as on (`had`)
/// before the answer goes, so a stop right after it sees it; when nobody waits for the answer
/// any more (the asker timed out and was told it failed), the source is dropped (closed) and
/// `had` is put back as it was: a source on earlier stays counted. The source has read
/// nothing yet, so the mix has nothing of it to drop.
fn answer<T>(reply: Sender<anyhow::Result<()>>, opened: anyhow::Result<T>, had: &AtomicBool) -> Option<T> {
    let source = match opened {
        Ok(s) => s,
        Err(e) => {
            let _ = reply.send(Err(e));
            return None;
        }
    };
    let was = had.swap(true, Ordering::Relaxed);
    if reply.send(Ok(())).is_err() {
        eprintln!("snaptocursor: an audio source opened after its turn-on gave up; closing it");
        had.store(was, Ordering::Relaxed);
        return None;
    }
    Some(source)
}

fn capture_thread(
    mic: Option<String>,
    loopback: bool,
    apps: bool,
    shared: Arc<Shared>,
    started: mpsc::Sender<anyhow::Result<()>>,
    cmds: mpsc::Receiver<AudioCmd>,
) {
    let _com = match Com::init() {
        Ok(c) => c,
        Err(e) => {
            let _ = started.send(Err(anyhow!("COM for audio capture: {e}")));
            return;
        }
    };
    // SAFETY: COM is initialised for this thread, which owns every interface it creates and
    // drops them before `_com`.
    unsafe {
        let enumerator = match enumerator() {
            Ok(e) => e,
            Err(e) => {
                let _ = started.send(Err(anyhow!("audio device enumerator: {e}")));
                return;
            }
        };
        let mut device_sources = HashMap::new();
        let mut loopback = if loopback {
            open_computer(&enumerator, apps, &mut device_sources, &shared)
        } else {
            None
        };
        // Computer audio is on: followed and re-opened once a second from now on.
        let mut want_loopback = loopback.is_some();
        shared.had_computer.store(want_loopback, Ordering::Relaxed);
        let mut mic = mic.and_then(|id| match open_mic(&enumerator, &id) {
            Ok(s) => Some(s),
            Err(e) => {
                eprintln!("snaptocursor: microphone {id} not opened: {e}");
                None
            }
        });
        shared.had_mic.store(mic.is_some(), Ordering::Relaxed);
        if started.send(Ok(())).is_err() {
            return;
        }

        let mut buf = Vec::new();
        let mut mic_failures = 0u32;
        let mut checked = Instant::now();
        while !shared.stop.load(Ordering::Relaxed) {
            // Sources turned on mid-take, each answered as soon as it opened or failed.
            while let Ok(cmd) = cmds.try_recv() {
                match cmd {
                    AudioCmd::OpenMic(id, reply) => {
                        // A drop asked for before this command still applies to the old mic.
                        if shared.drop_mic.swap(false, Ordering::Relaxed) && mic.take().is_some() {
                            shared.mixer.lock().unwrap_or_else(|e| e.into_inner()).clear_source(MIC);
                        }
                        let opened = open_mic(&enumerator, &id)
                            .map_err(|e| anyhow!("microphone {id} not opened: {e}"));
                        if opened.is_ok() {
                            // A new mic: not lost, not failing, not muted.
                            shared.mic_lost.store(false, Ordering::Relaxed);
                            mic_failures = 0;
                            shared.mixer.lock().unwrap_or_else(|e| e.into_inner()).set_muted(MIC, false);
                        }
                        if let Some(s) = answer(reply, opened, &shared.had_mic) {
                            mic = Some(s);
                        }
                    }
                    AudioCmd::OpenComputer(reply) => {
                        if want_loopback {
                            // Already on (a lost loopback re-opens at the next check).
                            let _ = reply.send(Ok(()));
                            continue;
                        }
                        let opened = open_computer(&enumerator, apps, &mut device_sources, &shared)
                            .ok_or_else(|| anyhow!("computer audio could not be opened"));
                        if let Some(c) = answer(reply, opened, &shared.had_computer) {
                            loopback = Some(c);
                            want_loopback = true;
                            checked = Instant::now();
                        }
                    }
                }
            }
            if shared.drop_mic.load(Ordering::Relaxed) && mic.take().is_some() {
                shared.mixer.lock().unwrap_or_else(|e| e.into_inner()).clear_source(MIC);
            }
            // Once a second: re-open a lost app loopback, or follow the output devices that
            // come and go (a headset plugged in mid-call).
            if want_loopback && checked.elapsed() >= LOOPBACK_CHECK {
                checked = Instant::now();
                match &mut loopback {
                    Some(Computer::Apps(_)) => {}
                    Some(Computer::Devices(open)) => {
                        follow_devices(&enumerator, open, &mut device_sources, &shared)
                    }
                    None => match open_apps(apps) {
                        Ok(s) => {
                            eprintln!("snaptocursor: computer audio re-opened");
                            loopback = Some(Computer::Apps(s));
                        }
                        Err(e) => {
                            eprintln!("snaptocursor: computer audio not re-opened ({e}); recording every output device instead");
                            let mut open = HashMap::new();
                            follow_devices(&enumerator, &mut open, &mut device_sources, &shared);
                            loopback = Some(Computer::Devices(open));
                        }
                    },
                }
            }

            match &mut loopback {
                Some(Computer::Apps(s)) => {
                    buf.clear();
                    let result = s.read(&mut buf);
                    push(&shared, LOOPBACK, &buf);
                    if let Err(e) = result {
                        // Zeros until it is re-opened, at the next check.
                        eprintln!("snaptocursor: computer audio lost: {e}");
                        loopback = None;
                    }
                }
                Some(Computer::Devices(open)) => {
                    open.retain(|_, (s, source)| {
                        buf.clear();
                        let result = s.read(&mut buf);
                        push(&shared, *source, &buf);
                        if let Err(e) = &result {
                            // Re-opened at the next check while the device is still there.
                            eprintln!("snaptocursor: computer audio on an output device lost: {e}");
                        }
                        result.is_ok()
                    });
                }
                None => {}
            }
            if let Some(s) = &mic {
                buf.clear();
                let result = s.read(&mut buf);
                push(&shared, MIC, &buf);
                match result {
                    Ok(()) => mic_failures = 0,
                    Err(e) => {
                        let gone = e.code() == AUDCLNT_E_DEVICE_INVALIDATED
                            || e.code() == AUDCLNT_E_SERVICE_NOT_RUNNING;
                        mic_failures += 1;
                        if gone || mic_failures >= MIC_MAX_FAILURES {
                            eprintln!("snaptocursor: microphone lost: {e}");
                            shared.mic_lost.store(true, Ordering::Relaxed);
                            mic = None;
                        } else if mic_failures == 1 {
                            eprintln!("snaptocursor: microphone read failed, retrying: {e}");
                        }
                    }
                }
            }
            std::thread::sleep(POLL);
        }
    }
}

fn push(shared: &Shared, source: usize, samples: &[f32]) {
    if !samples.is_empty() {
        shared.mixer.lock().unwrap_or_else(|e| e.into_inner()).push(source, samples);
    }
}

/// Loopback on the default render endpoint, with that endpoint's id.
#[cfg(test)]
unsafe fn open_loopback(
    enumerator: &IMMDeviceEnumerator,
) -> windows::core::Result<(Stream, String)> {
    let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
    let stream = Stream::open(&device, true)?;
    Ok((stream, device_id(&device).unwrap_or_default()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dropped: the source closed.
    struct Probe(Arc<AtomicBool>);

    impl Drop for Probe {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }

    /// A source that opened after its asker gave up (the session was told it failed) is closed
    /// again and not counted as on; one that was on before stays counted. Answered in time it
    /// is kept; a failure is answered with its error.
    #[test]
    fn a_source_opened_after_its_asker_gave_up_is_closed_and_not_counted() {
        let had = AtomicBool::new(false);
        let closed = Arc::new(AtomicBool::new(false));
        let gone = || mpsc::channel::<anyhow::Result<()>>().0;
        assert!(answer(gone(), Ok(Probe(closed.clone())), &had).is_none());
        assert!(closed.load(Ordering::Relaxed), "the late source is closed");
        assert!(!had.load(Ordering::Relaxed));

        let closed = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let kept = answer(tx, Ok(Probe(closed.clone())), &had);
        assert!(kept.is_some());
        assert!(rx.recv().unwrap().is_ok());
        assert!(had.load(Ordering::Relaxed));
        assert!(!closed.load(Ordering::Relaxed));

        // On before, then dropped and turned on again too late: closed, still counted.
        let late = Arc::new(AtomicBool::new(false));
        assert!(answer(gone(), Ok(Probe(late.clone())), &had).is_none());
        assert!(late.load(Ordering::Relaxed));
        assert!(had.load(Ordering::Relaxed));

        let had = AtomicBool::new(false);
        let (tx, rx) = mpsc::channel();
        assert!(answer::<Probe>(tx, Err(anyhow!("no such microphone")), &had).is_none());
        assert_eq!(rx.recv().unwrap().unwrap_err().to_string(), "no such microphone");
        assert!(!had.load(Ordering::Relaxed));
        drop(kept);
    }

    #[test]
    #[ignore = "needs Windows audio endpoints"]
    fn win_lists_mic_devices() {
        let devices = mic_devices();
        eprintln!("mic devices: {devices:?}; permission {:?}", mic_permission());
        assert!(devices.iter().all(|(id, _)| !id.is_empty()));
    }

    #[test]
    #[ignore = "needs a Windows render endpoint"]
    fn win_loopback_runs() {
        let mut cap = AudioCapture::start(None, true).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        let pcm = cap.pull(500, false).mix;
        assert!(pcm.len().abs_diff(48_000) <= 2_400, "{} samples", pcm.len());
    }

    #[test]
    #[ignore = "needs a Windows microphone and render endpoint"]
    fn win_mic_and_loopback_mix() {
        let mut cap = AudioCapture::start(Some("default"), true).unwrap();
        eprintln!("opened {:?}", cap.opened());
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(cap.pull(300, false).mix.len(), 300 * 96);
        // Paused: drained, nothing out, and take time doesn't advance.
        assert!(cap.pull(300, true).mix.is_empty());
        cap.drop_mic();
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(cap.pull(400, false).mix.len(), 100 * 96);
        assert!(!cap.mic_lost());

        let cap = AudioCapture::start(Some("no such endpoint"), false).unwrap();
        assert!(!cap.opened().mic);
    }

    /// The mic turned on after a start without it: answered, counted, and its sound comes.
    #[test]
    #[ignore = "needs a Windows microphone"]
    fn win_mic_opens_after_the_start() {
        let mut cap = AudioCapture::start(None, false).unwrap();
        assert_eq!(cap.opened(), Opened::default());
        let (tx, rx) = mpsc::channel();
        cap.add_mic("default", tx);
        match rx.recv_timeout(Duration::from_secs(7)).expect("an answer") {
            Ok(()) => {}
            Err(e) => {
                eprintln!("SKIPPED win_mic_opens_after_the_start: no mic here ({e:#})");
                return;
            }
        }
        assert_eq!(cap.opened(), Opened { mic: true, computer: false });
        assert!(!cap.mic_lost());
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(cap.pull(300, false).mix.len(), 300 * 96);

        // A mic that isn't there: answered with the error, not counted, not lost.
        let mut cap = AudioCapture::start(None, false).unwrap();
        let (tx, rx) = mpsc::channel();
        cap.add_mic("no such endpoint", tx);
        assert!(rx.recv_timeout(Duration::from_secs(7)).expect("an answer").is_err());
        assert!(!cap.opened().mic);
        assert!(!cap.mic_lost());
    }
}

/// When a sound louder than `level` first reaches the default speakers before `until`, by
/// the loopback stream's own clock (seconds on the performance counter).
#[cfg(test)]
pub(crate) fn first_loud(level: f32, until: Instant) -> Option<f64> {
    let _com = Com::init().ok()?;
    // SAFETY: COM is initialised for this thread; the packet is read before it is released.
    unsafe {
        let (s, _) = open_loopback(&enumerator().ok()?).ok()?;
        while Instant::now() < until {
            while s.capture.GetNextPacketSize().ok()? > 0 {
                let (mut data, mut frames, mut flags, mut qpc) = (null_mut(), 0u32, 0u32, 0u64);
                s.capture.GetBuffer(&mut data, &mut frames, &mut flags, None, Some(&mut qpc)).ok()?;
                if frames == 0 {
                    break;
                }
                let loud = (flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 == 0 && !data.is_null())
                    .then(|| std::slice::from_raw_parts(data as *const f32, frames as usize * 2))
                    .and_then(|pcm| pcm.iter().position(|v| v.abs() > level));
                s.capture.ReleaseBuffer(frames).ok()?;
                if let Some(i) = loud {
                    // The position is in 100 ns units.
                    return Some(qpc as f64 / 1e7 + (i / 2) as f64 / MIX_RATE as f64);
                }
            }
            std::thread::sleep(POLL);
        }
        None
    }
}
