# Phone keys and encrypted phone traffic — implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Every phone pairs with its own key, everything the phone page and the computer exchange is encrypted, videos go in retried pieces, and Settings lists phones with Remove.

**Architecture:** One small crypto module on each side (Rust `phone_crypto.rs`, TypeScript `crypto.ts`) that agree byte for byte through shared test vectors. A phone registry (`phones.rs`) replaces the single shared token (`pairing.rs`). The phone server's `/api/*` middleware verifies and decrypts per-phone envelopes; uploads become a pieces protocol under `/api/uploads`. The phone page wraps every call in an envelope and sends files in 4 MiB pieces, two in flight, with retries.

**Tech Stack:** Rust (axum 0.8, RustCrypto `x25519-dalek` 2, `chacha20poly1305` 0.10, `hkdf` 0.12, `hmac` 0.12, `sha2` 0.10), TypeScript/React phone page with `@noble/ciphers` 2, `@noble/curves`, `@noble/hashes`; Vitest; cargo test; the `e2e/` suite on a real iPhone and Android.

**Spec:** `docs/superpowers/specs/2026-12-12-phone-encryption-design.md`

## Global Constraints

- Plain HTTP only; the phone page has no `crypto.subtle`. Randomness from `crypto.getRandomValues` (phone) and `rand` (computer).
- AEAD: XChaCha20-Poly1305, random 24-byte nonce, 16-byte tag. Key agreement: X25519. KDF: HKDF-SHA256. Proofs and stream MACs: HMAC-SHA256. No other primitives, no hand-written primitives.
- Phone key = `HKDF-SHA256(ikm = X25519(shared), salt = <pairing secret | old token | empty for Ask to pair>, info = "snaptocursor phone key v1" ‖ phone_pub ‖ mac_pub)`, 32 bytes.
- Time window ±120 s against the computer's clock; replayed request nonces in that window are refused.
- Pieces: 4 MiB (4 194 304 bytes) of plaintext, last one shorter; two in flight; unfinished uploads removed after 10 minutes.
- Old token accepted only to move over, for 365 days after the new version first runs; then deleted.
- Remove makes a new pairing secret; Unpair all makes a new secret and empties the phone list.
- A notification "New phone paired" names the phone for every pairing (QR, Ask to pair, moving over).
- All new user-facing text in en, sv, de, es, fr, ja, pt-BR, zh-Hans (`locales/<lang>/*.ftl`), sentence case.
- Cargo commands prefixed `export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH";`, pnpm as `npx -y pnpm@12.26.0`, long commands bounded with `perl -e 'alarm N; exec @ARGV'`.
- Commit messages end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Review Focus

