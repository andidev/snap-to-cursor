# OpenSSF Best Practices badge: answers

**Earned 2026-12-11:** passing, at https://www.bestpractices.dev/projects/18008. Keep that entry
in step when anything below changes (anyone with commit access can edit it).

Answers for the **passing** level of the [OpenSSF Best Practices badge](https://www.bestpractices.dev/),
ready to paste into the form. Drafted 2026-12-10 from the repository as it was then; both items
under **Before submitting** are done once #91 and #92 are merged. Sign in at bestpractices.dev with GitHub, add
`https://github.com/andidev/snap-to-cursor`, and copy each answer and justification.

Once the badge is earned, add it to the README beside the Scorecard badge; Scorecard's
CII-Best-Practices check then scores it.

Repository: `https://github.com/andidev/snap-to-cursor` (shortened to `REPO` below).

## Before submitting

1. ~~**CodeQL alerts.**~~ Done 2026-12-10: the five open alerts (one critical, four high)
   were triaged as false positives and dismissed with reasons in the
   [Security tab](https://github.com/andidev/snap-to-cursor/security/code-scanning); the one
   that pointed at a real soundness gap (Windows version-block alignment) was fixed in #91.
2. ~~**Compiler warnings.**~~ Done 2026-12-10: the 13 "never used" warnings on macOS, for
   recording code only Windows and Linux use, are cleared in #92.

## Basics

| Criterion | Answer | Justification |
|---|---|---|
| description_good | Met | The README says what it does: photos, videos and files from your phone pasted into whatever has focus on your computer, over your own Wi-Fi. `REPO#readme` |
| interact | Met | Releases: `REPO/releases`. Issues: `REPO/issues`. Contributing: `REPO/blob/main/CONTRIBUTING.md` |
| contribution | Met | `REPO/blob/main/CONTRIBUTING.md`: issues are the main way in; small fixes as pull requests, bigger ones agreed in an issue first. |
| contribution_requirements | Met | `REPO/blob/main/CONTRIBUTING.md#what-a-pull-request-needs`: tests, CI passing, CHANGELOG line, no new warnings. |
| floss_license | Met | Apache-2.0. |
| floss_license_osi | Met | Apache-2.0 is OSI-approved. |
| license_location | Met | `REPO/blob/main/LICENSE` |
| documentation_basics | Met | README covers install per platform, pairing the phone, agent (MCP) setup, privacy and an FAQ. `REPO#readme` |
| documentation_interface | Met | The agent (MCP) tools are documented in the README: `REPO#let-your-ai-agent-ask-for-photos` |
| sites_https | Met | GitHub (`REPO`) and the site `https://andidev.github.io/snap-to-cursor` are HTTPS only. |
| discussion | Met | GitHub issues and pull requests: searchable, linkable, open to anyone with an account. |
| english | Met | All documentation and issues are in English. |
| maintained | Met | Active: releases 0.1.0 to 0.5.0 since 2026-12-02. |

## Change control

| Criterion | Answer | Justification |
|---|---|---|
| repo_public | Met | `REPO` |
| repo_track | Met | Git on GitHub. |
| repo_interim | Met | Every change goes through a public pull request to `main` before a release. |
| repo_distributed | Met | Git. |
| version_unique | Met | Every release has its own version number. |
| version_semver | Met | Semantic Versioning, stated in CHANGELOG.md. |
| version_tags | Met | Each release is a `vX.Y.Z` git tag. |
| release_notes | Met | `REPO/blob/main/CHANGELOG.md` (Keep a Changelog); each GitHub release carries its section. |
| release_notes_vulns | N/A | No publicly known vulnerability has been fixed yet. Fixes would be listed in CHANGELOG.md under *Security*. |

## Reporting

| Criterion | Answer | Justification |
|---|---|---|
| report_process | Met | `REPO/issues/new/choose`: bug report and feature request forms; the app's "Report an issue…" menu item opens the bug form. |
| report_tracker | Met | GitHub issues. |
| report_responses | Met | Bug reports are answered, usually within a week (CONTRIBUTING.md). |
| enhancement_responses | Met | Feature requests are answered the same way; they decide what gets built next. |
| report_archive | Met | `REPO/issues?q=is%3Aissue` |
| vulnerability_report_process | Met | `REPO/blob/main/SECURITY.md#reporting-a-vulnerability` |
| vulnerability_report_private | Met | GitHub private vulnerability reporting: `REPO/security/advisories/new` |
| vulnerability_report_response | Met | SECURITY.md promises a reply within a week (within the 14 days required). |

## Quality

| Criterion | Answer | Justification |
|---|---|---|
| build | Met | `pnpm build` (README, "Build from source"). |
| build_common_tools | Met | pnpm, Cargo and Tauri. |
| build_floss_tools | Met | All build tools are open source (Node, pnpm, Rust, Tauri). |
| test | Met | `pnpm test` runs the TypeScript and Rust tests (over 600 automated tests). |
| test_invocation | Met | `pnpm test` (README). |
| test_most | Met | Rust unit and integration tests, TypeScript tests, and phone end-to-end tests (`e2e/`); platform behaviour that can't be automated is in `docs/manual-checklist.md`. |
| test_continuous_integration | Met | The Test workflow runs on every pull request on macOS, Windows and Linux: `REPO/actions/workflows/test.yml` |
| test_policy | Met | CONTRIBUTING.md: new features and bug fixes come with automated tests. `REPO/blob/main/CONTRIBUTING.md#what-a-pull-request-needs` |
| tests_are_added | Met | Recent pull requests add tests with their changes, e.g. `REPO/pull/87` (fuzz targets plus a regression test). |
| tests_documented_added | Met | CONTRIBUTING.md states the test rule for pull requests. |
| warnings | Met | Rust compiler warnings (on by default) and TypeScript `strict` mode, checked by `pnpm typecheck` in CI. |
| warnings_fixed | Met | No compiler warnings on macOS, Windows or Linux; platform-only code is marked so (`REPO/pull/92`). |
| warnings_strict | Unmet (suggested) | Warnings don't fail the build yet; could add `cargo clippy -- -D warnings` to CI. |

## Security

| Criterion | Answer | Justification |
|---|---|---|
| know_secure_design | Met | The maintainer is an experienced professional developer. SnapToCursor is built with Claude Code: Claude proposes the security designs, and the maintainer reviews and approves them. Minimal exposure, per SECURITY.md: MCP server on 127.0.0.1 only; phone API behind a pairing token compared in constant time, local-network addresses only; upload size limits; received files quarantined; signed updates. |
| know_common_errors | Met | Common attacks on an app that receives files over the network, and the counter for each: path traversal and disguised extensions in file names (cleaned, and fuzzed); unpaired network access (pairing token, local-only addresses); oversized uploads (size limits); leaked tokens (never in logs or issue links); supply chain (pinned actions, cargo-deny, CodeQL, zizmor). Claude Code writes the code, and the maintainer reviews it. |
| crypto_published | Met | Only published algorithms: Ed25519 (minisign) for update signatures, TLS from the OS for downloads. |
| crypto_call | Met | No cryptography of its own; it calls Tauri's updater (minisign) and the OS TLS stack. |
| crypto_floss | Met | The updater's signature checking is open source (Tauri). |
| crypto_keylength | Met | Ed25519 for update signatures. |
| crypto_working | Met | No broken algorithms (no MD4, MD5, single DES, RC4). |
| crypto_weaknesses | Met | No SHA-1 or CBC-mode SSH in use. |
| crypto_pfs | N/A | The app runs no TLS server; outgoing HTTPS uses the OS stack. |
| crypto_password_storage | N/A | No passwords are stored. |
| crypto_random | Met | Pairing tokens and codes use `rand::rng()`, a cryptographically secure generator seeded by the OS. |
| delivery_mitm | Met | Releases and updates are downloaded over HTTPS from GitHub; updater bundles are signed and checked against the public key built into the app. |
| delivery_unsigned | Met | No hashes are fetched over HTTP; update signatures come over HTTPS. |
| vulnerabilities_fixed_60_days | Met | No unpatched vulnerabilities older than 60 days; cargo-deny and pnpm audit run on every pull request and weekly. |
| vulnerabilities_critical_fixed | Met | Same. |
| no_leaked_credentials | Met | Signing keys live in GitHub Actions secrets; `scripts/andidev.pem` is the public certificate only. |

## Analysis

| Criterion | Answer | Justification |
|---|---|---|
| static_analysis | Met | CodeQL (Rust, TypeScript, Actions) on every pull request and push: `REPO/actions/workflows/codeql.yml`; also zizmor and cargo-deny. |
| static_analysis_common_vulnerabilities | Met | CodeQL's security queries look for common vulnerabilities. |
| static_analysis_fixed | Met | Every CodeQL alert is fixed or dismissed with its reason in the Security tab (triaged 2026-12-10; one hardening fix in `REPO/pull/91`). |
| static_analysis_often | Met | On every pull request and push to main. |
| dynamic_analysis | Met | cargo-fuzz targets for the phone's file names and MIME types: `REPO/tree/main/apps/desktop/src-tauri/crates/file-names/fuzz`; Fuzz workflow weekly. |
| dynamic_analysis_unsafe | Unmet (suggested) | The fuzzed code is safe Rust; the `unsafe` code is OS calls (screen capture, keyboard, clipboard), checked by the tests on each platform but not fuzzed. |
| dynamic_analysis_enable_assertions | Met | The fuzz targets assert every promise of the functions they test. |
| dynamic_analysis_fixed | Met | The one problem found (a leading dot surviving in a saved name) was fixed in `REPO/pull/87`. |
