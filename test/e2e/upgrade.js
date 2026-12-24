// Installs ODM 1.5.3 on a real Windows, uses it with a real browser, updates it to the new version, and checks that
// everything went along.   node test/e2e/upgrade.js <ODM-Setup 1.5.3> <the new ODM-Setup> <the new version>
const { chromium } = require('playwright');
const { execFileSync, spawn } = require('child_process');
const assert = require('assert');
const crypto = require('crypto');
const fs = require('fs');
const http = require('http');
const os = require('os');
const path = require('path');

const [oldSetup, newSetup] = process.argv.slice(2, 4).map((p) => path.resolve(p));
const version = process.argv[4];
const work = fs.mkdtempSync(path.join(os.tmpdir(), 'odm-e2e-')), dl = path.join(work, 'dl');
const shots = path.join(__dirname, '..', '..', 'shots');
const data = path.join(process.env.APPDATA, 'ODM');
const programs = path.join(process.env.LOCALAPPDATA, 'Programs', 'Omni Download Manager');
const exe = path.join(programs, 'ODM.exe');
for (const d of [shots, dl]) fs.mkdirSync(d, { recursive: true });
// it uses the real folders, so never on a computer where somebody uses ODM
if (!process.env.CI) throw new Error('This test is only for throw-away machines');

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function until(what, fn, ms = 30000) {
  const end = Date.now() + ms;
  for (let last; ;) {
    try { const v = await fn(); if (v) return v; } catch (e) { last = e; }
    if (Date.now() > end) throw new Error(`Timed out: ${what}${last ? ' (' + last.message + ')' : ''}`);
    await sleep(200);
  }
}
const sha = (b) => crypto.createHash('sha256').update(b).digest('hex');
const ps = (cmd) => execFileSync('powershell', ['-NoProfile', '-Command', cmd], { encoding: 'utf8' }).trim();
const reg = (key, name) => { try { return execFileSync('reg', ['query', 'HKCU\\' + key, ...(name ? ['/v', name] : ['/ve'])], { encoding: 'utf8', stdio: 'pipe' }); } catch { return ''; } };
const RUN = 'Software\\Microsoft\\Windows\\CurrentVersion\\Run', UNINST = 'Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\OmniDownloadManager';
const runs = () => { try { return execFileSync('reg', ['query', 'HKCU\\' + RUN], { encoding: 'utf8' }); } catch { return 'no list of programs'; } };
// 1.x: Electron chose the name
const oldRun = () => ['electron.app.ODM', 'com.omar.odm'].filter((n) => reg(RUN, n).includes('--hidden'));
const json = (name) => JSON.parse(fs.readFileSync(path.join(data, name), 'utf8'));
const shot = (name) => ps(`Add-Type -AssemblyName System.Windows.Forms,System.Drawing; $b=[Windows.Forms.Screen]::PrimaryScreen.Bounds; $i=New-Object Drawing.Bitmap $b.Width,$b.Height; [Drawing.Graphics]::FromImage($i).CopyFromScreen(0,0,0,0,$i.Size); $i.Save('${path.join(shots, 'upgrade-' + name + '.png')}')`);
const pids = () => ps('@(Get-Process ODM -ErrorAction SilentlyContinue).Id -join ","');
const ping = () => fetch('http://127.0.0.1:6812/api/ping').then((r) => r.json());
const MOUSE = `Add-Type -Name U -Namespace W -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y); [DllImport("user32.dll")] public static extern void mouse_event(uint f,int x,int y,int d,UIntPtr e); [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr w,int x,int y,int cx,int cy,bool p); [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr w);'; [void][W.U]::SetProcessDPIAware();`;
// the window goes to the corner of the screen, then a click there, then keys
const press = (x, y, keys) => ps(`${MOUSE} $w=(Get-Process ODM | ? MainWindowHandle -ne 0 | Select -First 1).MainWindowHandle; [void][W.U]::MoveWindow($w,0,0,1010,720,$true); [void][W.U]::SetForegroundWindow($w); Start-Sleep -m 900; [void][W.U]::SetCursorPos(${x},${y}); Start-Sleep -m 150; [W.U]::mouse_event(2,0,0,0,[UIntPtr]::Zero); [W.U]::mouse_event(4,0,0,0,[UIntPtr]::Zero); Start-Sleep -m 400; ${keys ? `Add-Type -AssemblyName System.Windows.Forms; ${keys.map((k) => `[Windows.Forms.SendKeys]::SendWait('${k}'); Start-Sleep -m 300;`).join(' ')}` : ''}`);

