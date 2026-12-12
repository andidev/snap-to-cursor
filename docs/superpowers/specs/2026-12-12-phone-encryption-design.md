# Phone keys and encrypted phone traffic — design

Date: 2026-12-12. Owner-approved direction: "full design" (each phone gets its own key, everything
the phone and the computer exchange is encrypted, videos go in pieces, Settings lists phones with
Remove).

## Why

The phone page is served over plain HTTP on the local network (SECURITY.md, "Traffic on your
network isn't encrypted"). Today one shared pairing token rides on every request
(`Authorization: Bearer`, or `?t=` for the event stream and in the page URL). Anyone who can read
the Wi-Fi traffic (on WPA2 home Wi-Fi, anyone with the Wi-Fi password) captures that token once
and can then act as the owner's phone for good: send captures that paste into the focused app,
read the agent's requests, change delivery settings. They can also see every photo and video.

There is also one token for all phones, so a lost phone can only be removed by re-pairing every
phone (**Unpair phone…**).

## Goals

1. A listener on the network learns nothing that lets them act as a phone: no secret crosses the
   network after pairing, and the pairing itself doesn't expose one.
2. A listener can't read captures, agent requests, decline reasons or settings: everything after
   pairing is encrypted.
3. Each phone has its own key. Settings lists the paired phones and removes one at a time.
4. Phones paired before the update move over by themselves, without scanning again.
5. Uploads are no slower than today on a normal phone (measured, below).

## Non-goals

- Protection against an **active** attacker on the network (one who can change traffic). The page's
  own code still arrives over HTTP, so such an attacker can swap it. SECURITY.md says so plainly.
- HTTPS, certificates, a domain or a server run by us.
- A native phone app.
- Resuming an interrupted upload (the pieces make it possible later; not built now).

## Anti-goals (would make this a failure even if it works)

- A pairing or upgrade step the owner notices, other than the new Phones list.
- Any slowdown of uploads that people can feel on a normal phone.
- A phone locked out by the change (old bookmark, home-screen install, browser without some API).
- Hand-rolled cryptography primitives. Only audited libraries; our code only combines them.

## Measured cost

**The first build step measures an iPhone** (the same throwaway test). If Safari makes sending
noticeably slower, the piece size and the number in flight are tuned first; encryption of uploads
stays (the owner chose privacy). *(My call.)*

A throwaway test on the owner's Android phone (Chrome, plain HTTP, 2026-12-12), 200 MB:
sent as today 21.2 s (Wi-Fi ≈ 9.5 MB/s); encryption alone 1.6 s (≈ 120 MB/s, `@noble/ciphers`
ChaCha20-Poly1305); encrypt first then send 25.5 s (+20%); encrypt while sending in 4 MB pieces,
two in flight, 21.1 s (no measurable cost). The page confirmed `isSecureContext: false` and no
`crypto.subtle`, so WebCrypto is unavailable and a JavaScript library is required. No iPhone
figure yet; the build plan measures one.

## Approaches considered

1. **Prove only.** Phones sign each request with their key; the token never crosses the network.
   Stops take-over; captures and agent requests stay readable. Smallest change, no upload cost.
2. **Prove and encrypt everything (picked).** Also hides captures, agent requests and settings.
   About three times the work. The measured upload cost is nil when sent in pieces.
3. **Real HTTPS** through a domain and per-computer certificates. Full protection, including against
   active attackers, but needs a server, DNS and certificate renewal run by us. Rejected for now.

The owner picked 2: a screenshot often holds what you least want seen.

## The design

### Cryptography (all from audited libraries)

- Phone: `@noble/curves` (X25519), `@noble/hashes` (SHA-256, HKDF, HMAC), `@noble/ciphers`
  (XChaCha20-Poly1305). Randomness from `crypto.getRandomValues`, which works on HTTP pages.
- Computer: RustCrypto `x25519-dalek`, `chacha20poly1305` (XChaCha20Poly1305), `hkdf`, `hmac`,
  `sha2` (licenses already allowed by `deny.toml`).
- XChaCha20-Poly1305 everywhere, with random 24-byte nonces (safe to pick at random).
- Every encrypted message binds what it's for as associated data (method, path, upload id and piece
  number, time), so a message can't be moved to another request.

