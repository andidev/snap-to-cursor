//! A file name from the phone, any string at all: the saved name keeps every promise in
//! `sanitize_file_name`'s doc comment, and nothing panics.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|name: &str| {
    let saved = file_names::sanitize_file_name(name);
    assert!(!saved.is_empty());
    assert!(!saved.starts_with('.'), "{saved:?}");
    assert!(!saved.contains(['/', '\\', ':']), "{saved:?}");
    assert!(!saved.chars().any(char::is_control), "{saved:?}");
    assert!(
        !saved.chars().any(|c| matches!(c,
            '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')),
        "{saved:?}"
    );
    assert!(
        !saved.contains([
            '$', '(', ')', ';', '|', '&', '`', '<', '>', '\'', '"', '!', '*', '?', '{', '}', '[',
            ']'
        ]),
        "{saved:?}"
    );
    assert!(
        !saved.ends_with(|c: char| c == '.' || c.is_whitespace()),
        "{saved:?}"
    );
    let device = saved
        .split('.')
        .next()
        .unwrap()
        .trim_end()
        .to_ascii_uppercase();
    assert!(
        !["CON", "PRN", "AUX", "NUL", "COM1", "LPT1"].contains(&device.as_str()),
        "{saved:?}"
    );
    assert!(saved.chars().count() <= 100, "{saved:?}");
    assert!(saved.len() <= 150, "{saved:?}");
});
