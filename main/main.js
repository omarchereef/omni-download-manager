// Omni Download Manager — Electron main process.
const { app, BrowserWindow, ipcMain, shell, dialog, Tray, Menu, nativeTheme, Notification,
  clipboard, systemPreferences, powerSaveBlocker, nativeImage, safeStorage } = require('electron');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { Manager } = require('./manager');
const { Tools } = require('./tools');
const { Scheduler } = require('./scheduler');
const { startServer } = require('./server');
const { Pairing } = require('./pairing');
const { probe } = require('./net');
const { probeMedia } = require('./media');
const { CATEGORIES, categorize, LIBRARY, ICON_CHOICES, COLOR_CHOICES } = require('./categories');
const browsers = require('./browsers');
const { Updater } = require('./updater');
const PKG = require('../package.json');
const REPO = (PKG.odm && PKG.odm.repo) || '';
const SUPPORT_URL = (PKG.odm && PKG.odm.supportUrl) || '';
const { savePage } = require('./pagesaver');
const { sanitizeFileName } = require('./net');

const APP_ID = 'com.omar.odm';
app.setAppUserModelId(APP_ID);
app.setName('ODM');
if (!app.requestSingleInstanceLock()) { app.quit(); process.exit(0); }

const ROOT = path.join(__dirname, '..');
const RES = app.isPackaged ? process.resourcesPath : ROOT;
const DATA = app.getPath('userData');
const ICON = path.join(ROOT, 'assets', process.platform === 'win32' ? 'icon.ico' : 'icon.png');
// Windows toasts can't read icons from inside app.asar → keep a real copy in the data folder
let NOTIFY_ICON = ICON;
try { fs.mkdirSync(DATA, { recursive: true }); NOTIFY_ICON = path.join(DATA, 'icon.png'); fs.writeFileSync(NOTIFY_ICON, fs.readFileSync(path.join(ROOT, 'assets', 'icon.png'))); } catch { NOTIFY_ICON = ICON; }

// ---------- settings ----------
const SETTINGS_FILE = path.join(DATA, 'settings.json');
const defaults = () => ({
  theme: 'system',
  downloadRoot: app.getPath('downloads'),
  useCategoryFolders: true,
  categories: JSON.parse(JSON.stringify(CATEGORIES)),
  connections: 8,
  maxActive: 3,
  speedLimitKB: 0,
  retries: 8,
  confirmNew: true,
  showProgressWindow: true,
  closeProgressOnComplete: false,
  minimizeToTray: true,
  startWithWindows: false,
  notifyOnComplete: true,
  clipboardWatch: false,
  preventSleep: true,
  autoCheckUpdates: true,
  port: 6812,
  pairedBrowsers: [],
  scheduler: { enabled: false, mode: 'daily', startTime: '02:00', stopEnabled: false, stopTime: '07:00', days: [0, 1, 2, 3, 4, 5, 6], date: '', afterDone: 'nothing' },
});
let settings = defaults();
try {
  const saved = JSON.parse(fs.readFileSync(SETTINGS_FILE, 'utf8'));
  settings = { ...settings, ...saved, scheduler: { ...settings.scheduler, ...(saved.scheduler || {}) } };
  // keep new built-in categories if the saved list is older
  // older settings: give core categories their icon/colour/flags
  for (const c of settings.categories) {
    const core = CATEGORIES.find((x) => x.id === c.id);
    if (core) { c.core = true; c.icon = c.icon || core.icon; c.color = c.color || core.color; }
    if (c.enabled === undefined) c.enabled = true;
  }
  for (const c of CATEGORIES) {
    if (settings.categories.find((x) => x.id === c.id)) continue;
    const at = settings.categories.findIndex((x) => x.id === 'other');
    settings.categories.splice(at < 0 ? settings.categories.length : at, 0, JSON.parse(JSON.stringify(c)));
  }
} catch {}
function saveSettings() {
  fs.mkdirSync(DATA, { recursive: true });
  fs.writeFileSync(SETTINGS_FILE, JSON.stringify(settings, null, 2));
}

// ---------- core ----------
const tools = new Tools(path.join(DATA, 'tools'));
// cookies in the downloads list are encrypted with the Windows account's key
const vault = {
  seal: (text) => (app.isReady() && safeStorage.isEncryptionAvailable() ? safeStorage.encryptString(text).toString('base64') : null),
  open: (b64) => safeStorage.decryptString(Buffer.from(b64, 'base64')),
};
const manager = new Manager({ dataDir: DATA, settings, tools, vault, trash: (p) => shell.trashItem(p) });
let win = null, tray = null, quitting = false, serverPort = null, psbId = null;

