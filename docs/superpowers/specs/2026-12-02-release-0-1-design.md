# Release 0.1 — design

Date: 2026-12-02.

## Intent

Make SnapToCursor something a stranger can download from GitHub, open and keep up to date,
without the owner paying for Apple's developer program. 0.1 is a **quiet Mac release**:
early users find the rough edges. Windows joins the same pipeline soon, and the **public
launch** (Hacker News, Reddit, X) comes after that, with both platforms.

Until now the app has only ever been built and installed by the owner, on the owner's Mac.
There is no CI, no release, no updater and no website; the README (PR #16) is the only public
face.

## Goals

1. **One tag, one draft release.** Pushing `v0.1.0` builds the Mac app in GitHub Actions and
   creates a **draft** GitHub release with the `.dmg` and the update files. The owner installs
   the draft, runs the manual checks with real phones, and publishes it by hand.
2. **Accessibility survives updates.** Every release is signed with the same self-made
   "andidev" code-signing certificate, so macOS treats each version as the same app and keeps
   the Accessibility permission. Without that, pasting silently stops after each update.
3. **Everyone who installs 0.1 can get later versions**, Windows releases included, through
   the built-in updater. The updater is in the very first build anyone downloads.
4. **Updates never interrupt.** The app tells the user about an update and installs it only
   when they click.
5. **A landing page** at `https://andidev.github.io/snap-to-cursor/` that explains the app,
   links the download, and states the "Open Anyway" step up front.
6. **A repo that reads as a real project:** topics, homepage link, social preview image,
   `SECURITY.md`, `CHANGELOG.md`, and a demo GIF in the README and on the page.

## Non-goals

- **Apple Developer ID and notarization**, now and at the public launch (owner's decision).
  Users click "Open Anyway" once. Notarization stays a possible later change.
- **Windows builds.** The workflow is shaped so Windows is an added entry, but nothing for
  Windows is built here.
- Homebrew (main catalog is closed to apps that aren't notarized; an own tap is a later option).
- A docs site (Astro Starlight). Plain one-page site now; moving later keeps the URL.
- A custom domain. `andidev.github.io/snap-to-cursor` is enough.
- Automatic installation of updates, beta channels, or rollback.
- Running the real-phone e2e in CI. It needs a phone on the same Wi-Fi; the owner runs it.

## Anti-goals (failure even if it technically works)

- **A published build nobody tried on a real phone.** Releases are drafts until the owner
  publishes them.
- **An update that cuts off an agent.** A restart while an agent waits for a capture loses the
  request. The update never starts on its own, and the click warns when a request is waiting.
- **Pasting that stops after an update.** A release signed with anything but the one
  certificate breaks Accessibility for every user. CI must refuse to publish an unsigned or
  ad-hoc build.
- **Users stranded on 0.1.** A first release without a working updater can never be fixed for
  the people who installed it.
- **A hidden or scary first launch.** The "Open Anyway" step is on the download button's page
  and in the README, before people download, not buried in a FAQ.
- **Secrets in the repo.** The certificate's private key and the updater key exist only in
  GitHub secrets and the owner's password manager.

## Constraints

- Tauri 2 app in `apps/desktop/src-tauri` (`productName` SnapToCursor, `identifier`
  `dev.andidev.snaptocursor`, version `0.1.0` in `tauri.conf.json` and `Cargo.toml`).
  Frontends: `apps/phone` and `apps/settings` (Vite + React), built by `pnpm build`.
- pnpm 10.29.3, Node 24+, Rust stable. Tests: `pnpm test` (JS + `cargo test`).
- The repo is **public**, so GitHub Actions on standard runners, Releases and Pages cost
  nothing.
- The app is menu-bar only (`LSUIElement`), starts at login (autostart plugin), and already
  uses `tauri-plugin-notification`.
- The phone page is served by the Mac app itself, so phones get each new version
  automatically when the Mac app updates. Nothing on the phone needs updating.
- Paste needs Accessibility; macOS ties that grant to the app's code signature (its
  designated requirement). An ad-hoc signature changes with every build; a certificate-based
  one stays the same as long as the certificate does. The owner saw this on 2026-12-02: ad-hoc
  builds lost the grant on every reinstall.
- `scripts/build-mac.sh` currently signs the owner's local builds with the owner's personal
  Apple Development certificate. That can't be used for releases: Apple's terms don't allow it
  for distribution, and its name contains the owner's Apple ID.

## Approaches

**Release pipeline**
1. **`tauri-apps/tauri-action` (chosen).** The official action builds, signs with a
   certificate imported from secrets, creates the draft release, uploads the `.dmg` and the
   updater bundle, and writes `latest.json`. Windows later is one more matrix entry. Least of
   our own code.
2. A hand-written workflow running `tauri build` and `gh release`. Full control, but signing,
   `latest.json` and uploads would be ours to write and maintain, for no gain at this size.

**Signing**
1. **Self-made "andidev" certificate, 20 years (chosen).** Free, no Apple account, no personal
   data in the signature, stable identity for Accessibility. Gatekeeper still asks for
   "Open Anyway" once.
2. The company's Apple Developer ID (the owner owns the company). Removes the warning, but puts
   the company's name on the app and costs setup time the owner doesn't want to spend now.
3. Ad-hoc only. Free and simplest, but every update silently breaks paste. Ruled out.

**Updates**
1. **Tell, then install on click (chosen).** Check at launch and daily; a menu bar item and one
   notification per version; install and restart only on click.
2. Install quietly on next start. No clicks, but users can run old versions for weeks and the
   restart timing isn't theirs.

**Landing page**
1. **Plain HTML + CSS in `site/`, deployed by a Pages workflow (chosen).** One calm page, no
   build, no dependencies; reuses the app's colours and icon.
2. Vite + React + Tailwind like the other frontends: consistent, but a build and dependencies
   for a page with nothing interactive.
3. Astro Starlight like Kando: right once there are real docs (Windows guides, per-client
   agent setup); later.

## Design

### 1. Signing certificate

- A self-signed code-signing certificate, common name **`andidev`** (or
  `SnapToCursor (andidev)`, builder's choice), valid 20 years, key usage code signing.
- Exported as a password-protected `.p12`. Stored in GitHub secrets (`APPLE_CERTIFICATE`
  base64, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`) and in the owner's password
  manager as the backup. Never committed.
- The owner creates the certificate; the plan gives the exact steps (Keychain Access
  Certificate Assistant or `openssl`, whichever the spike shows works with `codesign` in CI).
- `scripts/build-mac.sh` signs local builds with the same certificate (from the owner's
  keychain), so the owner's own install and the releases are one app to macOS. Switching
  costs the owner one Accessibility re-grant.
- **Spike first (blocks everything else):** prove, on the owner's Mac, that two separate builds
  signed with this certificate keep the Accessibility grant across a reinstall, and that the
  certificate signs in a GitHub Actions macOS runner (self-signed identities can show as "not
  trusted" to `security find-identity`; the spike finds how `tauri-action`/`codesign` accepts
  it, e.g. trusting it in the temporary keychain). If either fails, stop and bring it back to
  the owner before building on it.

### 2. Release workflow (`.github/workflows/release.yml`)

- Trigger: pushing a tag `v*`. Also `workflow_dispatch` for a dry run that builds without
  creating a release (builder's call how).
- Runner `macos-latest`; one **universal** build (Apple silicon + Intel,
  `--target universal-apple-darwin`).
- Matrix with a single macOS entry, written so a Windows entry can be added later.
- Fails before building if the tag doesn't match the version in `tauri.conf.json`,
  `Cargo.toml` and `apps/desktop/package.json`.
- Runs `pnpm test` (JS and `cargo test`) before building; a failing test means no release.
- Builds with `tauri-action`, signed with the certificate secrets; fails if the result isn't
  signed with that certificate (check with `codesign -dv` / `codesign --verify`).
- Creates a **draft** release named `SnapToCursor 0.1.0`, body taken from the matching
  `CHANGELOG.md` section, with the `.dmg`, the updater bundle (`.app.tar.gz` + `.sig`) and
  `latest.json`.
- The owner then installs from the draft and publishes after the checks in §7.
- **What tests what (my call):** `e2e/run.sh` keeps testing a debug build of the same commit
  (it needs the debug-only hooks and quits on a running release app), with the installed draft
  quit while it runs. The draft binary itself is covered by hand: first launch and
  "Open Anyway", Accessibility and a real paste, pairing a phone, one photo per phone, one
  agent request, and the release items of `docs/manual-checklist.md`. Running the e2e against
  release builds is out of scope.
- A small CI workflow on pull requests (`pnpm test` on macOS) is welcome but optional;
  builder's call.

### 3. Updater

- `tauri-plugin-updater` (and `tauri-plugin-process` for the restart). Updater key pair
  generated with `tauri signer generate`; private key and password in GitHub secrets
  (`TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`) and the password manager;
  public key in `tauri.conf.json`. `bundle.createUpdaterArtifacts: true`.
- Endpoint: `https://github.com/andidev/snap-to-cursor/releases/latest/download/latest.json`.
  `latest` only resolves to **published** releases, so drafts never reach users.
- **Test override (owner's decision):** an environment variable (name builder's call, e.g.
  `SNAPTOCURSOR_UPDATE_URL`) replaces the endpoint, in release builds too, so the updater can be
  proven against drafts before anything is published. It is safe to ship because every update
  is still verified against the public key in `tauri.conf.json`; a different address can't
  install anything not signed with our updater key. Not shown anywhere in the UI.
- Check at launch (after a short delay) and every 24 h while running. Failures (offline, GitHub
  down) are silent apart from a log line.
- When a newer version exists:
  - The menu bar menu gets an item **"Update to 0.2.0… (restarts SnapToCursor)"** near the top.
  - One macOS notification per new version: "SnapToCursor 0.2.0 is available", body telling
    the user to use the menu bar item. Not repeated for the same version.
  - Settings shows the same, with an **Update** button (builder may keep it to a line of text
    plus the button).
- On click: download, verify, install, restart. If an agent request is waiting for a capture,
  first ask "An agent is waiting for a capture. Update and restart anyway?" (my call: a native
  dialog via `tauri-plugin-dialog`, already a dependency).
- During download the menu item reads "Downloading update…" and is disabled; on failure it
  goes back with an error notification.
- After the restart, the app starts as at login: phone pairing, save folder and MCP endpoint
  are unchanged.
- Settings shows the current version somewhere visible (my call: footer).

### 4. Landing page (`site/`)

Direction **A, clean** (chosen from mockups): white, the app's ink `#15171c`, haze `#f2f3f5`,
line `#e4e6ea`, muted `#6b7280`, cursor blue `#3b5bff`; system font; the app icon.

Sections, top to bottom:
1. **Header:** wordmark (with the I-beam caret like the app), links: Features, Agents, FAQ,
   GitHub.
2. **Hero, two columns:** icon + name; "Snap it on your phone. It lands where you're typing.";
   "Over your own Wi-Fi. No cloud, no account, no phone app."; **Download for macOS** button
   (links to the latest release page) and **View on GitHub**; a small line "Free · MIT ·
   Windows coming soon · How to open it the first time" (anchor to Install). Right column: the
   demo GIF/video once it exists, a simple phone → computer illustration until then.
3. **Why row:** three to six short benefits (pasted at your cursor, agents can ask, local only,
   photos/videos/files, pair once, iPhone and Android).
4. **How it works:** three steps (install, scan the QR code, snap).
5. **Install:** download, "Open Anyway" steps with a screenshot of the System Settings button,
   the Terminal alternative, Accessibility.
6. **Agents:** what the tools do, the `claude mcp add` command and the JSON config, with copy
   buttons (the only script on the page).
7. **Privacy:** the README's points.
8. **FAQ:** short; links to the README for the rest.
9. **Footer:** MIT, GitHub, made by andidev.

- Plain `index.html` + `style.css` (+ a few lines of JS for copy buttons), responsive down to
  phone width, light only (dark mode is the builder's call), no external fonts, trackers or
  CDNs.
- Open Graph / Twitter card meta with a 1280×640 preview image, which doubles as the GitHub
  social preview.
- `.github/workflows/pages.yml` deploys `site/` with `actions/deploy-pages` on pushes to `main`
  that touch `site/`. Pages source set to GitHub Actions.

### 5. Demo GIF

- 8–15 s, side by side: the phone page taking a photo, and the Mac where it lands in an agent's
  chat box (Claude Code or Cursor). Second clip optional: an agent asking and getting a photo.
- Claude records the Mac screen (`screencapture -v`, or QuickTime) while driving the phone the
  way `e2e/run.sh` does; the **owner** records the iPhone screen from Control Center at the
  same time. Claude stitches both with ffmpeg into an `.mp4` (page) and a `.gif` under ~5 MB
  (README), stored in `docs/media/` (or `site/media/`, builder's call).
- This task needs the owner present and comes last; the README and page ship with the
  illustration if it isn't done yet.

### 6. Repo and docs

- `CHANGELOG.md` in Keep a Changelog style; `0.1.0` lists what the app does today.
- `SECURITY.md`: what is exposed (phone server on the LAN, port 47800, plain HTTP, token from
  the QR code, phones without it must be allowed on the Mac; MCP server on `127.0.0.1:47801`
  only; received files saved quarantined), what isn't protected (traffic on the LAN isn't
  encrypted; anyone holding a paired phone's link can send captures), and how to report:
  GitHub private vulnerability reporting (turned on for the repo).
- README: the README of PR #16 is merged to `main` before this work starts (the plan builds
  on it; the landing page copy comes from it). Then: add the website link; the "built by GitHub Actions" line becomes true; the
  Accessibility FAQ entry stays.
- Repo settings (Claude can do these with `gh` once the owner says go): homepage URL, topics
  (e.g. `macos`, `menu-bar-app`, `tauri`, `mcp`, `ai-agents`, `iphone`, `android`,
  `screenshot`, `clipboard`, `local-network`), Pages, private vulnerability reporting. The
  social preview image has no API: the owner uploads it in the repo's settings.
- `docs/` keeps the internal specs, plans and checklists as they are (the owner hasn't asked to
  move them).

### 7. Cutting 0.1.0

1. Merge everything above to `main`.
2. Owner creates the certificate and updater keys and adds the GitHub secrets (the plan lists
   them).
3. Tag `v0.1.0`, push; the workflow makes the draft.
4. Owner installs the draft `.dmg` on the Mac (quit the old app first), goes through "Open
   Anyway" as a stranger would, and does the hand checks in §2.
5. **Prove the updater before publishing:** bump to `0.1.1` with a trivial change and tag it;
   CI makes a second draft. Download its updater bundle and write a local `latest.json`
   pointing at it, serve both locally, start the installed 0.1.0 with the test override
   pointing there, and confirm it offers 0.1.1, installs it on click, restarts, and still
   pastes (Accessibility kept). The plan gives the exact commands.
6. Publish 0.1.0. Publish 0.1.1 afterwards (or delete its draft), owner's call at the time.

## Left to the builder

- Certificate creation method, and how CI trusts it, from the spike.
- Workflow details: caching, dry-run mechanism, whether to add a PR test workflow.
- Exact wording of menu items, notification and dialog within the lines above; the Settings
  layout of the update row and version.
- Landing page markup, illustration, exact copy (based on the README), and dark mode.
- Where the demo media lives.
