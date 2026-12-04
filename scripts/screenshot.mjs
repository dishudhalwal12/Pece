#!/usr/bin/env node
/*
 * Phase-1 visual QA helper.
 * Drives an already-running Chrome devtools endpoint over raw CDP (no npm deps)
 * and captures the three sheets at an exact 390 × 844 CSS viewport, DPR 2.
 *
 *   node scripts/screenshot.mjs [outDir] [baseUrl]
 */
import { mkdir, writeFile, rm } from "node:fs/promises";
import { spawn } from "node:child_process";
import path from "node:path";

const OUT = process.argv[2] || ".work/qa";
const BASE = process.argv[3] || "http://127.0.0.1:8000";
const chromeBinary =
  process.env.CHROME_BIN ||
  "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const port = 9222;
const endpoint = process.env.CDP_ENDPOINT || `http://127.0.0.1:${port}`;
const profile = "/tmp/kacx-cdp-profile";

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

async function createTab(url = "about:blank") {
  const response = await fetch(`${endpoint}/json/new?${encodeURIComponent(url)}`, {
    method: "PUT",
  });
  if (!response.ok) throw new Error(`CDP tab creation failed: ${response.status}`);
  return response.json();
}

class Cdp {
  constructor(wsUrl) {
    this.wsUrl = wsUrl;
    this.id = 0;
    this.pending = new Map();
    this.events = new Map();
  }

  async connect() {
    this.socket = new WebSocket(this.wsUrl);
    await new Promise((resolve, reject) => {
      this.socket.addEventListener("open", resolve, { once: true });
      this.socket.addEventListener("error", reject, { once: true });
    });
    this.socket.addEventListener("message", (event) => {
      const message = JSON.parse(String(event.data));
      if (message.id) {
        const pending = this.pending.get(message.id);
        if (!pending) return;
        this.pending.delete(message.id);
        if (message.error) pending.reject(new Error(message.error.message));
        else pending.resolve(message.result);
        return;
      }
      const handlers = this.events.get(message.method) || [];
      for (const handler of handlers) handler(message.params);
    });
  }

  send(method, params = {}) {
    const id = ++this.id;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.socket.send(JSON.stringify({ id, method, params }));
    });
  }

  once(method) {
    return new Promise((resolve) => {
      const handler = (params) => {
        const list = this.events.get(method) || [];
        this.events.set(
          method,
          list.filter((entry) => entry !== handler),
        );
        resolve(params);
      };
      const list = this.events.get(method) || [];
      list.push(handler);
      this.events.set(method, list);
    });
  }

  close() {
    this.socket.close();
  }
}

async function launchChrome() {
  await rm(profile, { recursive: true, force: true });
  const child = spawn(
    chromeBinary,
    [
      "--headless=new",
      "--disable-gpu",
      "--hide-scrollbars",
      "--no-first-run",
      "--no-default-browser-check",
      "--disable-background-networking",
      "--disable-component-update",
      `--remote-debugging-port=${port}`,
      `--user-data-dir=${profile}`,
      "about:blank",
    ],
    { stdio: "ignore" },
  );
  for (let attempt = 0; attempt < 80; attempt += 1) {
    try {
      const response = await fetch(`${endpoint}/json/version`);
      if (response.ok) return child;
    } catch {}
    await sleep(120);
  }
  child.kill("SIGTERM");
  throw new Error("Chrome devtools endpoint did not start");
}

async function main() {
  await mkdir(OUT, { recursive: true });
  const chrome = await launchChrome();
  try {
    await captureAll();
  } finally {
    chrome.kill("SIGTERM");
    await sleep(250);
    const cleanup = spawn("pkill", ["-f", `user-data-dir=${profile}`], {
      stdio: "ignore",
    });
    cleanup.unref();
  }
}

async function captureAll() {
  const tab = await createTab();
  const cdp = new Cdp(tab.webSocketDebuggerUrl);
  await cdp.connect();

  await cdp.send("Page.enable");
  await cdp.send("Runtime.enable");
  await cdp.send("Network.enable");
  await cdp.send("Emulation.setDeviceMetricsOverride", {
    width: 390,
    height: 844,
    deviceScaleFactor: 2,
    mobile: true,
    screenWidth: 390,
    screenHeight: 844,
    screenOrientation: { type: "portraitPrimary", angle: 0 },
  });
  await cdp.send("Emulation.setTouchEmulationEnabled", {
    enabled: true,
    maxTouchPoints: 5,
  });
  await cdp.send("Emulation.setUserAgentOverride", {
    userAgent:
      "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1",
    platform: "iPhone",
  });

  for (const screen of ["wallet", "ai", "activity"]) {
    const loaded = cdp.once("Page.loadEventFired");
    await cdp.send("Page.navigate", {
      url: `${BASE}/?preview=1&freeze=1&shot=${screen}#${screen}`,
    });
    await loaded;
    await sleep(1300);
    const result = await cdp.send("Page.captureScreenshot", {
      format: "png",
      fromSurface: true,
      captureBeyondViewport: false,
    });
    const file = path.join(OUT, `${screen}.png`);
    await writeFile(file, Buffer.from(result.data, "base64"));
    console.log(`captured ${file}`);
  }

  cdp.close();
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