const send = (ch, data) => {
  for (const w of BrowserWindow.getAllWindows()) if (!w.isDestroyed()) w.webContents.send(ch, data);
};

let itemsTimer = null;
manager.on('changed', () => {
  if (itemsTimer) return;
  itemsTimer = setTimeout(() => { itemsTimer = null; send('items', manager.list()); updateTray(); updatePowerBlock(); }, 120);
});
manager.on('progress', (list) => send('progress', { list, speed: manager.totalSpeed() }));
manager.on('queue', (running) => send('queue', running));
manager.on('completed', (it) => {
  if (!settings.notifyOnComplete || !Notification.isSupported()) return;
  const n = new Notification({ title: 'Download complete', body: it.fileName, icon: NOTIFY_ICON, silent: false });
  n.on('click', () => shell.showItemInFolder(it.savePath));
  n.show();
});
manager.on('failed', (it) => {
  if (Notification.isSupported()) new Notification({ title: 'Download failed', body: `${it.fileName}\n${it.error}`, icon: NOTIFY_ICON }).show();
});

function notify(title, body) {
  if (Notification.isSupported()) new Notification({ title, body, icon: NOTIFY_ICON }).show();
}

const scheduler = new Scheduler(manager, () => settings, {
  notify, save: saveSettings, quit: () => { quitting = true; app.quit(); },
});

function updatePowerBlock() {
  const active = manager.activeCount() > 0 && settings.preventSleep;
  if (active && psbId === null) psbId = powerSaveBlocker.start('prevent-app-suspension');
  if (!active && psbId !== null) { powerSaveBlocker.stop(psbId); psbId = null; }
}

// ---------- window ----------
function isWin11() {
  if (process.platform !== 'win32') return false;
  const build = parseInt(os.release().split('.')[2] || '0', 10);
  return build >= 22000;
}

function overlayColors() {
  const dark = nativeTheme.shouldUseDarkColors;
  return { color: '#00000000', symbolColor: dark ? '#ffffff' : '#1b1b1b', height: 44 };
}

function createWindow() {
  win = new BrowserWindow({
    width: 1240, height: 760, minWidth: 900, minHeight: 560,
    title: 'Omni Download Manager',
    icon: ICON,
    show: false,
    titleBarStyle: 'hidden',
    titleBarOverlay: overlayColors(),
    backgroundColor: isWin11() ? '#00000000' : (nativeTheme.shouldUseDarkColors ? '#202020' : '#f3f3f3'),
    backgroundMaterial: isWin11() ? 'mica' : undefined,
    webPreferences: { preload: path.join(__dirname, 'preload.js'), contextIsolation: true, sandbox: false, spellcheck: false },
  });
  win.removeMenu();
  if (process.env.ODM_SHOT) win.webContents.on('preload-error', (_e, p, err) => console.log('[preload]', p, err));
  if (process.env.ODM_SHOT) win.webContents.on('console-message', (e, lvl, msg, line, src) => console.log('[renderer]', msg || (e && e.message), line || '', src || ''));
  win.loadFile(path.join(ROOT, 'renderer', 'index.html'));
  win.once('ready-to-show', () => { if (!process.argv.includes('--hidden')) win.show(); });
  // In the tray the window is closed for real (not hidden): the app then uses a fraction of the memory.
  win.on('closed', () => { win = null; });
  win.webContents.setWindowOpenHandler(({ url }) => { shell.openExternal(url); return { action: 'deny' }; });
}

function showWindow() {
  if (!win || win.isDestroyed()) createWindow();
  if (win.isMinimized()) win.restore();
  win.show();
  win.focus();
}

function updateTray() {
  if (!tray) return;
  const n = manager.activeCount();
  tray.setToolTip(n ? `ODM — ${n} downloading` : 'Omni Download Manager');
}

