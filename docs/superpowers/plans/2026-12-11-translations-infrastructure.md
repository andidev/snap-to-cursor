# Translations infrastructure Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Every string SnapToCursor shows a person comes from Fluent files in `locales/`. The app
picks the language (OS or Settings on desktop, browser on the phone) and checks catch strings
that were missed. Only English ships, so the UI looks exactly as it does today.

**Architecture:**
- `locales/<tag>/{desktop,settings,phone}.ftl` hold the messages.
- A new workspace package, `@snaptocursor/i18n`, holds the TypeScript side: negotiation, a
  `Translator`, React bindings, the pseudo-locale and the repo checks.
- The Rust side is a new `i18n` module. It embeds the `desktop.ftl` files, resolves the language
  (`SNAPTOCURSOR_LANG`, then the Settings choice, then the OS) and is the single source of the
  language for the settings windows, which ask for it over IPC.
- Agent-facing text (MCP) is never routed through `i18n`.

**Tech Stack:**
- Fluent: `@fluent/bundle`, `@fluent/langneg` and `@fluent/syntax` on the TypeScript side;
  `fluent-bundle` (`concurrent`), `fluent-langneg`, `unic-langid` and `sys-locale` crates on the
  Rust side.
- `@babel/parser` for the literal lint.
- React 19, Vitest, Tauri 2, `rust-embed`.

**Spec:** `docs/superpowers/specs/2026-12-11-translations-design.md`. This plan covers its "Order
of work" steps 1 and 2. Weblate, `docs/translating.md` for translators, the README section,
installers and the first languages are a later plan.

## Global Constraints

- **English is moved, not reworded.** Every string renders exactly as it does today, so existing
  tests that assert English keep passing unchanged. The one exception: glued strings become whole
  messages that render the same English.
- **What never goes through `i18n`:**
  - MCP tool names, descriptions, results and errors (`mcp_server.rs` and anything only it
    returns).
  - Logs (`eprintln!`, `log::`).
  - Error codes.
- **Text that is never translated:** product names (SnapToCursor, MCP, Cursor, Claude Code), the
  owner's own data (computer and phone names), file names and error codes. These are message
  arguments or literals, never translated text.
- **Message IDs:**
  - Kebab-case, with an area prefix: `tray-`, `update-`, `notify-`, `error-`, `pair-`, `phone-`,
    `settings-`, `editor-`, `picker-`, `rec-`.
  - Always written in full as a string literal at the call site (`t("tray-quit")`), never built
    (`` `phone-error-${n}` ``), so the checks can find them.
- **Context comments:** every message has a `#` comment saying where it appears, unless its ID
  makes that obvious.
- **Glued strings:** "Mac"/"PC" is the Fluent argument `$computer` with values `mac` and `pc`,
  selected inside the message: `{ $computer -> [mac] Mac *[pc] PC }`.
- **Isolation marks off:** Fluent's Unicode isolation marks are off on both sides
  (`useIsolating: false`, `set_use_isolating(false)`). Right-to-left languages are out of scope.
- **Fallback:** a message missing in the active language renders whole in English. A message
  missing in English renders its ID, and logs an error in debug builds.
- **Pseudo-locale `en-XA`:**
  - Every text element gets the accent map from `locales/pseudo.json`, plus `~` repeated
    `ceil(length × 0.35)` times.
  - The whole message is wrapped in `⟦…⟧`.
  - The Language setting offers it in debug builds only.
  - The phone page accepts it only through `?lang=en-XA`.
- **Language order:** `SNAPTOCURSOR_LANG`, then the saved setting (`"system"` or a tag), then the
  OS languages, then negotiation (filtering strategy, first match) against the shipped languages,
  then `en`. The phone page uses `?lang=`, then `navigator.languages`, then the same negotiation.
- **Shipped languages** come from `locales/languages.json`, entries
  `{ "tag": string, "name": string, "status": "shipped" | "hidden" }`. In this plan it holds only
  `{"tag":"en","name":"English","status":"shipped"}`.

## Review Focus

1. **Agent text under another language.** With the owner's language set to `en-XA`, everything an
   agent receives over MCP is still plain English. Pinned by the `mcp_server_never_translates`
   guard test (Task 4) and by the manual `en-XA` checklist pass (Task 9).
