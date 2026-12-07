const B = globalThis.browser || globalThis.chrome;
const I = window.ODM_ICONS || {};
const ic = (n) => `<svg viewBox="0 0 20 20" fill="currentColor">${I[n] || ''}</svg>`;
const $ = (s) => document.querySelector(s);
const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
const DEFAULTS = { enabled: true, video: true, audio: true, images: true, models: true, capture: true, show_video: true, show_audio: true, show_images: true, show_models: true, disabledSites: [] };
const send = (msg) => new Promise((res) => (globalThis.chrome || B).runtime.sendMessage(msg, (r) => { void B.runtime.lastError; res(r || {}); }));
const fmt = (n) => { if (!(n > 0)) return ''; const u = ['B', 'KB', 'MB', 'GB']; let i = 0; while (n >= 1024 && i < 3) { n /= 1024; i++; } return `${n >= 100 || !i ? Math.round(n) : n.toFixed(1)} ${u[i]}`; };

const TOGGLES = [
  ['video', 'video', '#e8556d', 'Videos', 'Download button on every video, all qualities'],
  ['audio', 'music_note_2', '#b455d4', 'Audio', 'Grab music and audio that plays on a page'],
  ['images', 'image', '#2ea271', 'Images', 'Small download icon on images'],
  ['models', 'cube', '#e7832a', '3D models', 'Finds GLB, FBX, OBJ, STL… on the page'],
  ['capture', 'arrow_download', '#3D5BF5', 'Catch browser downloads', 'Send file downloads to ODM'],
];

let S = { ...DEFAULTS }, tab = null, host = '';
const save = () => B.storage.local.set({ settings: S });

function draw() {
  $('#enabled').checked = S.enabled;
  $('#main').classList.toggle('off', !S.enabled);
  $('#toggles').innerHTML = TOGGLES.map(([k, icn, c, t, sub]) => `<div class="row"><span class="ic" style="--c:${c}">${ic(icn)}</span>
    <div class="grow"><div>${t}</div><small>${sub}</small></div>
    ${k === 'capture' ? '' : `<button class="eye ${S['show_' + k] === false ? 'off' : ''}" data-eye="${k}" ${S[k] ? '' : 'disabled'} title="${S['show_' + k] === false ? 'Hidden on pages (still detected, listed below). Click to show' : 'Shown on pages. Click to hide (still detected, listed below)'}">${ic(S['show_' + k] === false ? 'eye_off' : 'eye')}</button>`}
    <label class="switch"><input type="checkbox" data-k="${k}" ${S[k] ? 'checked' : ''}><span></span></label></div>`).join('');
  document.querySelectorAll('[data-k]').forEach((x) => (x.onchange = () => { S[x.dataset.k] = x.checked; save(); draw(); }));
  document.querySelectorAll('[data-eye]').forEach((b) => (b.onclick = () => { const k = 'show_' + b.dataset.eye; S[k] = S[k] === false; save(); draw(); }));
  $('#host').textContent = host || 'This page';
  $('#site').checked = !S.disabledSites.includes(host);
  $('#site').disabled = !host;
}

