//! The pseudo-locale `en-XA`: English with accents and padding, to spot hard-coded and cut-off
//! text. The same rule and table (`locales/pseudo.json`) as `pseudoText` in `packages/i18n`.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::OnceLock;

struct Table {
    map: HashMap<char, char>,
    expansion: f64,
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        #[derive(serde::Deserialize)]
        struct File {
            map: HashMap<String, String>,
            expansion: f64,
        }
        let file: File =
            serde_json::from_str(include_str!("../../../../../locales/pseudo.json")).unwrap();
        let map = file
            .map
            .iter()
            .filter_map(|(k, v)| Some((k.chars().next()?, v.chars().next()?)))
            .collect();
        Table { map, expansion: file.expansion }
    })
}

/// Accents every ASCII letter and pads with `~`, 35% of the length (in UTF-16 units, as in
/// TypeScript), rounded up.
pub fn pseudo_text(s: &str) -> Cow<'_, str> {
    let t = table();
    let mut out: String = s.chars().map(|c| *t.map.get(&c).unwrap_or(&c)).collect();
    let pad = (s.encode_utf16().count() as f64 * t.expansion).ceil() as usize;
    out.extend(std::iter::repeat_n('~', pad));
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pseudo_matches_typescript() {
        assert_eq!(pseudo_text("Settings"), "Šéţţîñĝš~~~");
        assert_eq!(pseudo_text(""), "");
    }
}
