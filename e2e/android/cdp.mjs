// Chrome on an Android phone, driven over USB through the DevTools protocol (`adb forward` to
// Chrome's `chrome_devtools_remote` socket). Built-ins only: fetch, WebSocket, child_process.
//
// Everything here reads the page's own DOM, never Chrome's UI, so the phone's language doesn't
// matter. Taps are real touch events (Input.dispatchTouchEvent), so a tap on a shutter opens the
// file chooser the way a finger does; the chooser is intercepted and given a fixture instead of
// opening the camera.

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

export const SERIAL = process.env.E2E_ANDROID_SERIAL ?? "ZD2225QCD9";
export const CDP_PORT = Number(process.env.E2E_CDP_PORT ?? 9223);
const ADB = process.env.ADB ?? "adb";

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** Runs adb against the test phone. Arguments after `shell` are joined by the device's shell. */
export function adb(args, timeoutMs = 20000) {
  return execFileSync(ADB, ["-s", SERIAL, ...args], { timeout: timeoutMs, encoding: "utf8" });
}

/** Wakes the screen (there is no lock screen on the test phone) and brings Chrome to the front. */
export function wakeChrome() {
  adb(["shell", "input", "keyevent", "KEYCODE_WAKEUP"]);
  adb(["shell", "am", "start", "-n", "com.android.chrome/com.google.android.apps.chrome.Main"]);
}

/** Forwards a Mac port to Chrome's DevTools socket on the phone. Idempotent. */
export function forwardDevtools() {
  adb(["forward", `tcp:${CDP_PORT}`, "localabstract:chrome_devtools_remote"]);
}

/** Opens a URL in Chrome the way a scanned QR code or tapped link does. */
export function openUrl(url) {
  // The device shell joins and re-splits these, so the URL is single-quoted for it.
  adb(["shell", "am", "start", "-a", "android.intent.action.VIEW", "-d", `'${url.replace(/'/g, "'\\''")}'`, "com.android.chrome"]);
}

async function targets() {
  const res = await fetch(`http://127.0.0.1:${CDP_PORT}/json`);
  return (await res.json()).filter((t) => t.type === "page");
}

const sameOrigin = (url, origin) => url.toLowerCase().startsWith(origin.toLowerCase());

/** Closes every Chrome tab on `origin`, so the next one opened is the only one. */
export async function closeTabs(origin) {
  for (const t of await targets()) {
    if (sameOrigin(t.url, origin)) await fetch(`http://127.0.0.1:${CDP_PORT}/json/close/${t.id}`).catch(() => {});
  }
}

/** The page of the first tab on `origin`, or null when there is none. */
export async function connectPage(origin) {
  const t = (await targets()).find((t) => sameOrigin(t.url, origin));
  if (!t) return null;
  const page = new Page(t);
  await page.open();
  return page;
}

/** Waits for a tab on `origin` to appear (after openUrl) and connects to it. */
export async function waitPage(origin, timeoutMs) {
  const end = Date.now() + timeoutMs;
  for (;;) {
    const p = await connectPage(origin).catch(() => null);
    if (p) return p;
    if (Date.now() > end) throw new Error(`no Chrome tab on ${origin} within ${timeoutMs} ms`);
    await sleep(500);
  }
}

// In the page: visible elements whose text or aria-label matches, innermost first.
const FIND = `(text, exact, role) => {
  const norm = (s) => (s || "").replace(/\\s+/g, " ").trim();
  const hit = (s) => (exact ? norm(s) === text : norm(s).includes(text));
  const visible = (el) => {
    const r = el.getBoundingClientRect();
    const st = getComputedStyle(el);
    return r.width > 0 && r.height > 0 && st.visibility !== "hidden" && st.display !== "none";
  };
  const roleOf = (el) => el.getAttribute("role") || (el.tagName === "BUTTON" ? "button" : "");
  const all = [...document.querySelectorAll("body *")].filter((el) =>
    (hit(el.getAttribute("aria-label")) || hit(el.innerText)) && (!role || roleOf(el) === role) && visible(el));
  return all.filter((el) => !all.some((o) => o !== el && el.contains(o)));
}`;

export class Page {
  constructor(target) {
    this.target = target;
    this.nextId = 1;
    this.pending = new Map();
    this.listeners = new Map();
  }

  async open() {
    this.ws = new WebSocket(this.target.webSocketDebuggerUrl);
    await new Promise((resolve, reject) => {
      this.ws.onopen = resolve;
      this.ws.onerror = () => reject(new Error("could not open the DevTools socket"));
    });
    this.ws.onmessage = (m) => {
      const msg = JSON.parse(m.data);
      if (msg.id && this.pending.has(msg.id)) {
        const { resolve, reject } = this.pending.get(msg.id);
        this.pending.delete(msg.id);
        if (msg.error) reject(new Error(`${msg.error.message}`));
        else resolve(msg.result);
      } else if (msg.method) {
        for (const fn of this.listeners.get(msg.method) ?? []) fn(msg.params);
      }
    };
    await this.send("Page.enable");
    await this.send("DOM.enable");
    await this.send("Runtime.enable");
    await this.send("Page.bringToFront");
  }

  close() {
    this.ws?.close();
  }

  send(method, params = {}) {
    const id = this.nextId++;
    this.ws.send(JSON.stringify({ id, method, params }));
    return new Promise((resolve, reject) => this.pending.set(id, { resolve, reject }));
  }

  on(method, fn) {
    this.listeners.set(method, [...(this.listeners.get(method) ?? []), fn]);
  }

