// How fast do the windows answer? Measures an installed ODM on Windows, to compare two versions on one machine.
//   node test/e2e/speed.js <ODM.exe> <its data folder>
// The data folder is overwritten: only for test machines.
const { chromium } = require('playwright');
const { execFileSync, spawn } = require('child_process');
const crypto = require('crypto');
const fs = require('fs');
const http = require('http');
const os = require('os');
const path = require('path');

const [exe, data] = process.argv.slice(2).map((p) => path.resolve(p));
const PORT = 9341;
const dl = fs.mkdtempSync(path.join(os.tmpdir(), 'odm-speed-'));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const median = (a) => [...a].sort((x, y) => x - y)[Math.floor(a.length / 2)];
const env = { ...process.env, ODM_TEST_PORT: String(PORT) };
const start = () => spawn(exe, [`--remote-debugging-port=${PORT}`], { env, detached: true, stdio: 'ignore' }).unref();
const targets = () => fetch(`http://127.0.0.1:${PORT}/json`).then((r) => r.json(), () => []);

async function until(what, fn, ms = 30000) {
  const end = Date.now() + ms;
  for (;;) {
    const v = await fn().catch(() => null);
    if (v) return v;
    if (Date.now() > end) throw new Error('Timed out: ' + what);
    await sleep(20);
  }
}

// from launching to a visible list
async function opened(t) {
  await until('the window', async () => (await targets()).some((x) => x.type === 'page' && x.url.includes('index.html')));
  const app = await chromium.connectOverCDP(`http://127.0.0.1:${PORT}`);
  const page = await until('the page', async () => app.contexts().flatMap((c) => c.pages()).find((p) => p.url().includes('index.html')));
  await page.waitForFunction(() => document.querySelectorAll('.row').length > 100 && document.visibilityState === 'visible');
  return { app, page, ms: Date.now() - t };
}