async function found() {
  const box = $('#found');
  if (!tab) { box.innerHTML = '<div class="empty">Nothing here.</div>'; return; }
  const r = await send({ type: 'tab-media', tabId: tab.id });
  let items = (r.items || []).filter((x) => x.kind === 'file' || x.kind === 'hls' || x.kind === 'dash').slice(-12).reverse();
  let note = '';
  try {
    const pg = await B.tabs.sendMessage(tab.id, { type: 'page-items' }, { frameId: 0 });
    if (pg) {
      note = pg.note || '';
      const seen = new Set(items.map((x) => x.url));
      for (const x of pg.items || []) if (!seen.has(x.url)) items.unshift({ ...x, kind: 'file', ext: x.label || (x.name || '').split('.').pop(), fromPage: true });
    }
  } catch {}
  if (!items.length && note) { box.innerHTML = `<div class="empty">${esc(note)}</div>`; return; }
  if (!items.length) { box.innerHTML = '<div class="empty">Nothing detected yet — play a video or audio on the page.<br>Images get their own icon when you hover them.</div>'; return; }
  const meta = { video: ['video', '#e8556d'], audio: ['music_note_2', '#b455d4'], model: ['cube', '#e7832a'] };
  box.innerHTML = items.map((x, i) => {
    const [icn, c] = meta[x.type] || meta.video;
    let label = x.kind === 'hls' ? 'Video stream (HLS)' : x.kind === 'dash' ? 'Video stream (DASH)' : (x.display || x.name || 'file');
    try { if (!x.display) label = decodeURIComponent(label); } catch {}
    return `<div class="row"><span class="ic" style="--c:${c}">${ic(icn)}</span><div class="grow"><div class="nm" title="${esc(x.url)}">${esc(label)}</div>
      <small>${esc((x.ext || '').toUpperCase())}${x.size ? ' · ' + fmt(x.size) : ''}</small></div><button class="dlb" data-i="${i}" title="Download">${ic('arrow_download')}</button></div>`;
  }).join('');
  box.querySelectorAll('[data-i]').forEach((b) => (b.onclick = async () => {
    const x = items[+b.dataset.i];
    b.innerHTML = '…';
    const res = x.kind === 'file'
      ? await send({ type: 'download-url', url: x.url, tabId: tab.id, pageUrl: tab.url, category: x.type === 'model' ? 'model' : x.type, ...(x.fromPage && x.display ? { fileName: x.name } : {}) })
      : await send({ type: 'download-format', tabId: tab.id, pageUrl: tab.url, title: tab.title, source: x.url, format: { id: 'bv*+ba/b', ext: 'mp4', label: 'Best quality', kind: 'video' } });
    b.innerHTML = ic(res && !res.error ? 'checkmark' : 'warning');
    b.classList.toggle('done', !!(res && !res.error));
    if (res && res.error) b.title = res.error;
  }));
}

async function status() {
  const r = await send({ type: 'ping' });
  $('#conn').innerHTML = r.ok
    ? `<i class="dot on"></i>Connected to ODM ${esc(r.version || '')}${r.engine ? '' : ' · media engine not installed'}`
    : '<i class="dot off"></i>ODM is not running';
}

(async () => {
  document.querySelectorAll('[data-i]').forEach((el) => (el.innerHTML = ic(el.dataset.i)));
  const r = await B.storage.local.get('settings');
  S = { ...DEFAULTS, ...(r.settings || {}) };
  [tab] = await B.tabs.query({ active: true, currentWindow: true });
  try { host = tab && /^https?:/.test(tab.url) ? new URL(tab.url).hostname : ''; } catch {}
  draw();
  $('#enabled').onchange = (e) => { S.enabled = e.target.checked; save(); draw(); };
  $('#site').onchange = (e) => {
    S.disabledSites = S.disabledSites.filter((h) => h !== host);
    if (!e.target.checked) S.disabledSites.push(host);
    save();
  };
  $('#open').onclick = () => { send({ type: 'open-app' }); window.close(); };
  $('#extract').onclick = async () => {
    const r = await send({ type: 'extract-images', tabId: tab.id });
    if (r.error) { $('#extract small').textContent = r.error; return; }
    window.close();
  };
  $('#savepage').onclick = async () => {
    const b = $('#savepage'), small = b.querySelector('small');
    b.classList.add('busy'); small.textContent = 'Saving page and its files…';
    const r = await send({ type: 'save-page', tabId: tab.id });
    b.classList.remove('busy');
    small.textContent = r.error ? (r.offline ? 'ODM isn’t running' : r.error) : `Saved ${r.files || ''} files ✓`;
  };
  status();
  found();
})();