1. **A phone page that was open before the update** (an iOS Home Screen app resumes, it doesn't reload) must reload into the new page and move over, not show "unpaired". Test owned by Task 5.
2. **A lost Wi-Fi mid-video and a locked screen** must continue from the next missing piece, not restart, within 10 minutes. Tests owned by Tasks 6 and 8.
3. **Two copies on one phone** (Safari and its Home Screen copy) pair as two phones and never share or clobber each other's key. Test owned by Task 7.
4. **A phone whose clock is far off** (hours, a different time zone setting) still connects. Test owned by Task 5.
5. **A removed phone opening its old saved link** (`#p=` of the old secret) gets "Ask to pair", never a silent pairing. Test owned by Task 4.

---

### Task 0: Measure an iPhone (gate)

**Files:** none in the repo (the throwaway test lives in the session scratchpad).

- [ ] **Step 1:** Start the throwaway speed test (scratchpad `speedtest/server.mjs`, port 47890) and send the owner its QR code.
- [ ] **Step 2:** The owner runs it in Safari on the iPhone. Read the `RESULT` line.
- [ ] **Step 3:** Record the figures under "Measured cost" in the spec. If "encrypt while sending" is more than 10% slower than plain, try 8 MiB pieces and three in flight in the test, and use the fastest in Task 8's constants. Commit the spec by path.

### Task 1: Rust crypto core

**Files:**
- Create: `apps/desktop/src-tauri/src/phone_crypto.rs` (register in `src/lib.rs`)
- Modify: `apps/desktop/src-tauri/Cargo.toml`
- Create: `apps/desktop/src-tauri/tests/fixtures/phone-crypto-vectors.json` (written by a test, committed)

**Interfaces — Produces:**
- `pub struct KeyPair { pub secret: [u8; 32], pub public: [u8; 32] }`, `KeyPair::generate() -> KeyPair`
- `pub fn derive_phone_key(own: &[u8; 32], their_pub: &[u8; 32], salt: &[u8], phone_pub: &[u8; 32], mac_pub: &[u8; 32]) -> Option<[u8; 32]>` (None for a low-order / all-zero shared secret)
- `pub fn proof(secret: &[u8], phone_pub: &[u8; 32]) -> [u8; 32]` and `pub fn proof_ok(secret: &[u8], phone_pub: &[u8; 32], proof: &[u8]) -> bool` (constant-time)
- `pub struct Envelope { pub v: u8, pub n: String, pub c: String }` (serde; base64url without padding), `pub fn seal(key: &[u8; 32], aad: &[u8], plain: &[u8]) -> Envelope`, `pub fn open(key: &[u8; 32], aad: &[u8], env: &Envelope) -> Option<Vec<u8>>`
- `pub fn seal_raw(key, aad, plain) -> Vec<u8>` / `open_raw(key, aad, bytes) -> Option<Vec<u8>>`: nonce ‖ ciphertext ‖ tag, for pieces
- `pub fn aad(parts: &[&str]) -> Vec<u8>`: the parts joined with `\n`
- `pub fn mac(key: &[u8; 32], msg: &[u8]) -> [u8; 32]`

- [ ] **Step 1: Write failing tests** in `phone_crypto.rs`: `seal_then_open_round_trips`; `open_refuses_other_aad` (`open(k, aad(["PUT","/api/delivery"]), &seal(k, aad(["GET","/api/delivery"]), b"x")) == None`); `open_refuses_a_flipped_bit`; `both_sides_derive_the_same_key` (two `KeyPair`s, same salt → equal keys); `all_zero_public_key_is_refused` (`derive_phone_key(&a.secret, &[0;32], …) == None`); `proof_ok_is_false_for_another_key`; `vectors_match_the_fixture` (fixed keys, salt, nonce via an internal `seal_with_nonce`, writes the JSON when `UPDATE_VECTORS=1`, else asserts equality with the committed file).
- [ ] **Step 2:** `cargo test --lib phone_crypto` → fails to compile (module missing).
- [ ] **Step 3:** Add the crates (`x25519-dalek = { version = "2", features = ["static_secrets"] }`, `chacha20poly1305 = "0.10"`, `hkdf = "0.12"`, `hmac = "0.12"`, `sha2 = "0.10"`) and implement. Run once with `UPDATE_VECTORS=1` to write the fixture.
- [ ] **Step 4:** `cargo test --lib phone_crypto` → all pass; `cargo deny check licenses` (in `apps/desktop/src-tauri`) → ok.
- [ ] **Step 5:** Commit.

### Task 2: Phone crypto, agreeing with the Rust vectors

**Files:**
- Create: `apps/phone/src/crypto.ts`
- Create: `apps/phone/test/crypto.test.ts`
- Modify: `apps/phone/package.json` (`@noble/ciphers`, `@noble/curves`, `@noble/hashes`, exact versions)

**Interfaces — Consumes:** the fixture from Task 1. **Produces** (same semantics as Task 1): `generateKeyPair(): {secret: Uint8Array; public: Uint8Array}`, `derivePhoneKey(own, theirPub, salt, phonePub, macPub): Uint8Array | null`, `proof(secret, phonePub): Uint8Array`, `seal(key, aad, plain): Envelope`, `open(key, aad, env): Uint8Array | null`, `sealRaw`, `openRaw`, `aad(parts: string[]): Uint8Array`, `mac(key, msg)`, `b64u(bytes)`, `unb64u(s)`.

- [ ] **Step 1:** Test `matches the Rust vectors`: for each vector, `derivePhoneKey`, `proof`, the fixed-nonce seal and `open` give the fixture's bytes; plus `open returns null for other aad`.
- [ ] **Step 2:** `npx -y pnpm@12.26.0 --filter @snaptocursor/phone exec vitest run test/crypto.test.ts` → fails.
- [ ] **Step 3:** Implement with `@noble/curves/ed25519` (`x25519`), `@noble/hashes` (`hkdf`, `hmac`, `sha256`), `@noble/ciphers/chacha` (`xchacha20poly1305`).
- [ ] **Step 4:** Test passes; `npx -y pnpm@12.26.0 --filter @snaptocursor/phone build` still under the size the old page was +60 KB (gzip).
- [ ] **Step 5:** Commit.

### Task 3: Phone registry, secrets and moving the old token aside

**Files:**
- Create: `apps/desktop/src-tauri/src/phones.rs`
- Modify: `src/pairing.rs` (keep `pairing_urls`, now `#p=`), `src/config.rs` (`Paths.phones_file`, `Paths.secret_file`), `src/app.rs`, `src/commands.rs`, `src/phone_server.rs` (`PhoneState.phones: Arc<Phones>` replaces `pairing`)

**Interfaces — Produces:**
- `pub struct PhoneEntry { pub id: String, pub key: [u8; 32], pub label: String, pub paired_at: SystemTime, pub moved_over: Option<SystemTime>, pub last_seen: Option<SystemTime> }`
- `pub struct Phones` with `load_or_create(dir: &Path) -> io::Result<Phones>`, `secret() -> String`, `legacy_ok(token: &str) -> bool` (false after `legacy_until`), `add(key: [u8;32], label: String, moved_over: bool) -> PhoneEntry`, `get(id) -> Option<PhoneEntry>`, `list() -> Vec<PhoneView>`, `remove(id) -> bool` (also new secret), `unpair_all()`, `touch(id)` (in memory; written at most once a minute), `revocations() -> watch::Receiver<u64>` (bumped by remove/unpair_all), `removed(id) -> bool`.
- `pub struct PhoneView { id, label, paired_at_ms: u64, moved_over_ms: Option<u64>, last_seen_ms: Option<u64> }` (serde, for Settings).
- Files: `pairing-secret` (new), `pairing-token` (old token, read once into `legacy.json` `{token, until}` then deleted), `phones.json`; all written atomically, 0600 on Unix, as `pairing.rs`'s `persist` does today.
- `pairing_urls(host, ip, port, secret) -> Vec<String>` gives `http://<host>.local:<port>/#p=<secret>` and the IP form.

- [ ] **Step 1:** Tests: `first_run_after_update_keeps_the_old_token_for_a_year` (dir with only `pairing-token` = "old" → `legacy_ok("old")`, `secret() != "old"`, `pairing-token` gone, `legacy.json` until ≈ now + 365 d); `legacy_token_expires` (until in the past → false); `remove_makes_a_new_secret_and_bumps_revocations`; `unpair_all_empties_and_rotates`; `files_are_owner_only` (unix); `phones_survive_a_restart`; `pairing_urls_put_the_secret_after_the_hash`.
- [ ] **Step 2:** Run → fail.
- [ ] **Step 3:** Implement; switch `PhoneState`, `SettingsState`, `get_status` (pairing URLs from `secret()`), `revoke_pairing` (→ `unpair_all`) and the debug hooks to `Phones`. `/api/*` still uses the old token check for now, from `legacy_ok`, so the build stays green until Task 5.
- [ ] **Step 4:** `cargo test` (whole crate) passes.
- [ ] **Step 5:** Commit.

### Task 4: Pairing endpoints and the notification

**Files:** Modify `src/phone_server.rs`, `src/pair_requests.rs`, `src/app.rs`, `src/notify.rs` callers, `locales/*/app.ftl` (or the file holding desktop notification strings); Test: `tests/phone_pairing.rs`

**Interfaces:**
- `POST /pair/key` body `{phone_pub, proof, label?}` (base64url) → 200 `{phone_id, mac_pub, time_ms}`; 401 `{time_ms}` when the proof matches neither the secret nor a valid old token. Salt = the secret or old token that matched. `moved_over` = matched the old token.
- `POST /pair` body `{phone_pub}` (Ask to pair; one-request rule of #6 unchanged); poll `allowed` → `{status, phone_id, mac_pub, time_ms}`, salt empty. `PairRequests::create(device, peer, phone_pub: [u8;32])`.
- `PhoneState.on_phone_paired: Arc<dyn Fn(&str /*label*/) + Send + Sync>`; app wires it to `Notifier::notify(t("notify-phone-paired-title"), t("notify-phone-paired-body", label))`. Copy: title "New phone paired", body "{ $label } can now send to this { $computer }. Not you? Remove it in Settings."

- [ ] **Step 1:** Tests: `qr_pairing_gives_a_key_both_sides_agree_on` (test client derives with Task 1's functions and opens a sealed `GET /api/state` answer after Task 5 lands — for now asserts `phones.get(id)` holds the same key); `wrong_proof_is_401_with_the_time`; `old_token_pairs_and_is_marked_moved_over`; `old_token_after_a_year_is_401`; `ask_to_pair_answer_carries_mac_pub_not_a_token`; `every_pairing_notifies_once`; Review Focus 5 — `a_removed_phone_cannot_pair_again_with_the_old_secret` (pair, remove, `POST /pair/key` with a proof from the old secret → 401).
- [ ] **Step 2:** Run → fail.
- [ ] **Step 3:** Implement. Labels come from `device_label(User-Agent)`; a page that says it runs from the Home Screen sends `label: "home-screen"`, and the label becomes "iPhone · Home Screen".
- [ ] **Step 4:** `cargo test --test phone_pairing --lib` passes.
- [ ] **Step 5:** Commit.

### Task 5: Per-phone auth, envelopes, events and the old-page bridge

**Files:** Create `src/phone_auth.rs`; modify `src/phone_server.rs` (`require_token` → `require_phone`), `tests/phone_auth.rs`, `tests/phone_requests.rs`, `tests/phone_liveness.rs`; Create `tests/support/phone_client.rs` (a test client that pairs and seals).

**Interfaces — Produces:**
- Request headers: `X-Phone: <id>`, `X-Seal: <b64u(seal(key, aad([method, path, time_ms, nonce]), body))>` for bodies, or for GETs `X-Seal` over an empty body; `time_ms` and `nonce` travel as `X-Time`, `X-Nonce`.
- Responses to sealed requests: body `Envelope` JSON over `aad(["resp", method, path, nonce])`.
- `GET /api/events?phone=<id>&time=<ms>&nonce=<b64u>&mac=<b64u(mac(key, aad(["events", id, time, nonce])))>`; every SSE `data:` is an `Envelope` over `aad(["event", <event name>])`; the stream's first event is `time` `{time_ms}`.
- `pub struct Replay` (bounded `HashSet` of nonces with expiry, cap 4096) in `phone_auth.rs`.
- Refusals: 401 `{reason: "unknown_phone" | "bad_seal", time_ms}` (unknown or removed phone, bad MAC), 400 `{reason: "stale_time", time_ms}` (outside ±120 s), 409 `{reason: "replayed"}`.
- Old-page bridge: `/api/events?t=<old token>` while `legacy_ok` → a stream with only the `build` event (and pings); every other `/api/*` with the old token → 401.

- [ ] **Step 1:** Tests: `sealed_get_state_round_trips`; `unknown_phone_is_401`; `removed_phone_is_401_and_its_stream_ends`; `stale_time_is_400_with_the_computer_time`; `replayed_nonce_is_409`; `body_moved_to_another_route_fails` (seal for `/api/delivery` replayed to `/api/requests/x/decline` → 401); `events_url_with_a_bad_mac_is_401`; `event_data_is_sealed`; Review Focus 1 — `old_token_stream_carries_only_the_build_event`; Review Focus 4 — `phone_clock_hours_off_still_connects` (client takes `time_ms` from the 400/401 body and retries once → 200); `the_shared_token_no_longer_opens_the_api`.
- [ ] **Step 2:** Run → fail.
- [ ] **Step 3:** Implement `require_phone` (decrypt request body into the extension the handlers read, seal the response), port `state_route`, `events`, `decline`, `get_delivery`, `put_delivery`; presence and `phones.touch` on every verified request; `last_seen`.
- [ ] **Step 4:** All phone integration suites pass (`cargo test --test phone_auth --test phone_requests --test phone_liveness --test phone_pairing --test phone_captures`; `phone_captures` may be temporarily `#[ignore]`d until Task 6 — say so in the commit).
- [ ] **Step 5:** Commit.

### Task 6: Uploads in pieces on the computer

**Files:** Create `src/phone_uploads.rs`; modify `src/phone_server.rs` (routes; split `free_capture` into `deliver_free(&state, record) -> Response` and `capture` into `answer_request(&state, id, record) -> Response`, both keeping today's behaviour), `src/store.rs` (`Store::adopt_file(meta: SaveMeta, part: &Path) -> Result<CaptureRecord, StoreError>`: same naming, sidecar and quarantine as `save_stream`, renaming instead of copying), `tests/phone_captures.rs`.

**Interfaces — Produces:**
- `POST /api/uploads` sealed `{name, type, size, request_id?}` → `{upload_id, piece_bytes: 4194304}`; 413 over the cap; 404/409 for a gone or answered request (`queue.lookup`, as today).
- `PUT /api/uploads/{id}/{n}` body = `seal_raw(key, aad(["piece", id, n, last ? "1" : "0"]), bytes)` → 204; writes at offset `n * 4194304` in `<captures>/<upload_id>.part`; refuses a piece past `size`, a wrong length for a non-last piece, or a bad seal (400).
- `GET /api/uploads/{id}` → sealed `{received: [n…], size}`.
- `POST /api/uploads/{id}/finish` → today's response for the route it replaces (free capture: `FreeCaptureResponse`; request: `{ok: true}`); 409 when pieces are missing (`{missing: [n…]}`).
- `DELETE /api/uploads/{id}` → removes the `.part`.
- Sweeper: an upload untouched for 10 minutes is removed (checked every minute; `UPLOAD_IDLE = 600 s`).
- The debug `capture-stall` gate applies to `PUT` pieces.
- Remove the multipart routes `/api/captures` and `/api/requests/{id}/capture`.

- [ ] **Step 1:** Tests: `pieces_in_any_order_make_the_file`; `a_piece_sent_twice_is_harmless`; `finish_with_a_missing_piece_is_409_with_the_list`; `status_lists_received_pieces` (Review Focus 2, server side); `an_idle_upload_is_swept_after_ten_minutes` (sweeper with an injected short idle); `over_the_cap_is_413_before_any_piece`; `answering_a_gone_request_is_refused_at_create`; `cancel_removes_the_part_file`; plus today's delivery assertions from `phone_captures.rs` ported to pieces.
- [ ] **Step 2:** Run → fail.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** All phone integration suites pass, none ignored.
- [ ] **Step 5:** Commit.

### Task 7: Phone page — pairing, keys and sealed calls

**Files:** Create `apps/phone/src/session.ts` (key storage, pairing, moving over, clock offset), modify `apps/phone/src/api.ts`, `apps/phone/src/PairPanel.tsx`, `apps/phone/src/App.tsx`; tests in `apps/phone/test/session.test.ts`, `apps/phone/test/api.test.ts`.

**Interfaces — Produces:**
- Storage key `snaptocursor.phone` → `{id, key, secretKey, publicKey}` (base64url); the old `STORAGE_KEY` and `REPLACED_KEY` entries are deleted after moving over.
- `session.pairFromUrl(): Promise<"paired" | "none">` (reads `#p=` or old `?t=`, pairs or moves over, then `history.replaceState` drops it; keeps `#p=` while this copy is unpaired so Add to Home Screen carries it); `session.askToPair()` / `awaitPairAnswer()` now carry `phone_pub`; `session.computerTime(): number` (offset from the last `time_ms`); `sealedFetch(method, path, body?): Promise<Response-like {status, json()}>` (retries once after a 400 `stale_time` or 401 with `time_ms`; after a network error retries after 1, 2 and 5 s, each freshly sealed, then throws `ApiError({network: true})`; never retries a 401 `unknown_phone`); `connectEvents` opens the MAC'd URL and opens each event.
- Home Screen: `navigator.standalone || matchMedia("(display-mode: standalone)")` → label `home-screen`.

- [ ] **Step 1:** Tests (jsdom, fetch mocked against a fake computer built from `crypto.ts`): `scanning_pairs_and_removes_the_secret_from_the_url`; `old_token_moves_over_and_is_forgotten`; Review Focus 3 — `two_storages_pair_as_two_phones` (two fresh `localStorage`s, same `#p=` → two different ids); `stale_time_retries_once_with_the_computer_time`; `events_are_opened_and_bad_ones_ignored`; `401_unknown_phone_shows_unpaired`.
- [ ] **Step 2:** Run → fail.
- [ ] **Step 3:** Implement; the page never sends the token or the secret in any request.
- [ ] **Step 4:** `npx -y pnpm@12.26.0 --filter @snaptocursor/phone test` and `typecheck` pass.
- [ ] **Step 5:** Commit.

### Task 8: Phone page — uploads in pieces with retries

**Files:** Create `apps/phone/src/uploads.ts`; modify `apps/phone/src/api.ts` (`uploadCapture`, `uploadFreeCapture` keep their signatures and progress callback), the capture card component that shows sending state, `locales/*/phone.ftl`; tests `apps/phone/test/uploads.test.ts`.

**Interfaces:**
- `PIECE_BYTES = 4194304`, `IN_FLIGHT = 2` (or Task 0's figures), retry delays `[1000, 2000, 5000]` then every 5000 ms, give up after 10 minutes without progress.
- New state `waiting` passed to the card: strings `phone-sending-waiting` = "Waiting for the network…", `phone-sending-waiting-detail` = "{ $pct }% is already on your { $computer }. Sending continues on its own.", `phone-sending-expired` = "Couldn't finish sending", `phone-sending-expired-detail` = "Your { $computer } was out of reach for more than 10 minutes.", `phone-send-again` = "Send again".
- On `visibilitychange` to visible, a `waiting` upload asks `GET /api/uploads/{id}` and continues from the missing pieces.

- [ ] **Step 1:** Tests: `sends_pieces_two_at_a_time_and_finishes`; `a_failed_piece_is_retried_after_1_2_5_seconds` (fake timers); Review Focus 2 — `after_a_drop_it_continues_from_the_missing_pieces`; `after_ten_minutes_it_offers_send_again`; `cancel_deletes_the_upload`; `progress_counts_confirmed_pieces`.
- [ ] **Step 2:** Run → fail.
- [ ] **Step 3:** Implement; add the strings in all eight languages.
- [ ] **Step 4:** Phone tests and typecheck pass.
- [ ] **Step 5:** Commit.

### Task 9: Settings — the Phones list

**Files:** modify `src/commands.rs` (`list_phones() -> Vec<PhoneView>`, `remove_phone(id: String) -> Result<(), String>`; `revoke_pairing` keeps its name for Unpair all), `src/app.rs` (register), `apps/settings/src/App.tsx` (Phones list under the QR code), `locales/*/settings.ftl`; tests in `src/commands.rs` tests and `apps/settings/test/`.

**Interfaces:** Strings: `settings-phones` = "Phones", `settings-phone-paired` = "Paired { $date }", `settings-phone-moved-over` = "moved over { $date }", `settings-phone-seen` = "seen { $when }", `settings-phone-remove` = "Remove", `settings-unpair-all` = "Unpair all…", `settings-remove-note` = "Removing a phone makes a new QR code. Your other phones keep working." Layout as the spec's mock (name, dates, Remove per row; note and Unpair all below). The list refreshes with the existing status poll.

- [ ] **Step 1:** Tests: Rust `remove_phone_removes_and_rotates_the_secret`; Settings `lists_phones_and_removes_one` (mocked `invoke`); `the_qr_code_changes_after_remove`.
- [ ] **Step 2:** Run → fail.
- [ ] **Step 3:** Implement with the existing `MacButton` and row styles; strings in all eight languages.
- [ ] **Step 4:** `cargo test --lib commands`, Settings `test` and `typecheck` pass.
- [ ] **Step 5:** Commit.

### Task 10: e2e, debug hooks, SECURITY.md and the real phones

**Files:** modify `src/debug_hooks.rs` (add `GET/PUT /debug/delivery`, `GET /debug/state`, `POST /debug/decline/{id}` mirroring the old API calls the orchestrator made), `e2e/mac/orchestrator.mjs` (pairing URL `#p=` from `pairing-secret`; API calls → debug hooks), `e2e/README.md`, `SECURITY.md`, `docs/release.md` if it mentions the token file.

- [ ] **Step 1:** Update the orchestrator and hooks; `e2e/run.sh` on the iPhone (Chrome and Safari) and Android: every scenario passes, plus a new `move-over` scenario (pair the old way on the previous build, update, phone continues without scanning) run by hand once and recorded in the PR.
- [ ] **Step 2:** On the iPhone, check Add to Home Screen carries pairing (`#p=` kept); if not, confirm the Home Screen copy offers Ask to pair, and note it in the spec.
- [ ] **Step 3:** SECURITY.md per the spec's wording; `cargo test`, phone and Settings tests, clippy on touched files, zizmor/actionlint untouched.
- [ ] **Step 4:** Commit; open the PR.
