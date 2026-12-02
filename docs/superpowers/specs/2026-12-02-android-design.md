# Android support — design

## Intent

Make the phone page work in Android Chrome as well as it does on the iPhone, over the same plain
HTTP: pairing (QR code and "Ask your Mac to pair"), Photo, Video, File, every "Goes to" mode,
paste, and adding the page to the home screen. Most of it should already work; this is mostly
proving it on a real Android phone and fixing what doesn't.

## What the Moto g60 showed (Android 12, Chrome 158, 2026-12-02)

- `http://anderss-macbook-air-3.local:47800` is **refused**. Android resolves the `.local` name to
  the Mac's IPv6 link-local address first, and the phone server listens on `0.0.0.0` (IPv4
  only). The pairing QR code uses the `.local` URL first, so pairing by QR fails on Android today.
- `http://192.168.86.42:47800` loads the page and shows "Ask your Mac to pair".
- Chrome's menu item for adding a page is now **"Install and create shortcut"**, not "Add to Home
  screen" as the Android steps in the install hint say.

## Goals

1. **The phone server accepts IPv6 as well as IPv4**: it binds `[::]` with `IPV6_V6ONLY` off, so
   the `.local` URL works on Android. The MCP server stays on 127.0.0.1.
2. **The Android install steps match Chrome 158**: the menu item's exact name, and what the
   dialog that follows offers on an HTTP page, written down from the Moto.
3. **Every phone feature checked on the Moto**: pairing by `.local` URL, by IP URL and by "Ask
   your Mac to pair"; Photo, Video and File, both as answers to an agent's request and as free
   sends; Decline and Cancel; folder and paste delivery; the "Goes to" picker; reconnecting
   after the connection drops; unpairing; the home-screen shortcut.
4. **Android e2e checks**, run like the iPhone ones: `E2E_PHONE=android e2e/run.sh`. The
   orchestrator's Mac-side checks stay as they are; an Android driver replaces the XCUITest
   step, driving Chrome on the phone over USB through the DevTools protocol (`adb forward`). It
   sets the file input from fixture files, so the automated run doesn't open the camera.
5. **A real-camera pass by hand, once**: Photo and Video with the Moto's camera app, File from
   Files and Photos, paste into Cursor.

## Non-goals

- **HTTPS, the installed app (WebAPK) and the Android share sheet.** The owner dropped them on
  2026-12-02: they need a certificate installed on the phone through Settings, about 10–12 taps
  with a security warning, and a public certificate needs a relay that isn't planned.
- iOS changes. Anything found that also affects iOS gets noted, not fixed here.

## Anti-goals

- Nothing on the iPhone gets worse: the iPhone e2e suite still passes.

## Approaches considered

1. **Plain HTTP, as on the iPhone (chosen by the owner).** No setup for the person; no share
   sheet and no real app install.
2. HTTPS with the Mac's own certificate authority, installed on the phone once. Probed on
   2026-12-02 over `adb reverse` to `localhost` (a secure context): Chrome installed the page as
   a real app, and Share → app from Photos delivered a PNG, plus shared text and links. Dropped
   because the certificate install is too much for the person (see Non-goals). The name-
   constraint check was not run.
3. A public certificate through a relay. Not planned.

For approach 2, if it comes back: the probe's page, manifest (`share_target` with `files` accept
`*/*`, `title`, `text`) and findings are above; the certificate install path on Android 12 is
Settings → Security → Encryption & credentials → Install a certificate → CA certificate.

## Left to the builder

- How the Android driver is laid out (`e2e/android/`) and how `run.sh` picks it.
- Which scenarios need Android-specific waits.
- The results file, `docs/checklist-results-<date>-android.md`, in the style of the earlier ones.