function createTray() {
  const img = nativeImage.createFromPath(path.join(ROOT, 'assets', 'tray.png'));
  tray = new Tray(img.isEmpty() ? nativeImage.createFromPath(ICON) : img);
  tray.setContextMenu(Menu.buildFromTemplate([
    { label: 'Open ODM', click: showWindow },
    { type: 'separator' },
    { label: 'Start queue', click: () => manager.startQueue() },
    { label: 'Pause all', click: () => manager.pauseAll() },
    { type: 'separator' },
    { label: 'Exit', click: () => { quitting = true; app.quit(); } },
  ]));
  tray.on('click', showWindow);
  updateTray();
}

// ---------- incoming downloads (extension / clipboard / drag & drop) ----------
async function describe(url, extra = {}) {
  const headers = {};
  if (extra.referrer) headers.Referer = extra.referrer;
  if (extra.userAgent) headers['User-Agent'] = extra.userAgent;
  let info = { fileName: extra.fileName || '', size: extra.size || -1, mime: extra.mime || '', resumable: false };
  // Browser downloads and media formats come with their details already — don't touch the link
  // (some links, like WeTransfer's, only work once).
  if (!extra.noProbe) {
    try {
      const p = await probe(url, headers, extra.cookies);
      info = { fileName: extra.fileName || p.fileName, size: p.size, mime: p.mime, resumable: p.resumable };
    } catch (e) { info.probeError = e.message; }
  } else info.resumable = extra.resumable ?? null;
  if (!info.fileName) info.fileName = require('./net').fileNameFrom(url);
  const s = manager.suggest(info.fileName, info.mime, info.size);
  const category = extra.category || s.category;
  return { url, ...extra, ...info, category, dir: manager.categoryDir(category) };
}

// Every single download (browser, video/audio format, image icon) asks first when "Ask before downloading" is on.
async function incoming(payload, { quick = false } = {}) {
  if (!settings.confirmNew) {
    const it = manager.add({ ...payload, start: true });
    if (settings.showProgressWindow && (!quick || payload.showProgress)) openProgressWindow(it.id);
    return { ok: true, id: it.id };
  }
  const d = await describe(payload.url, payload);
  openInfoWindow(d);
  return { ok: true, dialog: true };
}

const probeCache = new Map();
async function probeForExtension(b) {
  const key = (b.pageUrl || '') + '|' + (b.srcUrl || '') + '|' + (b.candidates || []).map((c) => c.url).join(',');
  const hit = probeCache.get(key);
  if (hit && Date.now() - hit.t < 10 * 60 * 1000) return hit.p;
  const p = (async () => {
    const opts = { cookies: b.cookies, userAgent: b.userAgent, referrer: b.pageUrl };
    const direct = (b.candidates || []).filter((c) => c.kind === 'file');
    const streams = (b.candidates || []).filter((c) => c.kind === 'hls' || c.kind === 'dash');
    let result = null, lastErr = null;
    if (tools.status().ytdlp) {
      const targets = [];
      // Facebook feeds/messages aren't video pages: use the video ids seen on the network instead
      const fbFeed = /facebook\.com|messenger\.com/.test(b.pageUrl || '') && !/\/(videos|reel|watch|posts|share\/[vr])\b|story\.php|[?&]v=/.test(b.pageUrl || '');
      if (fbFeed) for (const id of (b.fbVideoIds || []).slice(0, 2)) targets.push(`https://www.facebook.com/watch/?v=${id}`);
      if (b.pageUrl && /^https?:/.test(b.pageUrl) && !fbFeed) targets.push(b.pageUrl);
      for (const s of streams.slice(0, 2)) targets.push(s.url);
      if (b.srcUrl && /^https?:/.test(b.srcUrl) && !targets.includes(b.srcUrl)) targets.push(b.srcUrl);
      for (const t of targets) {
        try {
          const r = await probeMedia(tools, t, { ...opts, timeout: 40000, preferAudio: b.mediaKind === 'audio' });
          if (r.formats.length) { result = { ...r, source: r.source || t }; break; }
        } catch (e) { lastErr = e; }
      }
    } else {
      lastErr = new Error('engine-missing');
    }
    const out = result || { title: b.title || 'media', formats: [], source: '' };
    out.title = out.title || b.title;
    // add direct files the browser has seen (with real sizes) when yt-dlp found nothing better
    if (!result || !result.formats.some((f) => f.kind === b.mediaKind || (b.mediaKind === 'audio' && f.kind === 'audio'))) {
      for (const d of direct.slice(0, 6)) {
        out.formats.push({
          kind: d.type === 'audio' ? 'audio' : 'video', direct: true, url: d.url,
          label: d.type === 'audio' ? 'Audio file' : 'Video file', tag: 'Direct',
          ext: (d.ext || 'mp4'), size: d.size || 0, approx: false,
        });
      }
    }
    if (!out.formats.length) {
      const msg = lastErr && lastErr.message === 'engine-missing'
        ? 'The media engine is not installed yet. Open ODM › Options › Media engine.'
        : (lastErr ? lastErr.message : 'No downloadable media found');
      return { error: msg, engineMissing: !tools.status().ytdlp };
    }
    return out;
  })();
  probeCache.set(key, { t: Date.now(), p });
  p.then((r) => { if (r.error) probeCache.delete(key); }, () => probeCache.delete(key));
  return p;
}