2. **A saved language that no longer exists or is broken.** If `language.json` says `"xx"`,
   `"de"` (not shipped) or is unreadable JSON, the app follows the system language. The Language
   row shows "System", nothing crashes and nothing shows a raw ID. Pinned in Task 3
   (`unknown_saved_language_follows_system`).
3. **OS languages with regions or scripts.** `es-MX` should get `es`, `pt-PT` should get `pt-BR`,
   `zh-CN` should get `zh-Hans`, and `zh-TW` should get English (not Simplified Chinese). Pinned by
   the shared table `locales/negotiation-cases.json`, which both the Rust and the TypeScript tests
   read (Tasks 1 and 3).
4. **A broken or partial translation.** A message that is missing, or uses a variable the English
   doesn't have, shows the English sentence, never an ID or `{$x}`. Pinned in Task 1
   (`falls back to English for a missing message`, `falls back when a placeable fails`) and in
   Task 3.
5. **Changing the language with an editor open.** The editor re-renders in the new language
   without losing marks or the trim range, and the tray menu relabels, including the recording
   items. Pinned in Task 6 (`keeps component state across a language change`) and Task 4
   (`relabel_uses_current_language`).

---

### Task 1: `@snaptocursor/i18n` package (negotiation, translator, React, pseudo-locale)

**Files:**
- Create: `packages/i18n/package.json` (name `@snaptocursor/i18n`, `"type": "module"`,
  `main`/`types` → `src/index.ts`, scripts `test`/`typecheck` like `apps/phone`)
- Create: `packages/i18n/tsconfig.json`, `packages/i18n/vite.config.ts` (jsdom, like
  `apps/phone/vite.config.ts`)
- Create: `packages/i18n/src/{index.ts,negotiate.ts,translator.ts,pseudo.ts,react.tsx}`
- Create: `locales/pseudo.json`, `locales/negotiation-cases.json`, `locales/languages.json`
- Modify: `pnpm-workspace.yaml` (add `"packages/*"`)
- Test: `packages/i18n/test/{negotiate,translator,pseudo,react}.test.ts(x)`

**Interfaces:**
- Produces:
  - `negotiate(requested: readonly string[], available: readonly string[], fallback?: string): string`.
    `fallback` defaults to `"en"`. Uses `@fluent/langneg` `negotiateLanguages` with
    `strategy: "filtering"` and returns the first match.
  - `PSEUDO: "en-XA"` and `pseudoText(s: string): string`.
  - `type Args = Record<string, string | number>`
  - `class Translator`:
    - `constructor(locale: string, enSource: string, source?: string)`. For `en-XA`, `source` is
      ignored and the English source is used with `pseudoText` as the bundle transform.
    - `readonly locale: string`
    - `t(id: string, args?: Args): string`
  - `type TFn = Translator["t"]`
  - `createI18n(english: Translator)`, which returns:
    - `Provider: (p: { translator: Translator; children: ReactNode }) => ReactElement`. It sets
      `document.documentElement.lang` to `translator.locale`.
    - `useT(): TFn`. With no `Provider` above it, it uses `english`, so existing tests need no
      wrapper.
    - `T: (p: { id: string; args?: Args }) => string`
- `locales/pseudo.json`:
  - `{"map": {...}, "expansion": 0.35}`
  - Lowercase map, `a`–`z`: `á ƀ ç ð é ƒ ĝ ĥ î ĵ ķ ļ ɱ ñ ö þ ǫ ŕ š ţ û ṽ ŵ ẋ ý ž`
  - Uppercase map, `A`–`Z`: `Á Ɓ Ç Ð É Ƒ Ĝ Ĥ Î Ĵ Ķ Ļ Ṁ Ñ Ö Þ Ǫ Ŕ Š Ţ Û Ṽ Ŵ Ẋ Ý Ž`
- `locales/negotiation-cases.json`:
  - `{"available": ["en","es","pt-BR","de","fr","ja","zh-Hans"], "cases": [[["es-MX"],"es"], [["pt-PT"],"pt-BR"], [["pt"],"pt-BR"], [["zh-CN"],"zh-Hans"], [["zh-TW"],"en"], [["de-AT","en-US"],"de"], [["sv-SE"],"en"], [[],"en"]]}`
  - If `@fluent/langneg` disagrees on a case, stop and report it. Don't edit the table to make it
    pass.

