//! Token test (scripts/eval/recording-tokens): remake a recording's overview in place, as an
//! export does, without recording again: motion from the tap frames, the contact sheet's
//! picks and `contact.jpg`, and `media.motion` in `record.json`. Clicks (`events.json`) are
//! left as they are.
//!
//! ```text
//! cargo run --example regen_overview -- REC_DIR [REC_DIR ...]
//! ```

use std::path::PathBuf;

use snaptocursor::recording::{contact, motion, tap};
use snaptocursor::store::Store;

fn main() -> anyhow::Result<()> {
    let dirs: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
    anyhow::ensure!(
        !dirs.is_empty(),
        "usage: regen_overview REC_DIR [REC_DIR ...]"
    );
    for dir in dirs {
        let mut rec = Store::read_recording_record(&dir)?;
        let index = tap::read_index(&dir)?;
        let media = rec
            .media
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("{} is not a recording", dir.display()))?;
        media.motion = motion::motion(&index)?;
        let picks = contact::pick(&index, &media.motion, media.trim);
        contact::build(&index, &picks, media.trim, &dir.join("contact.jpg"))?;
        let store = Store::new(dir.parent().unwrap_or(&dir).to_path_buf());
        store.write_recording_record(&dir, &rec)?;
        println!("{}: tiles at {picks:?} ms", dir.display());
    }
    Ok(())
}
