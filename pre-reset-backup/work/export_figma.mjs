import { spawn } from 'node:child_process';
import { readFile, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';

const sleep = ms => new Promise(r => setTimeout(r, ms));
const port = 9227;
const httpPort = 4181;
const endpoint = `http://127.0.0.1:${port}`;
const profile = '/tmp/pece-cdp-figma-export';
await rm(profile, { recursive: true, force: true });

// Load assets as base64 data URIs
const assetNames = await (await import('node:fs/promises')).readdir('dist/assets');
const assetMap = {};
for (const name of assetNames) {
  const full = path.join('dist/assets', name);
  const st = await (await import('node:fs/promises')).stat(full);
  if (!st.isFile()) continue;
  const buf = await readFile(full);
  const ext = path.extname(name).toLowerCase();
  const mime = ext === '.svg' ? 'image/svg+xml' : ext === '.jpg' ? 'image/jpeg' : 'image/png';
  assetMap[`assets/${name}`] = `data:${mime};base64,${buf.toString('base64')}`;
}

let rawCss = await readFile('dist/styles.css', 'utf8');
for (const [rel, dataUri] of Object.entries(assetMap)) {
  rawCss = rawCss.replaceAll(rel, dataUri);
}

const srv = spawn('python3', ['-m', 'http.server', String(httpPort), '-d', 'dist'], { stdio: 'ignore' });
const chrome = spawn('/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', [
  '--headless=new', '--disable-gpu', '--hide-scrollbars', '--no-first-run',
  '--no-default-browser-check', `--remote-debugging-port=${port}`,
  `--user-data-dir=${profile}`, 'about:blank'
], { stdio: 'ignore' });

try {
  for (let i = 0; i < 80; i++) {
    try { const r = await fetch(`${endpoint}/json/version`); if (r.ok) break; } catch {}
    await sleep(100);
  }
  const tab = await (await fetch(`${endpoint}/json/new?about:blank`, { method: 'PUT' })).json();
  const ws = new WebSocket(tab.webSocketDebuggerUrl);
  await new Promise((res, rej) => { ws.addEventListener('open', res, { once: true }); ws.addEventListener('error', rej, { once: true }); });

  let id = 0;
  const pending = new Map();
  ws.addEventListener('message', e => {
    const m = JSON.parse(String(e.data));
    if (m.id) {
      const p = pending.get(m.id);
      pending.delete(m.id);
      m.error ? p.reject(new Error(m.error.message)) : p.resolve(m.result);
    }
  });
  const send = (method, params = {}) => new Promise((resolve, reject) => {
    const i = ++id;
    pending.set(i, { resolve, reject });
    ws.send(JSON.stringify({ id: i, method, params }));
  });
  const evalJs = async (expression) => {
    const res = await send('Runtime.evaluate', { expression, returnByValue: true });
    return res?.result?.value;
  };

  await send('Page.enable');
  await send('Runtime.enable');
  await send('Emulation.setDeviceMetricsOverride', {
    width: 390, height: 844, deviceScaleFactor: 2, mobile: true, screenWidth: 390, screenHeight: 844
  });

  await send('Page.navigate', { url: `http://127.0.0.1:${httpPort}/` });
  await sleep(2200);

  // Clean snapshot helper: clones #app, syncs form input values,
  // computes SVG dimensions & resolves images to base64
  const captureFrameHtml = async (frameClass, activeScreen, showModal) => {
    return await evalJs(`(() => {
      const assetMap = ${JSON.stringify(assetMap)};
      const srcFrame = document.getElementById('app');
      const clone = srcFrame.cloneNode(true);
      clone.className = 'app figma-device-frame ${frameClass}';
      clone.removeAttribute('id');
      clone.removeAttribute('style');

      // Sync live input values
      const liveInputs = srcFrame.querySelectorAll('input, textarea');
      const cloneInputs = clone.querySelectorAll('input, textarea');
      for (let i = 0; i < liveInputs.length; i++) {
        const li = liveInputs[i], ci = cloneInputs[i];
        if (!ci) continue;
        if (li.tagName === 'TEXTAREA') {
          ci.textContent = li.value;
        } else {
          ci.setAttribute('value', li.value);
        }
      }

      // Compute explicit dimensions on all SVGs so Figma html.to.design preserves icons accurately
      const liveSvgs = srcFrame.querySelectorAll('svg');
      const cloneSvgs = clone.querySelectorAll('svg');
      for (let i = 0; i < liveSvgs.length; i++) {
        const ls = liveSvgs[i], cs = cloneSvgs[i];
        if (!cs) continue;
        const r = ls.getBoundingClientRect();
        if (r.width > 0 && r.height > 0) {
          cs.setAttribute('width', Math.round(r.width));
          cs.setAttribute('height', Math.round(r.height));
        }
      }

      // Inline all image src as base64 data URIs
      clone.querySelectorAll('img').forEach(img => {
        const raw = img.getAttribute('src') || '';
        for (const [k, v] of Object.entries(assetMap)) {
          if (raw.endsWith(k)) img.setAttribute('src', v);
        }
      });

      // Set screen visibility explicitly
      clone.querySelectorAll('.screen').forEach(sc => {
        const name = sc.getAttribute('data-screen');
        sc.removeAttribute('style');
        if (name === ${JSON.stringify(activeScreen)}) {
          sc.classList.add('is-active');
          sc.classList.remove('is-exiting');
          sc.setAttribute('aria-hidden', 'false');
          sc.removeAttribute('hidden');
        } else {
          sc.classList.remove('is-active', 'is-exiting');
          sc.setAttribute('aria-hidden', 'true');
          sc.setAttribute('hidden', '');
        }
      });

      // Handle modal visibility
      const bd = clone.querySelector('#modal-backdrop');
      const sh = clone.querySelector('#bottom-sheet');
      if (${showModal ? 'true' : 'false'}) {
        if (bd) bd.removeAttribute('hidden');
        if (sh) sh.removeAttribute('hidden');
      } else {
        if (bd) bd.setAttribute('hidden', '');
        if (sh) sh.setAttribute('hidden', '');
      }

      clone.querySelectorAll('script').forEach(s => s.remove());
      return clone.outerHTML;
    })()`);
  };

  const frames = [];

  // 01 - Your Wallet
  frames.push({
    label: '01 - Your Wallet',
    html: await captureFrameHtml('frame-01-wallet', 'wallet', false)
  });

  // 02 - Activity
  await evalJs(`document.querySelector('[data-tab="activity"]').click()`);
  await sleep(600);
  frames.push({
    label: '02 - Activity',
    html: await captureFrameHtml('frame-02-activity', 'activity', false)
  });

  // 03 - Budgets & Guardrails
  await evalJs(`document.querySelector('[data-tab="profile"]').click()`);
  await sleep(600);
  frames.push({
    label: '03 - Budgets & Guardrails',
    html: await captureFrameHtml('frame-03-budgets', 'profile', false)
  });

  // 04 - AI Copilot
  await evalJs(`document.querySelector('[data-tab="ai"]').click()`);
  await sleep(600);
  frames.push({
    label: '04 - AI Copilot',
    html: await captureFrameHtml('frame-04-ai', 'ai', false)
  });

  // Back to Wallet for all modals (Row 2)
  await evalJs(`document.querySelector('[data-tab="wallet"]').click()`);
  await sleep(600);

  // 05 - Modal: Pay Merchant (Post-QR Scan)
  await evalJs(`document.querySelector('button[data-action="add-money"]').click()`);
  await sleep(350);
  await evalJs(`(() => {
    const inp = document.getElementById('qr-raw-input');
    inp.value = 'upi://pay?pa=bluetokai@okicici&pn=Blue%20Tokai%20Coffee&am=280.00&cu=INR&mc=5814&tr=BT20261204&orgid=159002&sign=MEUCIQD9signed';
    document.querySelector('#qr-paste-form button[type="submit"]').click();
  })()`);
  await sleep(350);
  frames.push({
    label: '05 - Modal: Pay Merchant (Post-QR Scan)',
    html: await captureFrameHtml('frame-05-pay-merchant', 'wallet', true)
  });
  await evalJs(`document.getElementById('bottom-sheet-close').click()`);
  await sleep(250);

  // 06 - Modal: Send Money
  await evalJs(`document.querySelector('button[data-action="transfer"]').click()`);
  await sleep(350);
  await evalJs(`(() => {
    document.getElementById('send-amount').value = '450.00';
    document.getElementById('send-vpa').value = 'rahul@okaxis';
    document.getElementById('send-name').value = 'Rahul Sharma';
  })()`);
  frames.push({
    label: '06 - Modal: Send Money',
    html: await captureFrameHtml('frame-06-send-money', 'wallet', true)
  });

  // 07 - Modal: Confirm Payment
  await evalJs(`document.querySelector('#send-money-form button[type="submit"]').click()`);
  await sleep(350);
  frames.push({
    label: '07 - Modal: Confirm Payment',
    html: await captureFrameHtml('frame-07-confirm-payment', 'wallet', true)
  });

  // 08 - Modal: Paid Return Confirmation
  await evalJs(`document.querySelector('[data-sheet-action="confirm-send-pay"]').click()`);
  await sleep(450);
  frames.push({
    label: '08 - Modal: Paid Return Confirmation',
    html: await captureFrameHtml('frame-08-paid-return', 'wallet', true)
  });
  // Cancel so seed wallet stays pristine
  await evalJs(`(() => { const b = document.querySelector('[data-cancel-attempt]'); if (b) b.click(); })()`);
  await sleep(250);

  // 09 - Modal: Add Expense (Manual & CSV)
  await evalJs(`document.querySelector('button[data-action="card-add"]').click()`);
  await sleep(350);
  await evalJs(`(() => {
    const body = document.getElementById('bottom-sheet-body');
    const csvBlock = document.createElement('label');
    csvBlock.className = 'sheet-file-card';
    csvBlock.innerHTML = '<span class="sheet-item-title">Or Import Bank / UPI Statement (.csv)</span><span class="bottom-sheet__subtitle">Processed 100% on-device with OTP &amp; duplicate protection</span>';
    body.appendChild(csvBlock);
  })()`);
  frames.push({
    label: '09 - Modal: Add Expense (Manual & CSV)',
    html: await captureFrameHtml('frame-09-add-expense', 'wallet', true)
  });
  await evalJs(`document.getElementById('bottom-sheet-close').click()`);
  await sleep(250);

  // 10 - Modal: Auto-Track UPI Setup (render complete Android 3-step setup card cleanly)
  await evalJs(`document.querySelector('button[data-action="add-account"]').click()`);
  await sleep(350);
  await evalJs(`(() => {
    const body = document.getElementById('bottom-sheet-body');
    body.innerHTML = \`
      <div class="approval-card">
        <span class="status-pill"><span class="status-dot is-warn"></span>Setup Required</span>
        <p class="bottom-sheet__subtitle">Reads GPay, PhonePe, Paytm, bank apps &amp; SMS locally. OTPs, promos and collect requests are discarded on-device.</p>
        <div class="approval-kv"><span>Notification Access</span><span><em class="status-dot is-active" style="display:inline-block;margin-right:6px;"></em>Active</span></div>
        <div class="approval-kv"><span>Background Service</span><span>Connected</span></div>
        <div class="approval-kv"><span>Battery Optimization</span><span><em class="status-dot is-warn" style="display:inline-block;margin-right:6px;"></em>Restricted</span></div>
      </div>
      <div class="sheet-form">
        <button class="sheet-btn-compact pressable" type="button">1. Allow Restricted Settings (App Info)</button>
        <button class="sheet-btn-compact pressable" type="button">2. Enable Notification Access</button>
        <button class="sheet-btn-compact pressable" type="button">3. Disable Battery Optimization</button>
        <button class="sheet-btn-primary pressable" type="button">Check Queued Alerts</button>
      </div>
    \`;
  })()`);
  frames.push({
    label: '10 - Modal: Auto-Track UPI Setup',
    html: await captureFrameHtml('frame-10-autotrack', 'wallet', true)
  });
  await evalJs(`document.getElementById('bottom-sheet-close').click()`);
  await sleep(250);

  // 11 - Modal: Alerts & Bills
  await evalJs(`document.querySelector('button[data-action="notifications"]').click()`);
  await sleep(350);
  frames.push({
    label: '11 - Modal: Alerts & Bills',
    html: await captureFrameHtml('frame-11-alerts', 'wallet', true)
  });
  await evalJs(`document.getElementById('bottom-sheet-close').click()`);
  await sleep(250);

  // 12 - Modal: Transaction Detail
  await evalJs(`document.querySelector('#wallet-tx-list .tx-card').click()`);
  await sleep(350);
  frames.push({
    label: '12 - Modal: Transaction Detail',
    html: await captureFrameHtml('frame-12-txn-detail', 'wallet', true)
  });
  await evalJs(`document.getElementById('bottom-sheet-close').click()`);
  await sleep(250);

  // 13 - Modal: Receipt Inbox (import real unknown VPA row via CSV file input so Figma shows live pending card!)
  await evalJs(`document.querySelector('button[data-action="card-add"]').click()`);
  await sleep(250);
  await evalJs(`document.querySelector('[data-ingest-tab="csv"]').click()`);
  await sleep(250);
  await evalJs(`(() => {
    const inp = document.getElementById('csv-file-input');
    const dt = new DataTransfer();
    dt.items.add(new File(['date,description,vpa,amount,type\\n2026-12-04,,paytmqr992@paytm,185.00,DEBIT\\n'], 'upi.csv', { type: 'text/csv' }));
    inp.files = dt.files;
    inp.dispatchEvent(new Event('change', { bubbles: true }));
  })()`);
  await sleep(450);
  await evalJs(`document.getElementById('profile-inbox-link').click()`);
  await sleep(350);
  frames.push({
    label: '13 - Modal: Receipt Inbox',
    html: await captureFrameHtml('frame-13-receipt-inbox', 'wallet', true)
  });

  const row1Html = frames.slice(0, 4).map(f => `
    <div class="figma-artboard-col">
      <div class="figma-frame-label">${f.label}</div>
      ${f.html}
    </div>
  `).join('\n');

  const row2Html = frames.slice(4).map(f => `
    <div class="figma-artboard-col">
      <div class="figma-frame-label">${f.label}</div>
      ${f.html}
    </div>
  `).join('\n');

  const exportDoc = `<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8">
  <title>Pece — Complete Figma Design Export (All Screens &amp; Modals)</title>
  <style>
${rawCss}

/* Figma Artboard Layout Overrides */
html, body {
  margin: 0;
  padding: 0;
  width: max-content;
  height: auto;
  min-height: 100vh;
  background: #141416 !important;
  overflow: auto !important;
  display: block !important;
}

.figma-canvas {
  display: flex;
  flex-direction: column;
  gap: 56px;
  padding: 48px;
  background: #141416;
  width: max-content;
}

.figma-section-title {
  margin: 0 0 20px;
  font-family: -apple-system, BlinkMacSystemFont, "SF Pro Display", "Inter", sans-serif;
  font-size: 20px;
  font-weight: 600;
  letter-spacing: -0.02em;
  color: #ffffff;
}

.figma-row {
  display: flex;
  flex-direction: row;
  align-items: flex-start;
  gap: 48px;
}

.figma-artboard-col {
  display: flex;
  flex-direction: column;
  gap: 14px;
  flex: 0 0 390px;
}

.figma-frame-label {
  font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", "Inter", sans-serif;
  font-size: 14px;
  font-weight: 600;
  color: rgba(255, 255, 255, 0.86);
  letter-spacing: -0.01em;
}

.figma-device-frame {
  position: relative !important;
  width: 390px !important;
  height: 844px !important;
  min-width: 390px !important;
  min-height: 844px !important;
  max-width: 390px !important;
  max-height: 844px !important;
  border-radius: 44px !important;
  overflow: hidden !important;
  box-shadow: 0 28px 80px rgba(0, 0, 0, 0.72) !important;
  border: 1px solid rgba(255, 255, 255, 0.08) !important;
  --safe-top: 0px !important;
  --safe-bottom: 16px !important;
}

.figma-device-frame .screen {
  position: absolute !important;
  inset: 0 !important;
  transition: none !important;
}

.figma-device-frame .screen.is-active {
  transform: none !important;
  opacity: 1 !important;
  z-index: 2 !important;
  visibility: visible !important;
}

.figma-device-frame .bottom-sheet {
  animation: none !important;
}
  </style>
</head>
<body>
  <main class="figma-canvas" id="pece-figma-artboard">
    <section id="row-1-main-screens">
      <h1 class="figma-section-title">Row 1 — Main Screens (01–04)</h1>
      <div class="figma-row">${row1Html}</div>
    </section>
    <section id="row-2-modal-sheets">
      <h1 class="figma-section-title">Row 2 — Modal Popups &amp; Bottom Sheets (05–13)</h1>
      <div class="figma-row">${row2Html}</div>
    </section>
  </main>
</body>
</html>
`;

  const outPath = path.join(os.homedir(), 'Downloads', 'PECE-figma-export.html');
  await writeFile(outPath, exportDoc, 'utf8');

  // Verify the exported static HTML in headless Chrome!
  await send('Emulation.setDeviceMetricsOverride', {
    width: 4120, height: 1980, deviceScaleFactor: 1, mobile: false, screenWidth: 4120, screenHeight: 1980
  });
  await send('Page.navigate', { url: `file://${outPath}` });
  await sleep(1000);
  const check = await evalJs(`(() => ({
    scripts: document.querySelectorAll('script').length,
    frames: document.querySelectorAll('.figma-device-frame').length,
    selects: document.querySelectorAll('select').length,
    brokenImgs: Array.from(document.querySelectorAll('img')).filter(i => !i.complete || i.naturalWidth === 0).length
  }))()`);
  const shot = await send('Page.captureScreenshot', { format: 'png', captureBeyondViewport: true });
  await writeFile('.work/pece-figma-v2-check.png', Buffer.from(shot.data, 'base64'));
  console.log('FIGMA_EXPORT_CHECK=' + JSON.stringify(check));
  ws.close();
} finally {
  chrome.kill('SIGTERM');
  srv.kill('SIGTERM');
  await sleep(200);
  spawn('pkill', ['-f', `user-data-dir=${profile}`], { stdio: 'ignore' }).unref();
}