const pairing = new Pairing({
  list: settings.pairedBrowsers, save: () => { saveSettings(); send('paired', pairedList()); },
  ask: async ({ browser, origin }) => {
    notify(`Connect ${browser} to ODM?`, 'Answer in the ODM window.'); // the question can open behind the browser
    const { response } = await dialog.showMessageBox({
      type: 'question', title: 'Omni Download Manager', noLink: true, buttons: ['Allow', 'Block'], defaultId: 1, cancelId: 1,
      message: `Connect ${browser} to ODM?`,
      detail: `The ODM extension wants to send downloads to this app. Choose Allow only if you have just installed or updated the ODM extension. You are asked once per browser.\n\nExtension: ${origin || 'unknown'}`,
    });
    return response === 0;
  },
});
const pairedList = () => settings.pairedBrowsers.map(({ browser, added }) => ({ browser, added }));

const api = {
  '/api/pair': (b, req) => pairing.request(b, req.headers.origin || ''),
  '/api/ping': () => ({ app: 'ODM', version: app.getVersion(), engine: tools.status().ytdlp }),
  '/api/status': () => ({ active: manager.activeCount(), speed: manager.totalSpeed() }),
  '/api/open': () => { showWindow(); return { ok: true }; },
  '/api/download': (b) => {
    if (!b.url || !/^https?:/i.test(b.url)) throw new Error('Only http(s) links can be downloaded');
    return incoming({
      url: b.url, fileName: b.fileName, referrer: b.referrer || b.pageUrl, pageUrl: b.pageUrl,
      cookies: b.cookies, userAgent: b.userAgent, mime: b.mime, size: b.size, category: b.category,
      noProbe: !!b.fromBrowser, thumbnail: b.category === 'image' ? b.url : undefined,
    }, { quick: !!b.quick });
  },
  '/api/probe': (b) => probeForExtension(b),
  // many files at once (Extract images) → main queue, optionally in a sub-folder named after the page
  '/api/download-batch': (b) => {
    const items = (b.items || []).filter((x) => /^https?:/i.test(x.url)).slice(0, 2000);
    const cat = b.category || 'image';
    const dir = b.subfolder ? path.join(manager.categoryDir(cat), sanitizeFileName(b.subfolder).slice(0, 80)) : undefined;
    for (const x of items) {
      manager.add({ url: x.url, fileName: x.fileName, dir, category: cat, referrer: b.referrer, pageUrl: b.referrer,
        cookies: b.cookies, userAgent: b.userAgent, queue: true, start: false, description: b.subfolder ? 'From ' + b.subfolder : '' });
    }
    if (items.length) manager.startQueue();
    notify('Images added', `${items.length} image${items.length === 1 ? '' : 's'} downloading${dir ? ' into ' + path.basename(dir) : ''}`);
    return { ok: true, count: items.length };
  },
  '/api/save-page': async (b) => {
    if (!b.html || !b.url) throw new Error('Nothing to save');
    const r = await savePage(b, manager.categoryDir('webpage'));
    manager.addCompleted({ url: b.url, savePath: r.zipPath, category: 'webpage', pageUrl: b.url,
      description: `Web page · ${r.files} files${r.failed ? ` · ${r.failed} could not be fetched` : ''}` });
    notify('Web page saved', path.basename(r.zipPath));
    return { ok: true, files: r.files, failed: r.failed, path: r.zipPath };
  },
  // screenshot of a video frame (PNG sent by the extension)
  '/api/save-image': async (b) => {
    const m = /^data:image\/(png|jpeg|webp);base64,(.+)$/s.exec(b.dataUrl || '');
    if (!m) throw new Error('No image data');
    const ext = m[1] === 'jpeg' ? 'jpg' : m[1];
    const dir = path.join(manager.categoryDir('image'), 'Screenshots');
    fs.mkdirSync(dir, { recursive: true });
    const { uniquePath } = require('./net');
    const file = uniquePath(path.join(dir, sanitizeFileName(b.fileName || 'Screenshot') + '.' + ext));
    fs.writeFileSync(file, Buffer.from(m[2], 'base64'));
    manager.addCompleted({ url: b.pageUrl || '', savePath: file, category: 'image', pageUrl: b.pageUrl, description: b.description || 'Video screenshot' });
    return { ok: true, path: file };
  },
  '/api/media-download': (b) => {
    if (b.direct && b.section) b.direct = false; // a part of a direct file still goes through yt-dlp
    if (b.direct) {
      return incoming({
        url: b.url, fileName: b.fileName || `${b.title || 'media'}.${b.ext || 'mp4'}`, referrer: b.pageUrl,
        pageUrl: b.pageUrl, cookies: b.cookies, userAgent: b.userAgent, size: b.size, thumbnail: b.thumbnail, showProgress: true,
      }, { quick: true });
    }
    const clip = b.section && b.section.end > b.section.start ? b.section : null;
    const hms = (t) => { t = Math.round(t); return [Math.floor(t / 3600), Math.floor((t % 3600) / 60), t % 60].map((x) => String(x).padStart(2, '0')).join('.'); };
    const payload = {
      kind: 'media', url: b.url, formatId: b.formatId, convert: b.convert, ext: b.ext, height: b.height, kindHint: b.kind,
      section: clip, preciseCut: b.preciseCut !== false,
      fileName: `${sanitizeFileName(b.title || 'media')}${clip ? ` [${hms(clip.start)} - ${hms(clip.end)}]` : ''}.${b.ext || 'mp4'}`,
      size: clip && b.duration ? Math.round((b.size || 0) * ((clip.end - clip.start) / b.duration)) : b.size, cookies: b.cookies,
      userAgent: b.userAgent, referrer: b.pageUrl, pageUrl: b.pageUrl, thumbnail: b.thumbnail,
      description: (b.label || '') + (clip ? ` · part ${hms(clip.start).replace(/\./g, ':')}–${hms(clip.end).replace(/\./g, ':')}` : ''),
      noProbe: true, resumable: true,
    };
    payload.category = manager.suggest(payload.fileName, '', b.size).category;
    if (settings.confirmNew) { describe(payload.url, payload).then(openInfoWindow); return { ok: true, dialog: true }; }
    const it = manager.add(payload);
    if (settings.showProgressWindow) openProgressWindow(it.id);
    return { ok: true, id: it.id };
  },
};

