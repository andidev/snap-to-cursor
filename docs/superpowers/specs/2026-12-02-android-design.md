# Android support — design

## Intent

Make the phone page work as well in Android Chrome as it does on the iPhone: pairing, Photo,
Video, File, every "Goes to" mode, and installing the page as an app. On Android, add the one
thing iOS can't have: **SnapToCursor in the share sheet**, so a screenshot, a downloaded PDF or a
photo in Google Photos is sent to the Mac with Share → SnapToCursor.

The share sheet needs Chrome to install the page as a real app (a WebAPK), and Chrome only
installs pages served over HTTPS. Today the phone reaches the Mac over
`http://<name>.local:47800`. So the Mac also has to serve HTTPS with a certificate the phone
trusts.

## What the Moto g60 showed (Android 12, Chrome 158, 2026-12-02)

- `http://anderss-macbook-air-3.local:47800` is **refused**. Android resolves the `.local` name
  to the Mac's IPv6 link-local address first, and the phone server listens on `0.0.0.0` (IPv4
  only). The first pairing URL, the `.local` one, never works on Android today.
- `http://192.168.86.42:47800` loads the page and shows "Ask your Mac to pair".

## Goals

1. **The servers accept IPv6 and IPv4.** The phone listener binds `[::]` dual-stack, so `.local`
   works on Android (and on any phone whose resolver prefers IPv6).
2. **The Mac serves HTTPS** on a second port, 47802, with the same router as 47800. HTTP on 47800
   stays as it is, so pairing a fresh phone needs no setup.
3. **A local certificate authority (CA) of the Mac's own.** On first start the Mac creates a CA
   and a server certificate signed by it, kept in the data folder. The phone installs the CA
   once; from then on every certificate this Mac issues is trusted.
4. **A guided setup on Android.** The HTTP page on Android shows a "Share from any app" pill
   whose sheet walks through: download the certificate, install it in Android Settings, open the
   secure page. The sheet checks on its own when the certificate is trusted.
