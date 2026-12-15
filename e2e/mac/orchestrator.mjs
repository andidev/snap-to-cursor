#!/usr/bin/env node
// Mac side of the phone end-to-end checks. Talks to the running (debug) SnapToCursor only via
// MCP (http://127.0.0.1:47801/mcp) and the debug-only loopback hooks (/debug/*); the phone API
// (/api/*) answers only sealed requests from a paired phone, so the Mac side never calls it.
// Runs each scenario's phone side on the iPhone as an XCUITest with
// `xcodebuild test-without-building`, or with E2E_PHONE=android on an Android phone over USB
// with e2e/android/driver.mjs (Chrome driven through the DevTools protocol).
//
// Built-ins only (fetch, child_process, fs): runs on Node 22 and 24 without installing anything.
// The pairing secret is never printed: every line that leaves this process goes through redact().
//
//   node e2e/mac/orchestrator.mjs [build] [smoke] [pair] [photo] [decline] [cancel] [video] [liveness]
//                                 [freefolder] [latest] [freepaste] [picker] [unpair]
//   (no scenario names = all but smoke, in that order)

import { spawn, execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const E2E = path.resolve(HERE, "..");
const OUT = process.env.E2E_OUT ?? path.join(E2E, "out");
const DERIVED = path.join(OUT, "DerivedData");
const PROJECT = path.join(E2E, "ios", "E2E.xcodeproj");
const UDID = process.env.E2E_DEVICE ?? "00008130-001865D42ED0001C";
const TEAM = process.env.E2E_TEAM ?? "JY279B9GCP";
const PHONE = process.env.E2E_PHONE ?? "ios"; // "ios" or "android"
const ANDROID_SERIAL = process.env.E2E_ANDROID_SERIAL ?? "ZD2225QCD9";
const DRIVER = path.join(E2E, "android", "driver.mjs");
const BROWSER = PHONE === "android" ? "android" : (process.env.E2E_BROWSER ?? "chrome");
const PHONE_PORT = Number(process.env.E2E_PHONE_PORT ?? 47800);
const MCP_PORT = Number(process.env.E2E_MCP_PORT ?? 47801);
const MCP_URL = `http://127.0.0.1:${MCP_PORT}/mcp`;
const DEBUG_URL = `http://127.0.0.1:${MCP_PORT}/debug`;
const MAC = process.platform === "darwin";
const WIN = process.platform === "win32";
/** The debug app's data folder (config.rs `data_dir_name(true)` under each system's data base), or E2E_DATA_DIR. */
const DATA_DIR =
  process.env.E2E_DATA_DIR ??
  (MAC
    ? path.join(os.homedir(), "Library/Application Support/SnapToCursor-dev")
    : WIN
      ? path.join(process.env.LOCALAPPDATA ?? path.join(os.homedir(), "AppData/Local"), "dev.andidev.snaptocursor-dev")
      : path.join(process.env.XDG_DATA_HOME || path.join(os.homedir(), ".local/share"), "SnapToCursor-dev"));
const SECRET_FILE = path.join(DATA_DIR, "pairing-secret"); // what the QR code carries after #p=
const CAPTURES_DIR = path.join(DATA_DIR, "captures");
const partFiles = () => (fs.existsSync(CAPTURES_DIR) ? fs.readdirSync(CAPTURES_DIR).filter((f) => f.endsWith(".part")) : []);
const LIVENESS_PAUSE_SECS = 25;
const UNPAIR_LIMIT_MS = 5000;
const IMAGE_LONG_EDGE = 1568;
const OUT_FOLDER = path.join(DATA_DIR, "e2e-out-folder"); // freefolder's custom folder, inside the dev data folder
// A phone photo saved to a folder, as delivery::capture_name names it.
const SAVED_NAME = /^Phone Photo \d{4}-\d{2}-\d{2} at \d{2}\.\d{2}\.\d{2}\.[a-z0-9]+$/i;
const COPIED_NO_TARGET = MAC ? "Copied on your Mac. Press ⌘V to paste." : "Copied on your PC. Press Ctrl+V to paste.";
// Exact: with Paste at cursor off, the switch's hint already reads "Saved to e2e-out-folder on
// your Mac and copied, ready to paste" before anything is sent, so a prefix would match it.
const SAVED_AND_COPIED = "Saved to e2e-out-folder and copied";

fs.mkdirSync(OUT, { recursive: true });

// ---------- secrets ----------

const knownSecrets = new Set();
function secret() {
  const s = fs.readFileSync(SECRET_FILE, "utf8").trim();
  knownSecrets.add(s);
  return s;
}
function redact(s) {
  // `#p=` is the pairing secret; `?t=` an old token, should a phone still carry one.
  let r = String(s).replace(/(#p=|[?&]t=)[^&\s"'<>]+/g, "$1…redacted");
  for (const t of knownSecrets) if (t) r = r.split(t).join("…redacted");
  return r;
}
const log = (...a) => console.log(redact(a.join(" ")));

/** Pairing URL the way the app builds it (`http://<LocalHostName>.local:<port>/#p=<secret>`), or E2E_PAIRING_HOST, with `?lang=en`: the checks match English text whatever the phone is set to. */
function pairingUrl() {
  const host =
    process.env.E2E_PAIRING_HOST ??
    `${MAC ? execFileSync("scutil", ["--get", "LocalHostName"], { timeout: 5000 }).toString().trim() : os.hostname()}.local`;
  return `http://${host}:${PHONE_PORT}/?lang=en#p=${secret()}`;
}

// ---------- small helpers ----------

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function until(what, fn, timeoutMs, everyMs = 500) {
  const end = Date.now() + timeoutMs;
  for (;;) {
    const v = await fn().catch(() => undefined);
    if (v) return v;
    if (Date.now() > end) throw new Error(`timed out after ${timeoutMs} ms waiting for ${what}`);
    await sleep(everyMs);
  }
}

async function debugStatus() {
  const r = await fetch(`${DEBUG_URL}/status`, { signal: AbortSignal.timeout(5000) });
  if (!r.ok) throw new Error(`/debug/status ${r.status}`);
  return r.json();
}
async function debugPost(route) {
  const r = await fetch(`${DEBUG_URL}/${route}`, { method: "POST", signal: AbortSignal.timeout(5000) });
  if (!r.ok) throw new Error(`/debug/${route.split("?")[0]} ${r.status}`);
}
async function debugPostJson(route, body) {
  const r = await fetch(`${DEBUG_URL}/${route}`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
    signal: AbortSignal.timeout(5000),
  });
  if (!r.ok) throw new Error(`/debug/${route} ${r.status}`);
}

/** The delivery mode ("Paste at cursor" on = paste, off = folder) as the phone sees it, `{mode, folder_name}`, through the debug hook. */
async function delivery(mode) {
  const r = await fetch(`${DEBUG_URL}/delivery`, {
    method: mode ? "PUT" : "GET",
    headers: { "Content-Type": "application/json" },
    body: mode ? JSON.stringify({ mode }) : undefined,
    signal: AbortSignal.timeout(5000),
  });
  if (!r.ok) throw new Error(`${mode ? "PUT" : "GET"} /debug/delivery ${r.status}`);
  return r.json();
}

/** The agents' open requests, as a paired phone's `/api/state` lists them. */
async function pending() {
  const r = await fetch(`${DEBUG_URL}/state`, { signal: AbortSignal.timeout(5000) });
  if (!r.ok) throw new Error(`/debug/state ${r.status}`);
  return (await r.json()).pending;
}
const pendingPrompts = async () => (await pending()).map((p) => p.prompt);

/** A failed scenario must not leave its card behind for the next one: decline it, as the phone would. */
async function declineLeftover(prompt) {
  for (const p of (await pending().catch(() => [])).filter((p) => p.prompt === prompt)) {
    await debugPostJson(`decline/${encodeURIComponent(p.id)}`, { reason: "e2e cleanup after a failed scenario" }).catch(() => {});
  }
}

// ---------- MCP (Streamable HTTP) ----------

class Mcp {
  nextId = 1;
  session = null;

  async post(body, timeoutMs) {
    const headers = { "Content-Type": "application/json", Accept: "application/json, text/event-stream" };
    if (this.session) headers["Mcp-Session-Id"] = this.session;
    const res = await fetch(MCP_URL, { method: "POST", headers, body: JSON.stringify(body), signal: AbortSignal.timeout(timeoutMs) });
    if (!res.ok && res.status !== 202) throw new Error(`MCP HTTP ${res.status}: ${await res.text()}`);
    this.session ??= res.headers.get("mcp-session-id");
    if (body.id === undefined) return null;
    const type = res.headers.get("content-type") ?? "";
    if (type.includes("application/json")) return res.json();
    // SSE: read events until the response with our id arrives (progress notifications come first).
    const text = res.body.pipeThrough(new TextDecoderStream()).getReader();
    let buf = "";
    for (;;) {
      const { value, done } = await text.read();
      if (done) throw new Error("MCP stream ended without a response");
      buf += value;
      let i;
      while ((i = buf.indexOf("\n\n")) >= 0) {
        const event = buf.slice(0, i);
        buf = buf.slice(i + 2);
        const data = event.split("\n").filter((l) => l.startsWith("data:")).map((l) => l.slice(5).trim()).join("\n");
        if (!data) continue;
        const msg = JSON.parse(data);
        if (msg.id === body.id) {
          text.cancel().catch(() => {});
          return msg;
        }
      }
    }
  }

  async init() {
    const r = await this.post(
      { jsonrpc: "2.0", id: this.nextId++, method: "initialize", params: { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "snaptocursor-e2e", version: "1" } } },
      10000,
    );
    if (!r.result) throw new Error(`MCP initialize failed: ${JSON.stringify(r)}`);
    await this.post({ jsonrpc: "2.0", method: "notifications/initialized" }, 10000);
    return this;
  }

  async call(name, args, timeoutMs) {
    const r = await this.post({ jsonrpc: "2.0", id: this.nextId++, method: "tools/call", params: { name, arguments: args } }, timeoutMs);
    if (r.error) throw new Error(`MCP ${name} error: ${JSON.stringify(r.error)}`);
    return r.result;
  }
}

// ---------- JPEG size ----------

function jpegSize(buf) {
  if (buf[0] !== 0xff || buf[1] !== 0xd8) throw new Error("not a JPEG");
  let i = 2;
  while (i < buf.length) {
    if (buf[i] !== 0xff) throw new Error("bad JPEG marker");
    const m = buf[i + 1];
    const len = buf.readUInt16BE(i + 2);
    if (m >= 0xc0 && m <= 0xcf && m !== 0xc4 && m !== 0xc8 && m !== 0xcc) {
      return { height: buf.readUInt16BE(i + 5), width: buf.readUInt16BE(i + 7) };
    }
    i += 2 + len;
  }
  throw new Error("no JPEG SOF");
}

function checkImages(result, expected) {
  if (result.isError) throw new Error(`tool error: ${textOf(result)}`);
  const images = result.content.filter((c) => c.type === "image");
  if (images.length !== expected) throw new Error(`expected ${expected} image(s), got ${images.length}`);
  return images.map((img) => {
    if (img.mimeType !== "image/jpeg") throw new Error(`image mimeType ${img.mimeType}`);
    const { width, height } = jpegSize(Buffer.from(img.data, "base64"));
    if (Math.max(width, height) > IMAGE_LONG_EDGE) throw new Error(`image ${width}x${height} exceeds ${IMAGE_LONG_EDGE}`);
    return `${width}x${height}`;
  });
}
const textOf = (result) => result.content.filter((c) => c.type === "text").map((c) => c.text).join(" ");

// ---------- xcodebuild ----------

// On a Mac `perl alarm` bounds the run (xcodebuild); elsewhere (only the Android driver runs there) a Node timer kills it.
const bounded = (secs, cmd, args) => (MAC ? ["perl", ["-e", `alarm ${secs}; exec @ARGV`, cmd, ...args]] : [cmd, args]);

// ---------- interrupt cleanup ----------

/** The xcodebuild running now and the xcresult it writes (it holds the secret): removed on any exit. */
const inFlight = { child: null, bundle: null };
const dropBundle = () => {
  if (inFlight.bundle && !process.env.E2E_KEEP_XCRESULT) fs.rmSync(inFlight.bundle, { recursive: true, force: true });
};
process.on("exit", dropBundle);
/** Signal the child's whole process group: /usr/bin/xcodebuild is a shim whose real xcodebuild is a child. */
const signalGroup = (child, sig) => {
  try {
    if (MAC) process.kill(-child.pid, sig);
    else if (sig === 0) process.kill(child.pid, 0);
    else child.kill(sig);
    return true;
  } catch {
    return false; // ESRCH: the group is gone
  }
};
let stopping = false;
for (const [sig, code] of [["SIGINT", 130], ["SIGTERM", 143], ["SIGALRM", 142], ["SIGHUP", 129]]) {
  process.on(sig, async () => {
    if (stopping) return;
    stopping = true;
    log(`\n${sig}: stopping the UI test and removing its xcresult`);
    const child = inFlight.child;
    if (child) {
      // SIGINT lets xcodebuild cancel the test run cleanly; KILL the group if it is still there after 10 s.
      signalGroup(child, "SIGINT");
      const end = Date.now() + 10000;
      while (Date.now() < end && signalGroup(child, 0)) await sleep(200);
      signalGroup(child, "SIGKILL");
      while (signalGroup(child, 0)) await sleep(100);
    }
    dropBundle(); // only now: nothing in the group can write it again
    process.exit(code);
  });
}

function runLogged(name, secs, cmd, args, { env = {}, onLine } = {}) {
  const [bin, argv] = bounded(secs, cmd, args);
  const logFile = fs.createWriteStream(path.join(OUT, `${name}.log`));
  return new Promise((resolve) => {
    // Own process group, so an interrupt can stop xcodebuild and everything it starts.
    const child = spawn(bin, argv, { env: { ...process.env, ...env }, stdio: ["ignore", "pipe", "pipe"], detached: MAC });
    inFlight.child = child;
    const killer = MAC ? null : setTimeout(() => child.kill("SIGKILL"), secs * 1000);
    let buf = "";
    const onData = (chunk) => {
      buf += chunk;
      let i;
      while ((i = buf.indexOf("\n")) >= 0) {
        const line = redact(buf.slice(0, i));
        buf = buf.slice(i + 1);
        logFile.write(line + "\n");
        if (/E2E-(MARK|STEP|FAIL)|Test Case|error:|\*\* TEST|Testing failed|XCTAssert|failed/.test(line)) console.log(`    [${name}] ${line.trim()}`);
        onLine?.(line);
      }
    };
    child.stdout.setEncoding("utf8").on("data", onData);
    child.stderr.setEncoding("utf8").on("data", onData);
    child.on("close", (code, signal) => {
      if (inFlight.child === child) inFlight.child = null;
      if (killer) clearTimeout(killer);
      logFile.end();
      resolve({ ok: code === 0, code, signal });
    });
  });
}

async function build() {
  if (PHONE === "android") return androidReady();
  const r = await runLogged("build", 900, "xcodebuild", [
    "build-for-testing", "-project", PROJECT, "-scheme", "E2E",
    "-destination", `id=${UDID}`, "-derivedDataPath", DERIVED,
    "-allowProvisioningUpdates", `DEVELOPMENT_TEAM=${TEAM}`,
  ]);
  if (!r.ok) throw new Error(`build-for-testing failed (see ${path.join(OUT, "build.log")})`);
}

/** The Android phone is attached over USB and its Chrome's DevTools socket is forwarded. */
async function androidReady() {
  const adb = (args) => execFileSync("adb", ["-s", ANDROID_SERIAL, ...args], { timeout: 20000, encoding: "utf8" }).trim();
  const state = (() => {
    try {
      return adb(["get-state"]);
    } catch {
      return "missing";
    }
  })();
  if (state !== "device") throw new Error(`Android phone ${ANDROID_SERIAL} is ${state} (connect it over USB and allow USB debugging)`);
  adb(["forward", `tcp:${process.env.E2E_CDP_PORT ?? 9223}`, "localabstract:chrome_devtools_remote"]);
  log(`Android phone ${ANDROID_SERIAL} ready, Chrome DevTools forwarded`);
}

/** Runs one scenario's phone side on the Android phone: the driver mirrors the XCUITest of the same name. */
async function androidTest(test, { env = {}, onLine, timeoutSecs = 420 } = {}) {
  const name = `${BROWSER}-${test}`;
  fs.rmSync(path.join(OUT, `${name}-attachments`), { recursive: true, force: true });
  const started = Date.now();
  const r = await runLogged(name, timeoutSecs, process.execPath, [DRIVER, test], {
    env: { PAIRING_URL: pairingUrl(), E2E_OUT: OUT, ...env },
    onLine,
  });
  if (!r.ok) log(`    [${name}] screenshot and page text in ${path.join(OUT, `${name}-attachments`)}`);
  return { ...r, secs: ((Date.now() - started) / 1000).toFixed(1) };
}

/** Runs one XCUITest on the phone. Exports failure attachments; drops the xcresult (it logs the opened URL, secret included). */
async function uiTest(test, { env = {}, onLine, timeoutSecs = 420 } = {}) {
  if (PHONE === "android") return androidTest(test, { env, onLine, timeoutSecs });
  const name = `${BROWSER}-${test}`;
  const bundle = path.join(OUT, `${name}.xcresult`);
  const attachments = path.join(OUT, `${name}-attachments`);
  fs.rmSync(bundle, { recursive: true, force: true });
  fs.rmSync(attachments, { recursive: true, force: true });
  const testEnv = { TEST_RUNNER_E2E_BROWSER: BROWSER };
  for (const [k, v] of Object.entries({ PAIRING_URL: pairingUrl(), ...env })) testEnv[`TEST_RUNNER_${k}`] = v;
  const started = Date.now();
  inFlight.bundle = bundle;
  const r = await runLogged(name, timeoutSecs, "xcodebuild", [
    "test-without-building", "-project", PROJECT, "-scheme", "E2E",
    "-destination", `id=${UDID}`, "-derivedDataPath", DERIVED,
    `-only-testing:E2EUITests/E2EUITests/${test}`, "-resultBundlePath", bundle,
  ], { env: testEnv, onLine });
  if (!r.ok && fs.existsSync(bundle)) {
    const dir = attachments;
    try {
      execFileSync("xcrun", ["xcresulttool", "export", "attachments", "--path", bundle, "--output-path", dir], { timeout: 120000, stdio: "ignore" });
      for (const f of fs.readdirSync(dir)) {
        const p = path.join(dir, f);
        // Screen recordings can show a URL being typed into Safari's address bar: drop them.
        if (/\.(mp4|mov)$/.test(f)) fs.rmSync(p);
        else if (/\.(txt|json)$/.test(f)) fs.writeFileSync(p, redact(fs.readFileSync(p, "utf8")));
      }
      log(`    [${name}] screenshots and element tree exported to ${dir}`);
    } catch (e) {
      log(`    [${name}] could not export attachments: ${e.message}`);
    }
  }
  dropBundle();
  inFlight.bundle = null;
  return { ...r, secs: ((Date.now() - started) / 1000).toFixed(1) };
}

function mustPass(r, test) {
  if (!r.ok) throw new Error(`UI test ${test} failed (exit ${r.code ?? r.signal}); see ${path.join(OUT, `${BROWSER}-${test}.log`)}`);
}

// ---------- scenarios ----------

const tag = () => Math.random().toString(36).slice(2, 7);

async function scenarioSmoke() {
  mustPass(await uiTest("testSmoke"), "testSmoke");
  return "browser launched";
}

async function scenarioPair() {
  let statusSeen = null;
  const r = await uiTest("testPair", {
    env: { PAIRING_URL: pairingUrl() },
    onLine: (l) => {
      if (l.includes("E2E-MARK connected")) {
        statusSeen = until("settings status phone_connected", async () => (await debugStatus()).phone_connected, 7000).then(
          () => true,
          () => false,
        );
      }
    },
  });
  mustPass(r, "testPair");
  if (!statusSeen || !(await statusSeen)) throw new Error("step settings status: phone_connected stayed false");
  return `badge Connected, phone_connected=true (ui ${r.secs} s)`;
}

/** Start a tool call, wait until its card is pending, run the UI test, return the tool result. */
async function withRequest(tool, args, test, extraEnv = {}, onLine = undefined) {
  const mcp = await new Mcp().init();
  const t0 = Date.now();
  const call = mcp.call(tool, { ...args, timeout_seconds: 400 }, 420000);
  call.catch(() => {});
  await until(`pending request "${args.prompt}"`, async () => (await pendingPrompts()).includes(args.prompt), 10000);
  const r = await uiTest(test, { env: { E2E_PROMPT: args.prompt, ...extraEnv }, onLine: onLine && ((l) => onLine(l, call)) });
  if (!r.ok) await declineLeftover(args.prompt);
  mustPass(r, test);
  const result = await Promise.race([call, sleep(60000).then(() => { throw new Error("step MCP result: none within 60 s after the UI test"); })]);
  return { result, secs: ((Date.now() - t0) / 1000).toFixed(1), ui: r.secs };
}

async function scenarioPhoto() {
  const prompt = `E2E photo ${tag()}: anything in front of the camera`;
  const { result, secs } = await withRequest("request_photo", { prompt }, "testPhoto");
  const sizes = checkImages(result, 1);
  if (!/^Photo saved at /.test(textOf(result))) throw new Error(`step MCP result: text was "${textOf(result)}"`);
  return `1 JPEG ${sizes[0]}, round trip ${secs} s`;
}

async function scenarioDecline() {
  const prompt = `E2E decline ${tag()}: please decline this`;
  // Capitalised: Android's keyboard capitalises the first letter of a field, as it would for a person.
  const reason = `E2E reason ${tag()}`;
  const { result, secs } = await withRequest("request_photo", { prompt }, "testDecline", { E2E_REASON: reason });
  const text = textOf(result);
  if (result.isError || text !== `The person declined: ${reason}`) throw new Error(`step MCP result: got "${text}"`);
  return `decline with reason, ${secs} s`;
}

async function scenarioCancel() {
  const prompt = `E2E cancel ${tag()}: take a photo, then cancel`;
  const reason = `E2E cancel ${tag()}`; // capitalised, as above
  let check = null;
  // A photo uploads over Wi-Fi faster than a UI test can tap Cancel: hold the Mac's read of
  // capture bodies until the phone has cancelled, as a slow network would.
  await debugPost("capture-stall?secs=90");
  let outcome;
  try {
    outcome = await withRequest("request_photo", { prompt }, "testCancel", { E2E_REASON: reason }, (l, call) => {
      if (!l.includes("E2E-MARK cancelled") || check) return;
      let settled = false;
      call.then(() => (settled = true), () => (settled = true));
      // Checked while the phone holds still after Cancel, before it declines. The stall ends
      // first, so the Mac reads the cut-off upload and must discard it.
      check = debugPost("capture-stall?secs=0")
        .then(() => sleep(1500))
        .then(async () => ({ stillPending: (await pendingPrompts()).includes(prompt), settled, parts: partFiles() }))
        .catch((error) => ({ error }));
    });
  } finally {
    await debugPost("capture-stall?secs=0").catch(() => {});
  }
  const { result, secs } = outcome;
  if (!check) throw new Error("step cancelled: the phone never reported the cancel");
  const after = await check;
  if (after.error) throw new Error(`step pending after cancel: ${after.error.message}`);
  if (after.settled) throw new Error("step pending after cancel: the MCP call had already returned");
  if (!after.stillPending) throw new Error("step pending after cancel: the request was no longer pending");
  if (after.parts.length) throw new Error(`step partial file: ${after.parts.length} .part file(s) left in captures`);
  const text = textOf(result);
  if (result.isError || text !== `The person declined: ${reason}`) throw new Error(`step MCP result: got "${text}"`);
  return `cancel left the request pending and no .part file, then declined, ${secs} s`;
}

async function scenarioVideo() {
  const prompt = `E2E video ${tag()}: record about 3 seconds`;
  const { result, secs } = await withRequest("request_video", { prompt, max_seconds: 3 }, "testVideo");
  const sizes = checkImages(result, 6);
  const m = textOf(result).match(/^Video saved at .* \(([\d.]+) s\)/);
  if (!m) throw new Error(`step MCP result: text was "${textOf(result)}"`);
  return `6 frames ${sizes[0]}, video ${m[1]} s, round trip ${secs} s`;
}

async function scenarioLiveness() {
  let pausedAt = 0;
  const presence = [];
  const marks = {};
  let watching = null;
  const r = await uiTest("testLiveness", {
    onLine: (l) => {
      const m = l.match(/E2E-MARK (\S+)(?: ([\d.]+))?/);
      if (!m) return;
      marks[m[1]] = { at: Date.now(), value: m[2] };
      if (m[1] === "connected" && !pausedAt) {
        pausedAt = Date.now();
        log(`    pausing SSE writes for ${LIVENESS_PAUSE_SECS} s`);
        watching = (async () => {
          await debugPost(`sse-pause?secs=${LIVENESS_PAUSE_SECS}`);
          const end = pausedAt + (LIVENESS_PAUSE_SECS + 25) * 1000;
          while (Date.now() < end) {
            const { phone_connected } = await debugStatus().catch(() => ({ phone_connected: null }));
            presence.push([Date.now() - pausedAt, phone_connected]);
            await sleep(1000);
          }
        })().then(() => null, (e) => e); // settles to the hook's error, never rejects
      }
    },
  });
  const hookError = watching ? await watching : null;
  mustPass(r, "testLiveness");
  if (!watching) throw new Error("step pause: the page never reported connected");
  if (hookError) throw new Error(`step pause SSE writes: ${hookError.message}`);
  const wentFalse = presence.find(([, c]) => c === false);
  const backTrue = wentFalse && presence.find(([t, c]) => t > wentFalse[0] && c === true);
  if (!wentFalse) throw new Error("step presence: phone_connected never went false during the pause");
  if (!backTrue) throw new Error("step presence: phone_connected did not come back after the pause");
  return (
    `pause ${LIVENESS_PAUSE_SECS} s; phone: Reconnecting… after ${marks["reconnecting-after"]?.value} s, Connected after ${marks["connected-after"]?.value} s; ` +
    `Mac presence false at +${(wentFalse[0] / 1000).toFixed(1)} s, true at +${(backTrue[0] / 1000).toFixed(1)} s`
  );
}

async function scenarioUnpair() {
  let revokedAt = 0;
  let revoked = null;
  let shownAt = 0;
  let markArrived = 0;
  let allowed = null;
  const r = await uiTest("testUnpair", {
    env: { PAIRING_URL: pairingUrl() },
    onLine: (l) => {
      if (l.includes("E2E-MARK connected") && !revokedAt) {
        revokedAt = Date.now();
        revoked = (async () => {
          await debugPost("revoke");
          secret(); // remember the new secret for redaction
          const dropped = await until("presence false after revoke", async () => (await debugStatus()).phone_connected === false, 3000).then(() => true, () => false);
          return { dropped, error: null };
        })().catch((error) => ({ dropped: false, error })); // never rejects
      }
      const m = l.match(/E2E-MARK unpaired-at (\d+)/);
      if (m) {
        shownAt = Number(m[1]);
        markArrived = Date.now();
      }
      // The phone asked to pair: Settings must show the same code; then Allow it, as the owner would.
      const c = l.match(/E2E-MARK pair-code (\d{4})/);
      if (c && !allowed) {
        allowed = (async () => {
          const shown = await until("Settings shows the pair request", async () => (await debugStatus()).pair_code, 5000);
          if (shown !== c[1]) throw new Error(`Settings shows code ${shown}, the phone ${c[1]}`);
          await debugPostJson("pair-answer", { code: c[1], allow: true });
          return { error: null };
        })().catch((error) => ({ error })); // never rejects
      }
    },
  });
  const hook = revoked ? await revoked : null;
  const allow = allowed ? await allowed : null;
  mustPass(r, "testUnpair");
  if (!hook) throw new Error("step revoke: the page never reported connected");
  if (hook.error) throw new Error(`step revoke: ${hook.error.message}`);
  if (!shownAt || !markArrived) throw new Error("step not-paired: the phone never reported the message");
  // The bound uses the Mac clock only: revoke sent → the phone's marker received (an upper bound).
  const macDelta = markArrived - revokedAt;
  if (macDelta > UNPAIR_LIMIT_MS) throw new Error(`step not-paired within 5 s: took ${macDelta} ms`);
  if (!hook.dropped) throw new Error("step presence: phone_connected still true after revoke");
  if (!allow) throw new Error("step ask to pair: the phone never reported a pairing code");
  if (allow.error) throw new Error(`step allow: ${allow.error.message}`);
  await until("presence true after re-pair", async () => (await debugStatus()).phone_connected === true, 15000);
  return `not-paired seen ${(macDelta / 1000).toFixed(1)} s after revoke (Mac clock, upper bound; phone clock says ${((shownAt - revokedAt) / 1000).toFixed(1)} s); presence dropped; re-paired by Ask your Mac → Allow, connected again`;
}

/** Free captures go nowhere unless no agent card is showing: the phone taps the section's button only. */
async function noPendingCards() {
  const left = await pending();
  if (left.length) throw new Error(`step no pending cards: ${left.length} request(s) still pending`);
}

/** Saved-name files in the out folder. */
const savedFiles = () => (fs.existsSync(OUT_FOLDER) ? fs.readdirSync(OUT_FOLDER).filter((f) => SAVED_NAME.test(f)) : []);

async function scenarioFreeFolder() {
  const before = await delivery();
  fs.rmSync(OUT_FOLDER, { recursive: true, force: true });
  fs.mkdirSync(OUT_FOLDER, { recursive: true }); // folder delivery never creates a missing folder
  try {
    await debugPostJson("delivery-folder", { path: OUT_FOLDER });
    const now = await delivery("folder");
    // Never send a capture unless the Mac is in folder mode on our folder (never Downloads).
    if (now.mode !== "folder" || now.folder_name !== "e2e-out-folder") throw new Error(`step set folder mode: got ${JSON.stringify(now)}`);
    await noPendingCards();
    const r = await uiTest("testFreeFolder", { env: { E2E_EXPECT: SAVED_AND_COPIED } });
    mustPass(r, "testFreeFolder");
    const files = await until("a timestamped file in e2e-out-folder", async () => (savedFiles().length ? savedFiles() : null), 5000);
    const other = fs.readdirSync(OUT_FOLDER).filter((f) => !SAVED_NAME.test(f));
    if (other.length) throw new Error(`step saved file: unexpected file(s) ${other.join(", ")}`);
    return `"${SAVED_AND_COPIED}"; ${files.join(", ")} (${fs.statSync(path.join(OUT_FOLDER, files[0])).size} bytes) (ui ${r.secs} s)`;
  } finally {
    fs.rmSync(OUT_FOLDER, { recursive: true, force: true });
    await debugPostJson("delivery-folder", { path: null }).catch((e) => log(`    cleanup: delivery-folder null: ${e.message}`));
    await delivery(before.mode).catch((e) => log(`    cleanup: restore mode ${before.mode}: ${e.message}`));
  }
}

async function scenarioLatest() {
  const mcp = await new Mcp().init();
  const result = await mcp.call("get_latest_capture", {}, 30000);
  const sizes = checkImages(result, 1);
  return `1 JPEG ${sizes[0]}; "${textOf(result).slice(0, 60)}"`;
}

const powershell = (cmd) =>
  execFileSync("powershell.exe", ["-NoProfile", "-STA", "-Command", cmd], { timeout: 15000 }).toString().trim();
/** The clipboard's type list (never its contents), an image named as on a Mac (TIFF) so one check fits all three. */
function clipboardTypes() {
  if (MAC) return execFileSync("osascript", ["-e", "clipboard info"], { timeout: 10000 }).toString().trim();
  const t = WIN
    ? powershell("Add-Type -AssemblyName System.Windows.Forms; [Windows.Forms.Clipboard]::GetDataObject().GetFormats() -join ','")
    : execFileSync("xclip", ["-selection", "clipboard", "-t", "TARGETS", "-o"], { timeout: 10000 }).toString().trim();
  return /Bitmap|PNG|image\/(png|jpeg)/i.test(t) ? `${t},TIFF` : t;
}
function setClipboardText(text) {
  if (MAC) execFileSync("osascript", ["-e", `set the clipboard to "${text}"`], { timeout: 10000 });
  else if (WIN) powershell(`Set-Clipboard -Value '${text}'`);
  else execFileSync("xclip", ["-selection", "clipboard"], { input: text, timeout: 10000 });
}

async function scenarioFreePaste() {
  const before = await delivery();
  try {
    // Dry-run: the Mac writes the clipboard but never posts a keystroke or reads Accessibility trust.
    await debugPostJson("delivery-dry-run", { on: true });
    const now = await delivery("paste");
    if (now.mode !== "paste") throw new Error(`step set paste mode: got ${JSON.stringify(now)}`);
    // Start from a text clipboard, so a picture on it can only come from this capture.
    setClipboardText("snaptocursor e2e");
    await noPendingCards();
    const r = await uiTest("testFreePaste", { env: { E2E_EXPECT: COPIED_NO_TARGET } });
    mustPass(r, "testFreePaste");
    // Only the type list is read; the clipboard's contents are never printed.
    const types = clipboardTypes();
    const kinds = [...new Set([...types.matchAll(/JPEG|TIFF|PNGf/g)].map((m) => m[0]))];
    if (!kinds.some((k) => k === "JPEG" || k === "TIFF")) throw new Error("step clipboard: no JPEG or TIFF on the clipboard");
    return `"${COPIED_NO_TARGET}"; clipboard has ${kinds.join(", ")} (ui ${r.secs} s)`;
  } finally {
    await debugPostJson("delivery-dry-run", { on: false }).catch((e) => log(`    cleanup: dry-run off: ${e.message}`));
    await delivery(before.mode).catch((e) => log(`    cleanup: restore mode ${before.mode}: ${e.message}`));
  }
}

async function scenarioPicker() {
  const before = await delivery();
  try {
    // Start from paste (switch on), so one tap turns it off. Nothing is sent in this scenario.
    await delivery("paste");
    let seen = null;
    const r = await uiTest("testPicker", {
      onLine: (l) => {
        if (l.includes("E2E-MARK picked") && !seen) {
          seen = until("GET /debug/delivery mode folder", async () => (await delivery()).mode === "folder", 10000).then(
            () => true,
            () => false,
          );
        }
      },
    });
    mustPass(r, "testPicker");
    if (!seen || !(await seen)) throw new Error("step GET /debug/delivery: mode did not become folder");
    return `Paste at cursor → off (one tap); GET /debug/delivery mode=folder; restored ${before.mode} (ui ${r.secs} s)`;
  } finally {
    await delivery(before.mode).catch((e) => log(`    cleanup: restore mode ${before.mode}: ${e.message}`));
  }
}

const SCENARIOS = {
  smoke: scenarioSmoke,
  pair: scenarioPair,
  photo: scenarioPhoto,
  decline: scenarioDecline,
  cancel: scenarioCancel,
  video: scenarioVideo,
  liveness: scenarioLiveness,
  freefolder: scenarioFreeFolder,
  latest: scenarioLatest,
  freepaste: scenarioFreePaste,
  picker: scenarioPicker,
  unpair: scenarioUnpair,
};
// latest runs after freefolder, so the newest owner capture is that photo; unpair stays last.
const DEFAULT = ["pair", "photo", "decline", "cancel", "video", "liveness", "freefolder", "latest", "freepaste", "picker", "unpair"];

async function main() {
  const args = process.argv.slice(2);
  const doBuild = args.includes("build");
  const names = args.filter((a) => a !== "build");
  for (const n of names) if (!SCENARIOS[n]) throw new Error(`unknown scenario "${n}" (known: build, ${Object.keys(SCENARIOS).join(", ")})`);
  const run = names.length ? names : DEFAULT;

  await debugStatus().catch(() => {
    throw new Error(`the debug SnapToCursor app is not reachable at ${DEBUG_URL} (start target/debug/snaptocursor)`);
  });
  // The phone server binds on demand; Settings starts it when the QR code shows, so do the same.
  const started = await fetch(`${DEBUG_URL}/phone-start`, { method: "POST", signal: AbortSignal.timeout(5000) });
  if (!started.ok) throw new Error(`POST /debug/phone-start failed (${started.status}): ${await started.text()}`);
  log(`phone=${PHONE} browser=${BROWSER} device=${PHONE === "android" ? ANDROID_SERIAL : UDID} pairing URL=${pairingUrl()}`);
  if (doBuild) {
    log(PHONE === "android" ? "checking the Android phone…" : "building UI tests…");
    await build();
  }
  const results = [];
  for (const n of run) {
    const t0 = Date.now();
    log(`▶ ${n}`);
    try {
      const detail = await SCENARIOS[n]();
      results.push([n, "PASS", ((Date.now() - t0) / 1000).toFixed(1), detail]);
      log(`✔ ${n}: ${detail}`);
    } catch (e) {
      results.push([n, "FAIL", ((Date.now() - t0) / 1000).toFixed(1), e.message]);
      log(`✘ ${n}: ${e.message}`);
    }
  }
  log(`\nSummary (${BROWSER}):`);
  for (const [n, s, secs, d] of results) log(`  ${s} ${n.padEnd(10)} ${secs.padStart(6)} s  ${d}`);
  fs.writeFileSync(path.join(OUT, `summary-${BROWSER}.json`), redact(JSON.stringify(results, null, 2)));
  process.exitCode = results.some(([, s]) => s === "FAIL") ? 1 : 0;
}

main().catch((e) => {
  log(`error: ${e.message}`);
  process.exitCode = 2;
});