- [ ] **Step 1: Write the failing tests**
  - `negotiate.test.ts`: `matches every case in locales/negotiation-cases.json`. It loops over the
    file with `expect(negotiate(req, available)).toBe(want)`.
  - `pseudo.test.ts`:
    - `expect(pseudoText("Settings")).toBe("Šéţţîñĝš~~~")`
    - `expect(pseudoText("")).toBe("")`
  - `translator.test.ts`, with `const en = "hello = Hello, { $name }!\nphones = { $n -> [one] One phone *[other] { $n } phones }\nonly-en = Only English\n"`:
    - `formats with arguments`: `new Translator("en", en).t("hello", { name: "Ana" })` is
      `"Hello, Ana!"`. It has no `⁨`, which shows isolation is off.
    - `formats plurals`: `t("phones", { n: 1 })` is `"One phone"`, and `{ n: 2 }` gives
      `"2 phones"`.
    - `falls back to English for a missing message`: `new Translator("de", en, "hello = Hallo, { $name }!").t("only-en")` is `"Only English"`.
    - `falls back when a placeable fails`: with the `de` source `"hello = Hallo, { $nope }!"`,
      `t("hello", { name: "Ana" })` is `"Hello, Ana!"`.
    - `shows the id when English lacks it`: `t("missing")` is `"missing"`.
    - `pseudo-localizes text but not arguments`: `new Translator("en-XA", en).t("hello", { name: "Ana" })` starts with `⟦Ĥéļļö`, ends with `⟧`, and contains `Ana`
      unchanged. The transform runs per text element, so padding sits after each one.
  - `react.test.tsx`:
    - `useT falls back to English without a Provider`
    - `Provider sets html lang`: render `Provider` with `new Translator("en-XA", en)` and check
      `document.documentElement.lang === "en-XA"`.

- [ ] **Step 2: Run `npx pnpm --filter @snaptocursor/i18n test` and confirm it fails** (modules
  missing)

- [ ] **Step 3: Implement the package**
  - Add `@fluent/bundle`, `@fluent/langneg` and `react` (peer) to the dependencies, and copy the
    dev dependencies from `apps/phone`.
  - `Translator` keeps two `FluentBundle`s (active and `en`, both `useIsolating: false`).
  - `t` formats with the active bundle and collects errors. On a missing message or any error, it
    formats with the `en` bundle instead.
  - For `en-XA`, it wraps the result in `⟦…⟧`.

- [ ] **Step 4: Run `npx pnpm --filter @snaptocursor/i18n test` and `typecheck` and confirm they
  pass**

- [ ] **Step 5: Commit**: `feat(i18n): shared translator package`

---

### Task 2: Repo checks (`.ftl` validity, IDs used, JSX literals)

**Files:**
- Create: `packages/i18n/src/check.ts`
- Create: `locales/en/{desktop,settings,phone}.ftl`. Each starts with a header comment only.
- Test: `packages/i18n/test/check.test.ts`, `packages/i18n/test/repo.test.ts`

**Interfaces:**
- Consumes: nothing from Task 1 except the package.
- Produces:
  - `interface Problem { file: string; message: string }`
  - `checkFtl(files: Record<string, string>): Problem[]`
    - Keys look like `"de/phone.ftl"`.
    - Flags: a file that doesn't parse (any `Junk` from `@fluent/syntax`), a message in another
      language that isn't in the matching `en` file, and a variable in a translation that the
      English message doesn't use.
  - `checkIdsUsed(enFiles: Record<string, string>, code: Record<string, string>): Problem[]`
    - Flags an `en` message ID that never appears in code, and an ID used in code that isn't in
      `en`.
    - Uses in code are matched by
      `/\b(?:t|en)\(\s*"([a-z][a-z0-9-]*)"|<T\s+id="([a-z][a-z0-9-]*)"/g`.
    - `code` holds `apps/{phone,settings}/src/**/*.{ts,tsx}` and
      `apps/desktop/src-tauri/src/**/*.rs`.
  - `lintLiterals(files: Record<string, string>): Problem[]`
    - Parses each `.tsx` with `@babel/parser` (`jsx`, `typescript` plugins) and walks the AST.
    - Flags `JSXText` containing a letter, and string-literal values of `aria-label`, `title`,
      `placeholder` and `alt`.
    - Allowed: text with no letters, and exactly `SnapToCursor`, `MCP`, `PNG`, `JPEG`, `GIF`,
      `MP4`. Line `file:line` is part of `message`.