// ---------- small IDM-style windows ----------
const infoQueue = new Map();   // token → download description
const progressWins = new Map(); // item id → BrowserWindow
let infoSeq = 0;

function miniWindow(file, query, { width, height }) {
  const w = new BrowserWindow({
    width, height, useContentSize: true, resizable: false, maximizable: false, minimizable: true, fullscreenable: false,
    show: false, title: 'ODM', icon: ICON,
    titleBarStyle: 'hidden', titleBarOverlay: { ...overlayColors(), height: 36 },
    backgroundColor: isWin11() ? '#00000000' : (nativeTheme.shouldUseDarkColors ? '#202020' : '#f3f3f3'),
    backgroundMaterial: isWin11() ? 'mica' : undefined,
    webPreferences: { preload: path.join(__dirname, 'preload.js'), contextIsolation: true, sandbox: false, spellcheck: false },
  });
  w.removeMenu();
  w.loadFile(path.join(ROOT, 'renderer', file), { query });
  w.once('ready-to-show', () => { w.show(); w.focus(); });
  return w;
}

function openInfoWindow(info) {
  const token = String(++infoSeq);
  infoQueue.set(token, info);
  const w = miniWindow('newdl.html', { t: token }, { width: 600, height: 372 });
  w.setAlwaysOnTop(true, 'floating');
  w.on('closed', () => infoQueue.delete(token));
}

function openProgressWindow(id) {
  const old = progressWins.get(id);
  if (old && !old.isDestroyed()) { old.show(); old.focus(); return; }
  const w = miniWindow('progress.html', { id }, { width: 560, height: 286 });
  progressWins.set(id, w);
  w.on('closed', () => progressWins.delete(id));
}

