//! Windows paste delivery: the Win32 clipboard, the foreground window's process, the input
//! desktop, and the paste keys through `SendInput`. The rules are in `win_rules.rs`.
//!
//! All calls block the current thread; async callers should use `spawn_blocking`.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use anyhow::{anyhow, Context};
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardSequenceNumber, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, GetUserObjectInformationW, OpenInputDesktop, DESKTOP_CONTROL_FLAGS,
    DESKTOP_READOBJECTS, UOI_NAME,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, OpenProcess, OpenProcessToken,
    QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use super::paste_keys::{load_overrides, PasteKey};
use super::win_rules::{self, decide_paste, PasteStep, Target};
use super::{
    CopyReason, Delivery, DeliveryMode, DeliveryOutcome, DeliveryResult, History,
    NotificationStatus, PasteInput, PermissionPane, Permissions,
};
use crate::store::CaptureKind;

const VK_V: VIRTUAL_KEY = VIRTUAL_KEY(0x56);

/// One paste at a time, from the clipboard write through the keystroke.
static PASTE: Mutex<()> = Mutex::new(());

pub struct WinDelivery {
    overrides_file: PathBuf,
    dry_run: AtomicBool,
}

impl WinDelivery {
    pub fn new(overrides_file: PathBuf) -> Self {
        WinDelivery {
            overrides_file,
            dry_run: AtomicBool::new(false),
        }
    }

    /// Debug only: write the clipboard but never press a key.
    #[cfg(debug_assertions)]
    pub fn set_dry_run(&self, on: bool) {
        self.dry_run.store(on, Ordering::SeqCst);
    }
}

fn copied(reason: CopyReason, app: Option<String>) -> DeliveryResult {
    DeliveryResult {
        mode: DeliveryMode::Paste,
        result: DeliveryOutcome::Copied,
        app,
        folder: None,
        message: None,
        reason: Some(reason),
        kind: None,
    }
}

impl Delivery for WinDelivery {
    fn copy(&self, cap: &PasteInput) -> Result<(), String> {
        let _one_at_a_time = PASTE.lock().unwrap_or_else(|e| e.into_inner());
        write_clipboard(cap).map_err(|e| format!("{e:#}"))
    }

    fn paste(&self, cap: &PasteInput) -> DeliveryResult {
        let _one_at_a_time = PASTE.lock().unwrap_or_else(|e| e.into_inner());
        if let Err(e) = write_clipboard(cap) {
            return DeliveryResult::failed_os(DeliveryMode::Paste, format!("{e:#}"));
        }
        let dry_run = self.dry_run.load(Ordering::SeqCst);
        let target = match decide_paste(foreground_app(), dry_run, input_desktop_locked, || {
            process_elevated(unsafe { GetCurrentProcess() })
        }) {
            PasteStep::Copy(CopyReason::Elevated) => {
                // Name the administrator app, so the phone can say where to press Ctrl+V.
                return copied(CopyReason::Elevated, foreground_app().map(|t| t.name));
            }
            PasteStep::Copy(reason) => return copied(reason, None),
            PasteStep::Post(target) => target,
        };
        let key =
            win_rules::paste_key(&target.exe, cap.kind, &load_overrides(&self.overrides_file));
        if let Err(e) = press_paste(key) {
            return DeliveryResult::failed_os(DeliveryMode::Paste, format!("{e:#}"));
        }
        DeliveryResult {
            mode: DeliveryMode::Paste,
            result: DeliveryOutcome::Pasted,
            app: Some(target.name),
            folder: None,
            message: None,
            reason: None,
            kind: None,
        }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// The foreground window's app, or `None` when there is none or it is SnapToCursor itself.
pub fn foreground_app() -> Option<Target> {
    // SAFETY: plain Win32 queries; the process handle is closed before returning.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == GetCurrentProcessId() {
            return None;
        }
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            // Not even limited query access: a protected or more privileged process, which
            // also won't take our keys.
            return Some(Target {
                exe: String::new(),
                name: win_rules::display_name("", None),
                elevated: true,
            });
        };
        let path = image_path(process);
        let elevated = process_elevated(process);
        let _ = CloseHandle(process);
        let exe = path
            .as_deref()
            .and_then(Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let description = path.as_deref().and_then(file_description);
        Some(Target {
            name: win_rules::display_name(&exe, description.as_deref()),
            exe,
            elevated,
        })
    }
}

