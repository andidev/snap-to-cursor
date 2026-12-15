//! The Windows paste rules that don't need Windows: which keys to press, when to copy only,
//! and the clipboard formats' bytes. Plain functions, so they are tested on every OS; the
//! Win32 calls that use them are in `windows.rs`.

use std::collections::HashMap;
use std::path::Path;

use super::paste_keys::PasteKey;
use super::CopyReason;
use crate::store::CaptureKind;

/// Console windows where a photo is pasted with Alt+V: Claude Code on Windows reads an image
/// from the clipboard on Alt+V, and the terminal takes Ctrl+V as a text paste. Lower case.
const ALT_PHOTO_TERMINALS: [&str; 10] = [
    "windowsterminal.exe",
    "openconsole.exe",
    "conhost.exe",
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "wezterm-gui.exe",
    "alacritty.exe",
    "warp.exe",
    "hyper.exe",
];

/// The paste keys for the app whose exe is `exe` (`Notepad.exe`). Photos into the terminals
/// above use Alt+V; everything else, and every video and file, Ctrl+V. `paste-keys.json` can
/// name an exe to override photos (case-insensitive; `"cmd"` means Ctrl on Windows).
pub fn paste_key(exe: &str, kind: CaptureKind, overrides: &HashMap<String, PasteKey>) -> PasteKey {
    if kind != CaptureKind::Photo {
        return PasteKey::Ctrl;
    }
    let exe = exe.to_ascii_lowercase();
    if let Some(k) = overrides
        .iter()
        .find(|(name, _)| name.to_ascii_lowercase() == exe)
        .map(|(_, k)| *k)
    {
        return if matches!(k, PasteKey::Cmd | PasteKey::CtrlShift) {
            PasteKey::Ctrl
        } else {
            k
        };
    }
    if ALT_PHOTO_TERMINALS.contains(&exe.as_str()) {
        PasteKey::Alt
    } else {
        PasteKey::Ctrl
    }
}

/// The window in front, as Windows reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// The process's exe file name (`Notepad.exe`); empty when the process can't be opened.
    pub exe: String,
    /// What the phone shows: the exe's description (`Notepad`), else the exe name.
    pub name: String,
    /// The process runs as administrator (or can't be opened, which means the same for input).
    pub elevated: bool,
}

/// What `paste` does after the clipboard is written.
#[derive(Debug, PartialEq, Eq)]
pub enum PasteStep {
    /// Copy only, with this reason.
    Copy(CopyReason),
    /// Press the paste keys in this target.
    Post(Target),
}

/// Pure paste decision. Order: no target, then dry-run, then a locked screen or a secure
/// desktop (keys would be lost), then an administrator app (Windows drops keys sent into a
/// more privileged app, UIPI) while SnapToCursor itself isn't one.
pub fn decide_paste(
    target: Option<Target>,
    dry_run: bool,
    locked: impl FnOnce() -> bool,
    self_elevated: impl FnOnce() -> bool,
) -> PasteStep {
    let Some(target) = target else {
        return PasteStep::Copy(CopyReason::NoTarget);
    };
    if dry_run {
        return PasteStep::Copy(CopyReason::NoTarget);
    }
    if locked() {
        return PasteStep::Copy(CopyReason::Locked);
    }
    if target.elevated && !self_elevated() {
        return PasteStep::Copy(CopyReason::Elevated);
    }
    PasteStep::Post(target)
}

/// The input desktop is the owner's own desktop: not the lock screen or a UAC prompt
/// (`Winlogon`), and not unreadable (`None`).
pub fn desktop_is_locked(input_desktop_name: Option<&str>) -> bool {
    !input_desktop_name.is_some_and(|n| n.eq_ignore_ascii_case("Default"))
}

/// The name the phone shows for an app: its description when it has one, else the exe name
/// without `.exe`.
pub fn display_name(exe: &str, description: Option<&str>) -> String {
    if let Some(d) = description.map(str::trim).filter(|d| !d.is_empty()) {
        return d.to_string();
    }
    let stem = Path::new(exe)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    if stem.is_empty() {
        "the app in front".to_string()
    } else {
        stem
    }
}