- [ ] **Step 1: Write the failing unit tests (`check.test.ts`)**
  - `flags junk`: `checkFtl({"en/a.ftl": "x = ok", "de/a.ftl": "x = {"})` returns one problem for
    `de/a.ftl`.
  - `flags an id English lacks`: `{"en/a.ftl":"x = X","de/a.ftl":"y = Y"}` returns one problem.
  - `flags a variable English lacks`: `{"en/a.ftl":"x = Hi { $a }","de/a.ftl":"x = Hallo { $b }"}`
    returns one problem.
  - `flags unused and unknown ids`:
    `checkIdsUsed({"en/a.ftl":"used = U\nunused = N"}, {"a.tsx":'t("used"); t("ghost")'})` returns
    two problems, naming `unused` and `ghost`.
  - `flags JSX text and labelled attributes`:
    `lintLiterals({"a.tsx":'<b title="Close">Save</b>'})` returns two problems.
  - `allows symbols and brand names`: `lintLiterals({"a.tsx":"<b>× · 3</b><i>SnapToCursor</i>"})`
    returns `[]`.
  - `flags a unit`: `lintLiterals({"a.tsx":"<b>3 s</b>"})` returns one problem (units are words).

- [ ] **Step 2: Run the package tests and confirm the new ones fail**

- [ ] **Step 3: Implement `check.ts`** (add `@fluent/syntax` and `@babel/parser` as dependencies)

- [ ] **Step 4: Write `repo.test.ts` with `describe.skip`**
  - Three tests that read the real repo (from `resolve(__dirname, "../../..")`) and expect `[]` from
    each check.
  - Skipped until Task 9 turns it on. The skip has a comment pointing to Task 9.

- [ ] **Step 5: Run the package tests and confirm they pass**

- [ ] **Step 6: Commit**: `feat(i18n): checks for ftl files, message ids and JSX literals`

---

### Task 3: Rust `i18n` module and the language setting

**Files:**
- Create: `apps/desktop/src-tauri/src/i18n/{mod.rs,pseudo.rs,setting.rs}`
- Modify: `apps/desktop/src-tauri/src/lib.rs` (`pub mod i18n;`)
- Modify: `apps/desktop/src-tauri/Cargo.toml` (add current releases of `fluent-bundle`,
  `fluent-langneg`, `unic-langid`, `sys-locale`)
- Modify: `apps/desktop/src-tauri/src/commands.rs` (add `get_language`, `set_language`)
- Modify: `apps/desktop/src-tauri/src/app.rs` (register the commands; at setup, next to
  `appearance.json` around line 561, load the setting and call `i18n::set_current`)
- Test: unit tests in each new file

**Interfaces:**
- Produces:
  - Embedding: `#[derive(RustEmbed)] #[folder = "../../../locales/"] #[include = "*/desktop.ftl"] #[include = "*.json"] struct Locales;`
  - `pub fn t(id: &str, args: &[(&str, FluentValue<'_>)]) -> String`. Uses the current language.
  - `pub fn en(id: &str, args: &[(&str, FluentValue<'_>)]) -> String`
  - `pub fn format_in(tag: &str, id: &str, args: &[(&str, FluentValue<'_>)]) -> String`. Pure, for
    tests.
  - `pub fn current() -> String` and `pub fn set_current(tag: &str)`.
    - The current language is a global `RwLock`.
    - It defaults to `"en"`, so tests that never set it see English.
    - Only the app's startup code and `set_language` call `set_current`. Tests use `format_in`.
  - `pub fn resolve(env: Option<&str>, setting: &str, os: &[String], available: &[String]) -> String`
  - `pub fn available(include_pseudo: bool) -> Vec<LanguageName>`
    - `#[derive(Serialize, Clone)] pub struct LanguageName { pub tag: String, pub name: String }`
    - Shipped entries come from `languages.json`.
    - `{tag:"en-XA", name:"Pseudo (en-XA)"}` is added when `include_pseudo` is true, which is
      `cfg!(debug_assertions)` at the call sites.
  - `pseudo::pseudo_text(s: &str) -> Cow<'_, str>`. Same rule and the same `pseudo.json` as Task 1.
  - `setting::LanguageSetting`, with the same shape as `appearance::AppearanceSetting`:
    - `load(path)`, `get() -> String`, `set(&str) -> io::Result<()>`
    - Stored in `language.json` as `{"language": "system"}`.
    - A missing or unreadable file means `"system"`.
  - Commands:
    - `#[derive(Serialize)] pub struct LanguageInfo { setting: String, resolved: String, available: Vec<LanguageName> }`
    - `get_language(state) -> LanguageInfo`
    - `set_language(app, state, language: String) -> Result<LanguageInfo, String>`. It saves,
      re-resolves, calls `i18n::set_current`, emits `"language-changed"` with the resolved tag to
      all windows, then calls `crate::app::relabel_tray(&app)` (a stub until Task 4).
    - A tag that isn't in `available(..)` and isn't `"system"` is refused with
      `t("error-unknown-language", ...)`.

