//! Linux media decoding: a stub until the codecs are built. Every call reports a missing codec,
//! so captures are pasted or saved as files.

use std::path::Path;

use image::DynamicImage;

use super::{MediaBackend, MissingCodec};

pub struct LinuxMedia;

fn unsupported() -> anyhow::Error {
    MissingCodec("SnapToCursor can't read photos and videos on Linux yet.".into()).into()
}

impl MediaBackend for LinuxMedia {
    fn decode(&self, _path: &Path) -> anyhow::Result<DynamicImage> {
        Err(unsupported())
    }

    fn video_frames(&self, _path: &Path, _n: u32) -> anyhow::Result<Vec<DynamicImage>> {
        Err(unsupported())
    }

    fn video_duration_secs(&self, _path: &Path) -> anyhow::Result<f64> {
        Err(unsupported())
    }
}
