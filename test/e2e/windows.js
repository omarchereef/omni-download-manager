// Installs the test build on a real Windows and uses it like a person would, with a real browser and extension.
//   node test/e2e/windows.js <installer.exe>
const { chromium } = require('playwright');
const { execFileSync, spawn } = require('child_process');
const assert = require('assert');
const crypto = require('crypto');
const fs = require('fs');
const http = require('http');
const os = require('os');
const path = require('path');

const ROOT = path.join(__dirname, '..', '..');
const installer = path.resolve(process.argv[2]);
const work = fs.mkdtempSync(path.join(os.tmpdir(), 'odm-e2e-'));
const shots = path.join(ROOT, 'dist', 'shots');
const real = path.join(work, 'real'), data = path.join(work, 'data'), dl = path.join(work, 'dl');
const programs = path.join(process.env.LOCALAPPDATA, 'Programs', 'Omni Download Manager Beta');
const exe = path.join(programs, 'ODM-Beta.exe');
for (const d of [shots, real, dl]) fs.mkdirSync(d, { recursive: true });

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function until(what, fn, ms = 30000) {
  const end = Date.now() + ms;
  let last;
  for (;;) {
    try { const v = await fn(); if (v) return v; } catch (e) { last = e; }
    if (Date.now() > end) throw new Error(`Timed out: ${what}${last ? ' (' + last.message + ')' : ''}`);
    await sleep(150);
  }
}
const sha = (b) => crypto.createHash('sha256').update(b).digest('hex');
const ps = (cmd) => execFileSync('powershell', ['-NoProfile', '-Command', cmd], { encoding: 'utf8' }).trim();
const whole = (p) => p.evaluate(() => [...document.images].filter((i) => i.complete && !i.naturalWidth).map((i) => i.src)).then((broken) => assert.deepEqual(broken, []));
const screen = (name) => ps(`Add-Type -AssemblyName System.Windows.Forms,System.Drawing; $b=[Windows.Forms.Screen]::PrimaryScreen.Bounds; $i=New-Object Drawing.Bitmap $b.Width,$b.Height; [Drawing.Graphics]::FromImage($i).CopyFromScreen(0,0,0,0,$i.Size); $i.Save('${path.join(shots, name + '.png')}')`);

// ---------- a web site ----------
const files = {
  '/big.zip': { data: crypto.randomBytes(40e6), slow: true },
  '/report.pdf': { data: crypto.randomBytes(3e6) },
  '/private.zip': { data: crypto.randomBytes(9e6), cookie: 'sid=topsecret', slow: true },
  '/photo.png': { data: fs.readFileSync(path.join(ROOT, 'docs', 'screenshot-list.png')) },
  '/setup.exe': { data: fs.readFileSync(installer) },
};
const releases = {};
const site = http.createServer((q, r) => {
  const p = q.url.split('?')[0];
  if (p === '/') { r.writeHead(200, { 'content-type': 'text/html', 'set-cookie': 'sid=topsecret; Path=/' }); return r.end('<title>Shop</title><a id=a href=/report.pdf download>report</a> <a id=b href=/private.zip download>private</a>'); }
  if (releases[p]) { r.writeHead(200, { 'content-type': 'application/json' }); return r.end(JSON.stringify(releases[p])); }
  const f = files[p] || (fs.existsSync(path.join(work, 'media' + p)) && p.length > 1 ? { data: fs.readFileSync(path.join(work, 'media' + p)) } : null);
  if (!f) { r.writeHead(404); return r.end(); }
  if (f.cookie && !(q.headers.cookie || '').includes(f.cookie)) { r.writeHead(403); return r.end(); }
  const m = /bytes=(\d+)-(\d*)/.exec(q.headers.range || '');
  const from = m ? +m[1] : 0, to = m && m[2] ? Math.min(+m[2], f.data.length - 1) : f.data.length - 1;
  r.writeHead(m ? 206 : 200, { 'content-length': to - from + 1, 'accept-ranges': 'bytes', etag: '"1"', ...(m ? { 'content-range': `bytes ${from}-${to}/${f.data.length}` } : {}) });
  if (q.method === 'HEAD') return r.end();
  let at = from;
  (function next() {
    if (r.destroyed) return;
    if (at > to) return r.end();
    r.write(f.data.subarray(at, Math.min(at + 65536, to + 1)));
    at += 65536;
    f.slow ? setTimeout(next, 25) : setImmediate(next);
  })();
});

