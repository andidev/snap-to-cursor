//! "Report an issue…": opens a new GitHub issue on the bug report form, with the app version
//! and the system already filled in. Only those go in the URL: never the pairing token, paths
//! or logs, since the URL passes through the browser and GitHub.
//!
//! "Request a feature…": opens the feature request form, with nothing filled in.

/// The bug report form in `.github/ISSUE_TEMPLATE/`.
const NEW_ISSUE: &str = "https://github.com/andidev/snap-to-cursor/issues/new";
const TEMPLATE: &str = "bug_report.yml";
/// The feature request form in `.github/ISSUE_TEMPLATE/`.
const FEATURE_TEMPLATE: &str = "feature_request.yml";

/// The new-issue URL. `version` and `system` fill the form fields with those ids.
pub fn issue_url(version: &str, system: &str) -> String {
    url::Url::parse_with_params(
        NEW_ISSUE,
        &[("template", TEMPLATE), ("version", version), ("system", system)],
    )
    .expect("NEW_ISSUE is a valid URL")
    .to_string()
}

/// The new-issue URL on the feature request form.
pub fn feature_url() -> String {
    url::Url::parse_with_params(NEW_ISSUE, &[("template", FEATURE_TEMPLATE)])
        .expect("NEW_ISSUE is a valid URL")
        .to_string()
}

/// The OS, its version where cheap to read, and the CPU, e.g. "macOS 15.2 (aarch64)".
pub fn system_description() -> String {
    let os = match os_version() {
        Some(v) => format!("{} {v}", os_name()),
        None => os_name().to_string(),
    };
    format!("{os} ({})", std::env::consts::ARCH)
}

fn os_name() -> &'static str {
    match std::env::consts::OS {
        "macos" => "macOS",
        "windows" => "Windows",
        "linux" => "Linux",
        other => other,
    }
}

#[cfg(target_os = "macos")]
fn os_version() -> Option<String> {
    let out = std::process::Command::new("sw_vers")
        .arg("-productVersion")
        .output()
        .ok()?;
    let v = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (!v.is_empty()).then_some(v)
}

/// Linux: the distribution's name, e.g. "Ubuntu 24.04.1 LTS".
#[cfg(target_os = "linux")]
fn os_version() -> Option<String> {
    let text = std::fs::read_to_string("/etc/os-release").ok()?;
    pretty_name(&text)
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn os_version() -> Option<String> {
    None
}

/// `PRETTY_NAME` from an os-release file, without its quotes.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn pretty_name(os_release: &str) -> Option<String> {
    os_release
        .lines()
        .find_map(|l| l.strip_prefix("PRETTY_NAME="))
        .map(|v| v.trim().trim_matches('"').to_string())
        .filter(|v| !v.is_empty())
}

/// Open the bug report form in the browser.
pub fn open() {
    crate::platform::open_url(&issue_url(env!("CARGO_PKG_VERSION"), &system_description()));
}

/// Open the feature request form in the browser.
pub fn open_feature_request() {
    crate::platform::open_url(&feature_url());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_opens_the_form_with_version_and_system_filled_in() {
        let url = url::Url::parse(&issue_url("0.1.0", "macOS 15.2 (aarch64)")).unwrap();
        assert_eq!(url.host_str(), Some("github.com"));
        assert_eq!(url.path(), "/andidev/snap-to-cursor/issues/new");
        let q: Vec<(String, String)> = url.query_pairs().into_owned().collect();
        assert_eq!(
            q,
            vec![
                ("template".into(), "bug_report.yml".into()),
                ("version".into(), "0.1.0".into()),
                ("system".into(), "macOS 15.2 (aarch64)".into()),
            ]
        );
    }

    #[test]
    fn feature_url_opens_the_feature_request_form() {
        let url = url::Url::parse(&feature_url()).unwrap();
        assert_eq!(url.host_str(), Some("github.com"));
        assert_eq!(url.path(), "/andidev/snap-to-cursor/issues/new");
        let q: Vec<(String, String)> = url.query_pairs().into_owned().collect();
        assert_eq!(q, vec![("template".into(), "feature_request.yml".into())]);
    }

    #[test]
    fn both_forms_exist_in_the_repository() {
        let forms = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../.github/ISSUE_TEMPLATE/");
        for form in [TEMPLATE, FEATURE_TEMPLATE] {
            assert!(std::path::Path::new(forms).join(form).is_file(), "{form}");
        }
    }

    #[test]
    fn url_escapes_odd_characters() {
        let url = issue_url("1.0", "Linux a&b=c #1");
        assert!(!url.contains("a&b"));
        let url = url::Url::parse(&url).unwrap();
        let system = url.query_pairs().find(|(k, _)| k == "system").unwrap().1;
        assert_eq!(system, "Linux a&b=c #1");
    }

    #[test]
    fn system_names_the_os_and_cpu() {
        let s = system_description();
        assert!(s.starts_with(os_name()), "{s}");
        assert!(s.ends_with(&format!("({})", std::env::consts::ARCH)), "{s}");
    }

    #[test]
    fn pretty_name_reads_os_release() {
        let text = "NAME=\"Ubuntu\"\nPRETTY_NAME=\"Ubuntu 24.04.1 LTS\"\nID=ubuntu\n";
        assert_eq!(pretty_name(text).as_deref(), Some("Ubuntu 24.04.1 LTS"));
        assert_eq!(pretty_name("PRETTY_NAME=Arch Linux"), Some("Arch Linux".into()));
        assert_eq!(pretty_name("ID=x\nPRETTY_NAME=\"\""), None);
        assert_eq!(pretty_name("ID=x"), None);
    }
}