- [ ] **Step 1: Write the failing tests**
  - `negotiation_cases`: reads `locales/negotiation-cases.json` (via
    `include_str!("../../../../../locales/negotiation-cases.json")`) and asserts
    `resolve(None, "system", &req, &available) == want` for each case.
  - `env_wins`: `resolve(Some("en-XA"), "de", &["es".into()], &avail_with_pseudo) == "en-XA"`.
  - `setting_beats_os`: `resolve(None, "es", &["de".into()], &avail) == "es"`.
  - `unknown_saved_language_follows_system`: `resolve(None, "xx", &["es-MX".into()], &avail) == "es"`.
    In `setting.rs`, a file containing `{"language": 5}` loads as `"system"`.
  - `pseudo_matches_typescript`: `pseudo_text("Settings") == "Šéţţîñĝš~~~"`.
  - `format_in_falls_back_to_english`, using a test-only `desktop.ftl` loaded through
    `format_in_sources(tag, en_src, active_src, id, args)` (the testable core that `format_in`
    wraps):
    - A missing ID in `de` returns the English text.
    - A bad variable returns the English text.
    - An ID missing in English returns the ID.
  - `no_isolation_marks`: a formatted message with an argument contains no `'\u{2068}'`.

- [ ] **Step 2: Run the tests and confirm they fail**

  Run: `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml i18n`

- [ ] **Step 3: Implement**
  - Use `fluent_bundle::concurrent::FluentBundle` with `set_use_isolating(false)`, and
    `set_transform(Some(pseudo_text))` for `en-XA`.
  - `resolve`: `env`, else `setting` if it is in `available`, else `os` (from
    `sys_locale::get_locales()` at the call site), all through `fluent_langneg::negotiate_languages`
    with `NegotiationStrategy::Filtering` and default `en`.
  - `SNAPTOCURSOR_LANG` is read once at startup in `app.rs`.

- [ ] **Step 4: Run the tests and confirm they pass**

  Run: `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml`. Expected: all pass,
  including the existing suite.

- [ ] **Step 5: Commit**: `feat(i18n): Rust i18n module and language setting`

---

### Task 4: Move the desktop app's own text into `desktop.ftl`

**Files:**
- Modify (owner-facing strings only):
  - `src/app.rs`: the tray items at lines 494–510, the warnings at 712–790 and
    `SHOW_EDITOR_ID`'s label.
  - `src/recording/tray.rs`: `menu_model` and `label`.
  - `src/updates.rs`: `CHECK_MENU_TEXT`, `CHECKING_MENU_TEXT`, `CONFIRM_TEXT`, the dialog texts
    and the notifications. The consts become functions returning `String`.
  - `src/commands.rs`: every `Err(String)` the settings UI shows.
  - `src/phone_name.rs`
  - `src/pair_requests.rs`: `device_label` and the dialog.
  - Notification call sites in `src/queue.rs`, `src/screenshot/{ui,session}.rs`,
    `src/recording/{ui,session,linux_capture}.rs` and `src/delivery/linux_wayland.rs`.
- Modify: `locales/en/desktop.ftl`
- Test: in `src/app.rs`, `src/i18n/mod.rs`