fn image_path(process: HANDLE) -> Option<PathBuf> {
    let mut buf = vec![0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: `buf` holds `len` UTF-16 units; the call writes at most that many.
    unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .ok()?;
    }
    buf.truncate(len as usize);
    Some(PathBuf::from(String::from_utf16_lossy(&buf)))
}

/// Whether `process` runs elevated (as administrator).
fn process_elevated(process: HANDLE) -> bool {
    // SAFETY: the token handle is closed below; TOKEN_ELEVATION is the documented out-type.
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(process, TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut info = TOKEN_ELEVATION::default();
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some((&mut info as *mut TOKEN_ELEVATION).cast()),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && info.TokenIsElevated != 0
    }
}

/// The exe's `FileDescription` (`Notepad`, `Google Chrome`), from its version resource.
fn file_description(exe: &Path) -> Option<String> {
    let path = wide(&exe.to_string_lossy());
    // SAFETY: the version block is `size` bytes; VerQueryValueW returns pointers into it,
    // which are read before `block` is dropped, and only after it reports success with a
    // length that covers the read. The block is held as u32s, so it starts 4-byte aligned and
    // the u16 reads below are aligned (the resource's own structures are 4-byte aligned within
    // it); a Vec<u8> only promises 1-byte alignment.
    unsafe {
        let size = GetFileVersionInfoSizeW(PCWSTR(path.as_ptr()), None);
        if size == 0 {
            return None;
        }
        let mut block = vec![0u32; (size as usize).div_ceil(4)];
        GetFileVersionInfoW(PCWSTR(path.as_ptr()), None, size, block.as_mut_ptr().cast()).ok()?;
        let mut ptr: *mut c_void = std::ptr::null_mut();
        let mut len = 0u32;
        if !VerQueryValueW(
            block.as_ptr().cast(),
            w!("\\VarFileInfo\\Translation"),
            &mut ptr,
            &mut len,
        )
        .as_bool()
            || len < 4
        {
            return None;
        }
        let lang = *(ptr as *const u16);
        let codepage = *(ptr as *const u16).add(1);
        let key = wide(&format!(
            "\\StringFileInfo\\{lang:04x}{codepage:04x}\\FileDescription"
        ));
        if !VerQueryValueW(
            block.as_ptr().cast(),
            PCWSTR(key.as_ptr()),
            &mut ptr,
            &mut len,
        )
        .as_bool()
            || len == 0
        {
            return None;
        }
        let text = std::slice::from_raw_parts(ptr as *const u16, len as usize);
        let end = text.iter().position(|&c| c == 0).unwrap_or(text.len());
        Some(String::from_utf16_lossy(&text[..end]))
    }
}

/// The lock screen or a UAC prompt holds the input desktop: keys would go nowhere.
fn input_desktop_locked() -> bool {
    // SAFETY: the desktop handle is closed below; the name buffer is sized in bytes.
    let name = unsafe {
        match OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS) {
            Ok(desk) => {
                let mut buf = [0u16; 64];
                let mut needed = 0u32;
                let ok = GetUserObjectInformationW(
                    HANDLE(desk.0),
                    UOI_NAME,
                    Some(buf.as_mut_ptr().cast()),
                    (buf.len() * 2) as u32,
                    Some(&mut needed),
                )
                .is_ok();
                let _ = CloseDesktop(desk);
                ok.then(|| {
                    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                    String::from_utf16_lossy(&buf[..end])
                })
            }
            Err(_) => None,
        }
    };
    win_rules::desktop_is_locked(name.as_deref())
}

fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    KEYBD_EVENT_FLAGS(0)
                },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Release any modifier the owner still holds (Alt from Alt+Tab, say), then modifier+V.
fn press_paste(paste: PasteKey) -> anyhow::Result<()> {
    let modifier = match paste {
        PasteKey::Alt => VK_MENU,
        PasteKey::Ctrl | PasteKey::CtrlShift | PasteKey::Cmd => VK_CONTROL,
    };
    let mut inputs = Vec::new();
    for held in [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN] {
        // SAFETY: a plain key-state read.
        if unsafe { GetAsyncKeyState(i32::from(held.0)) } < 0 {
            inputs.push(key(held, true));
        }
    }
    inputs.extend([
        key(modifier, false),
        key(VK_V, false),
        key(VK_V, true),
        key(modifier, true),
    ]);
    // SAFETY: `inputs` is a slice of initialised INPUT structs of the size passed.
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    anyhow::ensure!(
        sent as usize == inputs.len(),
        "could not press the paste keys: {}",
        std::io::Error::last_os_error()
    );
    Ok(())
}

/// The clipboard, open until dropped.
struct Clipboard;

impl Clipboard {
    /// Another app may hold the clipboard for a moment: try for about a second.
    fn open() -> anyhow::Result<Clipboard> {
        for _ in 0..50 {
            // SAFETY: balanced by CloseClipboard in Drop.
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Ok(Clipboard);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Err(anyhow!("the clipboard is busy in another app"))
    }

    fn set(&self, format: u32, bytes: &[u8]) -> anyhow::Result<()> {
        // SAFETY: the global memory is sized for `bytes`; once SetClipboardData succeeds the
        // clipboard owns it, otherwise it is freed here.
        unsafe {
            let mem: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
            let dst = GlobalLock(mem);
            if dst.is_null() {
                let _ = GlobalFree(Some(mem));
                return Err(anyhow!("could not lock clipboard memory"));
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), dst.cast::<u8>(), bytes.len());
            let _ = GlobalUnlock(mem);
            if let Err(e) = SetClipboardData(format, Some(HANDLE(mem.0))) {
                let _ = GlobalFree(Some(mem));
                return Err(e.into());
            }
        }
        Ok(())
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: the clipboard was opened by `open`.
        let _ = unsafe { CloseClipboard() };
    }
}

fn absolute(p: &Path) -> String {
    let abs = p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    win_rules::plain_path(&abs.to_string_lossy()).to_string()
}

/// Photo: `CF_DIB` from `agent_jpeg`, plus the JPEG as a file (`CF_HDROP`) and its path as text
/// (`CF_UNICODETEXT`). An app that takes images takes the bitmap or the file; a text-only field
/// (Notepad, a terminal) pastes the path, since nothing can tell which kind the cursor is in.
/// Video or file: `original` as a file, plus its path as text.
pub fn write_clipboard(input: &PasteInput) -> anyhow::Result<()> {
    match input.kind {
        CaptureKind::Photo => {
            let jpg = input
                .agent_jpeg
                .as_deref()
                .ok_or_else(|| anyhow!("photo has no JPEG to copy"))?;
            let img = image::open(jpg)
                .with_context(|| format!("reading {}", jpg.display()))?
                .to_rgb8();
            let dib = win_rules::dib_from_rgb(img.width(), img.height(), img.as_raw());
            let path = absolute(jpg);
            let cb = Clipboard::open()?;
            // SAFETY: the clipboard is open.
            unsafe { EmptyClipboard() }.context("could not clear the clipboard")?;
            cb.set(u32::from(CF_DIB.0), &dib)
                .context("could not write the photo to the clipboard")?;
            cb.set(u32::from(CF_HDROP.0), &win_rules::hdrop(&[&path]))
                .context("could not write the photo to the clipboard")?;
            cb.set(u32::from(CF_UNICODETEXT.0), &win_rules::unicode_text(&path))
                .context("could not write the photo to the clipboard")?;
        }
        CaptureKind::Screenshot => {
            anyhow::bail!("screenshots are copied by the screenshot session")
        }
        CaptureKind::Recording => {
            anyhow::bail!("recordings are copied by the recording session")
        }
        CaptureKind::Video | CaptureKind::File => {
            let what = if input.kind == CaptureKind::File {
                "file"
            } else {
                "video"
            };
            let path = absolute(&input.original);
            let cb = Clipboard::open()?;
            // SAFETY: the clipboard is open.
            unsafe { EmptyClipboard() }.context("could not clear the clipboard")?;
            cb.set(u32::from(CF_HDROP.0), &win_rules::hdrop(&[&path]))
                .with_context(|| format!("could not write the {what} to the clipboard"))?;
            cb.set(u32::from(CF_UNICODETEXT.0), &win_rules::unicode_text(&path))
                .with_context(|| format!("could not write the {what} to the clipboard"))?;
        }
    }
    Ok(())
}

