# Releasing SnapToCursor

How the app is signed, which secrets the release workflow needs, and how a release is cut.
The keys and passwords below are made by the owner and kept in the owner's password manager.
They never go into the repository.

## Signing certificate

Every build, local and in CI, is signed with one self-made certificate called `andidev`.
macOS ties the Accessibility permission to that signature, so as long as the certificate stays
the same, people keep the permission across updates. It is not an Apple certificate: macOS
still asks people to click **Open Anyway** the first time they open the app. That's why the
Mac download is a zip of the app, not a `.dmg`: newer macOS also checks an un-notarized disk
image itself, so a `.dmg` meant clicking **Open Anyway** twice.

The certificate doesn't need to be trusted in Keychain Access, and doesn't show as "valid" in
`security find-identity -v`. `codesign` signs with it anyway, and the signature's designated
requirement is `certificate leaf = H"<fingerprint>"`, which is what keeps the permission.

Make it once, in a folder outside the repository:

```sh
mkdir -p ~/andidev-cert && cd ~/andidev-cert
```

Create the key and the certificate, valid 20 years. Use Homebrew's OpenSSL: the one macOS
ships (LibreSSL) can't make a `.p12` that both macOS and CI read.

```sh
/opt/homebrew/bin/openssl req -x509 -newkey rsa:2048 -days 7300 -noenc \
  -keyout andidev.key -out andidev.pem -subj "/CN=andidev" \
  -addext "basicConstraints=critical,CA:false" \
  -addext "keyUsage=critical,digitalSignature" \
  -addext "extendedKeyUsage=critical,codeSigning"
```

Bundle them into a password-protected `.p12`. Choose a password when asked and save it in
your password manager:

```sh
/opt/homebrew/bin/openssl pkcs12 -export -legacy -inkey andidev.key -in andidev.pem -name andidev -out andidev.p12
```

Import it into your login keychain, for your own builds (`scripts/build-mac.sh`). Enter the
`.p12` password when asked:

```sh
security import andidev.p12 -k ~/Library/Keychains/login.keychain-db -T /usr/bin/codesign
```

Check that macOS sees it. The line should end with `"andidev" (CSSMERR_TP_NOT_TRUSTED)`, which
is expected:

```sh
security find-identity -p codesigning | grep andidev
```

