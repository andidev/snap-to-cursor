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
/// TypeScript), rounded up. Markup tags like `<b>` and `</field>` stay as they are.
pub fn pseudo_text(s: &str) -> Cow<'_, str> {
    let t = table();
    let mut out = String::with_capacity(s.len() * 2);
    let mut rest = s;
    while !rest.is_empty() {
        if let Some(len) = tag_len(rest) {
            out.push_str(&rest[..len]);
            rest = &rest[len..];
        } else {
            let c = rest.chars().next().unwrap();
            out.push(*t.map.get(&c).unwrap_or(&c));
            rest = &rest[c.len_utf8()..];
        }
    }
    let pad = (s.encode_utf16().count() as f64 * t.expansion).ceil() as usize;
    out.extend(std::iter::repeat_n('~', pad));
    Cow::Owned(out)
}

/// The length of a `<name>` or `</name>` tag at the start of `s`, if one is there.
fn tag_len(s: &str) -> Option<usize> {
    let body = s.strip_prefix('<')?;
    let slash = usize::from(body.starts_with('/'));
    let name = &body[slash..];
    let first = name.chars().next()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    let end = name.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))?;
    name[end..].starts_with('>').then_some(1 + slash + end + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pseudo_matches_typescript() {
        assert_eq!(pseudo_text("Settings"), "Šéţţîñĝš~~~");
        assert_eq!(pseudo_text(""), "");
    }

    #[test]
    fn pseudo_keeps_markup_tags() {
        let out = pseudo_text("Press <b>Esc</b> <field></field>");
        assert!(out.starts_with("Þŕéšš <b>Éšç</b> <field></field>~"), "{out}");
    }
}