/// The file [`write_file_clipboard`] put on the clipboard last, and the clipboard's sequence
/// number once it was closed: an unchanged number means the clipboard still holds it.
static LAST_FILE: Mutex<Option<(String, u32)>> = Mutex::new(None);

/// A finished file onto the clipboard: `CF_HDROP` (Explorer, chat apps) plus its absolute
/// path as text.
pub fn write_file_clipboard(path: &Path, history: History) -> anyhow::Result<()> {
    let path = absolute(path);
    let mut last = LAST_FILE.lock().unwrap_or_else(|e| e.into_inner());
    let cb = Clipboard::open()?;
    // SAFETY: the clipboard is open.
    unsafe { EmptyClipboard() }.context("could not clear the clipboard")?;
    // Only now is the file copied before gone; until here (the clipboard busy, say) it is
    // still there and still ours to clear.
    *last = None;
    cb.set(u32::from(CF_HDROP.0), &win_rules::hdrop(&[&path]))
        .context("could not write the file to the clipboard")?;
    cb.set(u32::from(CF_UNICODETEXT.0), &win_rules::unicode_text(&path))
        .context("could not write the file to the clipboard")?;
    if history == History::Skip {
        // What clipboard history (Win+V) and cloud sync read to leave an entry out.
        for (name, value) in [
            (w!("CanIncludeInClipboardHistory"), &0u32.to_le_bytes()[..]),
            (w!("CanUploadToCloudClipboard"), &0u32.to_le_bytes()[..]),
            (w!("ExcludeClipboardContentFromMonitorProcessing"), &[0u8][..]),
        ] {
            // SAFETY: a NUL-terminated UTF-16 string.
            let format = unsafe { RegisterClipboardFormatW(name) };
            if format != 0 {
                let _ = cb.set(format, value);
            }
        }
    }
    drop(cb);
    // SAFETY: no preconditions.
    *last = Some((path, unsafe { GetClipboardSequenceNumber() }));
    Ok(())
}

/// Empties the clipboard if it still holds `path` as [`write_file_clipboard`] put it there
/// (nothing else was copied since); else leaves it alone.
pub fn clear_file_clipboard(path: &Path) -> anyhow::Result<()> {
    let path = absolute(path);
    let mut last = LAST_FILE.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: no preconditions.
    if last.as_ref() != Some(&(path, unsafe { GetClipboardSequenceNumber() })) {
        return Ok(());
    }
    let cb = Clipboard::open()?;
    // SAFETY: the clipboard is open.
    unsafe { EmptyClipboard() }.context("could not clear the clipboard")?;
    drop(cb);
    *last = None;
    Ok(())
}

pub struct WinPermissions;

impl Permissions for WinPermissions {
    /// Windows has no Accessibility permission: any app may press keys into apps that aren't
    /// running as administrator.
    fn accessibility(&self) -> bool {
        true
    }

    /// Toasts need no permission up front; Settings only warns on an explicit Denied.
    fn notifications(&self) -> NotificationStatus {
        NotificationStatus::NotDetermined
    }

