import { spawn } from 'node:child_process';
import { rm, writeFile } from 'node:fs/promises';

const sleep = ms => new Promise(r => setTimeout(r, ms));
const port = 9225;
const httpPort = 4179;
const endpoint = `http://127.0.0.1:${port}`;
const profile = '/tmp/pece-cdp-sheets';
await rm(profile, { recursive: true, force: true });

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
  const errors = [];
  ws.addEventListener('message', e => {
    const m = JSON.parse(String(e.data));
    if (m.id) {
      const p = pending.get(m.id);
      pending.delete(m.id);
      m.error ? p.reject(new Error(m.error.message)) : p.resolve(m.result);
    } else if (m.method === 'Runtime.exceptionThrown') {
      errors.push('RuntimeException: ' + JSON.stringify(m.params.exceptionDetails));
    } else if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'error') {
      errors.push('ConsoleError: ' + JSON.stringify(m.params.args));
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
  const snap = async (file) => {
    const res = await send('Page.captureScreenshot', { format: 'png' });
    await writeFile(file, Buffer.from(res.data, 'base64'));
  };

  await send('Page.enable');
  await send('Runtime.enable');
  await send('Emulation.setDeviceMetricsOverride', {
    width: 390, height: 844, deviceScaleFactor: 2, mobile: true, screenWidth: 390, screenHeight: 844
  });

  await send('Page.navigate', { url: `http://127.0.0.1:${httpPort}/` });
  await sleep(2200);
  await snap('.work/sheet_00_wallet.png');

  // 1. Scan & Pay
  await evalJs(`document.querySelector('button[data-action="add-money"]').click()`);
  await sleep(350);
  await snap('.work/sheet_01_scan_pay.png');
  const select1 = await evalJs(`document.querySelectorAll('#bottom-sheet select').length`);

  // 2. Demo Blue Tokai QR -> Pay Merchant
  await evalJs(`document.querySelector('[data-demo-qr]').click()`);
  await sleep(350);
  await snap('.work/sheet_02_qr_review.png');
  const select2 = await evalJs(`document.querySelectorAll('#bottom-sheet select').length`);

  // 3. Submit QR payment -> Paid ₹280.00 to Blue Tokai Coffee?
  await evalJs(`document.querySelector('#qr-pay-form button[type="submit"]').click()`);
  await sleep(350);
  await snap('.work/sheet_03_paid_confirm.png');

  // 4. Simulate Bank SMS arrival -> Auto-Patch logs once & closes sheet
  const balBefore = await evalJs(`document.getElementById('balance-amount').textContent`);
  const txCountBefore = await evalJs(`document.querySelectorAll('#wallet-tx-list .tx-card').length`);
  await evalJs(`document.querySelector('[data-simulate-live-alert]').click()`);
  await sleep(350);
  const balAfter = await evalJs(`document.getElementById('balance-amount').textContent`);
  const txCountAfter = await evalJs(`document.querySelectorAll('#wallet-tx-list .tx-card').length`);

  // 5. Send Money
  await evalJs(`document.querySelector('button[data-action="transfer"]').click()`);
  await sleep(350);
  await snap('.work/sheet_04_send_money.png');
  const select4 = await evalJs(`document.querySelectorAll('#bottom-sheet select').length`);

  // 6. Confirm Payment
  await evalJs(`document.querySelector('#send-money-form button[type="submit"]').click()`);
  await sleep(350);
  await snap('.work/sheet_05_confirm_payment.png');
  await evalJs(`document.getElementById('bottom-sheet-close').click()`);
  await sleep(250);

  // 7. Auto-Track UPI
  await evalJs(`document.querySelector('button[data-action="add-account"]').click()`);
  await sleep(350);
  await snap('.work/sheet_06_autotrack.png');
  await evalJs(`document.getElementById('bottom-sheet-close').click()`);
  await sleep(250);

  // 8. Add Expense (Manual)
  await evalJs(`document.querySelector('button[data-action="card-add"]').click()`);
  await sleep(350);
  await snap('.work/sheet_07_add_expense.png');
  const select7 = await evalJs(`document.querySelectorAll('#bottom-sheet select').length`);

  console.log(JSON.stringify({
    selectCounts: [select1, select2, select4, select7],
    balBefore,
    balAfter,
    txCountBefore,
    txCountAfter,
    errors
  }, null, 2));

  ws.close();
} finally {
  chrome.kill('SIGTERM');
  srv.kill('SIGTERM');
  await sleep(200);
  spawn('pkill', ['-f', `user-data-dir=${profile}`], { stdio: 'ignore' }).unref();
}