manager.on('completed', (it) => {
  const w = progressWins.get(it.id);
  if (w && !w.isDestroyed() && settings.closeProgressOnComplete) setTimeout(() => !w.isDestroyed() && w.close(), 1500);
});

ipcMain.handle('info-get', (_e, token) => ({ info: infoQueue.get(token) || null, settings, dark: nativeTheme.shouldUseDarkColors, accent: process.platform === 'win32' ? systemPreferences.getAccentColor() : '', win11: isWin11() }));
ipcMain.handle('info-submit', (e, token, o) => {
  const info = infoQueue.get(token);
  if (!info) return null;
  infoQueue.delete(token);
  if (o.rememberDir && o.category) {
    const c = settings.categories.find((x) => x.id === o.category);
    if (c) { c.folder = o.dir; saveSettings(); }
  }
  const it = manager.add({ ...info, fileName: o.fileName, dir: o.dir, category: o.category, description: o.description, queue: !!o.later, start: !o.later });
  BrowserWindow.fromWebContents(e.sender)?.close();
  if (!o.later && settings.showProgressWindow) openProgressWindow(it.id);
  return it.id;
});
ipcMain.handle('progress-get', (_e, id) => {
  const it = manager.items.get(id);
  return { item: it ? manager.view(it) : null, dark: nativeTheme.shouldUseDarkColors, accent: process.platform === 'win32' ? systemPreferences.getAccentColor() : '', win11: isWin11() };
});
ipcMain.handle('show-progress', (_e, id) => openProgressWindow(id));
ipcMain.handle('win-size', (e, w, h) => {
  const bw = BrowserWindow.fromWebContents(e.sender);
  if (bw) bw.setContentSize(w, h, true);
});
ipcMain.handle('win-close', (e) => BrowserWindow.fromWebContents(e.sender)?.close());
ipcMain.handle('open-main', () => showWindow());

// ---------- updates (GitHub Releases) ----------
const updater = new Updater({ repo: REPO, currentVersion: app.getVersion(), packaged: app.isPackaged, resourcesDir: process.resourcesPath, exe: app.getPath('exe'), workDir: path.join(app.getPath('userData'), 'update') });
updater.on('state', (st) => send('update-state', st));
let notifiedVersion = '';
async function autoCheck() {
  if (!settings.autoCheckUpdates || !REPO) return;
  const st = await updater.check();
  if (st.status === 'available' && st.latest.version !== notifiedVersion) {
    notifiedVersion = st.latest.version;
    if (Notification.isSupported()) {
      const n = new Notification({ title: `ODM ${st.latest.version} is available`, body: 'Click to see what’s new and update.', icon: NOTIFY_ICON });
      n.on('click', () => { showWindow(); setTimeout(() => send('open-updates', true), 800); });
      n.show();
    }
  }
}
ipcMain.handle('update-check', () => updater.check());
ipcMain.handle('update-state', () => updater.state);
ipcMain.handle('update-install', () => updater.downloadAndInstall(() => { quitting = true; app.quit(); }).catch((e) => { throw e; }));

