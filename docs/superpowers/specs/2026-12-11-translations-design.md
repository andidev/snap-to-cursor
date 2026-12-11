# Translations: design

Written 2026-12-11. The owner asked for the spec with Claude's recommendations and skipped the
questions, so every decision below is Claude's call unless it says otherwise. Read it as a
proposal to correct.

## Why

SnapToCursor's UI is English only. The owner wants it translated, the way open-source desktop
tools usually are (Flameshot, OBS and LocalSend each have 40–60 community languages, translated
on Weblate or Crowdin). The users are developers, and most of them read English, so a translation
is a comfort, not a blocker. That favors a small set of languages done well, and infrastructure
that lets contributors add more without the owner.

## Goals

- Every string SnapToCursor shows a person can be translated. That covers the settings and editor
  windows (`apps/settings`), the phone page (`apps/phone`), and the desktop app's native text:
  the tray menu, dialogs, notifications and the macOS permission prompt.
- **Choosing the language:**
  - The desktop app follows the OS language by default, with a Language setting to override it.
  - The phone page follows the phone browser's language.
  - Changing the setting takes effect without restarting.
- **One message format and one set of files** for TypeScript and Rust, so translators work in one
  place.
- **First languages:** English (the source), Spanish, Brazilian Portuguese, German, French,
  Japanese, Simplified Chinese.
- **Contributors can add a language** without touching code, and the docs explain how.
- **Untranslated text is caught by checks**, not by someone noticing an English sentence
  in a German UI.

## Non-goals (first version)

- Right-to-left languages (Arabic, Hebrew). Not supported in this version, and existing CSS is not
  converted to logical properties. New CSS should prefer logical properties (`margin-inline-start`)
  when it costs nothing.
- Translating the website (`site/`), README, docs, CHANGELOG or release notes. They stay
  English, but the README and the website do *list* the languages the app speaks (see
  Documentation).
- Translating anything an agent sends. For example, the request text the phone shows is written by
  the agent in whatever language it chose, and is shown as-is.
- A language override on the phone page.

## Anti-goals (failure even if it works)

- **Changing what the agent sees.** MCP tool names, descriptions, results and errors stay English,
  byte for byte, whatever language the owner picks. Agent behaviour must not depend on the
  owner's language.
- **Error reports that can't be searched.** Logs and error codes stay English.
- **A mixed-up screen.** A partly translated language must not show half a sentence in English.
  A missing message falls back to English for the whole message. A language below the shipping
  bar (see Shipping a language) is not offered at all.
- **A slower phone page.** The phone page loads only English plus the one language it needs.

## Constraints found in the code

- **Text is built by gluing pieces together.** Strings like ``Can't reach your ${computer()}``
  (`apps/phone/src/errors.ts`) and `format!("Update to {version}… (restarts SnapToCursor)")`
  (`updates.rs`) must become whole messages with arguments. In many languages, "Mac" or "PC"
  changes the words around it, so `computer` is a message argument (a Fluent select on
  `mac`/`pc`), not a pasted-in word.
- **Some Rust text reaches two audiences.** Some strings go both to the owner (dialog,
  notification, menu) and to the agent (MCP results). These must be split: the owner's copy is
  looked up in the owner's language, and the agent's copy uses a separate English string or the
  English bundle. Each case must be decided one by one; never translate a string because it is
  shared.
- **Many Rust unit tests assert English text** (for example `updates.rs`). They keep asserting
  English by rendering with the `en` bundle.
- **E2E tests drive the app by its visible text.** They need a way to force English (see Testing).
- **Text people never read still has to be translated.** `aria-label`, `title` tooltips,
  placeholder text and `alt` text count as UI strings.
- **The HTML `lang` attribute must follow the language.** `index.html` in settings and phone has
  `lang="en"` hard-coded. The page must set `lang` to the active language, so screen readers and
  fonts behave. The phone's `translate="no"` stays, so the browser's own translator doesn't fight
  ours.
- **The macOS microphone prompt** (`NSMicrophoneUsageDescription` in `Info.plist`) is translated
  through `<lang>.lproj/InfoPlist.strings` files bundled as resources. `CFBundleLocalizations`
  lists the shipped languages.

## Approaches