// ---------- a web site ----------
const files = {
  '/report.pdf': { data: crypto.randomBytes(3e6) },
  '/after.pdf': { data: crypto.randomBytes(2e6) },
  '/private.zip': { data: crypto.randomBytes(24e6), cookie: 'sid=topsecret', slow: true },
  '/running.zip': { data: crypto.randomBytes(60e6), slow: true },
  '/queued.zip': { data: crypto.randomBytes(1e6) },
  '/setup.exe': { data: fs.readFileSync(newSetup) },
};
let release = null, slow = true;
const site = http.createServer((q, r) => {
  const p = q.url.split('?')[0];
  if (p === '/') { r.writeHead(200, { 'content-type': 'text/html', 'set-cookie': 'sid=topsecret; Path=/' }); return r.end('<title>Shop</title><a id=a href=/report.pdf download>report</a> <a id=b href=/private.zip download>private</a> <a id=c href=/after.pdf download>after</a>'); }
  if (p.startsWith('/repos/')) { r.writeHead(release ? 200 : 404, { 'content-type': 'application/json' }); return r.end(JSON.stringify(release)); }
  const f = files[p];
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
    f.slow && slow ? setTimeout(next, 60) : setImmediate(next);
  })();
});

let url, win;
const ask = (...a) => win.evaluate((a) => window.odm.invoke(...a), a);
const list = () => json('downloads.json');
const item = (name) => list().find((i) => i.fileName === name);
const finished = (name, ms = 60000) => until(name + ' finished', () => { const i = item(name); assert(i && i.status !== 'error', i && i.error); return i.status === 'completed' && i; }, ms);
const same = (name) => assert.equal(sha(fs.readFileSync(item(name).savePath)), sha(files['/' + name].data), name + ' is damaged');
// what the user chose; the rest of the file is about how it is written
const chosen = (s) => Object.fromEntries(['theme', 'downloadRoot', 'connections', 'maxActive', 'speedLimitKB', 'confirmNew', 'showProgressWindow', 'startWithWindows', 'notifyOnComplete', 'port'].map((k) => [k, s[k]]));