// ---------- IPC ----------
ipcMain.handle('state', () => ({
  items: manager.list(), settings, queueRunning: manager.queueRunning, tools: tools.status(),
  version: app.getVersion(), port: serverPort, platform: process.platform, win11: isWin11(),
  accent: process.platform === 'win32' ? systemPreferences.getAccentColor() : '',
  dark: nativeTheme.shouldUseDarkColors, repo: REPO, supportUrl: SUPPORT_URL, update: updater.state,
}));
ipcMain.handle('describe', (_e, url) => describe(url));
ipcMain.handle('probe-media', (_e, url) => probeMedia(tools, url, {}));
ipcMain.handle('add', (_e, o) => {
  const it = manager.add(o);
  if (o.start !== false && !o.queue && settings.showProgressWindow) openProgressWindow(it.id);
  return it.id;
});
ipcMain.handle('start', (_e, ids) => ids.forEach((id) => manager.start(id)));
ipcMain.handle('pause', (_e, ids) => ids.forEach((id) => manager.pause(id)));
ipcMain.handle('pause-all', () => manager.pauseAll());
ipcMain.handle('remove', (_e, ids, withFiles) => {
  for (const id of ids) { const w = progressWins.get(id); if (w && !w.isDestroyed()) w.close(); }
  return manager.remove(ids, withFiles);
});
ipcMain.handle('remove-completed', () => manager.removeCompleted());
ipcMain.handle('start-queue', () => manager.startQueue());
ipcMain.handle('stop-queue', () => manager.stopQueue());
ipcMain.handle('set-queued', (_e, ids, v) => manager.setQueued(ids, v));
ipcMain.handle('redownload', (_e, id) => manager.redownload(id));
ipcMain.handle('rename', (_e, id, name) => manager.rename(id, name));
ipcMain.handle('open-file', (_e, p) => shell.openPath(p));
ipcMain.handle('show-in-folder', (_e, p) => { if (fs.existsSync(p)) shell.showItemInFolder(p); else shell.openPath(path.dirname(p)); });
ipcMain.handle('open-path', (_e, p) => { fs.mkdirSync(p, { recursive: true }); return shell.openPath(p); });
ipcMain.handle('copy', (_e, text) => clipboard.writeText(text));
ipcMain.handle('read-clipboard', () => clipboard.readText());
ipcMain.handle('suggest', (_e, name, mime) => manager.suggest(name, mime));
ipcMain.handle('choose-folder', async (_e, current) => {
  const r = await dialog.showOpenDialog(win, { defaultPath: current, properties: ['openDirectory', 'createDirectory'] });
  return r.canceled ? null : r.filePaths[0];
});
ipcMain.handle('save-settings', (_e, s) => {
  const oldTheme = settings.theme;
  const { pairedBrowsers: _p, ...rest } = s; // connected browsers are changed only by pairing
  Object.assign(settings, rest);
  saveSettings();
  manager.applySettings();
  if (settings.theme !== oldTheme) nativeTheme.themeSource = settings.theme;
  if (process.platform === 'win32') app.setLoginItemSettings({ openAtLogin: !!settings.startWithWindows, args: ['--hidden'] });
  setupClipboardWatch();
  return settings;
});
ipcMain.handle('tools-install', async (_e, which) => {
  const push = () => send('tools', tools.status());
  if (which === 'all') await tools.installMissing(push); else await tools.install(which, push);
  push();
  return tools.status();
});
ipcMain.handle('browsers', () => browsers.detect());
ipcMain.handle('paired', () => pairedList());
ipcMain.handle('unpair-all', () => { pairing.clear(); return pairedList(); });
// ---------- thumbnails (small cached JPGs; Windows uses the same thumbnails as File Explorer) ----------
const THUMBS = path.join(DATA, 'thumbs');
const thumbJobs = new Map();
let thumbActive = 0;
const thumbWait = [];
const IMG_EXT = /\.(jpe?g|png|gif|webp|bmp|ico|jfif|avif)$/i;
async function makeThumb(it) {
  const st = fs.statSync(it.savePath);
  const out = path.join(THUMBS, `${it.id}-${Math.round(st.mtimeMs)}.jpg`);
  if (fs.existsSync(out)) return out;
  let img = null;
  if (process.platform === 'win32') {
    try { img = await nativeImage.createThumbnailFromPath(it.savePath, { width: 320, height: 320 }); } catch {}
  }
  if ((!img || img.isEmpty()) && IMG_EXT.test(it.savePath) && st.size < 60 * 1024 * 1024) {
    const full = nativeImage.createFromPath(it.savePath);
    if (!full.isEmpty()) img = full.getSize().width > 320 ? full.resize({ width: 320, quality: 'good' }) : full;
  }
  if (!img || img.isEmpty()) return null;
  fs.mkdirSync(THUMBS, { recursive: true });
  fs.writeFileSync(out, img.toJPEG(82));
  return out;
}
ipcMain.handle('thumb', (_e, id) => {
  const it = manager.items.get(id);
  if (!it || it.status !== 'completed' || !it.savePath || !fs.existsSync(it.savePath)) return null;
  if (thumbJobs.has(id)) return thumbJobs.get(id);
  const job = new Promise((resolve) => {
    const run = async () => {
      thumbActive++;
      try { resolve(await makeThumb(it)); } catch { resolve(null); }
      finally { thumbActive--; const next = thumbWait.shift(); if (next) next(); }
    };
    if (thumbActive < 2) run(); else thumbWait.push(run);
  });
  thumbJobs.set(id, job);
  job.then((r) => { if (!r) setTimeout(() => thumbJobs.delete(id), 60000); });
  return job;
});
ipcMain.handle('image-size', (_e, p) => { try { return nativeImage.createFromPath(p).getSize(); } catch { return null; } });

