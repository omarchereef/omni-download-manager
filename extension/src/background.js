// ODM extension — background (service worker in Chromium, event page in Firefox)
const B = globalThis.browser || globalThis.chrome;

const DEFAULTS = { enabled: true, video: true, audio: true, images: true, models: true, capture: true, disabledSites: [] };
let settings = { ...DEFAULTS };
const ready = B.storage.local.get('settings').then((r) => { settings = { ...DEFAULTS, ...(r.settings || {}) }; refreshIcon(); });
B.storage.onChanged.addListener((ch, area) => {
  if (area === 'local' && ch.settings) { settings = { ...DEFAULTS, ...ch.settings.newValue }; refreshIcon(); }
});

function refreshIcon() {
  const p = settings.enabled ? 'icon' : 'off';
  B.action.setIcon({ path: { 16: `icons/${p}16.png`, 32: `icons/${p}32.png`, 48: `icons/${p}48.png` } }).catch(() => {});
}

// ---------- talking to the ODM app ----------
const PORTS = [6812, 6813, 6814, 6815, 6816];
let port = null, alive = false, lastPing = 0;

// ODM only obeys extensions the user has approved: we make a secret token, ODM asks once, then we send it every time.
let tokenP = null;
function token() {
  return (tokenP = tokenP || B.storage.local.get('odmToken').then(async (r) => {
    if (r.odmToken) return r.odmToken;
    const t = [...crypto.getRandomValues(new Uint8Array(32))].map((x) => x.toString(16).padStart(2, '0')).join('');
    await B.storage.local.set({ odmToken: t });
    return t;
  }));
}
function browserName() {
  const ua = navigator.userAgent;
  return /Firefox\//.test(ua) ? 'Firefox' : /Edg\//.test(ua) ? 'Microsoft Edge' : /OPR\//.test(ua) ? 'Opera' : /Vivaldi/.test(ua) ? 'Vivaldi' : 'Chrome';
}
let pairP = null;
function pair() {
  return (pairP = pairP || (async () => {
    const end = Date.now() + 120000;
    while (Date.now() < end) {
      const { status } = await call('/api/pair', { token: await token(), browser: browserName() });
      if (status === 'allowed') return;
      if (status === 'blocked') throw new Error('This browser was blocked in ODM. Restart ODM to be asked again.');
      await new Promise((r) => setTimeout(r, 1200));
    }
    throw new Error('ODM is waiting for you to allow this browser');
  })().finally(() => { pairP = null; }));
}

async function call(path, body, timeout = 60000, retried = false) {
  const tk = await token();
  const tryPort = async (p) => {
    const ctl = new AbortController();
    const t = setTimeout(() => ctl.abort(), path === '/api/ping' ? 1500 : timeout);
    try {
      const r = await fetch(`http://127.0.0.1:${p}${path}`, {
        method: body ? 'POST' : 'GET', signal: ctl.signal,
        headers: { 'X-ODM-Token': tk, ...(body ? { 'Content-Type': 'application/json' } : {}) },
        body: body ? JSON.stringify(body) : undefined,
      });
      const j = await r.json();
      if (!r.ok) throw Object.assign(new Error(j.error || 'ODM error ' + r.status), { status: r.status });
      return j;
    } finally { clearTimeout(t); }
  };
  const order = port ? [port, ...PORTS.filter((x) => x !== port)] : PORTS;
  let err;
  for (const p of order) {
    try {
      const j = await tryPort(p);
      port = p; alive = true; lastPing = Date.now();
      return j;
    } catch (e) {
      err = e;
      if (e.status === 401 && !retried) { port = p; await pair(); return call(path, body, timeout, true); }
      if (e.name !== 'AbortError' && !/Failed to fetch|NetworkError|fetch/i.test(e.message)) throw e; // app answered with an error
    }
  }
  alive = false;
  throw Object.assign(new Error('ODM is not running'), { offline: true, cause: err });
}
async function isAlive() {
  if (Date.now() - lastPing < 8000) return alive;
  try { await call('/api/ping'); } catch { alive = false; lastPing = Date.now(); }
  return alive;
}

