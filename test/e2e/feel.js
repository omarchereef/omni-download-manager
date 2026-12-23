// Real mouse on a real desktop: does a hover come at once and stay, does scrolling start at once, is there Mica?
//   node test/e2e/feel.js <ODM.exe> <its data folder> <name> <input.exe> <pictures folder>
const { chromium } = require('playwright');
const { execFileSync, spawn } = require('child_process');
const fs = require('fs');
const path = require('path');

const [exe, data, name, input, shots] = process.argv.slice(2);
const PORT = 9342;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const mouse = (...a) => execFileSync(input, a.map(String), { encoding: 'utf8' }).trim().split(/\r?\n/);
const kill = () => { try { execFileSync('taskkill', ['/IM', path.basename(exe), '/T', '/F'], { stdio: 'pipe' }); } catch {} };

(async () => {
  kill();
  await sleep(1500);
  const items = Array.from({ length: 300 }, (_, i) => ({ id: 'x' + i, kind: 'http', url: 'https://a.test/' + i, finalUrl: null, fileName: `file-${i}.zip`, savePath: `C:\\x\\${i}.zip`, dir: 'C:\\x',
    category: 'compressed', size: 1e6, downloaded: 1e6, status: 'completed', created: 1e12 + i, completedAt: 1e12, segments: [], headers: {} }));
  fs.mkdirSync(data, { recursive: true });
  fs.writeFileSync(path.join(data, 'downloads.json'), JSON.stringify(items));
  fs.writeFileSync(path.join(data, 'settings.json'), JSON.stringify({ downloadRoot: 'C:\\x', theme: 'light', autoCheckUpdates: false }));
  spawn(exe, [`--remote-debugging-port=${PORT}`], { env: { ...process.env, ODM_TEST_PORT: String(PORT) }, detached: true, stdio: 'ignore' }).unref();
  let page;
  for (let i = 0; i < 150 && !page; i++) {
    await sleep(200);
    const app = await chromium.connectOverCDP(`http://127.0.0.1:${PORT}`).catch(() => null);
    page = app && app.contexts().flatMap((c) => c.pages()).find((p) => p.url().includes('index.html'));
  }
  await page.waitForFunction(() => document.querySelectorAll('.row').length > 100);
  await sleep(1500);
  await page.evaluate(() => {
    localStorage.setItem('odm-engine-asked', '1');
    window.seen = [];
    const log = (what) => window.seen.push([Date.now(), what]);
    document.addEventListener('mouseover', (e) => log('over ' + (e.target.dataset?.w || e.target.className?.baseVal || e.target.className || e.target.tagName)), true);
    document.documentElement.addEventListener('mouseleave', () => log('LEFT THE PAGE'));
    document.addEventListener('wheel', () => log('wheel'), { capture: true, passive: true });
    document.addEventListener('scroll', () => log('scroll'), true);
    const later = [...document.querySelectorAll('button')].find((b) => b.textContent === 'Later');
    if (later) later.click();
  });
  await sleep(500);
  // where the page is on the screen
  const win = await page.evaluate(() => ({ x: screenX, y: screenY, w: innerWidth, h: innerHeight, ow: outerWidth, oh: outerHeight, dpr: devicePixelRatio }));
  const X = win.x + (win.ow - win.w) / 2, Y = win.y + (win.oh - win.h);
  const seen = async (t) => (await page.evaluate(() => window.seen.splice(0))).map(([at, what]) => `${at - t}ms ${what}`);
  const start = (lines) => +lines[0].split(' ')[1];
  console.log(`\n==== ${name}  ${JSON.stringify(win)}`);
  mouse('click', X + win.w / 2, Y + win.h - 12);
  await sleep(600);
  mouse('shot', 0, 0, path.join(shots, name + '-active.png'));

  const row = await page.evaluate(() => { const r = document.querySelectorAll('.row')[4].getBoundingClientRect(); return [r.left, r.top, r.width, r.height]; });
  await seen(0);
  for (let i = 0; i < 2; i++) {
    const h = mouse('hover', X + row[0] + 260, Y + row[1] + 30, X + row[0] + 420, Y + row[1] + 8);
    console.log(' row hover, colours: ' + h.slice(1).join(' | '));
    console.log('   page: ' + (await seen(start(h))).slice(-6).join(' | '));
    mouse('click', X + win.w / 2, Y + win.h - 12);
    await sleep(300);
  }
  await seen(0);
  const c = mouse('hover', X + win.w - 23, Y + 20, X + win.w - 38, Y + 6);
  console.log(' close hover, colours: ' + c.slice(1).join(' | '));
  mouse('shot', 0, 0, path.join(shots, name + '-close.png'));
  console.log('   page: ' + (await seen(start(c))).slice(-8).join(' | '));
  for (let i = 0; i < 3; i++) {
    await seen(0);
    const w = mouse('wheel', X + row[0] + 260, Y + row[1] + 30);
    await sleep(700);
    const s = await seen(start(w));
    const first = (k) => (s.find((l) => l.endsWith(' ' + k)) || 'never');
    console.log(` wheel: page told ${first('wheel')}, scrolled ${first('scroll')}, ${s.filter((l) => l.endsWith('scroll')).length} steps, last ${s.filter((l) => l.endsWith('scroll')).pop()}`);
    await page.evaluate(() => { for (const e of document.querySelectorAll('*')) if (e.scrollTop) e.scrollTop = 0; });
    await sleep(200);
  }
  kill();
  process.exit(0);
})().catch((e) => { console.log(name, e.stack); kill(); process.exit(1); });