ipcMain.handle('categories-library', () => ({ library: LIBRARY, icons: ICON_CHOICES, colors: COLOR_CHOICES }));
ipcMain.handle('browser-install', (_e, id) =>
  browsers.install(id, { resourcesDir: RES, dataDir: DATA, shell, clipboard }));
ipcMain.handle('open-external', (_e, url) => shell.openExternal(url));

// ---------- clipboard monitor ----------
let clipTimer = null, lastClip = '';
const CLIP_EXT = /\.(zip|rar|7z|exe|msi|mp4|mkv|mp3|pdf|iso|apk|glb|fbx|obj|blend|docx?|xlsx?|pptx?|flac|wav|mov|avi)(\?|$)/i;
function setupClipboardWatch() {
  clearInterval(clipTimer);
  if (!settings.clipboardWatch) return;
  lastClip = clipboard.readText();
  clipTimer = setInterval(() => {
    const t = clipboard.readText().trim();
    if (t === lastClip) return;
    lastClip = t;
    if (/^https?:\/\/\S+$/i.test(t) && CLIP_EXT.test(t)) incoming({ url: t });
  }, 1500);
}

// ---------- protocol + lifecycle ----------
if (process.defaultApp && process.argv.length >= 2) app.setAsDefaultProtocolClient('odm', process.execPath, [path.resolve(process.argv[1])]);
else app.setAsDefaultProtocolClient('odm');

app.on('second-instance', () => showWindow());

app.commandLine.appendSwitch('disable-features', 'SpareRendererForSitePerProcess');
app.whenReady().then(async () => {
  nativeTheme.themeSource = settings.theme;
  nativeTheme.on('updated', () => {
    if (process.platform === 'win32') for (const w of BrowserWindow.getAllWindows()) { try { w.setTitleBarOverlay({ ...overlayColors(), height: w === win ? 44 : 36 }); } catch {} }
    send('theme', { dark: nativeTheme.shouldUseDarkColors });
  });
  if (process.platform === 'win32') {
    systemPreferences.on('accent-color-changed', (_e, c) => send('accent', c));
  }
  manager.save(); // rewrites lists of older versions with encrypted cookies
  createWindow();
  createTray();
  if (browsers.refresh({ resourcesDir: RES, dataDir: DATA, version: app.getVersion() })) {
    notify('Browser extension updated', 'Reload ODM on your browser’s extensions page (or restart the browser), then choose Allow.');
  }
  setupClipboardWatch();
  setTimeout(autoCheck, 8000);
  setInterval(autoCheck, 60 * 60 * 1000);
  const r = await startServer(settings.port || 6812, api, { allowed: (t) => pairing.allowed(t) });
  serverPort = r.port;
  send('port', serverPort);
});

app.on('before-quit', () => { quitting = true; manager.shutdown(); });
app.on('window-all-closed', () => { if (!settings.minimizeToTray || quitting) app.quit(); });

// Dev helper: ODM_SHOT=file.png captures the window (used for screenshots in the README).
if (process.env.ODM_SHOT) {
  app.whenReady().then(() => setTimeout(async () => {
    win.webContents.on('console-message', (e) => console.log('[renderer]', e.message || e));
    if (process.env.ODM_JS) await win.webContents.executeJavaScript(process.env.ODM_JS).catch((e) => console.error(e));
    setTimeout(async () => {
      const img = await win.webContents.capturePage();
      fs.writeFileSync(process.env.ODM_SHOT, img.toPNG());
      let n = 0;
      for (const w of BrowserWindow.getAllWindows()) {
        if (w === win || !w.isVisible()) continue;
        if (process.env.ODM_JSW) await w.webContents.executeJavaScript(process.env.ODM_JSW).catch(() => {});
        await new Promise((r) => setTimeout(r, 150));
        const im = await w.webContents.capturePage();
        fs.writeFileSync(process.env.ODM_SHOT.replace(/\.png$/, `-w${++n}.png`), im.toPNG());
      }
      quitting = true; app.quit();
    }, +(process.env.ODM_WAIT || 1500));
  }, 2500));
}
