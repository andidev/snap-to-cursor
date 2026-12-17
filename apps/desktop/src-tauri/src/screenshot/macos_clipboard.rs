//! The macOS clipboard for screenshots: PNG + TIFF, and snapshot/restore of
//! whatever the clipboard held before.

use anyhow::anyhow;
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{
    NSBitmapImageRep, NSPasteboard, NSPasteboardItem, NSPasteboardTypePNG, NSPasteboardTypeTIFF,
    NSPasteboardWriting,
};
use objc2_foundation::{NSArray, NSData, NSString};

use super::{ClipboardSnapshot, History, ScreenshotClipboard};
use crate::delivery::macos::TRANSIENT_TYPE;

pub struct MacClipboard {
    /// `None` is the general pasteboard.
    name: Option<String>,
}

impl MacClipboard {
    pub fn general() -> Self {
        MacClipboard { name: None }
    }

    /// A named pasteboard (tests use a private, uniquely named one).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn named(name: &str) -> Self {
        MacClipboard {
            name: Some(name.to_string()),
        }
    }

    fn pasteboard(&self) -> Retained<NSPasteboard> {
        match &self.name {
            None => NSPasteboard::generalPasteboard(),
            Some(n) => NSPasteboard::pasteboardWithName(&NSString::from_str(n)),
        }
    }
}

impl ScreenshotClipboard for MacClipboard {
    fn snapshot(&self) -> ClipboardSnapshot {
        autoreleasepool(|_| {
            let pb = self.pasteboard();
            let change_count = pb.changeCount() as i64;
            let items = pb
                .pasteboardItems()
                .map(|items| {
                    items
                        .iter()
                        .map(|item| {
                            item.types()
                                .iter()
                                .filter_map(|t| {
                                    // Types an app only produces on paste may yield no data.
                                    let data = item.dataForType(&t)?;
                                    Some((t.to_string(), data.to_vec()))
                                })
                                .collect::<Vec<_>>()
                        })
                        .filter(|types| !types.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            ClipboardSnapshot {
                items,
                change_count,
            }
        })
    }

    fn write_png(&self, png: &[u8], history: History) -> anyhow::Result<i64> {
        autoreleasepool(|_| {
            let data = NSData::with_bytes(png);
            let tiff = NSBitmapImageRep::imageRepWithData(&data)
                .and_then(|rep| rep.TIFFRepresentation())
                .ok_or_else(|| anyhow!("could not convert the screenshot for the clipboard"))?;
            let pb = self.pasteboard();
            pb.clearContents();
            let ok = pb.setData_forType(Some(&data), unsafe { NSPasteboardTypePNG })
                && pb.setData_forType(Some(&tiff), unsafe { NSPasteboardTypeTIFF })
                && (history == History::Record
                    || pb.setData_forType(
                        Some(&NSData::new()),
                        &NSString::from_str(TRANSIENT_TYPE),
                    ));
            anyhow::ensure!(ok, "could not write the screenshot to the clipboard");
            Ok(pb.changeCount() as i64)
        })
    }

    fn change_count(&self) -> i64 {
        self.pasteboard().changeCount() as i64
    }

    fn restore(&self, snap: &ClipboardSnapshot) -> anyhow::Result<()> {
        autoreleasepool(|_| {
            let pb = self.pasteboard();
            pb.clearContents();
            if snap.items.is_empty() {
                return Ok(());
            }
            let items: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> = snap
                .items
                .iter()
                .enumerate()
                .map(|(i, types)| {
                    let item = NSPasteboardItem::new();
                    for (t, data) in types {
                        // A type the pasteboard refuses is skipped; the rest still go back.
                        item.setData_forType(&NSData::with_bytes(data), &NSString::from_str(t));
                    }
                    if i == 0 {
                        item.setData_forType(&NSData::new(), &NSString::from_str(TRANSIENT_TYPE));
                    }
                    ProtocolObject::from_retained(item)
                })
                .collect();
            anyhow::ensure!(
                pb.writeObjects(&NSArray::from_retained_slice(&items)),
                "could not restore the clipboard"
            );
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::msg_send;

    fn tiny_png() -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(3, 2, image::Rgba([229, 72, 77, 255]));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn png_round_trip_and_restore() {
        let name = format!(
            "com.snaptocursor.test.{}.{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let clip = MacClipboard::named(&name);
        let pb = clip.pasteboard();
        let text_type = NSString::from_str("public.utf8-plain-text");
        pb.clearContents();
        assert!(pb.setString_forType(&NSString::from_str("before the screenshot"), &text_type));

        let snap = clip.snapshot();
        assert_eq!(snap.change_count, clip.change_count());
        assert!(snap
            .items
            .iter()
            .flatten()
            .any(|(t, d)| t == "public.utf8-plain-text" && d == b"before the screenshot"));

        let png = tiny_png();
        let after = clip.write_png(&png, History::Skip).unwrap();
        assert_eq!(after, clip.change_count());
        assert_ne!(after, snap.change_count);
        let has = |t: &str| pb.dataForType(&NSString::from_str(t)).is_some();
        assert_eq!(
            pb.dataForType(&NSString::from_str("public.png"))
                .unwrap()
                .to_vec(),
            png
        );
        assert!(has("public.tiff"));
        assert!(has(TRANSIENT_TYPE));
        assert!(!has("public.file-url"));
        assert!(!has("public.utf8-plain-text"));

        clip.restore(&snap).unwrap();
        assert_eq!(
            pb.stringForType(&text_type)
                .map(|s| s.to_string())
                .as_deref(),
            Some("before the screenshot")
        );
        assert!(!has("public.png"));
        // What is put back is in the history already.
        assert!(has(TRANSIENT_TYPE));

        // Done's copy is the one clipboard history keeps.
        clip.write_png(&png, History::Record).unwrap();
        assert!(has("public.png"));
        assert!(!has(TRANSIENT_TYPE));

        let _: () = unsafe { msg_send![&*pb, releaseGlobally] };
    }
}
