# Contributing to SnapToCursor

SnapToCursor grows from what its users need. Bug reports, feature requests and ideas for doing
something better are the most useful contributions: they decide what gets built next.

What stays the same while it grows: a minimal interface and quick flows. A new feature should
take no extra steps in the flows people already use, and add as little to the screen as it
can. So a request may be built a little differently from how it was asked, to fit that.

## Report a bug or ask for a feature

Open an [issue](https://github.com/andidev/snap-to-cursor/issues/new/choose):

- **Bug report**: something doesn't work as it should. **Report an issue…** in the
  SnapToCursor menu opens this form with your version and system already filled in.
- **Feature request**: something you'd like it to do, or do better. Describe what you're
  trying to get done; that matters more than how the button should look.

**Security problems** go through [SECURITY.md](SECURITY.md), never a public issue. And never
paste your pairing link or QR code into an issue: it lets anyone on your network send files to
your computer.

You'll usually get a reply within a week.

## Code

Issues are the main way in: the maintainer builds what they ask for. Pull requests are welcome
too, as follows:

- **Small fixes** (a typo, the docs, a one-line bug): send the pull request.
- **Anything bigger**: open an issue first and agree on the approach, so nobody builds
  something that won't be merged.

SnapToCursor is developed with [Claude Code](https://claude.com/claude-code) and the
[Superpowers](https://github.com/obra/superpowers) skills. That isn't required, but it's the
easiest way to match how the project is built: a plan first, tests first, small reviewed steps.
AI-assisted pull requests are welcome; say so in the pull request, and only send what you have
run and read yourself.

### What a pull request needs

- **Tests.** New features and bug fixes come with automated tests that fail without the
  change. What can't be automated (pasting into a real app, a real phone) gets a row in
  [docs/manual-checklist.md](docs/manual-checklist.md).
- **CI passing** on macOS, Windows and Linux: the Test, Security and CodeQL workflows.
- **A CHANGELOG line** under *Unreleased* for anything a user would notice, written for users.
- **No new warnings.** Rust formatted with `cargo fmt`; TypeScript passes `pnpm typecheck`.

### Build and test

See [Build from source](README.md#build-from-source) in the README. `pnpm test` runs every
automated test. The fuzz tests for file names from the phone run with
`cargo +nightly fuzz run <target>` in `apps/desktop/src-tauri/crates/file-names`.

## License

By sending a contribution you agree that it's licensed under the project's
[Apache-2.0](LICENSE) license.
