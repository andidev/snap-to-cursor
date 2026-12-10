//! A MIME type and file name from the phone, any strings at all: the extensions are short,
//! plain ASCII, and nothing panics.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|input: (&str, &str)| {
    let (mime, name) = input;
    let ext = file_names::extension(mime, name);
    assert!((1..=5).contains(&ext.len()), "{ext:?}");
    assert!(
        ext.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()),
        "{ext:?}"
    );
    if let Some(ext) = file_names::owner_extension(mime) {
        assert!(
            ext.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()),
            "{ext:?}"
        );
    }
});
