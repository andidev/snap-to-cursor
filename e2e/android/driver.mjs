#!/usr/bin/env node
// Phone side of the e2e checks on Android: one scenario per run, the Android twin of one
// XCUITest in e2e/ios/E2EUITests/E2EUITests.swift, step for step and with the same timeouts.
// The orchestrator runs it as `node e2e/android/driver.mjs <testName>` and reads the same
// `E2E-MARK <what>` lines from stdout; exit 0 is a pass.
//
// Env: PAIRING_URL, E2E_PROMPT, E2E_REASON, E2E_EXPECT, E2E_HOLD_SECS (as for the XCUITests),
// E2E_ANDROID_SERIAL, E2E_CDP_PORT, E2E_FIXTURES, E2E_OUT.

import path from "node:path";
import { fileURLToPath } from "node:url";
import { closeTabs, connectPage, forwardDevtools, openUrl, sleep, waitPage, wakeChrome } from "./cdp.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, "../..");
const FIXTURES = process.env.E2E_FIXTURES ?? path.join(ROOT, "apps/desktop/src-tauri/tests/fixtures");
const OUT = process.env.E2E_OUT ?? path.join(ROOT, "e2e/out");
const env = process.env;
const PAIRING_URL = env.PAIRING_URL ?? "";
const ORIGIN = PAIRING_URL ? new URL(PAIRING_URL).origin : "";
const NOT_PAIRED = "This phone isn't paired anymore.";
const hold = (dflt) => sleep(1000 * Number(env.E2E_HOLD_SECS ?? dflt));

const mark = (what) => console.log(`E2E-MARK ${what}`);
let page = null;

async function step(name, body) {
  console.log(`E2E-STEP ${name}`);
  try {
    return await body();
  } catch (e) {
    throw new Error(`step ${name}: ${e.message}`);
  }
}

async function waitConnected(timeoutMs = 30000) {
  await page.waitFor("Connected", "badge Connected", timeoutMs, { exact: true, role: "status" });
}

/** The page in front: the tab already open if it is connected, else a fresh one from the pairing URL. */
async function ensurePage() {
  await step("open page", async () => {
    if (!PAIRING_URL) throw new Error("PAIRING_URL is not set");
    wakeChrome();
    page = await connectPage(ORIGIN);
    if (page && (await page.badge()) === "Connected") return;
    page?.close();
    await closeTabs(ORIGIN);
    openUrl(PAIRING_URL);
    page = await waitPage(ORIGIN, 20000);
    await waitConnected();
  });
}

const photo = () => [path.join(FIXTURES, "sample.jpg"), "image/jpeg"];
const video = () => [path.join(FIXTURES, "sample.mov"), "video/quicktime"];

/** Tap the shutter and answer its chooser with a fixture: the camera's part, without the camera. */
async function pick(isVideo) {
  await step(isVideo ? "tap Record video" : "tap Take photo", async () => {
    const [file, mime] = isVideo ? video() : photo();
    await page.pickFile(isVideo ? "Record video" : "Take photo", file, mime);
  });
}

/** A capture for the card: it sends with no further tap. */
async function capture(isVideo) {
  await pick(isVideo);
  await step("no Send button", async () => {
    if (await page.exists("Send", { exact: true, role: "button" })) throw new Error("the page still shows a Send button");
  });
  await step("Sent to the agent", () => page.waitFor("Sent to the agent", "Sent confirmation", 120000));
}

async function cardShowsPrompt() {
  await step("card shows prompt", () => page.waitFor(env.E2E_PROMPT ?? "?", "request card", 30000));
}

async function decline() {
  await step("open Decline", () => page.tap("Decline", "Decline link", 10000, { exact: true, role: "button" }));
  await step("type reason", async () => {
    await page.tap("Reason (optional)", "reason field", 10000, { exact: true });
    const reason = env.E2E_REASON ?? "no reason";
    await page.type(reason);
    const value = await page.eval(`document.querySelector('input[aria-label="Reason (optional)"]')?.value ?? ""`);
    if (value !== reason) throw new Error(`the reason field holds ${JSON.stringify(value)}`);
  });
  await step("tap Decline", () => page.tap("Decline", "Decline button", 10000, { exact: true, role: "button" }));
  await step("Declined", () => page.waitFor("Declined", "Declined confirmation", 20000, { exact: true }));
}

async function sendFreePhoto() {
  await ensurePage();
  await pick(false);
  const expected = env.E2E_EXPECT ?? "?";
  // Exact: the "Copied…" no-target copy is a prefix of the not-trusted one.
  await step(`confirmation ${expected}`, () => page.waitFor(expected, `confirmation "${expected}"`, 120000, { exact: true }));
}