/// `CF_DIB`: a `BITMAPINFOHEADER` and bottom-up 24-bit BGR rows padded to 4 bytes, from
/// top-down RGB pixels.
pub fn dib_from_rgb(width: u32, height: u32, rgb: &[u8]) -> Vec<u8> {
    assert_eq!(rgb.len(), (width * height * 3) as usize, "RGB buffer size");
    let stride = (width as usize * 3).div_ceil(4) * 4;
    let image_size = stride * height as usize;
    let mut out = Vec::with_capacity(40 + image_size);
    out.extend_from_slice(&40u32.to_le_bytes()); // biSize
    out.extend_from_slice(&(width as i32).to_le_bytes()); // biWidth
    out.extend_from_slice(&(height as i32).to_le_bytes()); // biHeight > 0: bottom-up
    out.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    out.extend_from_slice(&24u16.to_le_bytes()); // biBitCount
    out.extend_from_slice(&0u32.to_le_bytes()); // biCompression = BI_RGB
    out.extend_from_slice(&(image_size as u32).to_le_bytes()); // biSizeImage
    out.extend_from_slice(&2835i32.to_le_bytes()); // 72 dpi
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // biClrUsed
    out.extend_from_slice(&0u32.to_le_bytes()); // biClrImportant
    let row = width as usize * 3;
    for y in (0..height as usize).rev() {
        let src = &rgb[y * row..(y + 1) * row];
        for px in src.chunks_exact(3) {
            out.extend_from_slice(&[px[2], px[1], px[0]]);
        }
        out.resize(out.len() + (stride - row), 0);
    }
    out
}

