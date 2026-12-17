//! The Windows clipboard for screenshots: `PNG` + `CF_DIB`, and snapshot/restore of whatever
//! the clipboard held before. The change count is the clipboard's sequence number.
//!
//! Writes before Done are kept out of clipboard history (Win+V) and cloud sync: a screenshot
//! that is discarded must leave no trace there, Done's copy is the one entry a screenshot gets,
//! and a restored clipboard is already in the history.

use std::time::Duration;

use anyhow::{anyhow, Context};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardFormatNameW, GetClipboardSequenceNumber, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::System::Ole::CF_DIB;

use super::{ClipboardSnapshot, History, ScreenshotClipboard};
use crate::delivery::win_rules;

pub struct WinClipboard;

/// Formats whose data is a GDI handle, not global memory: they can't be copied as bytes. The
/// clipboard makes them again from the memory formats kept (a bitmap from `CF_DIB`).
const HANDLE_FORMATS: &[u32] = &[
    2,    // CF_BITMAP
    3,    // CF_METAFILEPICT
    9,    // CF_PALETTE
    14,   // CF_ENHMETAFILE
    0x80, // CF_OWNERDISPLAY
    0x82, // CF_DSPBITMAP
    0x83, // CF_DSPMETAFILEPICT
    0x8E, // CF_DSPENHMETAFILE
];

/// What clipboard history and cloud sync read to leave an entry out.
const NO_HISTORY: &str = "CanIncludeInClipboardHistory";
const NO_CLOUD: &str = "CanUploadToCloudClipboard";
const NO_MONITORING: &str = "ExcludeClipboardContentFromMonitorProcessing";

