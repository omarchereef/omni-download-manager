// Small HTTP helpers: redirects, probing, file-name detection.
const http = require('http');
const https = require('https');
const path = require('path');
const fs = require('fs');

const agents = {
  http: new http.Agent({ keepAlive: true, maxSockets: 64 }),
  https: new https.Agent({ keepAlive: true, maxSockets: 64 }),
};

const DEFAULT_UA =
  'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36';

// The Cookie header a browser would send to this URL: only cookies of the same site, path and security level.
function cookieHeader(cookies, url) {
  let u;
  try { u = new URL(url); } catch { return ''; }
  return (cookies || []).filter((c) => {
    const d = String(c.domain || '').replace(/^\./, '').toLowerCase();
    if (!d || !(u.hostname === d || (!c.hostOnly && u.hostname.endsWith('.' + d)))) return false;
    if (c.secure && u.protocol !== 'https:') return false;
    const p = c.path || '/';
    return u.pathname === p || u.pathname.startsWith(p.endsWith('/') ? p : p + '/');
  }).map((c) => `${c.name}=${c.value}`).join('; ');
}

// Performs a request and follows redirects. Resolves with { res, url } (res is a readable stream).
// Cookies are chosen again for every address, so a redirect to another site never receives them.
function request(url, { headers = {}, cookies = [], method = 'GET', timeout = 30000, maxRedirects = 10 } = {}) {
  return new Promise((resolve, reject) => {
    let redirects = 0;
    const go = (u) => {
      let parsed;
      try { parsed = new URL(u); } catch (e) { return reject(new Error('Invalid URL')); }
      const mod = parsed.protocol === 'http:' ? http : parsed.protocol === 'https:' ? https : null;
      if (!mod) return reject(new Error('Unsupported protocol ' + parsed.protocol));
      const h = { 'User-Agent': DEFAULT_UA, Accept: '*/*', 'Accept-Encoding': 'identity', ...headers };
      const ck = cookieHeader(cookies, u);
      if (ck) h.Cookie = ck;
      const req = mod.request(u, { method, headers: h, agent: agents[parsed.protocol.slice(0, -1)] }, (res) => {
        if ([301, 302, 303, 307, 308].includes(res.statusCode) && res.headers.location) {
          res.resume();
          if (++redirects > maxRedirects) return reject(new Error('Too many redirects'));
          return go(new URL(res.headers.location, u).toString());
        }
        res.setTimeout(timeout, () => res.destroy(new Error('Read timeout')));
        resolve({ res, url: u, req });
      });
      req.setTimeout(timeout, () => req.destroy(new Error('Connection timeout')));
      req.on('error', reject);
      req.end();
    };
    go(url);
  });
}

function parseContentDisposition(cd) {
  if (!cd) return '';
  let m = /filename\*\s*=\s*(?:UTF-8|utf-8)?''([^;]+)/i.exec(cd);
  if (m) { try { return decodeURIComponent(m[1].trim().replace(/^"|"$/g, '')); } catch {} }
  m = /filename\s*=\s*"([^"]+)"/i.exec(cd) || /filename\s*=\s*([^;]+)/i.exec(cd);
  if (m) {
    const raw = m[1].trim();
    try { return decodeURIComponent(escape(raw)); } catch { return raw; }
  }
  return '';
}

const MIME_EXT = {
  'video/mp4': 'mp4', 'video/webm': 'webm', 'video/x-matroska': 'mkv', 'video/quicktime': 'mov',
  'audio/mpeg': 'mp3', 'audio/mp4': 'm4a', 'audio/ogg': 'ogg', 'audio/wav': 'wav', 'audio/x-wav': 'wav', 'audio/flac': 'flac', 'audio/aac': 'aac',
  'image/jpeg': 'jpg', 'image/png': 'png', 'image/gif': 'gif', 'image/webp': 'webp', 'image/avif': 'avif', 'image/svg+xml': 'svg',
  'application/pdf': 'pdf', 'application/zip': 'zip', 'application/x-rar-compressed': 'rar', 'application/vnd.rar': 'rar',
  'application/x-7z-compressed': '7z', 'application/x-msdownload': 'exe', 'application/x-msi': 'msi',
  'model/gltf-binary': 'glb', 'model/gltf+json': 'gltf', 'model/stl': 'stl', 'model/obj': 'obj',
};

function sanitizeFileName(name) {
  let n = String(name || '').replace(/[\u0000-\u001f<>:"/\\|?*]+/g, '_').replace(/\s+/g, ' ').trim();
  n = n.replace(/^[. ]+|[. ]+$/g, '');
  if (/^(con|prn|aux|nul|com\d|lpt\d)(\..*)?$/i.test(n)) n = '_' + n;
  if (n.length > 180) {
    const ext = path.extname(n);
    n = n.slice(0, 180 - ext.length) + ext;
  }
  return n || 'download';
}

function fileNameFrom(url, headers = {}) {
  let name = parseContentDisposition(headers['content-disposition']);
  if (!name) {
    try {
      const p = new URL(url).pathname;
      name = decodeURIComponent(p.split('/').filter(Boolean).pop() || '');
    } catch {}
  }
  if (!name) name = 'download';
  const mime = String(headers['content-type'] || '').split(';')[0].trim().toLowerCase();
  if (!/\.[a-z0-9]{1,6}$/i.test(name) && MIME_EXT[mime]) name += '.' + MIME_EXT[mime];
  return sanitizeFileName(name);
}

// Returns a path that does not exist yet: "name (1).ext", "name (2).ext"…
function uniquePath(p, extraTaken = new Set()) {
  if (!fs.existsSync(p) && !fs.existsSync(p + '.odmpart') && !extraTaken.has(p)) return p;
  const dir = path.dirname(p), ext = path.extname(p), base = path.basename(p, ext);
  for (let i = 1; i < 10000; i++) {
    const c = path.join(dir, `${base} (${i})${ext}`);
    if (!fs.existsSync(c) && !fs.existsSync(c + '.odmpart') && !extraTaken.has(c)) return c;
  }
  return path.join(dir, `${base}-${Date.now()}${ext}`);
}

// Probe: size, resumability, final url, file name.
async function probe(url, headers = {}, cookies = []) {
  const { res, url: finalUrl } = await request(url, { headers: { ...headers, Range: 'bytes=0-0' }, cookies, timeout: 20000 });
  res.resume();
  res.destroy();
  if (res.statusCode >= 400) {
    const e = new Error(`Server replied ${res.statusCode}`);
    e.status = res.statusCode;
    throw e;
  }
  let size = -1, resumable = false;
  if (res.statusCode === 206) {
    const m = /\/(\d+)\s*$/.exec(res.headers['content-range'] || '');
    if (m) { size = parseInt(m[1], 10); resumable = true; }
  } else if (res.headers['content-length']) {
    size = parseInt(res.headers['content-length'], 10);
  }
  return {
    finalUrl,
    size,
    resumable,
    mime: String(res.headers['content-type'] || '').split(';')[0].trim(),
    fileName: fileNameFrom(finalUrl, res.headers),
    fromHeader: !!parseContentDisposition(res.headers['content-disposition']),
  };
}

module.exports = { request, probe, cookieHeader, fileNameFrom, sanitizeFileName, uniquePath, DEFAULT_UA, parseContentDisposition };