async function cookiesFor(url) {
  try {
    if (!url || !/^https?:/.test(url)) return [];
    const list = await B.cookies.getAll({ url });
    return list.map((c) => ({ name: c.name, value: c.value, domain: c.domain, path: c.path, secure: c.secure, hostOnly: c.hostOnly, expirationDate: c.expirationDate }));
  } catch { return []; }
}

// ---------- media sniffing ----------
const VIDEO_EXT = ['mp4', 'webm', 'mkv', 'mov', 'm4v', 'flv', 'avi', 'wmv', 'ogv', '3gp'];
const AUDIO_EXT = ['mp3', 'm4a', 'aac', 'ogg', 'oga', 'opus', 'wav', 'flac', 'weba'];
const MODEL_EXT = ['glb', 'gltf', 'fbx', 'obj', 'stl', 'usdz', 'usd', 'ply', '3ds', 'dae', 'blend', '3mf', 'vrm', 'abc'];
const SKIP_HOST = /(^|\.)(googlevideo\.com|doubleclick\.net|googlesyndication\.com|googleadservices\.com|adnxs\.com|imasdk\.googleapis\.com|scorecardresearch\.com)$/i;
const SEGMENT = /(\.ts|\.m4s|\.m4f|\.cmfv|\.cmfa|\.aac\.part)$|[/_-](seg|segment|frag|fragment|chunk)[-_]?\d+|\/range\/\d|[?&](range|bytestart)=/i;

const tabs = new Map(); // tabId → Map(key → item)
// Facebook streams video in pieces from fbcdn; each piece carries the video id inside its "efg" parameter.
// We count recent pieces per id: the video you're watching is the one receiving the most.
const fbIds = new Map(); // tabId → Map(videoId → [timestamps])
function fbVideoId(u) {
  if (!/(^|\.)fbcdn\.net$/.test(u.hostname)) return null;
  const efg = u.searchParams.get('efg');
  if (!efg) return null;
  try {
    let b64 = efg.replace(/-/g, '+').replace(/_/g, '/').replace(/[^A-Za-z0-9+/]/g, '');
    b64 = b64.slice(0, b64.length - (b64.length % 4 === 1 ? 1 : 0));
    b64 += '='.repeat((4 - (b64.length % 4)) % 4);
    const json = atob(b64);
    const m = /"video_id"\s*:\s*"?(\d{6,})/.exec(json);
    return m ? m[1] : null;
  } catch { return null; }
}
function noteFbId(tabId, id) {
  let m = fbIds.get(tabId);
  if (!m) fbIds.set(tabId, (m = new Map()));
  const now = Date.now();
  const arr = (m.get(id) || []).filter((t) => now - t < 20000);
  arr.push(now);
  m.set(id, arr);
  if (m.size > 60) m.delete(m.keys().next().value);
}
function recentFbIds(tabId) {
  const m = fbIds.get(tabId);
  if (!m) return [];
  const now = Date.now();
  return [...m.entries()].map(([id, ts]) => [id, ts.filter((t) => now - t < 15000).length, Math.max(...ts)])
    .sort((a, b) => b[1] - a[1] || b[2] - a[2]).slice(0, 3).map((x) => x[0]);
}
const loaded = B.storage.session ? B.storage.session.get('tabs').then((r) => {
  for (const [id, arr] of Object.entries(r.tabs || {})) tabs.set(+id, new Map(arr.map((x) => [x.key, x])));
}).catch(() => {}) : Promise.resolve();
let persistT;
function persist() {
  if (!B.storage.session) return;
  clearTimeout(persistT);
  persistT = setTimeout(() => {
    const o = {};
    for (const [id, m] of tabs) o[id] = [...m.values()];
    B.storage.session.set({ tabs: o }).catch(() => {});
  }, 500);
}

function hdr(headers, name) {
  const h = (headers || []).find((x) => x.name.toLowerCase() === name);
  return h ? h.value : '';
}
function nameOf(url) {
  try { return decodeURIComponent(new URL(url).pathname.split('/').filter(Boolean).pop() || 'file'); } catch { return 'file'; }
}