/// A format as the snapshot names it: a registered format by its name (its number differs
/// between sessions), a standard one as `#<number>`.
fn format_name(format: u32) -> String {
    if format >= 0xC000 {
        let mut buf = [0u16; 256];
        // SAFETY: the buffer's length is passed with it.
        let n = unsafe { GetClipboardFormatNameW(format, &mut buf) };
        if n > 0 {
            return String::from_utf16_lossy(&buf[..n as usize]);
        }
    }
    format!("#{format}")
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// The format a snapshot name stands for.
fn format_of(name: &str) -> Option<u32> {
    if let Some(n) = name.strip_prefix('#') {
        return n.parse().ok();
    }
    let w = wide(name);
    // SAFETY: a NUL-terminated UTF-16 string.
    let f = unsafe { RegisterClipboardFormatW(PCWSTR(w.as_ptr())) };
    (f != 0).then_some(f)
}

/// The clipboard, open until dropped.
struct Open;

impl Open {
    /// Another app may hold the clipboard for a moment: try for about a second.
    fn new() -> anyhow::Result<Open> {
        for _ in 0..50 {
            // SAFETY: balanced by CloseClipboard in Drop.
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Ok(Open);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Err(anyhow!("the clipboard is busy in another app"))
    }

    fn empty(&self) -> anyhow::Result<()> {
        // SAFETY: the clipboard is open.
        unsafe { EmptyClipboard() }.context("could not clear the clipboard")
    }

    fn set(&self, format: u32, bytes: &[u8]) -> anyhow::Result<()> {
        // SAFETY: the global memory is sized for `bytes` (at least one byte); once
        // SetClipboardData succeeds the clipboard owns it, otherwise it is freed here.
        unsafe {
            let mem: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1))?;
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

    /// Keeps what was just written out of clipboard history and cloud sync.
    fn keep_out_of_history(&self) {
        for name in [NO_HISTORY, NO_CLOUD] {
            if let Some(f) = format_of(name) {
                let _ = self.set(f, &0u32.to_le_bytes());
            }
        }
        if let Some(f) = format_of(NO_MONITORING) {
            let _ = self.set(f, &[0]);
        }
    }

    /// One format's bytes, or `None` when it isn't memory or can't be read.
    fn get(&self, format: u32) -> Option<Vec<u8>> {
        if HANDLE_FORMATS.contains(&format) {
            return None;
        }
        // SAFETY: the clipboard is open; the handle stays the clipboard's, and is only read
        // between GlobalLock and GlobalUnlock, for GlobalSize bytes.
        unsafe {
            let h = GetClipboardData(format).ok()?;
            let mem = HGLOBAL(h.0);
            let size = GlobalSize(mem);
            if size == 0 {
                return None;
            }
            let src = GlobalLock(mem);
            if src.is_null() {
                return None;
            }
            let bytes = std::slice::from_raw_parts(src as *const u8, size).to_vec();
            let _ = GlobalUnlock(mem);
            Some(bytes)
        }
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: the clipboard was opened by `new`.
        let _ = unsafe { CloseClipboard() };
    }
}

/// The formats the clipboard holds now, in its order. The clipboard must be open.
fn formats() -> Vec<u32> {
    let mut out = Vec::new();
    let mut f = 0;
    loop {
        // SAFETY: the caller holds the clipboard open.
        f = unsafe { EnumClipboardFormats(f) };
        if f == 0 {
            return out;
        }
        out.push(f);
    }
}

fn sequence() -> i64 {
    // SAFETY: plain query.
    unsafe { GetClipboardSequenceNumber() as i64 }
}

impl ScreenshotClipboard for WinClipboard {
    fn snapshot(&self) -> ClipboardSnapshot {
        let change_count = sequence();
        let Ok(open) = Open::new() else {
            eprintln!("screenshot: the clipboard is busy; it can't be put back later");
            return ClipboardSnapshot {
                items: Vec::new(),
                change_count,
            };
        };
        let types: Vec<(String, Vec<u8>)> = formats()
            .into_iter()
            .filter_map(|f| Some((format_name(f), open.get(f)?)))
            .collect();
        ClipboardSnapshot {
            // Windows' clipboard holds one item.
            items: if types.is_empty() {
                Vec::new()
            } else {
                vec![types]
            },
            change_count,
        }
    }

    fn write_png(&self, png: &[u8], history: History) -> anyhow::Result<i64> {
        let rgb = image::load_from_memory_with_format(png, image::ImageFormat::Png)
            .context("could not convert the screenshot for the clipboard")?
            .to_rgb8();
        let dib = win_rules::dib_from_rgb(rgb.width(), rgb.height(), rgb.as_raw());
        let png_format = format_of("PNG").ok_or_else(|| anyhow!("no PNG clipboard format"))?;
        {
            let open = Open::new()?;
            open.empty()?;
            open.set(png_format, png)
                .and_then(|_| open.set(u32::from(CF_DIB.0), &dib))
                .context("could not write the screenshot to the clipboard")?;
            if history == History::Skip {
                open.keep_out_of_history();
            }
        }
        Ok(sequence())
    }

    fn change_count(&self) -> i64 {
        sequence()
    }

    fn restore(&self, snap: &ClipboardSnapshot) -> anyhow::Result<()> {
        let open = Open::new()?;
        open.empty()?;
        let mut failed = 0;
        for (name, data) in snap.items.iter().flatten() {
            // A format the clipboard refuses is skipped; the rest still go back.
            match format_of(name) {
                Some(f) if open.set(f, data).is_ok() => {}
                _ => failed += 1,
            }
        }
        if failed > 0 {
            eprintln!("screenshot: {failed} clipboard formats could not be put back");
        }
        if !snap.items.is_empty() {
            open.keep_out_of_history();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Ole::CF_UNICODETEXT;

    fn tiny_png() -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(3, 2, image::Rgba([229, 72, 77, 255]));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn text(s: &str) -> Vec<u8> {
        s.encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect()
    }

    fn has(format: u32) -> bool {
        let _open = Open::new().unwrap();
        formats().contains(&format)
    }

    /// Uses the real clipboard (Windows has no private one), so it runs by hand:
    /// `cargo test windows_clipboard -- --ignored`. It puts the clipboard's text back after.
    #[test]
    #[ignore]
    fn png_round_trip_and_restore() {
        let clip = WinClipboard;
        let original = clip.snapshot();
        {
            let open = Open::new().unwrap();
            open.empty().unwrap();
            open.set(u32::from(CF_UNICODETEXT.0), &text("before the screenshot"))
                .unwrap();
        }
        let snap = clip.snapshot();
        assert_eq!(snap.change_count, clip.change_count());
        assert!(snap
            .items
            .iter()
            .flatten()
            .any(|(t, d)| t == "#13" && d.starts_with(&text("before the screenshot")[..10])));

        let png = tiny_png();
        let after = clip.write_png(&png, History::Skip).unwrap();
        assert_eq!(after, clip.change_count());
        assert_ne!(after, snap.change_count);
        let png_format = format_of("PNG").unwrap();
        {
            let open = Open::new().unwrap();
            assert_eq!(open.get(png_format).unwrap(), png);
            let dib = open.get(u32::from(CF_DIB.0)).unwrap();
            // A 3×2 24-bit DIB: header, then rows padded to 4 bytes, bottom-up, BGR.
            assert_eq!(&dib[40..43], &[77, 72, 229]);
            assert!(open.get(format_of(NO_HISTORY).unwrap()).is_some());
        }
        assert!(!has(u32::from(CF_UNICODETEXT.0)));

        clip.restore(&snap).unwrap();
        {
            let open = Open::new().unwrap();
            let t = open.get(u32::from(CF_UNICODETEXT.0)).unwrap();
            assert!(t.starts_with(&text("before the screenshot")[..42]));
        }
        assert!(!has(png_format));

        clip.restore(&original).unwrap();
    }
}