**Interfaces:**
- Consumes: `i18n::t`, `i18n::en`, `i18n::format_in` (Task 3).
- Produces:
  - `pub fn relabel_tray(app: &AppHandle)`. It sets the text of every item from `t(..)`, and
    re-renders the recording items through the existing `render(&last)` in
    `recording/tray.rs`.
  - `updates::check_menu_text() -> String` and `updates::checking_menu_text() -> String`, which
    replace the consts.

Rule for each string: if only the owner sees it, use `t(..)`. If only the agent sees it, leave it
untouched. If both see it (for example a reason that ends up in both a dialog and an MCP
result), give the owner's side its own message and keep the agent's side a literal. List each of
these splits in the commit message.

- [ ] **Step 1: Write the failing tests**
  - `mcp_server_never_translates`: `assert!(!include_str!("mcp_server.rs").contains("i18n::"))`.
  - `relabel_uses_current_language`: `format_in("en-XA", "tray-quit", &[])` starts with `⟦` and
    contains `Ǫûîţ`, and `format_in("en", "tray-quit", &[])` is `"Quit"`. The test reads the real
    `desktop.ftl`, so it fails until the message exists.

- [ ] **Step 2: Run the tests and confirm `relabel_uses_current_language` fails**

- [ ] **Step 3: Move every owner-facing literal in the files above to `desktop.ftl`, call `t(..)`,
  and implement `relabel_tray`**
  - Arguments such as `{version}` and `{current}` become Fluent variables.
  - The `(restarts SnapToCursor)` style text stays in one message.

- [ ] **Step 4: Run the full Rust suite**

  Run: `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml`. Expected: all pass. The
  existing English assertions in `updates.rs`, `pair_requests.rs` and `phone_name.rs` are
  unchanged.

- [ ] **Step 5: Run `cargo clippy --manifest-path apps/desktop/src-tauri/Cargo.toml --all-targets`
  and confirm there are no new warnings**

- [ ] **Step 6: Commit**: `refactor(i18n): desktop text from desktop.ftl`

---

### Task 5: Phone page: translator, language, extraction

**Files:**
- Create: `apps/phone/src/i18n.ts`
- Modify: `apps/phone/package.json` (add the dependency `"@snaptocursor/i18n": "workspace:*"`),
  `apps/phone/src/main.tsx`, `platform.ts`, `errors.ts`, and every component in `apps/phone/src`
  that shows text
- Modify: `locales/en/phone.ftl`
- Test: `apps/phone/test/i18n.test.ts`, `apps/phone/test/errors.test.ts`

**Interfaces:**
- Consumes: `Translator`, `TFn`, `createI18n`, `negotiate`, `PSEUDO` (Task 1).
- Produces:
  - `english: Translator` and `{ Provider, useT, T }`, from `createI18n(english)`.
  - `loadTranslator(requested: readonly string[], search: string): Promise<Translator>`.
    - Order: `?lang=` from `search`, else `requested`, negotiated against the locales that have a
      `phone.ftl` plus `en-XA`.
    - Non-English sources are loaded through
      `import.meta.glob("../../../locales/*/phone.ftl", { query: "?raw", import: "default" })`.
    - English is imported eagerly.
  - `computerKind(doc?: Document): "mac" | "pc"` in `platform.ts`. Delete `computer()` once it has
    no callers.
  - `describeFailure(f: Failure, t: TFn)`, `describeFreeFailure(f, t)`, `describePairFailure(f, t)`.
- `main.tsx` awaits `loadTranslator(navigator.languages, location.search)` and renders
  `<Provider translator={…}><App/></Provider>`.

- [ ] **Step 1: Write the failing tests**
  - `i18n.test.ts`:
    - `?lang=en-XA wins`: the locale is `"en-XA"`.
    - `falls back to English`: `loadTranslator(["sv-SE"], "")` has locale `"en"`.
  - `errors.test.ts`: change the existing cases to pass `english.t`, keeping the same expected
    English text. Add `says PC on Windows`, which renders the network failure with a
    `snaptocursor-platform` meta of `windows` and expects `"Can't reach your PC. …"`.

- [ ] **Step 2: Run `npx pnpm --filter @snaptocursor/phone test` and confirm the new tests fail**

- [ ] **Step 3: Implement**
  - Move every visible string, `aria-label`, `title`, `placeholder` and `alt` into `phone.ftl`.
  - Components use `useT()`. The "Mac"/"PC" strings use `$computer` with `computerKind()`.
  - `index.html` keeps `lang="en"` as its initial value. The Provider overrides it at runtime.
  - `translate="no"` stays.