function classify(d) {
  let u;
  try { u = new URL(d.url); } catch { return null; }
  const fid = fbVideoId(u);
  if (fid) noteFbId(d.tabId, fid);
  if (!/^https?:$/.test(u.protocol) || SKIP_HOST.test(u.hostname)) return null;
  const ct = hdr(d.responseHeaders, 'content-type').split(';')[0].trim().toLowerCase();
  const ext = (u.pathname.toLowerCase().match(/\.([a-z0-9]{2,5})$/) || [])[1] || '';
  const cr = hdr(d.responseHeaders, 'content-range');
  const size = cr ? +(cr.split('/')[1] || 0) || 0 : +hdr(d.responseHeaders, 'content-length') || 0;
  if (d.statusCode >= 400) return null;
  if (/mpegurl/.test(ct) || ext === 'm3u8') return { kind: 'hls', type: 'video', ext: 'mp4', size: 0 };
  if (/dash\+xml/.test(ct) || ext === 'mpd') return { kind: 'dash', type: 'video', ext: 'mp4', size: 0 };
  if (MODEL_EXT.includes(ext) || ct.startsWith('model/')) return { kind: 'file', type: 'model', ext: ext || ct.split('/')[1], size };
  if (SEGMENT.test(u.pathname + u.search) || ct === 'video/mp2t') return null;
  if (ct.startsWith('video/') || (VIDEO_EXT.includes(ext) && !ct.startsWith('text'))) {
    if (size && size < 400 * 1024) return null;
    return { kind: 'file', type: 'video', ext: ext || ct.split('/')[1] || 'mp4', size };
  }
  if (ct.startsWith('audio/') || (AUDIO_EXT.includes(ext) && !ct.startsWith('text'))) {
    // voice messages are tiny — keep small audio on chat sites
    const chat = /messenger\.com|facebook\.com|instagram\.com|whatsapp\.com|telegram\.org/.test(d.initiator || d.documentUrl || '');
    if (size && size < (chat ? 3 * 1024 : 80 * 1024)) return null;
    return { kind: 'file', type: 'audio', ext: ext || (ct.includes('mpeg') ? 'mp3' : ct.split('/')[1]) || 'mp3', size };
  }
  return null;
}

B.webRequest.onHeadersReceived.addListener((d) => {
  if (d.tabId < 0) return;
  if (d.type === 'main_frame') { tabs.delete(d.tabId); persist(); updateBadge(d.tabId); return; }
  const c = classify(d);
  if (!c) return;
  const key = d.url.replace(/([?&])(range|bytestart|byteend|start|end)=[^&]*/gi, '$1');
  let m = tabs.get(d.tabId);
  if (!m) tabs.set(d.tabId, (m = new Map()));
  const prev = m.get(key);
  m.set(key, { key, url: d.url, ...c, size: Math.max(c.size || 0, prev ? prev.size : 0), name: nameOf(d.url), frameId: d.frameId, t: Date.now() });
  if (m.size > 40) m.delete(m.keys().next().value);
  persist();
  updateBadge(d.tabId);
  B.tabs.sendMessage(d.tabId, { type: 'media-update', items: [...m.values()] }, { frameId: 0 }).catch(() => {});
}, { urls: ['<all_urls>'] }, ['responseHeaders']);

B.tabs.onRemoved.addListener((id) => { tabs.delete(id); fbIds.delete(id); persist(); });

function updateBadge(tabId) {
  const m = tabs.get(tabId);
  const n = m ? [...m.values()].filter((x) => x.type !== 'audio' || x.size > 0).length : 0;
  B.action.setBadgeText({ tabId, text: n && settings.enabled ? String(Math.min(n, 99)) : '' }).catch(() => {});
  B.action.setBadgeBackgroundColor({ tabId, color: '#3D5BF5' }).catch(() => {});
}