/** One side of the "Goes to" toggle, waited on until it is (or isn't) selected. */
async function sideChecked(label, want, timeoutMs) {
  const end = Date.now() + timeoutMs;
  for (;;) {
    // Each side is a <label> around a native radio input; find() reads that input's checked state.
    const [side] = await page.find(label, { exact: true });
    if (side && side.checked === want) return side;
    if (Date.now() > end) throw new Error(`Goes to side ${label} is ${side ? (side.checked ? "on" : "off") : "missing"}`);
    await sleep(300);
  }
}

const TESTS = {
  async testPair() {
    await step("open pairing URL", async () => {
      if (!PAIRING_URL) throw new Error("PAIRING_URL is not set");
      wakeChrome();
      await closeTabs(ORIGIN);
      openUrl(PAIRING_URL);
      page = await waitPage(ORIGIN, 20000);
    });
    await step("badge Connected", () => waitConnected());
    mark("connected");
    await hold(8); // the orchestrator checks the Mac's status meanwhile
  },

  async testPhoto() {
    await ensurePage();
    await cardShowsPrompt();
    await capture(false);
    mark("photo-sent");
  },

  async testDecline() {
    await ensurePage();
    await cardShowsPrompt();
    await decline();
    mark("declined");
  },

  async testCancel() {
    await ensurePage();
    await cardShowsPrompt();
    await pick(false);
    await step("tap Cancel", () => page.tap("Cancel", "Cancel button", 10000, { exact: true, role: "button" }));
    await step("card back at start", async () => {
      await page.waitFor("Take photo", "Take photo button", 10000);
      if (await page.exists("Sent to the agent")) throw new Error("the photo was sent");
      if (await page.exists("Sending…")) throw new Error("still sending");
    });
    mark("cancelled");
    await hold(3); // the orchestrator checks the request is still pending
    await decline();
    mark("declined");
  },

  async testVideo() {
    await ensurePage();
    await cardShowsPrompt();
    await capture(true);
    mark("video-sent");
  },

  async testLiveness() {
    await ensurePage();
    mark("connected");
    const start = Date.now();
    await step("badge Reconnecting…", () =>
      page.waitFor("Reconnecting…", "badge Reconnecting…", 45000, { exact: true, role: "status" }),
    );
    mark(`reconnecting-after ${((Date.now() - start) / 1000).toFixed(1)}`);
    await step("badge Connected again", () => waitConnected(90000));
    mark(`connected-after ${((Date.now() - start) / 1000).toFixed(1)}`);
  },

  async testFreeFolder() {
    await sendFreePhoto();
    mark("free-folder-sent");
  },

  async testFreePaste() {
    await sendFreePhoto();
    mark("free-paste-sent");
  },

  async testPicker() {
    await ensurePage();
    // The orchestrator's freefolder cleanup leaves no custom folder, so the folder side reads "Downloads".
    await step("Goes to shows Paste", () => sideChecked("Paste", true, 15000));
    await step("tap the folder side once", async () => page.tapAt(await sideChecked("Downloads", false, 5000)));
    await step("Goes to shows the folder", () => sideChecked("Downloads", true, 10000));
    mark("picked");
    await hold(3); // the orchestrator checks GET /api/delivery
  },

  async testUnpair() {
    await ensurePage();
    mark("connected");
    await step("not-paired message", () => page.waitFor(NOT_PAIRED, "not-paired message", 30000));
    mark(`unpaired-at ${Date.now()}`);
    await step("badge Not paired", () => page.waitFor("Not paired", "badge Not paired", 5000, { exact: true, role: "status" }));
    await step("tap Ask your Mac to pair", () => page.tap("Ask your Mac to pair", "Ask your Mac to pair", 5000, { exact: true }));
    await step("pairing code shown", async () => {
      const end = Date.now() + 15000;
      for (;;) {
        const code = await page.eval(
          `[...document.querySelectorAll("body *")].map((e) => (e.innerText || "").trim()).find((t) => /^[0-9]{4}$/.test(t)) ?? ""`,
        );
        if (code) return mark(`pair-code ${code}`);
        if (Date.now() > end) throw new Error("pairing code did not appear within 15 s");
        await sleep(300);
      }
    });
    await step("connected again after Allow", () => waitConnected(45000));
    mark("repaired");
  },
};

async function main() {
  const name = process.argv[2];
  const test = TESTS[name];
  if (!test) throw new Error(`unknown test "${name}" (known: ${Object.keys(TESTS).join(", ")})`);
  forwardDevtools();
  try {
    await test();
  } catch (e) {
    if (page) await page.evidence(path.join(OUT, `android-${name}-attachments`)).catch(() => {});
    throw e;
  } finally {
    page?.close();
  }
}

main().then(
  () => process.exit(0),
  (e) => {
    console.log(`E2E-FAIL ${e.message}`);
    process.exit(1);
  },
);
