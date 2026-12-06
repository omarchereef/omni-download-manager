// Save a web page (snapshot from the extension) as a ZIP: index.html + assets/ (CSS, JS, images, fonts, media).
const path = require('path');
const crypto = require('crypto');
const { request, sanitizeFileName, uniquePath } = require('./net');
const { writeZip } = require('./zip');

const MAX_FILES = 600, MAX_SIZE = 30 * 1024 * 1024, CONCURRENCY = 8;
const EXT_BY_TYPE = {
  'text/css': 'css', 'text/javascript': 'js', 'application/javascript': 'js', 'application/x-javascript': 'js', 'module': 'js',
  'image/png': 'png', 'image/jpeg': 'jpg', 'image/gif': 'gif', 'image/webp': 'webp', 'image/svg+xml': 'svg', 'image/avif': 'avif', 'image/x-icon': 'ico', 'image/vnd.microsoft.icon': 'ico',
  'font/woff2': 'woff2', 'font/woff': 'woff', 'font/ttf': 'ttf', 'font/otf': 'otf', 'application/font-woff': 'woff', 'application/font-woff2': 'woff2',
  'video/mp4': 'mp4', 'video/webm': 'webm', 'audio/mpeg': 'mp3', 'application/json': 'json',
};
const decodeEnt = (s) => s.replace(/&amp;/g, '&').replace(/&quot;/g, '"').replace(/&#39;/g, "'").replace(/&lt;/g, '<').replace(/&gt;/g, '>');

function cookieHeader(cookies, url) {
  let host;
  try { host = new URL(url).hostname; } catch { return ''; }
  return (cookies || []).filter((c) => {
    const d = (c.domain || '').replace(/^\./, '');
    return host === d || (!c.hostOnly && host.endsWith('.' + d));
  }).map((c) => `${c.name}=${c.value}`).join('; ');
}

async function fetchBuffer(url, { referer, cookies, userAgent }) {
  const headers = { Referer: referer };
  const ck = cookieHeader(cookies, url);
  if (ck) headers.Cookie = ck;
  if (userAgent) headers['User-Agent'] = userAgent;
  const { res } = await request(url, { headers, timeout: 20000 });
  if (res.statusCode >= 400) { res.resume(); throw new Error('HTTP ' + res.statusCode); }
  const chunks = []; let n = 0;
  for await (const c of res) { n += c.length; if (n > MAX_SIZE) { res.destroy(); throw new Error('too large'); } chunks.push(c); }
  return { data: Buffer.concat(chunks), type: String(res.headers['content-type'] || '').split(';')[0].trim().toLowerCase() };
}

// ---- reference discovery ----
const ATTR_RE = /\s(src|href|poster|srcset|data-src|style)\s*=\s*("([^"]*)"|'([^']*)')/gi;
function htmlRefs(html) {
  const refs = new Set();
  const tagRe = /<(img|script|source|video|audio|link|input|embed|track|image|use|div|span|section|a|body|td|figure|picture|header|li|button)\b[^>]*>/gi;
  let m;
  while ((m = tagRe.exec(html))) {
    const tag = m[1].toLowerCase(), t = m[0];
    if (tag === 'a') continue;
    if (tag === 'link' && !/rel\s*=\s*["']?[^"'>]*(stylesheet|icon|preload|apple-touch-icon|modulepreload)/i.test(t)) continue;
    let a;
    ATTR_RE.lastIndex = 0;
    while ((a = ATTR_RE.exec(t))) {
      const name = a[1].toLowerCase(), val = decodeEnt(a[3] ?? a[4] ?? '');
      if (name === 'srcset') val.split(/,\s+(?=\S)/).forEach((p) => refs.add(p.trim().split(/\s+/)[0]));
      else if (name === 'style') for (const u of cssUrls(val)) refs.add(u);
      else if ((name === 'href' && tag === 'link') || name !== 'href') refs.add(val);
    }
  }
  const styleRe = /<style\b[^>]*>([\s\S]*?)<\/style>/gi;
  while ((m = styleRe.exec(html))) for (const u of cssUrls(m[1])) refs.add(u);
  return [...refs].filter((u) => /^https?:\/\//i.test(u));
}
function cssUrls(css) {
  const out = [];
  for (const m of css.matchAll(/url\(\s*(['"]?)([^'")]+)\1\s*\)/gi)) out.push(m[2].trim());
  for (const m of css.matchAll(/@import\s+(['"])([^'"]+)\1/gi)) out.push(m[2].trim());
  return out.filter((u) => !/^(data|blob|#)/i.test(u));
}

async function savePage(snap, targetDir) {
  const base = snap.url;
  const ctx = { referer: base, cookies: snap.cookies, userAgent: snap.userAgent };
  const map = new Map();       // absolute url → 'assets/name'
  const files = new Map();     // 'assets/name' → Buffer
  const used = new Set();
  let failed = 0;

  const localName = (url, type) => {
    let name = '';
    try { name = decodeURIComponent(new URL(url).pathname.split('/').filter(Boolean).pop() || ''); } catch {}
    name = sanitizeFileName(name || 'file').replace(/\s+/g, '_').slice(0, 80);
    let ext = (name.match(/\.([a-z0-9]{1,5})$/i) || [])[1];
    const want = EXT_BY_TYPE[type];
    if (!ext || (want && ['css', 'js'].includes(want) && ext.toLowerCase() !== want)) { name += '.' + (want || 'bin'); }
    let n = name, i = 1;
    while (used.has(n.toLowerCase())) { const e = path.extname(name); n = `${path.basename(name, e)}-${i++}${e}`; }
    used.add(n.toLowerCase());
    return 'assets/' + n;
  };

  // queue with simple concurrency
  const queue = [];
  const enqueue = (url, from) => {
    let abs;
    try { abs = new URL(url, from).href.split('#')[0]; } catch { return null; }
    if (!/^https?:/i.test(abs)) return null;
    if (!map.has(abs) && map.size < MAX_FILES) { map.set(abs, null); queue.push(abs); }
    return abs;
  };
  for (const u of htmlRefs(snap.html)) enqueue(u, base);

  const cssFix = []; // [local, url] to rewrite after everything is fetched
  async function worker() {
    while (queue.length) {
      const url = queue.shift();
      try {
        const { data, type } = await fetchBuffer(url, ctx);
        const isCss = type === 'text/css' || /\.css(\?|$)/i.test(url);
        const local = localName(url, isCss ? 'text/css' : type);
        map.set(url, local);
        files.set(local, data);
        if (isCss) {
          for (const u of cssUrls(data.toString('utf8'))) enqueue(u, url);
          cssFix.push([local, url]);
        }
      } catch { failed++; map.delete(url); }
    }
  }
  // run in waves so CSS sub-resources discovered later are fetched too
  while (queue.length) await Promise.all(Array.from({ length: CONCURRENCY }, worker));

  // rewrite CSS (assets live in the same folder → plain file names)
  for (const [local, cssUrl] of cssFix) {
    let css = files.get(local).toString('utf8');
    css = css.replace(/url\(\s*(['"]?)([^'")]+)\1\s*\)/gi, (m, q, u) => {
      if (/^(data|blob|#)/i.test(u)) return m;
      let abs; try { abs = new URL(u, cssUrl).href.split('#')[0]; } catch { return m; }
      const l = map.get(abs);
      return l ? `url("${path.posix.basename(l)}")` : `url("${abs}")`;
    }).replace(/@import\s+(['"])([^'"]+)\1/gi, (m, q, u) => {
      let abs; try { abs = new URL(u, cssUrl).href; } catch { return m; }
      const l = map.get(abs);
      return l ? `@import "${path.posix.basename(l)}"` : m;
    });
    files.set(local, Buffer.from(css, 'utf8'));
  }

  // rewrite HTML
  const swap = (u) => { const l = map.get(decodeEnt(u).split('#')[0]); return l || u; };
  let html = snap.html.replace(/<(?!a\b)([a-z][\w-]*)\b[^>]*>/gi, (tag) => tag.replace(ATTR_RE, (all, name, quoted, dq, sq) => {
    const q = dq !== undefined ? '"' : "'";
    const val = dq ?? sq ?? '';
    const n = name.toLowerCase();
    let out = val;
    if (n === 'srcset') out = val.split(/,\s+(?=\S)/).map((p) => { const [u, d] = p.trim().split(/\s+/); return swap(u) + (d ? ' ' + d : ''); }).join(', ');
    else if (n === 'style') out = val.replace(/url\(\s*(['"]?|&quot;)([^'")&]+)\1\s*\)/gi, (m, qq, u) => `url(${swap(u)})`);
    else out = swap(val);
    return ` ${name}=${q}${out}${q}`;
  }));
  html = html.replace(/<style\b([^>]*)>([\s\S]*?)<\/style>/gi, (m, attrs, css) =>
    `<style${attrs}>${css.replace(/url\(\s*(['"]?)([^'")]+)\1\s*\)/gi, (mm, q, u) => { const l = map.get(u.split('#')[0]); return l ? `url("${l}")` : mm; })}</style>`);
  html = html.replace(/\s(integrity|crossorigin|nonce)\s*=\s*("[^"]*"|'[^']*'|[^\s>]+)/gi, '');
  if (!/<meta[^>]+charset/i.test(html)) html = html.replace(/<head([^>]*)>/i, '<head$1><meta charset="utf-8">');
  const stamp = `<!-- Saved by Omni Download Manager from ${base} on ${new Date().toISOString()} -->\n`;
  html = html.replace(/^(<!DOCTYPE[^>]*>\s*)?/i, (d) => (d || '') + stamp);

  const zipFiles = [{ name: 'index.html', data: Buffer.from(html, 'utf8') }];
  for (const [n, d] of files) zipFiles.push({ name: n, data: d });
  let title = sanitizeFileName((snap.title || '').trim() || new URL(base).hostname).slice(0, 120);
  const zipPath = uniquePath(path.join(targetDir, title + '.zip'));
  require('fs').mkdirSync(targetDir, { recursive: true });
  writeZip(zipPath, zipFiles);
  return { zipPath, files: zipFiles.length, failed };
}

module.exports = { savePage, htmlRefs, cssUrls };
