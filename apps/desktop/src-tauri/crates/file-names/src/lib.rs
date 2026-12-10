//! The rules that turn a file name and MIME type sent from the phone into the name
//! SnapToCursor saves under. The phone is on the network, so these see untrusted input;
//! `fuzz/` feeds them random input and checks the promises in each doc comment.

/// The saved extension for a photo or video the owner sends, from its MIME type alone.
/// `None` means the type is not accepted.
pub fn owner_extension(mime: &str) -> Option<&'static str> {
    Some(match mime {
        "image/jpeg" => "jpg",
        "image/heic" => "heic",
        "image/heif" => "heif",
        "image/png" => "png",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/tiff" => "tiff",
        "video/quicktime" => "mov",
        "video/mp4" => "mp4",
        "video/x-m4v" => "m4v",
        _ => return None,
    })
}

/// Zero-width, bidi-control and byte-order-mark characters. They render as nothing (or reorder
/// the text around them), so they can disguise a file's real extension.
fn is_invisible_format(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
}

/// A file name that is safe to save under: no directories, control characters, `:` or leading
/// dots, at most 100 characters and 150 bytes (the stem is cut, a 1-10 character extension is kept).
pub fn sanitize_file_name(name: &str) -> String {
    const MAX_CHARS: usize = 100;
    // macOS limits a file name to 255 bytes, and the `.part` name must fit too.
    const MAX_BYTES: usize = 150;
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = base
        .chars()
        .filter(|c| !c.is_control() && !is_invisible_format(*c))
        .map(|c| if c == ':' { '-' } else { c })
        .collect();
    // Dots and spaces together, so ". .zshrc" can't come out as ".zshrc".
    let cleaned = cleaned
        .trim_start_matches(|c: char| c == '.' || c.is_whitespace())
        .trim_end();
    if cleaned.is_empty() {
        return "file.bin".to_string();
    }
    if cleaned.chars().count() <= MAX_CHARS && cleaned.len() <= MAX_BYTES {
        return cleaned.to_string();
    }
    // Cut the stem so the whole name fits both caps, keeping a 1-10 character extension.
    let (stem, ext) = match cleaned.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && (1..=10).contains(&ext.chars().count()) => {
            (stem, format!(".{ext}"))
        }
        _ => (cleaned, String::new()),
    };
    let max_chars = MAX_CHARS - ext.chars().count();
    let max_bytes = MAX_BYTES - ext.len();
    let mut bytes = 0;
    let cut: String = stem
        .chars()
        .take(max_chars)
        .take_while(|c| {
            bytes += c.len_utf8();
            bytes <= max_bytes
        })
        .collect();
    format!("{cut}{ext}")
}

/// The saved extension for an agent's capture: from the MIME type when it is a known one, else
/// the file name's own extension (lowercased) if it is 1-5 ASCII letters or digits, else `bin`.
pub fn extension(mime: &str, original_name: &str) -> String {
    match mime {
        "image/jpeg" => "jpg",
        "image/heic" => "heic",
        "image/png" => "png",
        "video/quicktime" => "mov",
        "video/mp4" => "mp4",
        _ => {
            let ext = original_name
                .rsplit_once('.')
                .map(|(_, e)| e.to_ascii_lowercase())
                .filter(|e| {
                    !e.is_empty() && e.len() <= 5 && e.chars().all(|c| c.is_ascii_alphanumeric())
                });
            return ext.unwrap_or_else(|| "bin".to_string());
        }
    }
    .to_string()
}