// ---------- catching browser downloads ----------
const bypass = new Set();
function siteOff(url) {
  try { return settings.disabledSites.includes(new URL(url).hostname); } catch { return false; }
}
B.downloads.onCreated.addListener(async (item) => {
  await ready;
  const url = item.finalUrl || item.url;
  if (!settings.enabled || !settings.capture) return;
  if (!/^https?:/i.test(url) || bypass.has(url) || bypass.has(item.url)) { bypass.delete(url); bypass.delete(item.url); return; }
  if (item.byExtensionId && item.byExtensionId === B.runtime.id) return;
  if (item.referrer && siteOff(item.referrer)) return;
  if (!(await isAlive())) return; // let the browser handle it
  try { await B.downloads.cancel(item.id); } catch {}
  try { await B.downloads.erase({ id: item.id }); } catch {}
  const fileName = (item.filename || '').split(/[\\/]/).pop();
  try {
    await call('/api/download', {
      url, fileName: fileName || undefined, referrer: item.referrer || '', pageUrl: item.referrer || '',
      mime: item.mime, size: item.totalBytes > 0 ? item.totalBytes : (item.fileSize > 0 ? item.fileSize : undefined),
      cookies: await cookiesFor(url), userAgent: navigator.userAgent, fromBrowser: true,
    });
  } catch (e) {
    // ODM failed → give it back to the browser
    bypass.add(url);
    B.downloads.download({ url }).catch(() => {});
  }
});

// ---------- messages from content scripts / popup ----------
function candidates(tabId, kind) {
  const m = tabs.get(tabId);
  if (!m) return [];
  return [...m.values()].filter((x) => x.kind !== 'file' || x.type === kind || (kind === 'video' && x.type === 'video'))
    .sort((a, b) => (b.kind !== 'file') - (a.kind !== 'file') || b.size - a.size);
}

