//! The owner's language: messages from `locales/<tag>/desktop.ftl`. Text an agent reads (MCP)
//! never comes from here; it stays English.

pub mod pseudo;
pub mod setting;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use fluent_langneg::{negotiate_languages, NegotiationStrategy};
use rust_embed::RustEmbed;
use serde::{Deserialize, Serialize};
use unic_langid::LanguageIdentifier;

pub const PSEUDO: &str = "en-XA";
/// Overrides the language, for tests and screenshots.
pub const ENV: &str = "SNAPTOCURSOR_LANG";

#[derive(RustEmbed)]
#[folder = "../../../locales/"]
#[include = "*/desktop.ftl"]
struct Locales;

#[derive(Debug, Serialize, Clone, PartialEq, Eq)]
pub struct LanguageName {
    pub tag: String,
    pub name: String,
}

/// A message in the owner's language.
pub fn t(id: &str, args: &[(&str, FluentValue<'_>)]) -> String {
    format_in(&current(), id, args)
}

/// A message in English, whatever the owner's language.
pub fn en(id: &str, args: &[(&str, FluentValue<'_>)]) -> String {
    format_in("en", id, args)
}

fn bundle(tag: &str, source: &str, pseudo: bool) -> FluentBundle<FluentResource> {
    let lang: LanguageIdentifier = if pseudo { "en".parse() } else { tag.parse() }
        .unwrap_or_else(|_| "en".parse().unwrap());
    let mut b = FluentBundle::new_concurrent(vec![lang]);
    b.set_use_isolating(false);
    if pseudo {
        b.set_transform(Some(pseudo::pseudo_text));
    }
    // A file with errors still gives its good messages; the repo checks catch the rest.
    let resource = FluentResource::try_new(source.to_string()).unwrap_or_else(|(r, _)| r);
    let _ = b.add_resource(resource);
    b
}

/// The messages of one language, with English behind them.
struct Catalog {
    en: FluentBundle<FluentResource>,
    active: Option<FluentBundle<FluentResource>>,
    pseudo: bool,
}

impl Catalog {
    fn new(tag: &str, en_src: &str, active_src: Option<&str>) -> Self {
        let pseudo = tag == PSEUDO;
        let active = if pseudo {
            Some(bundle(tag, en_src, true))
        } else if tag == "en" {
            None
        } else {
            active_src.map(|src| bundle(tag, src, false))
        };
        Catalog { en: bundle("en", en_src, false), active, pseudo }
    }

    fn format(&self, id: &str, args: &[(&str, FluentValue<'_>)]) -> String {
        let mut fluent_args = FluentArgs::new();
        for (k, v) in args {
            fluent_args.set(*k, v.clone());
        }
        let one = |b: &FluentBundle<FluentResource>| -> Option<String> {
            let pattern = b.get_message(id)?.value()?;
            let mut errors = vec![];
            let out = b.format_pattern(pattern, Some(&fluent_args), &mut errors);
            errors.is_empty().then(|| out.into_owned())
        };
        if let Some(out) = self.active.as_ref().and_then(one) {
            return if self.pseudo { format!("⟦{out}⟧") } else { out };
        }
        one(&self.en).unwrap_or_else(|| {
            if cfg!(debug_assertions) {
                eprintln!("missing message: {id}");
            }
            id.to_string()
        })
    }
}

fn embedded(tag: &str) -> Option<String> {
    let file = Locales::get(&format!("{tag}/desktop.ftl"))?;
    Some(String::from_utf8_lossy(&file.data).into_owned())
}

/// A message in `tag`, from the bundled `desktop.ftl` files.
pub fn format_in(tag: &str, id: &str, args: &[(&str, FluentValue<'_>)]) -> String {
    static CATALOGS: OnceLock<Mutex<HashMap<String, Arc<Catalog>>>> = OnceLock::new();
    let catalog = CATALOGS
        .get_or_init(Default::default)
        .lock()
        .unwrap()
        .entry(tag.to_string())
        .or_insert_with(|| {
            let en = embedded("en").unwrap_or_default();
            Arc::new(Catalog::new(tag, &en, embedded(tag).as_deref()))
        })
        .clone();
    catalog.format(id, args)
}

/// `format_in` with the sources given, for tests.
pub fn format_in_sources(
    tag: &str,
    en_src: &str,
    active_src: Option<&str>,
    id: &str,
    args: &[(&str, FluentValue<'_>)],
) -> String {
    Catalog::new(tag, en_src, active_src).format(id, args)
}

static CURRENT: RwLock<String> = RwLock::new(String::new());

/// The owner's language tag; English until the app sets it.
pub fn current() -> String {
    let tag = CURRENT.read().unwrap();
    if tag.is_empty() { "en".to_string() } else { tag.clone() }
}

/// Only the app's startup and the Language setting call this; tests use `format_in`.
pub fn set_current(tag: &str) {
    *CURRENT.write().unwrap() = tag.to_string();
}

fn script(l: &LanguageIdentifier) -> Option<unic_langid::subtags::Script> {
    let mut l = l.clone();
    l.maximize();
    l.script
}

/// The first requested language with a match wins. Unlike `@fluent/langneg`, Rust's
/// fluent-langneg lets `zh-TW` (Traditional) match `zh-Hans`, so a match must also share the
/// requested language's likely script.
fn negotiate(requested: &[String], available: &[String]) -> String {
    let available: Vec<LanguageIdentifier> =
        available.iter().filter_map(|s| s.parse().ok()).collect();
    for r in requested.iter().filter_map(|s| s.parse::<LanguageIdentifier>().ok()) {
        let same_script: Vec<&LanguageIdentifier> =
            available.iter().filter(|a| script(a) == script(&r)).collect();
        let found = negotiate_languages(
            std::slice::from_ref(&r),
            &same_script,
            None,
            NegotiationStrategy::Filtering,
        );
        if let Some(l) = found.first() {
            return l.to_string();
        }
    }
    "en".to_string()
}

/// The language to use: `env`, else the saved `setting` if it still ships, else the OS's.
pub fn resolve(env: Option<&str>, setting: &str, os: &[String], available: &[String]) -> String {
    if let Some(env) = env.filter(|e| !e.is_empty()) {
        return negotiate(&[env.to_string()], available);
    }
    if available.iter().any(|a| a == setting) {
        return setting.to_string();
    }
    negotiate(os, available)
}

/// The language right now, from the environment, `setting` and the OS.
pub fn resolve_now(setting: &str) -> String {
    let tags: Vec<String> =
        available(cfg!(debug_assertions)).into_iter().map(|l| l.tag).collect();
    let os: Vec<String> = sys_locale::get_locales().collect();
    resolve(std::env::var(ENV).ok().as_deref(), setting, &os, &tags)
}

/// Whether the Language setting may be set to `language`.
pub fn is_choice(language: &str, include_pseudo: bool) -> bool {
    language == setting::SYSTEM || available(include_pseudo).iter().any(|l| l.tag == language)
}

/// The shipped languages (from `locales/languages.json`), and the pseudo-locale when asked.
pub fn available(include_pseudo: bool) -> Vec<LanguageName> {
    #[derive(Deserialize)]
    struct Entry {
        tag: String,
        name: String,
        status: String,
    }
    let entries: Vec<Entry> =
        serde_json::from_str(include_str!("../../../../../locales/languages.json")).unwrap();
    let mut out: Vec<LanguageName> = entries
        .into_iter()
        .filter(|e| e.status == "shipped")
        .map(|e| LanguageName { tag: e.tag, name: e.name })
        .collect();
    if include_pseudo {
        out.push(LanguageName { tag: PSEUDO.into(), name: "Pseudo (en-XA)".into() });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const EN: &str = "hello = Hello, { $name }!\nonly-en = Only English\n";

    fn tags(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn negotiation_cases() {
        let file: serde_json::Value =
            serde_json::from_str(include_str!("../../../../../locales/negotiation-cases.json"))
                .unwrap();
        let available: Vec<String> = serde_json::from_value(file["available"].clone()).unwrap();
        let cases: Vec<(Vec<String>, String)> =
            serde_json::from_value(file["cases"].clone()).unwrap();
        for (requested, want) in cases {
            assert_eq!(resolve(None, "system", &requested, &available), want, "{requested:?}");
        }
    }

    #[test]
    fn env_wins() {
        let avail = tags(&["en", "es", "de", PSEUDO]);
        assert_eq!(resolve(Some("en-XA"), "de", &tags(&["es"]), &avail), "en-XA");
    }

    #[test]
    fn setting_beats_os() {
        let avail = tags(&["en", "es", "de"]);
        assert_eq!(resolve(None, "es", &tags(&["de"]), &avail), "es");
    }

    #[test]
    fn unknown_saved_language_follows_system() {
        let avail = tags(&["en", "es", "de"]);
        assert_eq!(resolve(None, "xx", &tags(&["es-MX"]), &avail), "es");
        assert_eq!(resolve(None, "fr", &tags(&["es-MX"]), &avail), "es");
    }

    #[test]
    fn format_in_falls_back_to_english() {
        let args = [("name", FluentValue::from("Ana"))];
        let de = "hello = Hallo, { $name }!\n";
        assert_eq!(format_in_sources("de", EN, Some(de), "hello", &args), "Hallo, Ana!");
        assert_eq!(format_in_sources("de", EN, Some(de), "only-en", &[]), "Only English");
        let bad = "hello = Hallo, { $nope }!\n";
        assert_eq!(format_in_sources("de", EN, Some(bad), "hello", &args), "Hello, Ana!");
        assert_eq!(format_in_sources("de", EN, Some(de), "missing", &[]), "missing");
    }

    #[test]
    fn no_isolation_marks() {
        let out = format_in_sources("en", EN, None, "hello", &[("name", "Ana".into())]);
        assert_eq!(out, "Hello, Ana!");
        assert!(!out.contains('\u{2068}'));
    }

    #[test]
    fn pseudo_locale_wraps_and_keeps_arguments() {
        let out = format_in_sources(PSEUDO, EN, None, "hello", &[("name", "Ana".into())]);
        assert!(out.starts_with("⟦Ĥéļļö"), "{out}");
        assert!(out.ends_with('⟧'));
        assert!(out.contains("Ana"));
    }

    #[test]
    fn english_ships_and_pseudo_only_when_asked() {
        let shipped = available(false);
        assert_eq!(shipped[0], LanguageName { tag: "en".into(), name: "English".into() });
        assert!(!shipped.iter().any(|l| l.tag == PSEUDO));
        assert!(available(true).iter().any(|l| l.tag == PSEUDO));
    }

    /// Each shipped language has its own desktop.ftl in the binary, and the OS's language picks it.
    #[test]
    fn shipped_languages_are_embedded_and_negotiated() {
        let shipped: Vec<String> = available(false).into_iter().map(|l| l.tag).collect();
        assert!(shipped.len() > 1, "{shipped:?}");
        for tag in shipped.iter().filter(|t| *t != "en") {
            assert!(embedded(tag).is_some(), "no locales/{tag}/desktop.ftl");
            assert_ne!(format_in(tag, "tray-quit", &[]), format_in("en", "tray-quit", &[]), "{tag}");
            assert_eq!(resolve(None, "system", &[tag.clone()], &shipped), *tag);
        }
        assert_eq!(resolve(None, "system", &tags(&["de-CH"]), &shipped), "de");
        assert_eq!(resolve(None, "system", &tags(&["zh-Hans-CN"]), &shipped), "zh-Hans");
    }

    #[test]
    fn choices_are_system_or_an_offered_language() {
        assert!(is_choice("system", false));
        assert!(is_choice("en", false));
        assert!(!is_choice("xx", false));
        assert!(!is_choice(PSEUDO, false));
        assert!(is_choice(PSEUDO, true));
    }

    #[test]
    fn unknown_language_error_names_it() {
        assert_eq!(
            format_in("en", "error-unknown-language", &[("language", "xx".into())]),
            "SnapToCursor doesn't offer the language \"xx\"."
        );
    }

    /// What an agent reads stays English, whatever the owner's language.
    #[test]
    fn mcp_server_never_translates() {
        assert!(!include_str!("../mcp_server.rs").contains("i18n::"));
    }

    #[test]
    fn relabel_uses_current_language() {
        assert_eq!(format_in("en", "tray-quit", &[]), "Quit");
        let pseudo = format_in(PSEUDO, "tray-quit", &[]);
        assert!(pseudo.starts_with('⟦') && pseudo.contains("Ǫûîţ"), "{pseudo}");
    }

    #[test]
    fn current_defaults_to_english() {
        assert_eq!(current(), "en");
    }
}