5. **Installing the app on HTTPS.** On the HTTPS page, Android's install hint offers a one-tap
   **Install** (Chrome's `beforeinstallprompt`); the step-by-step sheet stays as a fallback.
6. **Share target.** The manifest declares a `share_target` that accepts any files. Shared files
   are sent to the Mac one after another, to the current "Goes to", with the same progress and
   result lines as the File button.
7. **Android end-to-end checks** that drive the real page in Chrome on the Moto over USB, with
   the same Mac-side checks as the iPhone suite, plus a real-camera pass done once by hand.

## Non-goals

- A publicly trusted certificate (a domain plus a relay). That's the later "relay" project.
- HTTPS for iOS. The iPhone keeps using HTTP; nothing on iOS changes.
- Sharing text or links (a share with no file shows "Only files can be sent").
- Showing or checking certificate fingerprints. The certificate is fetched over the LAN once,
  the same trust the pairing token already relies on.
- Pairing QR codes and Mac Settings URLs stay HTTP.

## Anti-goals

- The Mac's CA must not be able to vouch for any public website. If the CA key leaked, it must
  not let anyone impersonate a bank to the phone.
- Nothing about pairing or sending gets slower or needs more steps for someone who never
  sets up sharing.
- An expired or out-of-date certificate must never leave an installed app unable to reach the
  Mac without the owner knowing why.

## Approaches considered

1. **The Mac's own CA, installed on the phone once (chosen by the owner).** No infrastructure,
   works offline, and the CA is limited to local names and private addresses. Costs one setup
   trip through Android Settings.
2. A public certificate through a domain and a relay. Nothing to install on the phone, but it
   needs a domain, certificate issuing and a service to run. Left for the relay project.
3. HTTP only. No share sheet and no real app install on Android.

## The design

### Listeners

- 47800 HTTP and 47802 HTTPS both bind `[::]` with `IPV6_V6ONLY` off, so each accepts IPv4 and
  IPv6. The MCP server stays on 127.0.0.1:47801.
- `settings.json` gets a `phone_tls` port next to `phone` and `mcp`, default 47802, so e2e and a
  second instance can move it like the other ports.
- TLS uses rustls. The certificate is picked per handshake by a resolver, so a new server
  certificate takes effect without restarting the listener.

### Certificates

Kept in `<data folder>/tls/`, private keys at mode 0600:

- **CA**: ECDSA P-256, valid 10 years, common name `SnapToCursor on <ComputerName>`. It has
  **name constraints**: it may only vouch for DNS names under `local` and for the private
  address ranges 10/8, 172.16/12, 192.168/16, 169.254/16, fc00::/7 and fe80::/10. This covers
  the anti-goal.
- **Server certificate**: ECDSA P-256, valid 397 days, signed by the CA. Names:
  `<LocalHostName>.local` and the current LAN IPv4 address.
- The Mac reissues the server certificate (never the CA) when it is within 30 days of expiring,
  or when the LocalHostName or the LAN address no longer matches it. It checks at start and
  then at most every 30 seconds, on a handshake.
- The CA is served at `GET /snaptocursor-ca.crt` on both ports, no token needed (a certificate is
  public), as `application/x-x509-ca-cert`, named `SnapToCursor-<LocalHostName>.crt`.

### Setting up sharing (phone, HTTP, Android only)

A pill like the install hint, "Share from any app", shown on Android while the page is on HTTP.
Its sheet:

1. **Download the certificate** (a button that downloads `/snaptocursor-ca.crt`).
2. **Install it**: "Open Settings → Security → More security settings → Encryption &
   credentials → Install a certificate → CA certificate, then pick the file you just
   downloaded." The exact menu names are checked on the Moto and written as Android 12+ shows
   them. Android asks for the screen lock; that's expected.
3. **Open the secure page**: a button to `https://<same host>:47802/?t=<token>`. It is
   disabled, reading "Waiting for the certificate…", until a background probe
   (`fetch(httpsUrl, { mode: "no-cors" })` every 2 s while the sheet is open) succeeds. A TLS
   error rejects; a trusted certificate resolves.

The token goes along in the link because the HTTPS page is a separate origin with its own
storage. Once the probe succeeds on a later visit to the HTTP page, the pill reads "Open the
secure page" and goes straight there.

### Installing and sharing (phone, HTTPS)

- The manifest gets `id: "/"`, `start_url: "/"` and:

  ```json
  "share_target": {
    "action": "/share", "method": "POST", "enctype": "multipart/form-data",
    "params": { "title": "title", "text": "text", "files": [{ "name": "files", "accept": ["*/*"] }] }
  }
  ```

- A service worker, `/sw.js`, registered on secure pages only. It answers only `POST /share`: it
  puts the shared files in Cache Storage under a fresh id and redirects (303) to
  `/?shared=<id>`. Every other request goes to the network untouched; nothing is cached for
  offline use.
- The page sees `?shared=<id>`, takes the files from the cache, removes the entry and the query,
  and sends each file through the existing free-capture path (kind by MIME type: photo, video or
  file). Files send one at a time, with progress and the existing result line. A share with no
  files shows "Only files can be sent". A share when the phone isn't paired keeps the files and
  sends them after pairing.
- The install hint on HTTPS: if Chrome fired `beforeinstallprompt`, the pill's button is
  **Install** and calls `prompt()`. Otherwise it shows the steps as today.

### The Mac side

No new routes except `/snaptocursor-ca.crt`. Shared files arrive as ordinary free captures, so
delivery, naming, quarantine and paste are unchanged.

### Testing

- Rust unit tests: CA has the name constraints; the server certificate verifies against the CA
  with rustls for `<name>.local` and the IP; reissue on a changed name or IP and near expiry;
  key files are 0600; a dual-stack listener answers on `::1` and `127.0.0.1`.
- Phone unit tests (Vitest): the setup sheet's probe states, the shared-files handoff, the
  Install button.
- **Android e2e** (`e2e/android/`): a Node runner that drives Chrome on the phone through the
  DevTools protocol over `adb forward` and reuses the iPhone orchestrator's Mac-side checks:
  pair, photo, video, file, decline, freefolder, freepaste, picker, unpair, plus **share** (an
  `adb` SEND intent to the installed app with a fixture file). Photo and video set the file
  input from fixtures, so the camera app is not opened in the automated run.
- **By hand on the Moto, once**: the certificate install (the owner enters the screen lock),
  Install, a real camera photo and video, and Share → SnapToCursor from Files and Photos.

## Risks to check first

1. **Will Chrome mint a WebAPK for a `.local` origin with a user-installed CA, and will
   `share_target` work there?** The first task checks this with `adb reverse` to
   `http://localhost` (a secure context with no certificate) and then over HTTPS. If Chrome
   won't install it as a WebAPK, the share sheet can't work this way and we come back to this
   design.
2. **Does Chrome on Android honour name constraints on a user CA?** If it rejects the
   constrained CA, the fallback is an unconstrained CA, but that weakens the anti-goal and
   comes back to the owner first.

## Left to the builder

- Crates (`rcgen` for certificates, `tokio-rustls`/`rustls` for TLS, `socket2` for dual-stack
  binding are the expected picks).
- Exact copy of the sheets and pills, within the tone of the existing install hint.
- How the Android e2e runner is split between `e2e/android/` and the shared orchestrator.