(async () => {
  const items = Array.from({ length: 300 }, (_, i) => {
    const name = `file-${i}.${['zip', 'pdf', 'mp4', 'exe'][i % 4]}`;
    return { id: 'x' + i, kind: 'http', url: 'https://a.test/' + name, finalUrl: null, fileName: name, savePath: path.join(dl, name), dir: dl,
      category: ['compressed', 'pdf', 'video', 'program'][i % 4], size: 1e6 * i, downloaded: 1e6 * i, status: 'completed', created: 1e12 + i * 1e7, completedAt: 1e12 + i * 1e7, segments: [], headers: {} };
  });
  fs.mkdirSync(data, { recursive: true });
  fs.writeFileSync(path.join(data, 'downloads.json'), JSON.stringify(items));
  fs.writeFileSync(path.join(data, 'settings.json'), JSON.stringify({ downloadRoot: dl, theme: 'light', autoCheckUpdates: false, showProgressWindow: false }));
  const block = crypto.randomBytes(1 << 20), size = 3000 * block.length;
  const site = http.createServer((q, r) => {
    const m = /bytes=(\d+)-(\d*)/.exec(q.headers.range || 'bytes=0-');
    const from = +m[1], to = m[2] ? +m[2] : size - 1;
    r.writeHead(206, { 'content-length': to - from + 1, 'content-range': `bytes ${from}-${to}/${size}`, etag: '"1"' });
    let left = to - from + 1;
    (function next() { // about 5 MB/s for each connection
      if (r.destroyed || left <= 0) return r.end();
      const n = Math.min(left, 65536);
      r.write(block.subarray(0, n));
      left -= n;
      setTimeout(next, 12);
    })();
  });
  await new Promise((r) => site.listen(0, '127.0.0.1', r));

  const out = {};
  start();
  let { app, page, ms } = await opened(Date.now());
  out['start, first time'] = ms;
  await sleep(1500);
  const later = page.getByRole('button', { name: 'Later' });
  if (await later.isVisible()) await later.click();

  // time from the click until the next picture is drawn
  await page.evaluate(() => {
    window.times = [];
    const measure = (e) => {
      const t = e.timeStamp;
      requestAnimationFrame(() => requestAnimationFrame(() => window.times.push(performance.now() - t)));
    };
    for (const type of ['mousedown', 'click', 'input']) document.addEventListener(type, measure, true);
  });
  const answer = async (n, act) => {
    const all = [];
    for (let i = 0; i < n; i++) {
      await page.evaluate(() => { window.times = []; });
      await act(i);
      await sleep(250);
      all.push(Math.max(...(await page.evaluate(() => window.times)), 0));
    }
    return median(all);
  };
  const nav = page.locator('.nav-item[data-view]');
  const tests = async (when) => {
    out[`${when}: select a file`] = await answer(8, (i) => page.locator('.row').nth(1 + (i % 6)).click({ position: { x: 200, y: 20 } }));
    out[`${when}: open Add URL`] = await answer(5, async () => { await page.keyboard.press('Escape'); await sleep(150); await page.locator('.cmd', { hasText: 'Add URL' }).first().click(); });
    await page.keyboard.press('Escape');
    if (await nav.count()) out[`${when}: change category`] = await answer(6, (i) => nav.nth(1 + (i % 3)).click());
    if (await nav.count()) await nav.nth(0).click();
    await sleep(300);
    out[`${when}: ask the app (state)`] = await page.evaluate(async () => {
      const all = [];
      for (let i = 0; i < 15; i++) { const t = performance.now(); await window.odm.invoke('state'); all.push(performance.now() - t); }
      return all.sort((a, b) => a - b)[7];
    });
    const scrolling = page.evaluate(() => new Promise((done) => {
      const gaps = []; let last = performance.now(); const end = last + 1500;
      const el = document.querySelector('.row').closest('#list').parentElement;
      (function f(t) { gaps.push(t - last); last = t; el.scrollTop += 25; document.querySelector('#list').scrollTop += 25; t < end ? requestAnimationFrame(f) : done(gaps.slice(2)); })(last);
    }));
    const gaps = await scrolling;
    out[`${when}: scrolling, pictures per second`] = 1000 / (gaps.reduce((a, b) => a + b, 0) / gaps.length);
    out[`${when}: scrolling, longest gap`] = Math.max(...gaps);
  };
  await tests('idle');
  const id = await page.evaluate((u) => window.odm.invoke('add', { url: u }), `http://127.0.0.1:${site.address().port}/big.zip`);
  await sleep(2500);
  await tests('downloading');
  const cpu = +execFileSync('powershell', ['-NoProfile', '-Command', `(Get-Counter '\\Processor(_Total)\\% Processor Time' -SampleInterval 3).CounterSamples[0].CookedValue`], { encoding: 'utf8' });
  out['downloading: whole PC busy (%)'] = cpu;

  const small = [];
  for (let i = 0; i < 4; i++) {
    const t = Date.now();
    page.evaluate((i) => window.odm.invoke('show-progress', i), id).catch(() => {});
    const p = await until('the progress window', async () => app.contexts().flatMap((c) => c.pages()).find((p) => p.url().includes('progress.html')));
    await p.waitForFunction(() => /MB/.test(document.body.innerText) && document.visibilityState === 'visible');
    small.push(Date.now() - t);
    await p.close().catch(() => {});
    await sleep(600);
  }
  out['open a progress window'] = median(small);
  await page.evaluate((i) => window.odm.invoke('pause', [i]), id);
  await sleep(500);

  await app.close().catch(() => {});
  execFileSync('taskkill', ['/IM', path.basename(exe), '/T', '/F'], { stdio: 'pipe' });
  await sleep(2500);
  start();
  ({ app, page, ms } = await opened(Date.now()));
  out['start, second time'] = ms;
  execFileSync('taskkill', ['/IM', path.basename(exe), '/T', '/F'], { stdio: 'pipe' });
  console.log(`== ${path.basename(exe)}`);
  for (const [k, v] of Object.entries(out)) console.log(`${k.padEnd(48)} ${v.toFixed(1)}`);
  process.exit(0);
})().catch((e) => { console.log(e.stack); process.exit(1); });