Add the GitHub secrets the release workflow reads. They go in the `release` environment (see
[The release environment](#the-release-environment)), never in the repository's own secrets.
Run these in this folder, before deleting anything:

```sh
base64 -i andidev.p12 | gh secret set APPLE_CERTIFICATE --env release --repo andidev/snap-to-cursor
```

```sh
gh secret set APPLE_CERTIFICATE_PASSWORD --env release --repo andidev/snap-to-cursor
```

(paste the `.p12` password when asked)

```sh
gh secret set APPLE_SIGNING_IDENTITY --env release --repo andidev/snap-to-cursor --body andidev
```

```sh
/opt/homebrew/bin/openssl rand -base64 24 | gh secret set KEYCHAIN_PASSWORD --env release --repo andidev/snap-to-cursor
```

Save `andidev.p12` itself in your password manager (as an attached file), next to its password.
**If both copies are lost, every user has to allow Accessibility again after the next update.**

Copy the public certificate into the repository (it isn't secret; CI uses it to check that a
release was signed with this certificate), then delete the private files:

```sh
cp andidev.pem <path to the repository>/scripts/andidev.pem
```

```sh
rm andidev.key andidev.p12
```

### After switching

The first build signed with `andidev` is a new app to macOS, so allow Accessibility once more
(System Settings → Privacy & Security → Accessibility). If pasting still doesn't work, remove
SnapToCursor from that list with **−** and allow it again.

## Updater key

The app installs an update only when it is signed with the updater key, a separate key from
the certificate above. **If this key is lost, apps already installed can never update again.**
Keep it in your password manager.

Create it once, and choose a password when asked:

```sh
npx -y @tauri-apps/cli@2 signer generate -w ~/.tauri/snaptocursor-updater.key
```

Save the contents of `~/.tauri/snaptocursor-updater.key` and its password in your password
manager. Then add both GitHub secrets:

```sh
gh secret set TAURI_SIGNING_PRIVATE_KEY --env release --repo andidev/snap-to-cursor < ~/.tauri/snaptocursor-updater.key
```

```sh
gh secret set TAURI_SIGNING_PRIVATE_KEY_PASSWORD --env release --repo andidev/snap-to-cursor
```

(paste the password when asked)

The public half, `~/.tauri/snaptocursor-updater.key.pub`, goes into `plugins.updater.pubkey` in
`apps/desktop/src-tauri/tauri.conf.json`. It isn't secret.

Local release builds (`scripts/build-mac.sh`) need the key too. The script reads the key file
itself; set the password in the terminal you build from:

```sh
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD='…'
```

## Cutting a release

A release can be cut from any computer with this repository, Git and `gh` (on Windows, run
the commands in Git Bash). The apps are built and signed by the Release workflow on GitHub, not
locally; only testing the macOS app in the draft needs a Mac.

1. Set the new version in all three places: `apps/desktop/src-tauri/tauri.conf.json`,
   `apps/desktop/src-tauri/Cargo.toml` (`[package]`) and `apps/desktop/package.json`. Run
   `cargo check` once in `apps/desktop/src-tauri` so `Cargo.lock` follows.
2. In `CHANGELOG.md`, move the `Unreleased` entries under `## [X.Y.Z] - YYYY-MM-DD`.
3. Commit and merge it to `main`, then tag and push the tag. Optionally, first run a full dry
   run on `main` (Actions → **Release** → **Run workflow**): pull requests only build the Mac
   app when they change the release setup (see below), so a Mac packaging break from the last
   few days would show here rather than in the tag's build. Skipping it is safe: the tag's
   build checks the same things and deletes the draft if the Mac app fails, and a tag whose
   draft was deleted can be deleted and pushed again.

   ```sh
   git tag vX.Y.Z && git push origin vX.Y.Z
   ```

4. The **Release** workflow checks the tag against the versions, runs the tests, builds one
   app for Apple silicon and Intel, signs it with `andidev`, and creates a **draft** release
   `SnapToCursor X.Y.Z` with the updater bundle (`.app.tar.gz` + `.sig`) and `latest.json`, then adds
   `SnapToCursor_X.Y.Z_macOS.zip` (the app zipped with `ditto`, for people to download). If any
   check fails (for example the app isn't signed with the `andidev` certificate, the zipped app's
   signature doesn't verify, or the updater bundle is missing), it deletes the draft and fails.
   A second job then builds the Windows installer (`SnapToCursor_X.Y.Z_x64-setup.exe` + `.sig`,
   not code-signed) and adds it, and a `windows-x86_64` entry in `latest.json`, to the same
   draft. A third job builds the Linux AppImage (`SnapToCursor_X.Y.Z_amd64.AppImage` + `.sig`) and
   `.deb`, and adds them and a `linux-x86_64` entry in `latest.json`. The jobs run one after the other so they never race to create the draft. If the macOS
   job fails it deletes the draft, and the Windows job then makes one with only Windows in it:
   check that the draft has all three platforms before publishing. The Linux job can fail on its own without deleting the draft; if it does, re-run it or publish without Linux.
5. Test the draft (below), then publish it on GitHub. Only published releases reach the
   updater: the app reads `releases/latest/download/latest.json`.
   The repository has immutable releases on (since 2026-12-10): once published, a release's
   files and tag can't be changed or deleted, and GitHub attaches an attestation to it. Check
   the draft before publishing; a broken published release is fixed with a new version.

Pull requests that change the app or the release setup run the same workflow as a dry run:
built and signed with throwaway keys (ad hoc on the Mac, a fresh updater key), nothing
released. Dry runs never see the real keys: they build whatever dependency versions the pull
request brings, Renovate's included, and those dependencies' build scripts run with the job's
environment. The check that the app is signed with the andidev certificate runs on the tag
build, before the draft can be published. To spare GitHub's scarce macOS runners (a job
that waits too long for one is cancelled before it starts), a pull request's dry run builds the
Mac app only when the pull request changes the release setup: `release.yml`, the release
scripts, the signing certificate, `tauri.conf.json`, `Info.plist`, `Entitlements.plist` or
`build.rs`. The Test workflow still builds and tests the Mac code on every pull request. A full
dry run of all three platforms runs from `main` every Monday, and one can be started by hand
from the Actions tab.

If a macOS job is cancelled with "The job was not acquired by Runner of type hosted", GitHub
had no Mac free: re-run the failed jobs.

## The release environment

The signing secrets (`APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`,
`KEYCHAIN_PASSWORD`, `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`) live in a
GitHub environment named `release` that only `v*` tags may use. The build (`build-app.yml`, called
from `release.yml`) uses that environment for a tag and none otherwise, so pull requests, the
weekly run and manual dry runs can't read them, even from a branch in this repository. A dry run
also gets a read-only GitHub token; only a tag's build may draft the release. The tag's `release` job in
`release.yml` passes `secrets: inherit`: without it, the called workflow's environment secrets
come through empty and the Mac build fails at importing the certificate (as `v0.6.0` first did).

To set it up, in the repository's **Settings → Environments**:

1. **New environment**, named `release`.
2. Under **Deployment branches and tags**, choose **Selected branches and tags** and add a
   **tag** rule `v*` (no branches).
3. Add the six secrets to it (the `gh secret set … --env release` commands above).
4. Delete the same six from **Settings → Secrets and variables → Actions → Repository
   secrets**. Until they're gone, a dry run's job could still be given them.