1. **Fluent everywhere (picked).**
   - Rust uses the `fluent-bundle` crate (with `fluent-langneg` for picking the language).
   - TypeScript uses `@fluent/bundle` and `@fluent/langneg`, behind a small `t()` / `<T>` helper
     of our own.
   - Fluent handles plurals and selects such as `computer` natively. It has a mature Rust
     implementation, and Weblate supports `.ftl` files.
2. **i18next (JSON) for the web, `rust-i18n` (YAML) for Rust.** Better known on the web side, but
   it means two formats and two key sets, translators see two projects, and Rust plurals are
   weaker. Rejected for that split.
3. **ICU MessageFormat (FormatJS) plus a Rust ICU message crate.** Good on the web, but Rust
   support for ICU messages is immature. Rejected.

## Design

### Files

```
locales/
  en/
    desktop.ftl    # Rust: tray, dialogs, notifications
    settings.ftl   # settings and editor windows
    phone.ftl      # phone page
  es/ …
  pt-BR/ …
  de/ fr/ ja/ zh-Hans/ …
  macos/<lang>.lproj/InfoPlist.strings
```

- **Location:** at the repo root, shared by all three apps.
- **Message IDs:** kebab-case, prefixed by area. For example `tray-check-updates`,
  `phone-error-unpaired`, `editor-tool-arrow`.
- **Comments:** every message has a `#` comment saying where it appears, unless its ID makes that
  obvious.
- **English is the source.** Other languages are written only through the translation platform
  (below), not by hand in pull requests.

### Picking the language

- **Desktop:**
  - Rust resolves the language once at start, and again when the setting changes.
  - The order is: the config's `language` setting (`"system"` or a tag), then the OS
    language list (the `sys-locale` crate), then negotiation against the shipped languages, then
    `en`.
  - The settings windows don't detect the language themselves. They ask Rust for the resolved tag
    with a Tauri command and listen for a change event, so the tray and the windows always agree.
- **Fallback:** `pt-BR` → `pt` → `en`. `zh-Hans` also matches `zh-CN` and `zh-SG`. Negotiation
  is done by `fluent-langneg`, not by hand.
- **Phone:** `navigator.languages`, negotiated the same way. It loads the `en` bundle plus the
  matched one through a dynamic `import`, so unused languages stay out of the first load.
- **Override:** `SNAPTOCURSOR_LANG=<tag>` overrides everything, for tests and screenshots. On the
  phone, `?lang=<tag>` does the same.

### Settings

- **Where:** a "Language" row in Settings.
- **Choices:** "System (Español)" first, then each shipped language in its own name ("Deutsch",
  "日本語"), sorted by that name.
- **Effect of a change:**
  - Open windows re-render.
  - The tray menu is rebuilt.
  - Notifications already shown stay as they are.
- **Saved as:** `language` in the existing config, defaulting to `"system"`.

### Using it in code