  async eval(expression) {
    const r = await this.send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (r.exceptionDetails) throw new Error(`page script failed: ${r.exceptionDetails.text}`);
    return r.result.value;
  }

  /** Centres and states of matching elements: [{x, y, text, checked}]. */
  find(text, { exact = false, role = null } = {}) {
    return this.eval(`(${FIND})(${JSON.stringify(text)}, ${exact}, ${JSON.stringify(role)}).map((el) => {
      el.scrollIntoView({ block: "center", inline: "center" });
      const r = el.getBoundingClientRect();
      // Taps land in the visual viewport, which the open keyboard shifts against the layout one.
      const vv = window.visualViewport ?? { offsetLeft: 0, offsetTop: 0, scale: 1 };
      return { x: (r.x + r.width / 2 - vv.offsetLeft) * vv.scale, y: (r.y + r.height / 2 - vv.offsetTop) * vv.scale,
               text: (el.innerText || "").trim(),
               checked: el.getAttribute("aria-checked") === "true" || el.closest("label")?.querySelector("input")?.checked === true };
    })`);
  }

  async exists(text, opts) {
    return (await this.find(text, opts)).length > 0;
  }

  /** Waits for a matching element; keeps the screen awake meanwhile. Returns the first match. */
  async waitFor(text, what, timeoutMs, opts = {}) {
    const end = Date.now() + timeoutMs;
    let woke = Date.now();
    for (;;) {
      const found = await this.find(text, opts).catch(() => []);
      if (found.length) return found[0];
      if (Date.now() > end) throw new Error(`${what} did not appear within ${Math.round(timeoutMs / 1000)} s`);
      if (Date.now() - woke > 10000) {
        adb(["shell", "input", "keyevent", "KEYCODE_WAKEUP"]);
        woke = Date.now();
      }
      await sleep(300);
    }
  }

  /**
   * A finger tap at the element's centre: touch start and end, as the phone sends them. Not a
   * mouse press: pressing a button blurs a focused field, the keyboard closes, the page moves,
   * and a mouse release then lands beside the button.
   */
  async tapAt({ x, y }) {
    const point = { x, y, radiusX: 4, radiusY: 4, force: 1, id: 1 };
    await this.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [point] });
    await sleep(60);
    await this.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    await sleep(150);
  }

  async tap(text, what, timeoutMs, opts = {}) {
    await this.tapAt(await this.waitFor(text, what, timeoutMs, opts));
  }

  /**
   * Types `text` into the focused field the way the browser applies a keyboard's committed text:
   * the native value setter, then an `input` event (what React listens to). Not Input.insertText,
   * which leaves the field empty on Android, and not `adb shell input text`, which goes through
   * the keyboard app and gets auto-capitalised and auto-corrected.
   */
  async type(text) {
    // Chrome focuses a tapped field on the click that follows the touch, a moment later.
    const end = Date.now() + 3000;
    while (!(await this.eval(`"value" in (document.activeElement ?? {})`)) && Date.now() < end) await sleep(100);
    const ok = await this.eval(`(() => {
      const el = document.activeElement;
      if (!el || !("value" in el)) return false;
      const proto = el instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
      Object.getOwnPropertyDescriptor(proto, "value").set.call(el, el.value + ${JSON.stringify(text)});
      el.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: ${JSON.stringify(text)} }));
      return true;
    })()`);
    if (!ok) throw new Error("no text field has focus");
  }

  /** The connection badge's text ("Connected", "Reconnecting…", "Not paired"). */
  badge() {
    return this.eval(`document.querySelector('[role="status"]')?.innerText.trim() ?? ""`);
  }

  /**
   * Taps `buttonText`, catches the file chooser it opens and answers it with `file` (a path on
   * the Mac) as `mime`, as if it came back from the camera or the picker.
   */
  async pickFile(buttonText, file, mime, timeoutMs = 20000) {
    await this.send("Page.setInterceptFileChooserDialog", { enabled: true });
    const opened = new Promise((resolve) => this.on("Page.fileChooserOpened", resolve));
    await this.tap(buttonText, `${buttonText} button`, timeoutMs);
    const chooser = await Promise.race([opened, sleep(10000).then(() => null)]);
    if (!chooser) throw new Error(`tapping ${buttonText} opened no file chooser`);
    const { object } = await this.send("DOM.resolveNode", { backendNodeId: chooser.backendNodeId });
    const b64 = fs.readFileSync(file).toString("base64");
    await this.send("Runtime.callFunctionOn", {
      objectId: object.objectId,
      arguments: [{ value: b64 }, { value: path.basename(file) }, { value: mime }],
      functionDeclaration: `function (b64, name, type) {
        const bin = atob(b64);
        const bytes = new Uint8Array(bin.length);
        for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
        const dt = new DataTransfer();
        dt.items.add(new File([bytes], name, { type, lastModified: Date.now() }));
        this.files = dt.files;
        this.dispatchEvent(new Event("change", { bubbles: true }));
      }`,
    });
    await this.send("Page.setInterceptFileChooserDialog", { enabled: false });
  }

  /** A screenshot and the page's text, for a failed run. */
  async evidence(dir) {
    fs.mkdirSync(dir, { recursive: true });
    const shot = await this.send("Page.captureScreenshot", { format: "png" }).catch(() => null);
    if (shot) fs.writeFileSync(path.join(dir, "screenshot.png"), Buffer.from(shot.data, "base64"));
    const text = await this.eval("document.body.innerText").catch(() => "");
    fs.writeFileSync(path.join(dir, "page.txt"), text);
  }
}
