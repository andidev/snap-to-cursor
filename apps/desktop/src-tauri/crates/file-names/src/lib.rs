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

/// Characters a shell acts on, plus Windows' wildcard and quoting characters. The saved path
/// can be pasted as text into a terminal, so the name must read as plain words there.
fn is_shell_special(c: char) -> bool {
    "$();|&`<>'\"!*?{}[]".contains(c)
}

/// Whether Windows treats the name as a device (`CON`, `NUL`, `COM1`, `LPT1`...), which it does
/// whatever the case and whatever comes after the first dot.
fn is_windows_reserved(name: &str) -> bool {
    let base = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    match base.as_str() {
        "CON" | "PRN" | "AUX" | "NUL" => true,
        _ => {
            let rest = base
                .strip_prefix("COM")
                .or_else(|| base.strip_prefix("LPT"));
            let mut digits = rest.unwrap_or("").chars();
            matches!(
                (digits.next(), digits.next()),
                (Some('0'..='9' | '¹' | '²' | '³'), None)
            )
        }
    }
}

/// A file name that is safe to save under: no directories, control characters, `:`, shell
/// characters (`$ ( ) ; | & \` < > ' " ! * ? { } [ ]` become `-`), leading dots, trailing dots or
/// spaces, or Windows device names (they get a `_` in front); at most 100 characters and
/// 150 bytes (the stem is cut, a 1-10 character extension is kept). Letters in any script,
/// accents, emoji and spaces are kept.
pub fn sanitize_file_name(name: &str) -> String {
    const MAX_CHARS: usize = 100;
    // macOS limits a file name to 255 bytes, and the `.part` name must fit too.
    const MAX_BYTES: usize = 150;
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = base
        .chars()
        .filter(|c| !c.is_control() && !is_invisible_format(*c))
        .map(|c| {
            if c == ':' || is_shell_special(c) {
                '-'
            } else {
                c
            }
        })
        .collect();
    // Dots and spaces together, so ". .zshrc" can't come out as ".zshrc". Windows drops
    // trailing dots and spaces when it creates the file, so the saved name would differ.
    let cleaned = trim_dots_and_spaces(&cleaned);
    if cleaned.is_empty() {
        return "file.bin".to_string();
    }
    let saved = cap_length(cleaned, MAX_CHARS, MAX_BYTES);
    // Checked on the final name, since the cut can leave a device name behind. The `_` keeps
    // the start, so a second pass can't cut back to a device name.
    if is_windows_reserved(&saved) {
        return sanitize_file_name(&format!("_{saved}"));
    }
    saved
}

/// Cuts the stem so the whole name fits both caps, keeping a 1-10 character extension.
fn cap_length(cleaned: &str, max_chars: usize, max_bytes: usize) -> String {
    if cleaned.chars().count() <= max_chars && cleaned.len() <= max_bytes {
        return cleaned.to_string();
    }
    let (stem, ext) = match cleaned.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && (1..=10).contains(&ext.chars().count()) => {
            (stem, format!(".{ext}"))
        }
        _ => (cleaned, String::new()),
    };
    let max_chars = max_chars - ext.chars().count();
    let max_bytes = max_bytes - ext.len();
    let mut bytes = 0;
    let cut: String = stem
        .chars()
        .take(max_chars)
        .take_while(|c| {
            bytes += c.len_utf8();
            bytes <= max_bytes
        })
        .collect();
    // The cut can leave a space or dot at the end of the stem.
    trim_dots_and_spaces(&format!("{cut}{ext}")).to_string()
}

fn trim_dots_and_spaces(s: &str) -> &str {
    s.trim_matches(|c: char| c == '.' || c.is_whitespace())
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

#[cfg(test)]
mod tests {
    use super::sanitize_file_name;

    #[test]
    fn ordinary_names_do_not_change() {
        for name in [
            "report.pdf",
            "Résumé 2026.docx",
            "漢字のファイル.txt",
            "🎉 party pic.jpg",
            "a_b-c.tar.gz",
            "100% done, v2 + notes.md",
        ] {
            assert_eq!(sanitize_file_name(name), name);
        }
    }

    #[test]
    fn shell_metacharacters_become_dashes() {
        assert_eq!(
            sanitize_file_name("Invoice (final).pdf"),
            "Invoice -final-.pdf"
        );
        assert_eq!(
            sanitize_file_name("a$(b)`c`;d|e&f.pdf"),
            "a--b--c--d-e-f.pdf"
        );
        assert_eq!(sanitize_file_name("<x>'y'\"z\"!*?.txt"), "-x--y--z----.txt");
        assert_eq!(sanitize_file_name("{a}[b].txt"), "-a--b-.txt");
    }

    #[test]
    fn trailing_dots_and_spaces_go() {
        assert_eq!(sanitize_file_name("report.pdf. . "), "report.pdf");
        assert_eq!(sanitize_file_name("notes."), "notes");
    }

    #[test]
    fn windows_reserved_names_get_a_prefix() {
        assert_eq!(sanitize_file_name("CON"), "_CON");
        assert_eq!(sanitize_file_name("nul.txt"), "_nul.txt");
        assert_eq!(sanitize_file_name("Com1.tar.gz"), "_Com1.tar.gz");
        assert_eq!(sanitize_file_name("LPT9.pdf"), "_LPT9.pdf");
        assert_eq!(sanitize_file_name("aux .txt"), "_aux .txt");
        assert_eq!(sanitize_file_name("CONSOLE.txt"), "CONSOLE.txt");
        assert_eq!(sanitize_file_name("COM10.txt"), "COM10.txt");
        // Found by the fuzzer: the cut can leave a device name behind.
        let s = sanitize_file_name(&format!("LPT1{}x", " ".repeat(150)));
        assert_eq!(s, "_LPT1");
        let s = sanitize_file_name(&format!("NUL.{}", "a".repeat(150)));
        assert!(s.starts_with("_NUL."), "{s}");
        assert!(s.chars().count() <= 100, "{s}");
    }

    #[test]
    fn cut_names_do_not_end_in_a_space() {
        let s = sanitize_file_name(&format!("{} {}", "a".repeat(99), "b".repeat(50)));
        assert_eq!(s, "a".repeat(99));
    }
}