- [ ] **Step 4: Run the phone `test`, `typecheck` and `build` and confirm they pass**

  Run: `npx pnpm --filter @snaptocursor/phone test && npx pnpm --filter @snaptocursor/phone typecheck && npx pnpm --filter @snaptocursor/phone build`.
  Expected: all pass, and the build output has a separate chunk per non-English `phone.ftl` (none
  yet besides English is fine).

- [ ] **Step 5: Commit**: `refactor(i18n): phone page text from phone.ftl`

---

### Task 6: Settings windows: language from Rust, Language row

**Files:**
- Create: `apps/settings/src/i18n.ts`
- Modify: `apps/settings/package.json` (add the workspace dependency),
  `apps/settings/src/main.tsx`, `apps/settings/src/App.tsx` (the Language row only)
- Modify: `locales/en/settings.ftl`
- Test: `apps/settings/test/i18n.test.tsx`, `apps/settings/test/App.test.tsx`

**Interfaces:**
- Consumes: Task 1 exports. Task 3 commands `get_language` and `set_language`, and the event
  `"language-changed"` (payload: resolved tag).
- Produces:
  - `english`, `{ Provider, useT, T }`
  - `LanguageRoot({ children }: { children: ReactNode })`
    - Calls `invoke<LanguageInfo>("get_language")` and builds a `Translator` from the eagerly
      globbed `../../../locales/*/settings.ftl`.
    - Renders nothing until that resolves.
    - Listens for `"language-changed"` and swaps the translator without remounting `children`.
  - `type LanguageInfo = { setting: string; resolved: string; available: { tag: string; name: string }[] }`
- `main.tsx` wraps `page()` in `<LanguageRoot>`.
- The Language row in `App.tsx`:
  - Choices: `System (<name of resolved>)` first, then `available` sorted by `name`.
  - Changing it calls `set_language` with `"system"` or the tag.

- [ ] **Step 1: Write the failing tests**
  - `i18n.test.tsx`:
    - `keeps component state across a language change`: mock `invoke`/`listen`, render a child
      with a counter, increment it, fire `"language-changed"` with `"en-XA"`, and expect the
      counter value kept, the text pseudo-localized, and `document.documentElement.lang === "en-XA"`.
    - `renders nothing before the language is known`
  - `App.test.tsx`, `Language row lists System first and saves the choice`: with `get_language`
    mocked as `{setting:"system", resolved:"en", available:[{tag:"en",name:"English"}]}`, the
    select shows `System (English)` and then `English`, and choosing `English` calls
    `set_language` with `{ language: "en" }`.

- [ ] **Step 2: Run `npx pnpm --filter @snaptocursor/settings test` and confirm the new tests fail**

- [ ] **Step 3: Implement**

- [ ] **Step 4: Run the settings `test` and `typecheck` and confirm they pass**

- [ ] **Step 5: Commit**: `feat(i18n): settings windows follow the app language; Language setting`

---

### Task 7: Settings windows: extract Settings and pairing text

**Files:**
- Modify: `apps/settings/src/App.tsx`, `apps/settings/src/PairWindow.tsx`,
  `apps/settings/src/ui.tsx`
- Modify: `locales/en/settings.ftl`
- Test: the existing `apps/settings/test/{App,PairWindow,checkedAgo}.test.ts(x)`

**Interfaces:**
- Consumes: `useT`, `T` (Task 6).
- Relative times ("checked 3 min ago") become Fluent plurals.
- Numbers, dates and sizes use `Intl` with `useT`'s translator locale. Expose
  `useLocale(): string` from `apps/settings/src/i18n.ts` if it's needed.

- [ ] **Step 1: Write the failing test**

  `App.test.tsx`, `Settings renders in en-XA`: rendered under a Provider with `en-XA`, the
  heading text starts with `⟦`. Pick a heading the test file already queries.

- [ ] **Step 2: Run it and confirm it fails** (the text is still a literal)

- [ ] **Step 3: Move every visible string and labelled attribute in these three files into
  `settings.ftl`**

- [ ] **Step 4: Run the settings `test` and `typecheck` and confirm they pass.** The existing
  English assertions are unchanged.