### Secrets on the computer

- **Pairing secret**: a **new** random secret, made when the new version first runs (the old token
  has crossed the network in clear text, so it can't become the QR secret). It is never sent over
  the network by a new phone page: it rides in the URL's `#` part, which browsers don't send.
- **Old token**: the existing `pairing-token` value, kept apart and accepted only to move existing
  phones over (below), for one year, then deleted.
- **Phones**: a new `phones.json` beside it, owner-only (0600 on Unix, as the token file): per phone
  an id, its 32-byte key, a label ("iPhone · Safari"), when it was paired and last seen.
- **Unpair all** (today's **Unpair phone…**) makes a new pairing secret and empties `phones.json`.
  **Remove** deletes one entry **and makes a new pairing secret** (owner's decision): the removed
  phone's saved link, its Home Screen copy and any synced browser history hold the old secret, so it
  can't silently pair again. Other phones keep working (they have their own keys); only a device not
  yet paired needs the new QR code. Either ends that phone's open event streams at once (as the
  revocation counter does today).
- **A notification when a phone pairs** ("New phone paired: iPhone · Safari"), by QR, by "Ask to
  pair" or by moving over, so a pairing the owner didn't do is visible at once (owner's decision).

### Pairing a phone

**By QR code.** The QR link becomes `http://<name>.local:47800/#p=<pairing secret>` (and the IP
form). The page:
1. makes an X25519 key pair and keeps it in local storage;
2. `POST /pair/key` with its public key and `HMAC(secret, public key)` as proof;
3. gets the computer's fresh X25519 public key and a phone id back;
4. both sides derive the phone key: `HKDF-SHA256(X25519 shared secret, salt = pairing secret,
   info = "snaptocursor phone key v1" + both public keys)`.
A listener sees two public keys and a proof; without the secret or a private key they can't derive
the key, and replaying the proof gets them a key they can't compute.

**By "Ask to pair".** Same exchange, without the secret: the phone sends its public key with
`POST /pair`; once the owner allows the code in Settings, the poll answer carries the computer's
public key and the phone id instead of the token. (The 4-digit code shown on both sides stays the
owner's check that it's their phone.)

**One-request rule** and the denial wait from #6 stay as they are.

### Moving existing phones over (legacy token)

A phone that holds an old token (in storage or `?t=` in its URL) runs the same exchange with
`HMAC(old token, public key)` as proof, then drops the token from storage and its URL. The old token
is accepted **only** for this exchange, never for the API, and only for **one year** after the
update first runs (then it's forgotten and those phones scan again). Each moved-over phone appears in
the Phones list, so an unexpected one is visible and removable. *(Owner's decision: one year, so rarely used phones still move over.)*

**Old pages already open when the computer updates** (a tab, or an iOS Home Screen app that resumes
rather than reloads) still run the old code, which uses the old token on `/api/events`. For that
year, the old token on `/api/events` gets a stream carrying only the `build` event (the page's
version, nothing private), so the old page reloads itself into the new one and moves over. Every
other `/api/*` call refuses the old token. *(Builder check; my call.)*

### Every request after pairing

- Each request names its phone (`X-Phone: <id>`, or `?phone=` for the event stream) and carries a
  time and a random request nonce inside its authenticated part.
- **Time**: the `/pair/key` answer, every 400/401 answer and the event stream's first message tell
  the phone the computer's clock (the clock isn't a secret); the phone sends the computer's time.
  The event-stream URL also carries a request nonce, so a listener can't replay it. The computer refuses times more than 2 minutes off and request nonces it has
  seen in that window (a bounded set), so a captured request can't be replayed.
- **JSON calls** (`/api/state`, `/api/delivery`, decline): request and response bodies are
  encrypted envelopes `{v, n, c}` (version, nonce, ciphertext).
- **Event stream** (`/api/events`): EventSource can't send headers, so the URL carries the phone id,
  a time and an HMAC over them with the phone key; every event's data is an encrypted envelope.
- A request without a valid phone, MAC or envelope gets 401 (unknown or removed phone) or 400.
- `/api/*` no longer accepts the shared token at all.

### Uploads in pieces

Replaces the multipart upload for both a free capture and a reply to an agent's request:
1. `POST /api/uploads` (encrypted JSON: file name, type, size, and the request id when replying)
   → an upload id; the computer refuses files over the upload cap here.
2. `PUT /api/uploads/{id}/{n}`: piece `n`, 4 MiB of file (the last one shorter), encrypted with
   associated data (upload id, `n`, last-piece flag). Two pieces in flight; the computer writes each
   at its offset in the `.part` file, so order doesn't matter.
3. `POST /api/uploads/{id}/finish` → the same delivery result as today (paste, copy, saved).
4. Cancel: `DELETE /api/uploads/{id}` removes the `.part` file (today's cancel behaviour).
Progress is pieces confirmed. An upload left unfinished for 10 minutes is removed.

### When the network fails

Today the event stream already reconnects (1 s, 2 s, then every 5 s) and treats silence as a drop;
uploads have no retry (one XHR for the whole file). With pieces:

| Problem | Behaviour |
|---|---|
| Short Wi-Fi drop mid-upload | Only the piece in flight is resent: after 1 s, 2 s, 5 s, then every 5 s. Received pieces stay. |
| Longer drop (router restart, other room), computer asleep | The card shows "Waiting for the network…" and the upload continues by itself when the computer answers again, within the 10 minutes the computer keeps the `.part` file. After that the page says so and offers to send again. |
| Screen locked or app switched (iOS pauses the page) | On return, continue from the next piece the computer is missing (`GET /api/uploads/{id}` lists the received pieces), within the 10 minutes. |
| Computer's IP changes | Reached by its `.local` name as today; pieces continue. |
| A piece arrives twice | Written at the same offset again; harmless. |
| Clocks disagree | The phone uses the computer's clock from the stream; a request refused for its time re-reads the clock and retries once. |
| JSON calls (settings, decline) | A few retries with backoff, each freshly encrypted, then reported. |
| Phone removed / Unpair all (401) | Never retried: "This phone isn't paired", as today. |

Out of scope: resuming after the page is closed (the file would have to be picked again) or after
the 10 minutes.

### Settings: the Phones list

In Settings' phone section, under the QR code:

```
Phones
  iPhone · Safari        paired 12 Dec · seen now          [Remove]
  Android · Chrome       paired 12 Dec · seen 2 h ago      [Remove]
[Unpair all…]
```

Remove asks nothing; afterwards the QR code is new (the removed phone can't pair again with its old link). Unpair all keeps today's confirmation. All eight
languages get the new strings (machine translations, as the rest).

### Phone page

- Reads `#p=` (or a legacy `?t=`) on load, pairs or moves over, then rewrites its URL to drop it.
- Keeps `phone id`, the phone key and its key pair in local storage.
- **Home-screen install**: today the token in the URL carries pairing to the installed copy (it has
  its own storage). The new page keeps `#p=<secret>` in the URL while unpaired-from-this-copy so
  "Add to Home Screen" carries it; the installed copy then pairs as its own phone (a second entry,
  "iPhone · Home Screen"). **Must be checked on a real iPhone**: if Safari drops the `#` part on
  install, the installed copy offers "Ask to pair" instead (works, one extra step).

### SECURITY.md

"Traffic on your network isn't encrypted" becomes: everything is encrypted and each phone has its
own key, which protects against anyone listening on the network; someone who can change traffic on
your network (not just read it) could still swap the page, so use trusted networks. The Phones list
and Remove are described under pairing.

## Constraints

- Plain HTTP only; no `crypto.subtle`. No new network services.
- Windows, Linux and macOS share the server code; nothing platform-specific is expected, but the
  Windows and Linux builds must be checked on real machines.
- Keep the iPhone/Android end-to-end suite (`e2e/`) passing; its pairing and upload steps change.
- Debug hooks (`/debug/*`) keep working for e2e.

## Left to the builder

- Exact envelope encoding (base64url JSON is fine), header names, error bodies.
- Where the phone key code lives in the phone page (a small `crypto.ts` module is expected).
- How the computer keeps last-seen times without rewriting `phones.json` on every request.
- The bounded nonce set's size.
- Tests: unit tests on both sides with shared test vectors (same keys, same envelope, both
  languages agree), server integration tests per route, and the e2e suite on a real phone.