const env = { ...process.env, ODM_DATA_DIR: data, ODM_REAL_DIR: real, ODM_TEST_PORT: '9333' };
let app, url;
const pages = () => app.contexts().flatMap((c) => c.pages());
const page = (part, ms) => until('window ' + part, () => pages().find((p) => p.url().includes(part)), ms);
const connect = () => until('ODM’s windows', async () => (app = await chromium.connectOverCDP('http://127.0.0.1:9333')), 40000);
const ask = (p, ...a) => p.evaluate((a) => window.odm.invoke(...a), a);
const state = async () => ask(await page('index.html'), 'state');
const item = async (name) => (await state()).items.find((i) => i.fileName === name);
const finished = (name, ms) => until(name + ' finished', async () => { const i = await item(name); assert(!i || i.status !== 'error', i && i.error); return i && i.status === 'completed' && i; }, ms);
const ping = () => fetch('http://127.0.0.1:6812/api/ping').then((r) => r.json());
const memory = () => {
  const list = JSON.parse(ps(`$all=Get-CimInstance Win32_Process | Select ProcessId,ParentProcessId,Name; $ids=@(($all | ? Name -eq 'ODM-Beta.exe').ProcessId); do { $n=$ids.Count; $ids=@($ids + ($all | ? { $ids -contains $_.ParentProcessId }).ProcessId | Select -Unique) } while ($ids.Count -ne $n); ConvertTo-Json @(Get-Process -Id $ids -ErrorAction SilentlyContinue | Select ProcessName,PrivateMemorySize64)`));
  return `${Math.round(list.reduce((a, p) => a + p.PrivateMemorySize64, 0) / 1048576)} MB in ${list.length} processes`;
};