- [ ] **Step 5: Commit**: `refactor(i18n): Settings and pairing text from settings.ftl`

---

### Task 8: Settings windows: extract screenshot and recording text

**Files:**
- Modify: every text-showing file in `apps/settings/src/screenshot/` (`Editor.tsx`, `Picker.tsx`,
  `FrostedBar.tsx`, `PickerHighlight.tsx`, `shortcut.ts`, …) and `apps/settings/src/recording/`
  (`Ready.tsx`, `RecPill.tsx`, `VideoEditor.tsx`, `state.tsx`, …)
- Modify: `locales/en/settings.ftl` (IDs prefixed `editor-`, `picker-`, `rec-`)
- Test: the existing `Editor`, `Picker`, `Recording` and `VideoEditor` tests

**Interfaces:**
- Consumes: `useT`, `useLocale` (Tasks 6 and 7).
- Key names such as `⌘`, `⇧` and `Esc` are not translated. Words such as "Any key starts · Esc
  cancels" are, with the key name as an argument.
- Durations in `RecPill` (`0:42`) are not translated.

- [ ] **Step 1: Write the failing test**

  `Editor.test.tsx`, `Editor toolbar renders in en-XA`: under a Provider with `en-XA`, an existing
  toolbar button's accessible name starts with `⟦`.

- [ ] **Step 2: Run it and confirm it fails**

- [ ] **Step 3: Extract the strings in both folders**

- [ ] **Step 4: Run the settings `test` and `typecheck` and confirm they pass**

- [ ] **Step 5: Commit**: `refactor(i18n): editor, picker and recording text from settings.ftl`

---

### Task 9: Turn the checks on, macOS prompt, tests forced to English, developer notes

**Files:**
- Modify: `packages/i18n/test/repo.test.ts` (remove `describe.skip`)
- Create: `locales/macos/en.lproj/InfoPlist.strings`, which holds `NSMicrophoneUsageDescription`
  with the current text from `Info.plist`
- Modify:
  - `apps/desktop/src-tauri/tauri.conf.json`: `bundle.macOS.files` maps
    `"Resources/en.lproj/InfoPlist.strings"` to the file above.
  - `apps/desktop/src-tauri/Info.plist`: `CFBundleDevelopmentRegion` `en`, and
    `CFBundleLocalizations` `[en]`.
- Modify: `e2e/run.sh` (start the app with `SNAPTOCURSOR_LANG=en`), `e2e/README.md` (one line on
  this)
- Modify: `docs/manual-checklist.md`, adding a new section "18. Pseudo-locale pass", which checks:
  - With Language set to Pseudo (en-XA), every window and the tray show `⟦…⟧` text, with no plain
    English and no cut-off text.
  - An MCP `request_photo` result is plain English.
  - The phone page at `?lang=en-XA` is pseudo-localized.
  - Switching back to System relabels everything without a restart.
- Create: `docs/translating.md`, with the developer section only:
  - How to add a message (ID with an area prefix, a context comment, whole sentences with
    arguments, IDs as full literals).
  - What stays English.
  - How to test with `en-XA` and `SNAPTOCURSOR_LANG`.
  - The translator sections come in the next plan.

- [ ] **Step 1: Remove the skip and run the repo checks**

  Run: `npx pnpm --filter @snaptocursor/i18n test`

  Expected: PASS. If `lintLiterals` or `checkIdsUsed` lists anything, fix it at the source (a
  missed string, an unused message) and rerun. Don't add it to the allowlist unless it is a
  product name.

- [ ] **Step 2: Run the whole suite**

  Run: `npx pnpm test` (bounded, as the repo's other long commands). Expected: typecheck, every
  package's tests and `cargo test` all pass.

- [ ] **Step 3: Build the `.app` and check the bundle**

  Build a debug `.app` the way `docs/release.md` does, then run
  `plutil -p <app>/Contents/Info.plist | grep -A2 CFBundleLocalizations` and
  `ls <app>/Contents/Resources/en.lproj/InfoPlist.strings`. Expected: `en` is listed and the file
  exists.

- [ ] **Step 4: Run the manual pseudo-locale pass (checklist section 18) on the Mac and record the
  result in `docs/checklist-results-<date>-translations.md`**

- [ ] **Step 5: Commit**: `chore(i18n): enforce checks, bundle the macOS prompt, en-XA checklist`