const steps = {
  async 'ODM 1.5.3 is used for a while'() {
    execFileSync(oldSetup, ['/S']);
    await until('1.5.3', async () => (await ping()).version === '1.5.3', 60000);
    ps('Stop-Process -Name ODM -Force'); await sleep(1500);
    spawn(exe, ['--remote-debugging-port=9333'], { detached: true, stdio: 'ignore' }).unref();
    const app = await until('its window', () => chromium.connectOverCDP('http://127.0.0.1:9333'), 40000);
    win = await until('the page', () => app.contexts().flatMap((c) => c.pages()).find((p) => p.url().includes('index.html')));
    const { settings } = await ask('state');
    const mine = { id: 'my-own', name: 'مشاريع Omni', folder: path.join(dl, 'My own'), exts: ['report'], icon: 'cube', color: '#e8557a', enabled: true };
    await ask('save-settings', { ...settings, theme: 'dark', downloadRoot: dl, connections: 6, maxActive: 5, startWithWindows: true, confirmNew: false, showProgressWindow: false, notifyOnComplete: false,
      categories: [...settings.categories.slice(0, -1), mine, settings.categories.at(-1)], scheduler: { ...settings.scheduler, startTime: '03:15', days: [1, 3], stopEnabled: true } });
    assert(oldRun().length === 1, runs());
    // the extension, in the folder where ODM puts it for the browsers
    const ext = path.join(data, 'extension', 'chromium');
    fs.cpSync(path.join(programs, 'resources', 'extension', 'chromium'), ext, { recursive: true });
    this.browser = await chromium.launchPersistentContext(path.join(work, 'browser'), { headless: false, channel: 'chromium', acceptDownloads: true, args: [`--disable-extensions-except=${ext}`, `--load-extension=${ext}`] });
    this.tab = await this.browser.newPage();
    await this.tab.goto(url);
    const worker = this.browser.serviceWorkers()[0] || (await this.browser.waitForEvent('serviceworker'));
    await until('the extension finds ODM', () => worker.evaluate(() => isAlive()));
    await this.tab.click('#a');
    await sleep(3500);
    shot('1-question');
    // the question is a box of Windows with "Block" chosen
    ps(`${MOUSE} Add-Type -AssemblyName System.Windows.Forms; Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes; $c=New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::NameProperty),'Allow'; $b=[Windows.Automation.AutomationElement]::RootElement.FindFirst('Descendants',$c); $b.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()`);
    await until('the approval', () => json('settings.json').pairedBrowsers.length === 1);
    await until('the first download', () => item('report.pdf') || this.tab.click('#a').then(() => sleep(2500)).then(() => null));
    await finished('report.pdf');
  },
  async 'some downloads are left unfinished'() {
    await this.tab.click('#b');
    await until('some of the private file', async () => ((await ask('state')).items.find((i) => i.fileName === 'private.zip') || {}).downloaded > 3e6);
    await ask('pause', [item('private.zip').id]);
    await ask('add', { url: url + '/queued.zip', queue: true, start: false });
    await ask('add', { url: url + '/running.zip' });
    await until('some of the running file', async () => (await ask('state')).items.find((i) => i.fileName === 'running.zip').downloaded > 6e6);
    await sleep(2500);
    this.before = { list: list(), settings: json('settings.json') };
    assert(this.before.list.find((i) => i.fileName === 'private.zip').cookiesSealed, 'the cookie is kept, encrypted');
    shot('2-before');
  },
  async 'the update replaces 1.5.3 and starts the new version'() {
    // what the updater of 1.5.3 does
    spawn(newSetup, ['/S'], { detached: true, stdio: 'ignore' }).unref();
    await until('the new version', async () => (await ping()).version === version, 60000);
    await sleep(3000);
    shot('3-after');
    assert.deepEqual(fs.readdirSync(programs).sort(), ['ODM.exe', 'Uninstall ODM.exe', 'resources'].sort(), 'nothing of 1.x is left');
    assert(reg(UNINST, 'DisplayVersion').includes(version));
    assert(reg('Software\\Classes\\odm\\shell\\open\\command').includes('ODM.exe'));
    assert.deepEqual(oldRun(), []);
    assert(reg(RUN, 'ODM').includes('ODM.exe" --hidden'), 'it still starts with Windows: ' + runs());
    assert.equal(pids().split(',').length, 1);
  },
  async 'the settings, the categories, the browser and the list are the same'() {
    const now = json('settings.json'), old = this.before.settings;
    assert.deepEqual(chosen(now), chosen(old));
    assert.deepEqual(now.scheduler, old.scheduler);
    assert.deepEqual(now.pairedBrowsers, old.pairedBrowsers);
    assert.deepEqual(now.categories.map((c) => [c.id, c.name, c.folder, c.exts, c.icon, c.color]), old.categories.map((c) => [c.id, c.name, c.folder, c.exts, c.icon, c.color]));
    const short = (l) => l.map((i) => [i.id, i.fileName, i.savePath, i.category, i.size, i.created]);
    assert.deepEqual(short(list()), short(this.before.list));
    const was = this.before.list.find((i) => i.fileName === 'running.zip'), is = item('running.zip');
    assert.equal(is.status, 'paused');
    assert(is.downloaded >= was.downloaded - 1e6 && is.downloaded > 4e6, `kept ${is.downloaded} of ${was.downloaded}`);
    this.kept = is.downloaded;
    assert(json('extension/chromium/manifest.json').version === version, 'the copy of the extension is new');
  },
  async 'the unfinished downloads continue, and the files are whole'() {
    press(600, 704, ['^a', ' ']);
    await sleep(2500);
    shot('4-continuing');
    slow = false;
    for (const n of ['private.zip', 'running.zip', 'queued.zip']) { await finished(n); same(n); }
    same('report.pdf');
  },
  async 'the browser, still with the old extension, needs no new approval'() {
    await this.tab.click('#c');
    await until('the download', () => item('after.pdf'));
    await finished('after.pdf');
    same('after.pdf');
    shot('5-browser');
  },
  async 'the new version can update itself too'() {
    release = { tag_name: 'v9.9.9', name: 'ODM 9.9.9', body: 'Test', html_url: '', assets: [{ name: 'ODM-Setup-9.9.9-x64.exe', size: files['/setup.exe'].data.length, browser_download_url: url + '/setup.exe', digest: 'sha256:' + sha(files['/setup.exe'].data) }] };
    ps('Stop-Process -Name ODM -Force'); await sleep(800);
    spawn(exe, [], { detached: true, stdio: 'ignore', env: { ...process.env, ODM_UPDATE_API: url } }).unref();
    await sleep(12000);
    const before = pids();
    press(600, 704);
    shot('6-update');
    press(900, 121);
    await until('the new ODM', () => { const now = pids(); return now && now !== before; }, 60000);
    await until('its browser link', async () => (await ping()).version === version);
    assert(list().length >= 5);
    await sleep(2500);
    shot('7-updated');
  },
  async 'uninstalling removes the program and keeps the downloads'() {
    ps('Stop-Process -Name ODM -Force');
    spawn(path.join(programs, 'Uninstall ODM.exe'), ['/S'], { detached: true, stdio: 'ignore' }).unref();
    await until('removed', () => !fs.existsSync(programs));
    assert.equal(reg(RUN, 'ODM') + reg('Software\\Classes\\odm') + reg(UNINST, 'DisplayVersion'), '');
    assert(fs.existsSync(path.join(data, 'downloads.json')) && fs.existsSync(path.join(dl, 'Compressed', 'running.zip')));
  },
};

(async () => {
  await new Promise((r) => site.listen(0, '127.0.0.1', r));
  url = 'http://127.0.0.1:' + site.address().port;
  const ctx = {};
  let failed = 0;
  for (const [name, step] of Object.entries(steps)) {
    const t = Date.now();
    try { await step.call(ctx); console.log(`ok   ${name} (${((Date.now() - t) / 1000).toFixed(1)} s)`); } catch (e) {
      failed++;
      console.log(`FAIL ${name}\n${e.stack}`);
      try { shot('failed-' + failed); } catch {}
      try { console.log(fs.readFileSync(path.join(data, 'crash.txt'), 'utf8')); } catch {}
      if (!ctx.before) break; // nothing else can work
    }
  }
  if (ctx.browser) await ctx.browser.close().catch(() => {});
  console.log(failed ? `${failed} failed` : 'Everything works');
  process.exit(failed ? 1 : 0);
})();