- **TypeScript:**
  - `t(id, args?)` returns a string, and `<T id args />` renders one.
  - A React context holds the active bundle.
  - Numbers, dates, file sizes and durations go through `Intl` (or Fluent's `NUMBER()`/`DATETIME()`)
    with the active language.
- **Rust:**
  - `i18n::t(id, args)` returns a string in the owner's language.
  - `i18n::en(id, args)` returns English, for agent-facing text, tests and logs where wanted.
  - Errors that reach both audiences carry an ID plus arguments, not a finished sentence. Each
    side renders them in its own language.
- **Never translated:** product names (SnapToCursor, MCP, Cursor, Claude Code), the owner's own
  data (computer and phone names), file names, error codes. These are message arguments or
  literals, never part of the translated text.

### Testing and checks

- **Pseudo-locale `en-XA`:** generated from `en` at build time (accented letters, about 35% longer,
  wrapped in `⟦ ⟧`). It appears in the Language list in dev builds only. It shows hard-coded
  strings and text that gets cut off.
- **CI check (a script run by `pnpm test`):**
  - Every `.ftl` file parses.
  - Every message in another language also exists in `en`.
  - Every argument a translation uses exists in the English message.
  - Every `en` message is used somewhere in the code (no dead keys).
- **A lint for string literals in JSX text and in `aria-label`/`title`/`placeholder`/`alt`** in
  `apps/settings` and `apps/phone`, with an allowlist for symbols and brand names.
- **E2E and the manual checklist** run with `SNAPTOCURSOR_LANG=en`. One checklist pass runs in
  `en-XA` and one in `de` (the longest of the first languages), checking for cut-off text.

### Translation platform

- **Deferred (owner, 2026-12-11):** the first languages are machine-translated straight into the
  `.ftl` files, with no translation platform. Weblate is added later, once people offer
  corrections or ask for languages. The rest of this section is the plan for then.
- **Platform:** Hosted Weblate (free for libre projects; Apache-2.0 qualifies), connected to the
  GitHub repo. Weblate opens pull requests with translations.
  - Rejected Crowdin: also free for open source, but proprietary, and its `.ftl` support is weaker.
- **Setting it up is a manual step for the owner:** a Weblate account, the libre hosting request
  and installing its GitHub app.
- **Machine translation:** allowed as a suggestion in Weblate. Nothing is marked approved without a
  human.

### Shipping a language

- **The bar:** a language is shipped (listed in Settings, `CFBundleLocalizations`, the README)
  when it is 100% translated. A human review is not required (owner, 2026-12-11): a wrong
  translation is not the end of the world, and users report it as a bug. A separate review
  session may check each language after it ships.
- **Dropping below the bar:** a shipped language that falls under 80% for two releases is hidden
  again.
- **Where the list lives:** in one file, `locales/languages.json` (tag, native name, status). The
  apps and the README badge read it.

### Installers

- Windows NSIS installer languages (`bundle.windows.nsis.languages` in `tauri.windows.conf.json`)
  match the shipped list.
- The Linux `.desktop` entry gets translated `Comment[<lang>]` lines.

## Documentation

- **`docs/translating.md`** (new), covering:
  - How to translate on Weblate.
  - How to try a language locally (`SNAPTOCURSOR_LANG`, `?lang=`, the Language setting).
  - The shipping bar.
  - How to ask for a new language.
  - A **glossary**:
    - Terms that are never translated.
    - Approved terms per language for the core words: capture, pairing, request, recording, editor.
  - **Per-language style notes**, for example:
    - Spanish: informal *tú*.
    - German: *du*.
    - French: *vous*.
    - Japanese: polite です/ます.
    - Brazilian Portuguese: *você*.
- **A section for developers in the same file:**
  - How to add a message: an ID with an area prefix, a context comment, and whole sentences with
    arguments.
  - What stays English: agent-facing text, logs, error codes.
  - How to test with `en-XA`.
- **README:** a "Languages" section listing the shipped languages, a Weblate status badge once Weblate is set up, and
  a link to `docs/translating.md`.
- **Website (`site/index.html`):** added at the owner's request on 2026-12-11.
  - A FAQ entry, "Which languages does SnapToCursor speak?". It lists the shipped languages by
    their own names (Español, Deutsch, 日本語), says the app follows the computer's and the phone's
    language, and links to `docs/translating.md` for anyone who wants to help translate.
  - The page itself stays English.
- **Kept in step by a test:** the README section and the website FAQ list exactly the shipped
  languages from `locales/languages.json`. The test fails when a language ships or is hidden and
  either list wasn't updated.
- **`docs/manual-checklist.md`:** the `en-XA` and `de` passes.

## Order of work

1. **Infrastructure and extraction, English only.** Add `locales/en`, the helpers in Rust and
   TypeScript, language negotiation, the Language setting (listing English only), the `lang`
   attribute, and the agent/owner split in Rust. Move every string to `.ftl` and rewrite glued
   strings as whole messages. The UI should look exactly the same.
2. **Checks.** Add `en-XA`, the CI check script, the JSX literal lint, and
   `SNAPTOCURSOR_LANG` in e2e.
3. **Languages and docs.** `languages.json`, the README section, the website FAQ entry and the
   test that keeps both lists in step with `languages.json`; the first languages (es, pt-BR, de,
   fr, ja, zh-Hans), machine-translated and complete, shipped without waiting for a reviewer.
4. **Later: Weblate**, the owner's manual setup, once people offer corrections.

Steps 1 and 2 are one implementation plan. Steps 3 and 4 are mostly setup and outside
contributions.

## Left to the builder

- How to split the string extraction across tasks (by app, or by area within an app).
- The exact message IDs and English comments.
- Which lint carries the JSX literal check: an existing ESLint plugin, or a small custom script if
  the repo has no ESLint.
- How the pseudo-locale is generated (a script, or a Fluent transform at load time in dev).
- How Tauri bundles the `.lproj` folders and the `.desktop` translations.