async function handle(msg, sender) {
  await ready; await loaded;
  const tabId = msg.tabId ?? (sender.tab && sender.tab.id);
  const tabUrl = sender.tab ? sender.tab.url : msg.pageUrl;
  switch (msg.type) {
    case 'ping':
      try { const r = await call('/api/ping'); return { ok: true, ...r }; } catch { return { ok: false }; }
    case 'open-app':
      try { await call('/api/open', {}); return { ok: true }; }
      catch { B.tabs.create({ url: 'odm://open' }); return { ok: false }; }
    case 'tab-media':
      return { items: [...(tabs.get(tabId) || new Map()).values()] };
    case 'probe': {
      const pageUrl = msg.pageUrl || tabUrl;
      const cookies = [...await cookiesFor(pageUrl), ...(msg.srcUrl ? await cookiesFor(msg.srcUrl) : [])];
      return call('/api/probe', {
        pageUrl, srcUrl: msg.srcUrl, title: msg.title, mediaKind: msg.mediaKind, fbVideoIds: recentFbIds(tabId),
        candidates: candidates(tabId, msg.mediaKind).slice(0, 8), cookies, userAgent: navigator.userAgent,
      }, 90000);
    }
    case 'download-format': {
      const f = msg.format, pageUrl = msg.pageUrl || tabUrl;
      const src = f.direct ? f.url : msg.source || pageUrl;
      return call('/api/media-download', {
        direct: !!f.direct, url: src, formatId: f.id, convert: f.convert, ext: f.ext, size: f.size, label: f.label, height: f.height,
        kind: f.kind, title: msg.title, pageUrl, cookies: await cookiesFor(src), userAgent: navigator.userAgent, thumbnail: msg.thumbnail,
        section: msg.section, preciseCut: msg.preciseCut, duration: msg.duration,
      });
    }
    case 'download-url': {
      const pageUrl = msg.pageUrl || tabUrl;
      if (/^(data|blob):/.test(msg.url)) {
        // the app can't reach page-local data → save it through the browser
        bypass.add(msg.url);
        await B.downloads.download({ url: msg.url, filename: msg.fileName || undefined });
        return { ok: true, local: true };
      }
      return call('/api/download', {
        url: msg.url, fileName: msg.fileName, referrer: pageUrl, pageUrl, quick: msg.quick !== false,
        cookies: await cookiesFor(msg.url), userAgent: navigator.userAgent, category: msg.category,
      });
    }
    case 'sf-info': {
      // Sketchfab's public API (no sign-in needed) says whether the model can be downloaded
      try {
        const r = await fetch(`https://api.sketchfab.com/v3/models/${encodeURIComponent(msg.uid)}`);
        if (!r.ok) return { error: 'Sketchfab replied ' + r.status };
        const j = await r.json();
        return { name: j.name, isDownloadable: !!j.isDownloadable, license: j.license && j.license.label };
      } catch (e) { return { error: e.message }; }
    }
    case 'screenshot': {
      let dataUrl = msg.dataUrl;
      if (!dataUrl) {
        // the site blocks reading the video → capture the visible tab and crop the picture
        const shot = await B.tabs.captureVisibleTab(sender.tab.windowId, { format: 'png' });
        const bmp = await createImageBitmap(await (await fetch(shot)).blob());
        const k = msg.dpr || 1, r = msg.rect;
        const sx = Math.max(0, Math.round(r.x * k)), sy = Math.max(0, Math.round(r.y * k));
        const sw = Math.max(1, Math.min(bmp.width - sx, Math.round(r.w * k))), sh = Math.max(1, Math.min(bmp.height - sy, Math.round(r.h * k)));
        const cv = new OffscreenCanvas(sw, sh);
        cv.getContext('2d').drawImage(bmp, sx, sy, sw, sh, 0, 0, sw, sh);
        const buf = new Uint8Array(await (await cv.convertToBlob({ type: 'image/png' })).arrayBuffer());
        let bin = '';
        for (let i = 0; i < buf.length; i += 0x8000) bin += String.fromCharCode.apply(null, buf.subarray(i, i + 0x8000));
        dataUrl = 'data:image/png;base64,' + btoa(bin);
      }
      return call('/api/save-image', { dataUrl, fileName: msg.fileName, pageUrl: msg.pageUrl }, 60000);
    }
    case 'extract-images': {
      let data;
      try { data = await B.tabs.sendMessage(tabId, { type: 'collect-images' }, { frameId: 0 }); }
      catch { return { error: 'Can’t read this page. Refresh it and try again (browser pages like the New Tab page are not supported).' }; }
      if (!data || !data.images) return { error: 'Nothing found on this page' };
      // forget lists older than a day
      const all = await B.storage.local.get(null);
      const old = Object.keys(all).filter((k) => k.startsWith('extract_') && Date.now() - +k.split('_')[2] > 864e5);
      if (old.length) await B.storage.local.remove(old);
      const key = 'extract_' + tabId + '_' + Date.now();
      await B.storage.local.set({ [key]: data });
      await B.tabs.create({ url: B.runtime.getURL('extract.html') + '?k=' + encodeURIComponent(key), index: (sender.tab ? sender.tab.index : undefined) });
      return { ok: true, count: data.images.length };
    }
    case 'get-extract': {
      const r = await B.storage.local.get(msg.key);
      return r[msg.key] || null;
    }
    case 'drop-extract':
      await B.storage.local.remove(msg.key);
      return { ok: true };
    case 'download-images': {
      const web = msg.items.filter((x) => /^https?:/.test(x.url));
      const local = msg.items.filter((x) => /^data:/.test(x.url));
      for (const x of local) { bypass.add(x.url); B.downloads.download({ url: x.url, filename: x.fileName || undefined }).catch(() => {}); }
      if (!web.length) return { ok: true, count: local.length };
      const hosts = [...new Set(web.map((x) => { try { return new URL(x.url).origin + '/'; } catch { return ''; } }).filter(Boolean))].slice(0, 6);
      const cookies = (await Promise.all(hosts.map(cookiesFor))).flat();
      const r = await call('/api/download-batch', { items: web, subfolder: msg.subfolder || '', referrer: msg.pageUrl, cookies, userAgent: navigator.userAgent, category: 'image' });
      return { ok: true, count: (r.count || 0) + local.length };
    }
    case 'save-page': {
      let snap;
      try { snap = await B.tabs.sendMessage(tabId, { type: 'collect-page' }, { frameId: 0 }); }
      catch { return { error: 'Can’t read this page. Refresh it and try again.' }; }
      if (!snap || snap.error) return { error: (snap && snap.error) || 'Could not read the page' };
      const r = await call('/api/save-page', { ...snap, cookies: await cookiesFor(snap.url), userAgent: navigator.userAgent }, 5 * 60 * 1000);
      B.tabs.sendMessage(tabId, { type: 'toast', text: 'Page saved to ODM › Web Pages' }, { frameId: 0 }).catch(() => {});
      return r;
    }
  }
  return { error: 'unknown message' };
}

B.runtime.onMessage.addListener((msg, sender, sendResponse) => {
  handle(msg, sender).then(sendResponse, (e) => sendResponse({ error: e.message, offline: !!e.offline }));
  return true;
});

B.runtime.onInstalled.addListener(() => { ready.then(refreshIcon); });