/// `CF_HDROP`: a `DROPFILES` header (wide paths) and the NUL-terminated UTF-16 paths, ending
/// in one more NUL.
pub fn hdrop(paths: &[&str]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&20u32.to_le_bytes()); // pFiles: offset of the list
    out.extend_from_slice(&0i32.to_le_bytes()); // pt.x
    out.extend_from_slice(&0i32.to_le_bytes()); // pt.y
    out.extend_from_slice(&0u32.to_le_bytes()); // fNC
    out.extend_from_slice(&1u32.to_le_bytes()); // fWide
    for p in paths {
        for unit in p.encode_utf16().chain([0]) {
            out.extend_from_slice(&unit.to_le_bytes());
        }
    }
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// `CF_UNICODETEXT`: UTF-16 with a closing NUL.
pub fn unicode_text(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

/// A path as Windows apps expect it on the clipboard: no `\\?\` prefix from `canonicalize`.
pub fn plain_path(p: &str) -> &str {
    p.strip_prefix(r"\\?\").unwrap_or(p)
}

/// A path as File Explorer's `/select,` reads it: backslashes only, no `\\?\` prefix. Given a `/`
/// (a save folder written as `C:/Users/...`), Explorer selects nothing and opens a default folder.
pub fn explorer_path(p: &str) -> String {
    plain_path(p).replace('/', "\\")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explorer_paths_have_backslashes_only() {
        assert_eq!(
            explorer_path(r"C:/Users/me/Shots\Screenshot 1.png"),
            r"C:\Users\me\Shots\Screenshot 1.png"
        );
        assert_eq!(explorer_path(r"\\?\C:\a\b.png"), r"C:\a\b.png");
        assert_eq!(explorer_path(r"C:\a\b.png"), r"C:\a\b.png");
    }

    fn target(exe: &str, elevated: bool) -> Option<Target> {
        Some(Target {
            exe: exe.into(),
            name: exe.trim_end_matches(".exe").into(),
            elevated,
        })
    }

    #[test]
    fn photos_into_terminals_use_alt_v() {
        for exe in ["WindowsTerminal.exe", "pwsh.exe", "conhost.exe"] {
            assert_eq!(
                paste_key(exe, CaptureKind::Photo, &HashMap::new()),
                PasteKey::Alt,
                "{exe}"
            );
        }
    }

    #[test]
    fn everything_else_is_ctrl_v() {
        let none = HashMap::new();
        assert_eq!(
            paste_key("Notepad.exe", CaptureKind::Photo, &none),
            PasteKey::Ctrl
        );
        assert_eq!(
            paste_key("Cursor.exe", CaptureKind::Photo, &none),
            PasteKey::Ctrl
        );
        for kind in [CaptureKind::Video, CaptureKind::File] {
            assert_eq!(
                paste_key("WindowsTerminal.exe", kind, &none),
                PasteKey::Ctrl
            );
        }
    }

    #[test]
    fn overrides_match_exe_names_case_insensitively() {
        let mut o = HashMap::new();
        o.insert("windowsterminal.exe".to_string(), PasteKey::Ctrl);
        o.insert("Cursor.exe".to_string(), PasteKey::Alt);
        o.insert("chrome.exe".to_string(), PasteKey::Cmd);
        assert_eq!(
            paste_key("WindowsTerminal.exe", CaptureKind::Photo, &o),
            PasteKey::Ctrl
        );
        assert_eq!(
            paste_key("cursor.exe", CaptureKind::Photo, &o),
            PasteKey::Alt
        );
        // "cmd" from a Mac's paste-keys.json means Ctrl here.
        assert_eq!(
            paste_key("chrome.exe", CaptureKind::Photo, &o),
            PasteKey::Ctrl
        );
    }

    #[test]
    fn no_target_copies_without_reading_anything() {
        let step = decide_paste(
            None,
            false,
            || panic!("lock read"),
            || panic!("elevation read"),
        );
        assert_eq!(step, PasteStep::Copy(CopyReason::NoTarget));
    }

    #[test]
    fn dry_run_never_reads_the_desktop() {
        let step = decide_paste(target("Notepad.exe", false), true, || panic!(), || panic!());
        assert_eq!(step, PasteStep::Copy(CopyReason::NoTarget));
    }

    #[test]
    fn locked_desktop_copies() {
        let step = decide_paste(target("Notepad.exe", false), false, || true, || panic!());
        assert_eq!(step, PasteStep::Copy(CopyReason::Locked));
    }

    #[test]
    fn administrator_app_copies_unless_we_are_one_too() {
        let step = decide_paste(target("regedit.exe", true), false, || false, || false);
        assert_eq!(step, PasteStep::Copy(CopyReason::Elevated));
        let step = decide_paste(target("regedit.exe", true), false, || false, || true);
        assert!(matches!(step, PasteStep::Post(_)));
    }

    #[test]
    fn ordinary_app_gets_the_keys() {
        let step = decide_paste(target("Notepad.exe", false), false, || false, || false);
        assert_eq!(step, PasteStep::Post(target("Notepad.exe", false).unwrap()));
    }

    #[test]
    fn only_the_default_desktop_is_unlocked() {
        assert!(!desktop_is_locked(Some("Default")));
        assert!(desktop_is_locked(Some("Winlogon")));
        assert!(desktop_is_locked(None));
    }

    #[test]
    fn display_name_prefers_the_description() {
        assert_eq!(
            display_name("chrome.exe", Some("Google Chrome")),
            "Google Chrome"
        );
        assert_eq!(display_name("Cursor.exe", Some("  ")), "Cursor");
        assert_eq!(display_name("", None), "the app in front");
    }

    #[test]
    fn dib_is_bottom_up_bgr_with_padded_rows() {
        // 1×2: top pixel red, bottom pixel blue. One row is 3 bytes, padded to 4.
        let dib = dib_from_rgb(1, 2, &[255, 0, 0, 0, 0, 255]);
        assert_eq!(dib.len(), 40 + 8);
        assert_eq!(&dib[0..4], &40u32.to_le_bytes());
        assert_eq!(&dib[14..16], &24u16.to_le_bytes());
        // First stored row is the bottom one (blue → BGR 255,0,0), then the top (red → 0,0,255).
        assert_eq!(&dib[40..44], &[255, 0, 0, 0]);
        assert_eq!(&dib[44..48], &[0, 0, 255, 0]);
    }

    #[test]
    fn hdrop_lists_wide_paths_double_nul_terminated() {
        let b = hdrop(&[r"C:\a.jpg"]);
        assert_eq!(&b[0..4], &20u32.to_le_bytes());
        assert_eq!(&b[16..20], &1u32.to_le_bytes());
        let units: Vec<u16> = b[20..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let mut want: Vec<u16> = r"C:\a.jpg".encode_utf16().collect();
        want.extend([0, 0]);
        assert_eq!(units, want);
    }

    #[test]
    fn unicode_text_ends_in_nul() {
        assert_eq!(unicode_text("é"), vec![0xE9, 0, 0, 0]);
    }

    #[test]
    fn plain_path_drops_the_verbatim_prefix() {
        assert_eq!(plain_path(r"\\?\C:\x\a.jpg"), r"C:\x\a.jpg");
        assert_eq!(plain_path(r"C:\x\a.jpg"), r"C:\x\a.jpg");
    }
}