    fn prompt_accessibility(&self) {}

    fn open_settings(&self, which: PermissionPane) {
        let uri = match which {
            PermissionPane::Notifications => "ms-settings:notifications",
            PermissionPane::Network => "ms-settings:network-status",
            PermissionPane::Accessibility | PermissionPane::ScreenRecording => return,
        };
        crate::platform::reveal(Path::new(uri));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::DataExchange::{GetClipboardData, IsClipboardFormatAvailable};

    /// The clipboard is process-global: serialize the ignored tests.
    static CLIPBOARD: Mutex<()> = Mutex::new(());

    #[test]
    fn own_process_is_not_elevated_in_tests_unless_run_as_admin() {
        // Only checks the call works; CI runners may run elevated.
        let _ = process_elevated(unsafe { GetCurrentProcess() });
    }

    #[test]
    fn desktop_check_runs() {
        let _ = input_desktop_locked();
    }

    #[test]
    fn notepad_has_a_description() {
        let notepad = Path::new(r"C:\Windows\System32\notepad.exe");
        if notepad.exists() {
            assert!(file_description(notepad).is_some_and(|d| !d.is_empty()));
        }
    }

    fn read_text() -> Option<String> {
        let _cb = Clipboard::open().ok()?;
        // SAFETY: the clipboard is open; the handle's memory is read while locked.
        unsafe {
            let h = GetClipboardData(u32::from(CF_UNICODETEXT.0)).ok()?;
            let p = GlobalLock(HGLOBAL(h.0)) as *const u16;
            let mut n = 0;
            while *p.add(n) != 0 {
                n += 1;
            }
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
            let _ = GlobalUnlock(HGLOBAL(h.0));
            Some(s)
        }
    }

    #[test]
    #[ignore = "overwrites the Windows clipboard"]
    fn win_clipboard_file_is_hdrop_and_path() {
        let _g = CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner());
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("take.mp4");
        std::fs::write(&f, b"x").unwrap();
        write_file_clipboard(&f, History::Skip).unwrap();
        assert_eq!(read_text().as_deref(), Some(absolute(&f).as_str()));
        unsafe {
            assert!(IsClipboardFormatAvailable(u32::from(CF_HDROP.0)).is_ok());
        }
    }

    #[test]
    #[ignore = "overwrites the Windows clipboard"]
    fn clipboard_photo_has_bitmap_and_file() {
        let _g = CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner());
        let d = tempfile::tempdir().unwrap();
        let jpg = d.path().join("agent.jpg");
        image::RgbImage::from_pixel(8, 8, image::Rgb([200, 30, 30]))
            .save(&jpg)
            .unwrap();
        let input = PasteInput {
            kind: CaptureKind::Photo,
            original: d.path().join("original.heic"),
            agent_jpeg: Some(jpg),
            file_name: None,
        };
        write_clipboard(&input).unwrap();
        assert_eq!(
            read_text().as_deref(),
            Some(absolute(input.agent_jpeg.as_deref().unwrap()).as_str())
        );
        unsafe {
            assert!(IsClipboardFormatAvailable(u32::from(CF_DIB.0)).is_ok());
            assert!(IsClipboardFormatAvailable(u32::from(CF_HDROP.0)).is_ok());
        }
    }

    #[test]
    #[ignore = "overwrites the Windows clipboard"]
    fn clipboard_video_has_path_text() {
        let _g = CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner());
        let d = tempfile::tempdir().unwrap();
        let mov = d.path().join("clip.mov");
        std::fs::write(&mov, b"not really a movie").unwrap();
        let input = PasteInput {
            kind: CaptureKind::Video,
            original: mov.clone(),
            agent_jpeg: None,
            file_name: None,
        };
        write_clipboard(&input).unwrap();
        assert_eq!(read_text().as_deref(), Some(absolute(&mov).as_str()));
        unsafe {
            assert!(IsClipboardFormatAvailable(u32::from(CF_HDROP.0)).is_ok());
        }
    }
}
