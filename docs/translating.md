# Translating SnapToCursor

SnapToCursor's own text (the settings windows, the editors, the tray menu, notifications and the phone page) comes from [Fluent](https://projectfluent.org/) files in `locales/`. English is the source; every other language is translated from it.

The sections for translators come later. This page is for anyone writing code that shows text.

## Where text lives

| File | Used by |
|---|---|
| `locales/<lang>/desktop.ftl` | Rust: the tray menu, notifications, dialogs and errors that reach the person (`i18n::t`) |
| `locales/<lang>/settings.ftl` | The Settings, pairing, picker, editor and recording windows (`useT()` in `apps/settings`) |
| `locales/<lang>/phone.ftl` | The phone page (`useT()` in `apps/phone`) |
| `locales/macos/<lang>.lproj/InfoPlist.strings` | macOS permission prompts (the microphone one) |
| `locales/languages.json` | The languages that ship, and the name each shows in Settings |

## Adding a message

- **One message per whole sentence.** Never glue pieces together (`"Saved to " + folder`). Put the changing part in an argument: `phone-delivery-saved-to = Saved to { $folder }`. Word order differs between languages; translators can only move what is inside one message.
- **IDs are kebab-case with the file's area first**: `tray-`, `update-`, `error-`, `shot-`, `rec-` (desktop); `settings-`, `editor-`, `picker-`, `rec-` (settings); `phone-` (phone).
- **Write the ID out in full where it's used**: `t("phone-paste-again")`, never `t("phone-" + kind)`. The checks find IDs by searching for them. When code picks between messages, list each in full (`kind === "photo" ? t("phone-take-photo") : t("phone-record-video")`). In Rust a full literal ID passed around and formatted later (`tray_item(app, "quit", "tray-quit")`) counts too.
- **Add a comment above anything a translator can't work out alone**: what each argument holds, what a short word refers to, a key name to keep, markup to keep.
- **Counts use plurals**, not `n === 1 ? … : …`:

  ```ftl
  settings-checked-minutes-ago = { $count ->
          [one] Checked { $count } minute ago
         *[other] Checked { $count } minutes ago
      }
  ```

- **Mac or PC** is a select on `$computer` (`mac` or `pc`), never a word passed in, since some languages change the words around it.
- **Numbers with decimals or sizes**: pass the number and format it in the message (`{ NUMBER($mb, minimumFractionDigits: 1, maximumFractionDigits: 1) } MB`), so each language gets its own decimal separator.
- **Styled parts** (bold, a key cap, a field inside a sentence) are tags in the message, drawn with `rich()` from `@snaptocursor/i18n`: `editor-esc-again = Press <b>Esc</b> again to discard this screenshot and your marks`.
- **Code outside React** (`errors.ts`, `api.ts`, helpers like `checkedAgo`) takes a `t` argument, with English as the default.

## What stays English

- **Everything the agent reads**: MCP tool descriptions, results and errors. `mcp_server.rs` must not use `i18n::`, and a test checks that. When Rust text reaches both the person and the agent, it gets two messages: the person's from `t`, the agent's written in English in the code.
- Logs, debug output and error codes.
- Text from the system or a library, like an OS error. It goes into a message as an argument (`Couldn't save the recording: { $error }`).
- Key names and symbols: ⌘, ⇧, Esc, Enter, the tool letters A, R, T, P, H. The words around them are translated.
- Clock times like `0:42`.
- Product names: SnapToCursor, Claude Code, Cursor, MCP, and format names like PNG, MP4 and GIF.
- The docs, the website and the CHANGELOG.

## Testing

- **Pseudo (en-XA)** is a fake language for finding text that isn't translated, or that won't fit. It accents every letter, makes each message about a third longer, and wraps it in `⟦…⟧`. Any plain English left on screen is a hard-coded string.
  - Desktop: Settings → General → Language → Pseudo (en-XA), in debug builds only. Or start the app with `SNAPTOCURSOR_LANG=en-XA`.
  - Phone page: add `?lang=en-XA` to its address.
  - Section 18 of [manual-checklist.md](manual-checklist.md) is the full pass.
- **`SNAPTOCURSOR_LANG`** overrides the language for one run: the setting and the OS are ignored. The e2e scripts set `SNAPTOCURSOR_LANG=en` because they match English text.
- **`pnpm test`** runs `packages/i18n/test/repo.test.ts`, which fails when:
  - an `.ftl` file doesn't parse, or a translation has a message English doesn't, or uses an argument English doesn't;
  - an ID used in code isn't in English, or an English message is never used;
  - JSX in `apps/phone` or `apps/settings` holds a hard-coded word (text, `aria-label`, `title`, `placeholder`, `alt`).
- Unit tests render in English by default (no Provider means English). To test another language, wrap in the app's `Provider` with a `Translator`, as `Settings renders in en-XA` does.