const steps = {
  async 'the installer works silently and starts ODM next to the real one'() {
    const settings = { downloadRoot: dl, theme: 'light', connections: 6, startWithWindows: true, pairedBrowsers: [{ id: 'x', browser: 'Chrome', origin: '', added: 1 }] };
    fs.writeFileSync(path.join(real, 'settings.json'), JSON.stringify(settings));
    fs.writeFileSync(path.join(dl, 'old.zip'), 'old');
    const it = (id, status) => ({ id, kind: 'http', url: 'https://a.test/' + id, finalUrl: null, fileName: id, savePath: path.join(dl, id), dir: dl, category: 'compressed', size: 3, downloaded: 3, status, created: 1, completedAt: 1, segments: [], headers: {} });
    fs.writeFileSync(path.join(real, 'downloads.json'), JSON.stringify([it('old.zip', 'completed'), it('unfinished.zip', 'paused')]));
    this.real = fs.readdirSync(real).map((f) => f + sha(fs.readFileSync(path.join(real, f)))).join();
    execFileSync(installer, ['/S'], { env });
    assert(fs.existsSync(exe));
    await connect();
    const st = await state();
    assert.deepEqual([st.items.map((i) => i.fileName), st.settings.connections, st.settings.startWithWindows, st.beta], [['old.zip'], 6, false, true]);
    assert.equal(st.win11, true);
    await until('the browser port', async () => (await ping()).app === 'ODM');
    assert.throws(() => execFileSync('reg', ['query', 'HKCU\\Software\\Classes\\odm'], { stdio: 'pipe' }), 'the beta must not take odm:// links');
    const later = (await page('index.html')).getByRole('button', { name: 'Later' });
    await later.click({ timeout: 5000 });
    await whole(await page('index.html'));
    screen('1-main');
  },
  async 'add a link, pause, close the app, continue: the file is identical'() {
    const p = await page('index.html');
    await ask(p, 'copy', url + '/big.zip');
    await p.keyboard.press('Control+n');
    await p.locator('#fn').waitFor();
    assert.equal(await p.locator('#u').inputValue(), url + '/big.zip');
    await p.locator('#start').click();
    const w = await page('progress.html');
    await until('some progress', async () => (await item('big.zip')).downloaded > 8e6);
    await w.locator('[data-a=details]').click();
    await sleep(900);
    await whole(w);
    screen('2-progress');
    assert((await w.locator('#tb tr').count()) > 2, 'several connections');
    await w.locator('[data-a=toggle]').click();
    const it = await until('paused', async () => { const i = await item('big.zip'); return i.status === 'paused' && i; });
    this.exit();
    this.start();
    await connect();
    const again = await item('big.zip');
    assert(again.downloaded >= it.downloaded - 3e6 && again.downloaded > 5e6, `kept ${again.downloaded} of ${it.downloaded}`);
    await ask(await page('index.html'), 'start', [again.id]);
    const done = await finished('big.zip');
    assert.equal(done.savePath, path.join(dl, 'Compressed', 'big.zip'));
    assert.equal(sha(fs.readFileSync(done.savePath)), sha(files['/big.zip'].data));
  },
  async 'a real browser with the extension: approve once, then downloads are caught'() {
    const ext = path.join(programs, 'resources', 'extension', 'chromium');
    this.browser = await chromium.launchPersistentContext(path.join(work, 'browser'), { headless: false, channel: 'chromium', acceptDownloads: true, args: [`--disable-extensions-except=${ext}`, `--load-extension=${ext}`] });
    const tab = await this.browser.newPage();
    await tab.goto(url);
    const worker = this.browser.serviceWorkers()[0] || (await this.browser.waitForEvent('serviceworker'));
    await until('the extension finds ODM', () => worker.evaluate(() => isAlive()));
    await tab.click('#a');
    const pair = await page('pair.html');
    await pair.locator('#q').filter({ hasText: 'Connect Chrome to ODM?' }).waitFor();
    await sleep(500);
    await whole(pair);
    screen('3-pair');
    await pair.click('#yes');
    const info = await page('newdl.html');
    await until('the file name', async () => (await info.locator('#name').inputValue()) === 'report.pdf');
    await sleep(500);
    await whole(info);
    screen('4-file-info');
    await info.click('#start').catch((e) => { if (!/closed/.test(e.message)) throw e; });
    const done = await finished('report.pdf');
    assert.equal(done.savePath, path.join(dl, 'PDF', 'report.pdf'));
    assert.equal(sha(fs.readFileSync(done.savePath)), sha(files['/report.pdf'].data));
    this.tab = tab;
  },
  async 'cookies: used for the download, encrypted on disk, still valid after a restart'() {
    await ask(await page('index.html'), 'save-settings', { confirmNew: false });
    await this.tab.click('#b');
    await until('some progress', async () => ((await item('private.zip')) || {}).downloaded > 1e6);
    await ask(await page('index.html'), 'pause', [(await item('private.zip')).id]);
    await sleep(1500);
    const saved = fs.readFileSync(path.join(data, 'downloads.json'), 'utf8');
    assert(!saved.includes('topsecret') && saved.includes('cookiesSealed'));
    this.exit();
    this.start();
    await connect();
    await ask(await page('index.html'), 'start', [(await item('private.zip')).id]);
    const done = await finished('private.zip');
    assert.equal(sha(fs.readFileSync(done.savePath)), sha(files['/private.zip'].data));
  },
  async 'ODM opens every time, also right after it was killed'() {
    for (let i = 0; i < 6; i++) {
      this.exit();
      this.start();
      await connect();
      await state();
    }
  },
  async 'pictures: Windows thumbnail, preview and size'() {
    const p = await page('index.html');
    await ask(p, 'add', { url: url + '/photo.png' });
    const it = await finished('photo.png');
    const thumb = await ask(p, 'thumb', it.id);
    assert(fs.statSync(thumb).size > 1000);
    const load = (file) => p.evaluate((f) => new Promise((r) => { const i = new Image(); i.onload = () => r(i.naturalWidth); i.onerror = () => r(0); i.src = window.odm.fileUrl(f); }), file);
    assert((await load(thumb)) > 100 && (await load(thumb)) <= 320);
    assert((await ask(p, 'image-size', it.savePath)).width > 500);
    assert.equal(await load(path.join(data, 'icon.png')), 0, 'other files can’t be read');
  },
  async 'closing the window keeps ODM in the tray, opening it again shows the same ODM'() {
    await sleep(1000);
    const open = memory();
    for (const p of pages()) await ask(p, 'win-close').catch(() => {});
    await until('no windows', async () => { const l = await fetch('http://127.0.0.1:9333/json').then((r) => r.json(), () => []); return !l.some((x) => x.type === 'page'); });
    await sleep(3000);
    console.log(`   memory: ${open} with the window, ${memory()} in the tray`);
    assert.equal((await ping()).app, 'ODM');
    this.start();
    await connect();
    assert.equal(+ps(`@(Get-Process ODM-Beta).Count`), 1);
    const p = await page('index.html');
    await until('the list', async () => (await p.locator('.row').count()) >= 4);
    await sleep(800);
    screen('5-list');
  },
  async 'the options reach Windows'() {
    const p = await page('index.html');
    const run = () => { try { return execFileSync('reg', ['query', 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run', '/v', 'ODM Beta'], { encoding: 'utf8', stdio: 'pipe' }); } catch { return ''; } };
    await ask(p, 'save-settings', { startWithWindows: true });
    assert(run().includes('ODM-Beta.exe" --hidden'));
    await ask(p, 'save-settings', { startWithWindows: false });
    assert.equal(run(), '');
    await ask(p, 'save-settings', { theme: 'dark' });
    await until('dark', () => p.evaluate(() => document.documentElement.classList.contains('dark')));
    await sleep(1200);
    screen('6-dark');
    // the middle of the title bar must be dark, with or without Windows' own backdrop
    const at = await p.evaluate(() => [screenX + innerWidth / 2, screenY + 4].map((v) => Math.round(v * devicePixelRatio)));
    const red = +ps(`Add-Type -AssemblyName System.Drawing; ([Drawing.Bitmap]'${path.join(shots, '6-dark.png')}').GetPixel(${at}).R`);
    assert(red < 100, 'the title bar is not dark: ' + red);
    await ask(p, 'save-settings', { theme: 'light' });
    const found = (await ask(p, 'browsers')).filter((b) => b.installed).map((b) => b.id);
    assert(found.includes('edge') && found.includes('chrome'), 'found ' + found);
    // the Recycle Bin
    const it = await item('photo.png');
    assert.deepEqual(await ask(p, 'remove', [it.id], true), { errors: [] });
    assert(!fs.existsSync(it.savePath));
  },
  async 'the media engine installs itself, and downloads streams, parts and sound'() {
    const p = await page('index.html');
    await ask(p, 'tools-install', 'all');
    const t = (await state()).tools;
    assert(t.ytdlp && t.ffmpeg && t.deno);
    const ff = path.join(data, 'tools', 'ffmpeg.exe'), media = path.join(work, 'media');
    fs.mkdirSync(media);
    execFileSync(ff, ['-v', 'error', '-f', 'lavfi', '-i', 'testsrc2=size=640x360:rate=25:duration=20', '-f', 'lavfi', '-i', 'sine=frequency=440:duration=20',
      '-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-g', '50', '-hls_time', '2', '-hls_playlist_type', 'vod', path.join(media, 'v.m3u8')]);
    const m = await ask(p, 'probe-media', url + '/v.m3u8');
    assert(m.formats.some((f) => f.kind === 'video') && m.formats.some((f) => f.convert === 'mp3'));
    const f = m.formats.find((x) => x.kind === 'video');
    const add = (o) => ask(p, 'add', { kind: 'media', url: url + '/v.m3u8', formatId: f.id, ext: 'mp4', height: f.height, ...o });
    await add({ fileName: 'فيديو 100%.mp4' });
    await add({ fileName: 'part.mp4', section: { start: 5, end: 11 } });
    await add({ fileName: 'sound.mp3', ext: 'mp3', convert: 'mp3', formatId: 'best' });
    const seconds = (file) => +execFileSync(ff.replace('ffmpeg.exe', 'ffprobe.exe'), ['-v', 'error', '-show_entries', 'format=duration', '-of', 'csv=p=0', file], { encoding: 'utf8' });
    const names = ['فيديو 100％.mp4', 'part.mp4', 'sound.mp3'], want = [20, 6, 20];
    for (let i = 0; i < 3; i++) {
      const got = seconds((await finished(names[i], 90000)).savePath);
      assert(Math.abs(got - want[i]) < 0.6, `${names[i]}: ${got} s instead of ${want[i]}`);
    }
  },
  async 'an update is checked, installed and started'() {
    const asset = { name: 'ODM-Setup-9.9.9-x64.exe', size: 1, browser_download_url: url + '/setup.exe' };
    const release = (digest) => (releases['/repos/omarchereef/omni-download-manager/releases/latest'] = { tag_name: 'v9.9.9', name: 'ODM 9.9.9', body: 'Test', html_url: '', assets: [{ ...asset, digest }] });
    const p = await page('index.html');
    release('sha256:' + '0'.repeat(64));
    assert.equal((await ask(p, 'update-check')).status, 'available');
    await assert.rejects(ask(p, 'update-install'), /not the published one/);
    release('sha256:' + sha(files['/setup.exe'].data));
    await ask(p, 'update-check');
    await sleep(500);
    screen('7-update');
    const pid = ps('(Get-Process ODM-Beta).Id');
    await p.locator('[data-ub=install]').click();
    await until('the new ODM', () => { const now = ps('(Get-Process ODM-Beta -ErrorAction SilentlyContinue).Id'); return now && now !== pid; }, 60000);
    await until('its windows', async () => { await connect(); return (await state()).items.length >= 6; }, 40000);
  },
  async 'uninstalling removes the program, and the real ODM was never touched'() {
    this.exit();
    const un = path.join(programs, 'Uninstall ODM.exe');
    spawn(un, ['/S'], { detached: true });
    await until('removed', () => !fs.existsSync(exe), 30000);
    assert(fs.existsSync(path.join(data, 'downloads.json')) && fs.existsSync(path.join(dl, 'PDF', 'report.pdf')));
    assert.equal(fs.readdirSync(real).map((f) => f + sha(fs.readFileSync(path.join(real, f)))).join(), this.real);
  },
};

(async () => {
  await new Promise((r) => site.listen(0, '127.0.0.1', r));
  url = 'http://127.0.0.1:' + site.address().port;
  env.ODM_UPDATE_API = url;
  const ctx = {
    start: () => {
      const p = spawn(exe, [], { env, detached: true, stdio: 'ignore' });
      p.on('exit', (code) => console.log(`   (ODM ended: ${code})`));
      p.unref();
    },
    // like a crash or a power cut: nothing is saved at the last moment
    exit: () => { app && app.close().catch(() => {}); try { execFileSync('taskkill', ['/IM', 'ODM-Beta.exe', '/T', '/F'], { stdio: 'pipe' }); } catch {} },
  };
  let failed = 0;
  for (const [name, step] of Object.entries(steps)) {
    const t = Date.now();
    try { await step.call(ctx); console.log(`ok   ${name} (${((Date.now() - t) / 1000).toFixed(1)} s)`); } catch (e) {
      failed++;
      console.log(`FAIL ${name}\n${e.stack}`);
      try { screen('failed-' + failed); } catch {}
      try { console.log(fs.readFileSync(path.join(data, 'crash.txt'), 'utf8')); } catch {}
      if (!app) break; // nothing else can work
    }
  }
  if (ctx.browser) await ctx.browser.close().catch(() => {});
  console.log(failed ? `${failed} failed` : 'Everything works');
  process.exit(failed ? 1 : 0);
})();
