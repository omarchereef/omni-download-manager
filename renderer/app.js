/* Omni Download Manager — renderer */
'use strict';
const $ = (s, r = document) => r.querySelector(s);
const $$ = (s, r = document) => [...r.querySelectorAll(s)];
const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
const api = window.odm;

const C = window.ODMC;
const CAT = C.CAT;
const STATUS_VIEWS = {
  active: { name: 'Downloading', icon: 'arrow_download', test: (i) => ['downloading', 'connecting', 'merging', 'queued'].includes(i.status) },
  unfinished: { name: 'Unfinished', icon: 'clock', test: (i) => i.status !== 'completed' },
  completed: { name: 'Completed', icon: 'checkmark_circle', test: (i) => i.status === 'completed' },
  queue: { name: 'Main queue', icon: 'text_bullet_list_square', test: (i) => i.inQueue },
};
const ACTIVE = ['downloading', 'connecting', 'merging'];

const S = {
  items: new Map(), settings: {}, view: 'all', search: '', sort: { key: 'created', dir: -1 },
  sel: new Set(), anchor: null, queueRunning: false, tools: {}, port: null, speed: 0, rows: new Map(),
  layout: localStorage.getItem('odm-layout') || 'list', meta: new Map(),
};
try { const so = JSON.parse(localStorage.getItem('odm-sort') || 'null'); if (so && so.key) S.sort = so; } catch {}

// ---------- formatting (shared helpers in common.js) ----------
const { fmtBytes, fmtSpeed, fmtEta, fmtDate, pct, fmtExact, fmtDuration } = C;
const applyTheme = (dark, accent) => C.applyTheme(dark, accent);
const fileUrl = (p) => (api.fileUrl ? api.fileUrl(p) : 'file:///' + encodeURI(String(p).replace(/\\/g, '/').replace(/^\/+/, '')).replace(/#/g, '%23').replace(/\?/g, '%3F'));
const extOf = (n) => ((n || '').match(/\.([a-z0-9]{1,6})$/i) || [, ''])[1].toLowerCase();
const IMG_EXT = ['jpg', 'jpeg', 'png', 'gif', 'webp', 'bmp', 'avif', 'svg', 'ico', 'jfif'];
const VID_EXT = ['mp4', 'webm', 'mkv', 'mov', 'm4v', 'ogv'];

// ---------- data ----------
function counts() {
  const c = { all: 0 };
  for (const k of Object.keys(CAT)) c[k] = 0;
  for (const k of Object.keys(STATUS_VIEWS)) c[k] = 0;
  for (const i of S.items.values()) {
    c.all++; c[i.category] = (c[i.category] || 0) + 1;
    for (const [k, v] of Object.entries(STATUS_VIEWS)) if (v.test(i)) c[k]++;
  }
  return c;
}
function visible() {
  let arr = [...S.items.values()];
  if (S.view !== 'all') arr = STATUS_VIEWS[S.view] ? arr.filter(STATUS_VIEWS[S.view].test) : arr.filter((i) => i.category === S.view);
  if (S.search) {
    const q = S.search.toLowerCase();
    arr = arr.filter((i) => i.fileName.toLowerCase().includes(q) || i.url.toLowerCase().includes(q));
  }
  const { key, dir } = S.sort;
  const val = (i) => key === 'name' ? i.fileName.toLowerCase() : key === 'size' ? i.size : key === 'status' ? pct(i) + (i.status === 'completed' ? 1000 : 0)
    : key === 'speed' ? i.speed : key === 'eta' ? i.eta : key === 'type' ? (i.category + extOf(i.fileName)) : key === 'completed' ? (i.completedAt || 0) : i.created;
  arr.sort((a, b) => { const x = val(a), y = val(b); return (x < y ? -1 : x > y ? 1 : 0) * dir; });
  return arr;
}
const selItems = () => [...S.sel].map((id) => S.items.get(id)).filter(Boolean);

// ---------- command bar ----------
function renderCommands() {
  const sel = selItems();
  const canResume = sel.some((i) => !ACTIVE.includes(i.status) && i.status !== 'completed');
  const canPause = sel.some((i) => ACTIVE.includes(i.status) || i.status === 'queued');
  const anyActive = [...S.items.values()].some((i) => ACTIVE.includes(i.status) || i.status === 'queued');
  const anyDone = [...S.items.values()].some((i) => i.status === 'completed');
  const b = (id, ic, label, enabled = true, cls = '', icCls = '') =>
    `<button class="cmd ${cls}" data-cmd="${id}" ${enabled ? '' : 'disabled'} title="${label}">${icon(ic, icCls)}<span class="lbl">${label}</span></button>`;
  $('#commandbar').innerHTML = [
    b('add', 'add', 'Add URL', true, 'primary'),
    b('resume', 'play', 'Resume', canResume, '', 'tint-play'),
    b('pause', 'pause', 'Pause', canPause),
    b('pauseAll', 'record_stop', 'Pause all', anyActive),
    '<span class="sep"></span>',
    b('delete', 'delete', 'Delete', sel.length > 0),
    b('deleteDone', 'delete_dismiss', 'Delete completed', anyDone),
    '<span class="sep"></span>',
    S.queueRunning ? b('stopQueue', 'stop', 'Stop queue') : b('startQueue', 'play_circle', 'Start queue'),
    b('scheduler', 'calendar_clock', 'Scheduler'),
    '<span class="sep"></span>',
    b('options', 'settings', 'Options'),
    `<button class="cmd support" data-cmd="support" title="Support ODM">${icon('heart_f', 'tint-heart')}<span class="lbl-s">Support</span></button>`,
    S.update ? `<button class="cmd upd" data-cmd="update" title="Update available">${icon('arrow_download')}<span class="lbl">Update ${esc(S.update.version)}</span></button>` : '',
  ].join('');
}
$('#commandbar').addEventListener('click', (e) => {
  const c = e.target.closest('[data-cmd]');
  if (!c || c.disabled) return;
  const ids = [...S.sel];
  ({
    add: () => addUrlDialog(),
    resume: () => api.invoke('start', ids),
    pause: () => api.invoke('pause', ids),
    pauseAll: () => api.invoke('pause-all'),
    delete: () => deleteDialog(ids),
    deleteDone: () => confirmDialog('Delete completed downloads?', 'They will be removed from the list. Files stay on your disk.', 'Delete', () => api.invoke('remove-completed')),
    startQueue: () => { if (![...S.items.values()].some((i) => i.inQueue && i.status !== 'completed')) toast('The main queue is empty. Right-click downloads and choose “Add to queue”, or use “Download later”.', 'info'); api.invoke('start-queue'); },
    stopQueue: () => api.invoke('stop-queue'),
    scheduler: () => schedulerDialog(),
    options: () => optionsDialog(),
    support: () => supportDialog(),
    update: () => optionsDialog('updates'),
  })[c.dataset.cmd]();
});

// ---------- navigation ----------
function renderNav() {
  const c = counts();
  const item = (id, m) =>
    `<div class="nav-item ${S.view === id ? 'active' : ''}" data-view="${id}" style="--c:${m.color || 'var(--text-2)'}">
      <span class="glyph">${icon(m.icon, 'lg')}</span><span class="nm-t">${esc(m.name)}</span><span class="count">${c[id] || ''}</span></div>`;
  const cats = (S.settings.categories || []).filter((x) => x.enabled !== false && x.id !== 'other');
  // empty categories you added stay visible; core ones without files stay too (they're the defaults)
  $('#nav').innerHTML = item('all', CAT.all) +
    `<h6 class="h-edit">Categories<button class="ib sm-ib" id="editCats" title="Edit categories">${icon('edit')}</button></h6>` +
    cats.map((x) => item(x.id, CAT[x.id])).join('') + item('other', CAT.other) +
    '<h6>Status</h6>' + ['active', 'unfinished', 'completed'].map((k) => item(k, STATUS_VIEWS[k])).join('') +
    '<h6>Queues</h6>' + item('queue', STATUS_VIEWS.queue);
}
$('#nav').addEventListener('click', (e) => {
  if (e.target.closest('#editCats')) { categoryManager(); return; }
  const n = e.target.closest('[data-view]');
  if (!n) return;
  S.view = n.dataset.view;
  S.sel.clear();
  renderAll();
});

// ---------- list & cards ----------
const COLS = [['name', 'Name'], ['size', 'Size'], ['status', 'Status'], ['speed', 'Speed'], ['eta', 'Time left'], ['created', 'Date added']];
const SORTS = [['created', 'Date added'], ['completed', 'Date completed'], ['name', 'Name'], ['size', 'Size'], ['type', 'Type'], ['status', 'Progress']];

function renderHead() {
  const v = S.view === 'all' ? CAT.all : CAT[S.view] || STATUS_VIEWS[S.view];
  $('#view-title').textContent = v.name;
  const arr = visible();
  const total = arr.reduce((a, i) => a + Math.max(0, i.size), 0);
  $('#view-sub').textContent = arr.length ? `${arr.length} item${arr.length > 1 ? 's' : ''} · ${fmtBytes(total)}` : '';
  const cards = S.layout === 'cards';
  $('#head-tools').innerHTML = `
    ${S.view === 'queue' ? `<span class="chip ${S.queueRunning ? 'q' : ''}">${S.queueRunning ? 'Running' : 'Stopped'}</span>` : ''}
    ${CAT[S.view] && S.view !== 'all' ? `<button class="btn sm" data-open-cat="${S.view}" title="Open folder">${icon('folder_open')}<span class="lbl-o">Open folder</span></button>` : ''}
    <select class="input sortsel" id="sortsel" title="Sort by">${SORTS.map(([k, l]) => `<option value="${k}" ${S.sort.key === k ? 'selected' : ''}>Sort: ${l}</option>`).join('')}</select>
    <button class="ib" id="sortdir" title="${S.sort.dir > 0 ? 'Ascending' : 'Descending'}" style="border:1px solid var(--control-stroke);background:var(--control)">${icon('arrow_sort')}</button>
    <div class="seg-ctl"><button data-layout="list" class="${cards ? '' : 'on'}" title="List view">${icon('text_bullet_list_square')}</button><button data-layout="cards" class="${cards ? 'on' : ''}" title="Card view">${icon('board')}</button></div>`;
  $('#list-head').hidden = cards;
  $('#list-head').className = 'list-head cols';
  $('#list-head').innerHTML = COLS.map(([k, l]) =>
    `<div ${k ? `data-sort="${k}"` : ''}>${l}${k && S.sort.key === k ? `<span style="display:inline-flex;transform:rotate(${S.sort.dir > 0 ? 180 : 0}deg)">${icon('chevron_down')}</span>` : ''}</div>`).join('');
}
function setSort(key, dir) {
  S.sort = { key, dir };
  localStorage.setItem('odm-sort', JSON.stringify(S.sort));
  renderList();
}
$('#list-head').addEventListener('click', (e) => {
  const h = e.target.closest('[data-sort]');
  if (!h) return;
  const k = h.dataset.sort;
  setSort(k, S.sort.key === k ? -S.sort.dir : (k === 'name' ? 1 : -1));
});
$('#head-tools').addEventListener('click', (e) => {
  const b = e.target.closest('[data-open-cat]');
  if (b) {
    const c = S.settings.categories.find((x) => x.id === b.dataset.openCat);
    api.invoke('open-path', S.settings.useCategoryFolders && c ? C.joinPath(S.settings.downloadRoot, c.folder) : S.settings.downloadRoot);
  }
  const l = e.target.closest('[data-layout]');
  if (l) { S.layout = l.dataset.layout; localStorage.setItem('odm-layout', S.layout); renderList(); }
  if (e.target.closest('#sortdir')) setSort(S.sort.key, -S.sort.dir);
});
$('#head-tools').addEventListener('change', (e) => {
  if (e.target.id === 'sortsel') setSort(e.target.value, ['name'].includes(e.target.value) ? 1 : -1);
});
const joinPath = C.joinPath;

function statusHTML(i) {
  const p = pct(i);
  const pr = (cls) => `<div class="progress ${cls}"><i style="width:${p}%"></i></div>`;
  switch (i.status) {
    case 'completed':
      return `<div class="line"><span class="s-done">${icon('checkmark_circle_f')} Completed</span><span></span></div>`;
    case 'error':
      return `<div class="line"><span class="s-err" title="${esc(i.error)}">${icon('error_circle')} ${esc(i.error || 'Failed')}</span></div>${pr('error')}`;
    case 'connecting':
      return `<div class="line"><span>Connecting…</span><span>${i.downloaded > 0 && i.size > 0 ? p.toFixed(0) + '%' : ''}</span></div>${pr('indet')}`;
    case 'merging':
      return `<div class="line"><span>Merging & converting…</span><span>${i.size > 0 ? p.toFixed(0) + '%' : ''}</span></div>${pr('indet')}`;
    case 'queued':
      return `<div class="line"><span>Queued</span><span>${p ? p.toFixed(0) + '%' : ''}</span></div>${pr('paused')}`;
    case 'downloading':
      return i.size > 0
        ? `<div class="line"><span><b style="font-weight:600;color:var(--text)">${p.toFixed(1)}%</b></span><span>${fmtBytes(i.downloaded)} / ${fmtBytes(i.size)}</span></div>${pr('')}`
        : `<div class="line"><span>${fmtBytes(i.downloaded)}</span><span>Unknown size</span></div>${pr('indet')}`;
    default:
      return `<div class="line"><span>Paused</span><span>${i.size > 0 ? p.toFixed(0) + '%' : ''}</span></div>${pr('paused')}`;
  }
}
function fileIcon(i, big = false) {
  const m = CAT[i.category] || CAT.other;
  const badge = i.status === 'completed' ? '' : ACTIVE.includes(i.status) ? `<span class="badge" style="color:var(--accent)">${icon('arrow_download_f')}</span>`
    : i.status === 'error' ? `<span class="badge" style="color:var(--critical)">${icon('error_circle_f')}</span>` : `<span class="badge" style="color:var(--caution)">${icon('pause_f')}</span>`;
  return `<span class="ficon" style="--c:${m.color}">${C.glyph(m, big ? 'xl' : '')}${big ? '' : badge}</span>`;
}
function actionBtns(i) {
  const done = i.status === 'completed';
  return `${done ? `<button class="ib" data-ra="open" title="Open">${icon('open')}</button>`
    : ACTIVE.includes(i.status) ? `<button class="ib" data-ra="pause" title="Pause">${icon('pause')}</button>` : `<button class="ib" data-ra="resume" title="Resume">${icon('play')}</button>`}
    <button class="ib" data-ra="folder" title="Show in folder">${icon('folder_open')}</button>
    <button class="ib danger" data-ra="delete" title="Delete">${icon('delete')}</button>`;
}
function rowHTML(i) {
  const sub = i.status === 'completed' ? esc(i.dir) : esc(i.description || hostOf(i.pageUrl || i.url));
  return `<div class="cell name-cell">${fileIcon(i)}<div class="nm"><b title="${esc(i.fileName)}">${esc(i.fileName)}</b><small>${i.inQueue ? '<span class="chip q">Queue</span> ' : ''}${sub}</small></div></div>
    <div class="cell" data-c="size">${fmtBytes(i.size)}</div>
    <div class="cell st" data-c="st">${statusHTML(i)}</div>
    <div class="cell" data-c="speed">${ACTIVE.includes(i.status) ? fmtSpeed(i.speed) : ''}</div>
    <div class="cell" data-c="eta">${i.status === 'downloading' ? fmtEta(i.eta) : ''}</div>
    <div class="cell" title="${i.completedAt ? 'Completed ' + fmtDate(i.completedAt) : ''}">${fmtDate(i.created)}</div>
    <div class="ra" data-c="ra">${actionBtns(i)}</div>`;
}
const hostOf = (u) => { try { return new URL(u).hostname.replace(/^www\./, ''); } catch { return ''; } };

// preview: small cached thumbnail made by the app (never a live <video>), loaded only when visible
S.thumbs = new Map(); // id → file path | null
function previewHTML(i, cls = '') {
  const m = CAT[i.category] || CAT.other;
  const ext = extOf(i.fileName);
  const t = S.thumbs.get(i.id);
  const isVid = i.category === 'video' || VID_EXT.includes(ext);
  let inner;
  if (t) inner = `<img src="${fileUrl(t)}" alt="" draggable="false">`;
  else if (i.thumbnail && /^https?:/.test(i.thumbnail)) inner = `<img loading="lazy" src="${esc(i.thumbnail)}" alt="" referrerpolicy="no-referrer" draggable="false">`;
  else inner = `<span class="big">${C.glyph(m)}</span>`;
  const lazy = i.status === 'completed' && t === undefined ? `data-thumb="${i.id}"` : '';
  return `<div class="thumb ${cls}" ${lazy} data-cat="${i.category}" style="--c:${m.color}">${inner}${isVid && (t || i.thumbnail) ? `<span class="play">${icon('play_f')}</span>` : ''}${ext ? `<span class="ext">${ext.toUpperCase()}</span>` : ''}</div>`;
}
const fmtClock = (s) => { s = Math.round(s); const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), x = s % 60; return (h ? h + ':' + String(m).padStart(2, '0') : m) + ':' + String(x).padStart(2, '0'); };
function cardHTML(i) {
  const active = i.status !== 'completed';
  return `${previewHTML(i)}<div class="ca">${actionBtns(i)}</div>
    <div class="meta"><b title="${esc(i.fileName)}">${esc(i.fileName)}</b>
      <small><span data-c="csz">${fmtBytes(i.size)}</span><span>${fmtDate(i.completedAt || i.created)}</span></small>
      <div class="st" data-c="st" ${active ? '' : 'hidden'}>${active ? statusHTML(i) : ''}</div></div>`;
}
const thumbQ = [];
let thumbBusy = 0;
function pumpThumbs() {
  while (thumbBusy < 3 && thumbQ.length) {
    const el = thumbQ.shift();
    const id = el.dataset.thumb;
    if (!el.isConnected || S.thumbs.has(id)) continue;
    thumbBusy++;
    api.invoke('thumb', id).then((p) => {
      S.thumbs.set(id, p || null);
      if (p && el.isConnected) {
        const i = S.items.get(id);
        el.querySelector('.big')?.remove();
        el.insertAdjacentHTML('afterbegin', `<img src="${fileUrl(p)}" alt="" draggable="false">`);
        if (i && (i.category === 'video' || VID_EXT.includes(extOf(i.fileName))) && !el.querySelector('.play')) el.insertAdjacentHTML('beforeend', `<span class="play">${icon('play_f')}</span>`);
      }
    }).catch(() => S.thumbs.set(id, null)).finally(() => { thumbBusy--; pumpThumbs(); });
  }
}
const thumbObserver = new IntersectionObserver((entries) => {
  for (const e of entries) if (e.isIntersecting) { thumbObserver.unobserve(e.target); thumbQ.push(e.target); }
  pumpThumbs();
}, { root: null, rootMargin: '200px' });
function observeThumbs(root) { root.querySelectorAll('[data-thumb]').forEach((el) => thumbObserver.observe(el)); }

// dimensions / length for the details panel — read once, for the selected file only
function loadMeta(i) {
  if (S.meta.has(i.id) || i.status !== 'completed') return;
  S.meta.set(i.id, {});
  const ext = extOf(i.fileName);
  if (IMG_EXT.includes(ext)) {
    api.invoke('image-size', i.savePath).then((sz) => { if (sz && sz.width) { S.meta.set(i.id, sz); refreshDetailsFor(i.id); } });
  } else if (VID_EXT.includes(ext) || ['mp3', 'm4a', 'wav', 'flac', 'ogg', 'opus', 'aac'].includes(ext)) {
    const v = document.createElement('video');
    v.preload = 'metadata'; v.muted = true;
    const done = () => { v.removeAttribute('src'); v.load(); };
    v.onloadedmetadata = () => { S.meta.set(i.id, { width: v.videoWidth, height: v.videoHeight, duration: v.duration }); done(); refreshDetailsFor(i.id); };
    v.onerror = done;
    setTimeout(done, 8000);
    v.src = fileUrl(i.savePath);
  }
}
function refreshDetailsFor(id) { const s = selItems(); if (s.length === 1 && s[0].id === id) renderDetails(); }

// Windows keeps a file locked while a <video>/<img> shows it — let go before deleting
function releasePreviews(ids) {
  const set = new Set(ids);
  document.querySelectorAll('[data-meta]').forEach((el) => {
    if (!set.has(el.dataset.meta)) return;
    if (el.tagName === 'VIDEO') { el.pause(); el.removeAttribute('src'); el.load(); }
    else el.removeAttribute('src');
  });
}

function renderList() {
  renderHead();
  const arr = visible();
  const cards = S.layout === 'cards';
  const list = $('#list'), grid = $('#grid');
  $('#content').classList.toggle('cards-mode', cards);
  list.hidden = cards; grid.hidden = !cards;
  S.rows.clear();
  if (cards) {
    list.innerHTML = '';
    grid.innerHTML = arr.map((i) => `<div class="card ${S.sel.has(i.id) ? 'sel' : ''}" data-id="${i.id}" data-status="${i.status}">${cardHTML(i)}</div>`).join('');
    for (const el of grid.children) S.rows.set(el.dataset.id, el);
    observeThumbs(grid);
  } else {
    grid.innerHTML = '';
    list.innerHTML = arr.map((i) => `<div class="row cols ${S.sel.has(i.id) ? 'sel' : ''}" data-id="${i.id}">${rowHTML(i)}</div>`).join('');
    for (const el of list.children) S.rows.set(el.dataset.id, el);
  }
  const empty = $('#empty');
  empty.hidden = arr.length > 0;
  if (!arr.length) {
    const searching = !!S.search;
    empty.innerHTML = searching
      ? `<h2>No results</h2><p>Nothing matches “${esc(S.search)}”.</p>`
      : `<img src="../assets/icon.png" alt=""><h2>${S.items.size ? 'Nothing here yet' : 'Welcome to Omni Download Manager'}</h2>
         <p>${S.items.size ? 'Downloads of this type will appear here.' : 'Paste a link, drop one onto this window, or let the browser extension send downloads here.'}</p>
         <div class="row2"><button class="btn accent" data-e="add">${icon('add')} Add URL</button><button class="btn" data-e="ext">${icon('puzzle_piece')} Get the browser extension</button></div>`;
  }
  renderDetails();
}
$('#empty').addEventListener('click', (e) => {
  const b = e.target.closest('[data-e]');
  if (!b) return;
  if (b.dataset.e === 'add') addUrlDialog();
  else optionsDialog('browser');
});

function patchRow(i) {
  const el = S.rows.get(i.id);
  if (!el) return;
  if (el.classList.contains('card') && el.dataset.status !== i.status && (i.status === 'completed' || el.dataset.status === 'completed')) {
    el.dataset.status = i.status;
    el.innerHTML = cardHTML(i);
    observeThumbs(el);
    return;
  }
  el.dataset.status = i.status;
  const st = el.querySelector('[data-c="st"]');
  if (st) st.innerHTML = statusHTML(i);
  const set = (c, v) => { const x = el.querySelector(`[data-c="${c}"]`); if (x) x.textContent = v; };
  set('speed', ACTIVE.includes(i.status) ? fmtSpeed(i.speed) : '');
  set('eta', i.status === 'downloading' ? fmtEta(i.eta) : '');
  set('size', fmtBytes(i.size));
  set('csz', fmtBytes(i.size));
  const ra = el.querySelector('[data-c="ra"], .ca');
  const want = actionBtns(i);
  if (ra && ra.dataset.sig !== i.status) { ra.innerHTML = want; ra.dataset.sig = i.status; }
}

// quick action buttons (both views)
function onAction(e) {
  const b = e.target.closest('[data-ra]');
  if (!b) return false;
  e.stopPropagation();
  const id = b.closest('[data-id]').dataset.id;
  const i = S.items.get(id);
  if (!i) return true;
  ({
    open: () => api.invoke('open-file', i.savePath),
    folder: () => api.invoke('show-in-folder', i.savePath),
    pause: () => api.invoke('pause', [id]),
    resume: () => api.invoke('start', [id]),
    delete: () => deleteDialog([id]),
  })[b.dataset.ra]();
  return true;
}
['#list', '#grid'].forEach((sel) => {
  const box = $(sel);
  box.addEventListener('click', (e) => onAction(e), true);
  box.addEventListener('mousedown', (e) => {
    if (e.target.closest('[data-ra]')) { e.stopPropagation(); return; }
    const r = e.target.closest('[data-id]');
    if (!r) { if (e.button === 0) startBand(e, box); return; }
    const id = r.dataset.id;
    if (e.button === 2 && S.sel.has(id)) return;
    if (e.shiftKey && S.anchor) {
      const ids = visible().map((i) => i.id);
      const a = ids.indexOf(S.anchor), b = ids.indexOf(id);
      if (!e.ctrlKey) S.sel.clear();
      ids.slice(Math.min(a, b), Math.max(a, b) + 1).forEach((x) => S.sel.add(x));
    } else if (e.ctrlKey) {
      S.sel.has(id) ? S.sel.delete(id) : S.sel.add(id);
      S.anchor = id;
    } else {
      S.sel.clear(); S.sel.add(id); S.anchor = id;
    }
    refreshSel();
  });
  box.addEventListener('dblclick', (e) => {
    if (e.target.closest('[data-ra]')) return;
    const r = e.target.closest('[data-id]');
    if (!r) return;
    const i = S.items.get(r.dataset.id);
    if (i.status === 'completed') api.invoke('open-file', i.savePath);
    else if (ACTIVE.includes(i.status)) api.invoke('show-progress', i.id);
    else { api.invoke('start', [i.id]); api.invoke('show-progress', i.id); }
  });
  box.addEventListener('contextmenu', (e) => {
    e.preventDefault();
    if (e.target.closest('[data-id]')) contextMenu(e.clientX, e.clientY);
  });
});
// Windows-style rubber-band selection: press on an empty spot and drag
function startBand(e, box) {
  e.preventDefault();
  const base = e.ctrlKey ? new Set(S.sel) : new Set();
  const sx = e.clientX, sy0 = e.clientY + box.scrollTop;
  let last = { x: e.clientX, y: e.clientY }, el = null, raf = 0, scrollT = 0;
  const rects = () => [...S.rows].map(([id, row]) => [id, row]);
  const update = () => {
    raf = 0;
    const sy = sy0 - box.scrollTop;
    const x1 = Math.min(sx, last.x), x2 = Math.max(sx, last.x), y1 = Math.min(sy, last.y), y2 = Math.max(sy, last.y);
    if (!el) {
      if (Math.abs(last.x - sx) < 4 && Math.abs(last.y - sy) < 4) return;
      el = document.createElement('div'); el.className = 'band'; document.body.appendChild(el);
    }
    const br = box.getBoundingClientRect();
    const cx1 = Math.max(x1, br.left), cy1 = Math.max(y1, br.top), cx2 = Math.min(x2, br.right), cy2 = Math.min(y2, br.bottom);
    Object.assign(el.style, { left: cx1 + 'px', top: cy1 + 'px', width: Math.max(0, cx2 - cx1) + 'px', height: Math.max(0, cy2 - cy1) + 'px' });
    S.sel = new Set(base);
    for (const [id, row] of rects()) {
      const b = row.getBoundingClientRect();
      if (b.right > x1 && b.left < x2 && b.bottom > y1 && b.top < y2) S.sel.add(id);
    }
    for (const [id, row] of S.rows) row.classList.toggle('sel', S.sel.has(id));
  };
  const move = (ev) => { last = { x: ev.clientX, y: ev.clientY }; if (!raf) raf = requestAnimationFrame(update); };
  // keep scrolling while the pointer is above/below the list
  scrollT = setInterval(() => {
    const br = box.getBoundingClientRect();
    if (last.y > br.bottom - 16) box.scrollTop += 14; else if (last.y < br.top + 16) box.scrollTop -= 14; else return;
    if (!raf) raf = requestAnimationFrame(update);
  }, 30);
  const up = () => {
    document.removeEventListener('mousemove', move);
    document.removeEventListener('mouseup', up);
    clearInterval(scrollT);
    if (raf) cancelAnimationFrame(raf);
    if (el) el.remove(); else if (!e.ctrlKey) S.sel.clear();
    refreshSel();
  };
  document.addEventListener('mousemove', move);
  document.addEventListener('mouseup', up);
}

function refreshSel() {
  for (const [id, el] of S.rows) el.classList.toggle('sel', S.sel.has(id));
  renderCommands();
  renderDetails();
}

// ---------- details (Windows-style properties) ----------
function typeName(i) {
  const ext = extOf(i.fileName);
  const m = CAT[i.category] || CAT.other;
  return `${ext ? ext.toUpperCase() + ' file' : 'File'} · ${m.name}`;
}
function propsHTML(i) {
  const meta = S.meta.get(i.id) || {};
  const rows = [
    ['Name', esc(i.fileName)],
    ['Type', typeName(i)],
    ['Size', fmtExact(i.size)],
    meta.width ? ['Dimensions', `${meta.width} × ${meta.height}`] : null,
    meta.duration && isFinite(meta.duration) ? ['Length', fmtClock(meta.duration)] : null,
    ['Location', esc(i.dir)],
    ['Status', esc(i.status === 'error' ? 'Error — ' + i.error : i.status[0].toUpperCase() + i.status.slice(1))],
    ['Date added', fmtDate(i.created)],
    i.completedAt ? ['Date completed', fmtDate(i.completedAt)] : null,
    i.completedAt && i.startedAt ? ['Download time', fmtDuration(i.completedAt - i.startedAt)] : null,
    i.completedAt && i.startedAt && i.size > 0 ? ['Average speed', fmtSpeed(i.size / Math.max(1, (i.completedAt - i.startedAt) / 1000))] : null,
    ['Connections', i.kind === 'media' ? 'Media engine (yt-dlp)' : String(i.segments && i.segments.length ? i.segments.length : 1)],
    ['Resume', i.resumable ? 'Supported' : 'Not supported'],
    i.description ? ['Description', esc(i.description)] : null,
    ['Source', `<a class="link" data-copy="${esc(i.url)}" title="Click to copy">${esc(i.url)}</a>`],
    i.pageUrl && i.pageUrl !== i.url ? ['Web page', `<a class="link" data-ext="${esc(i.pageUrl)}">${esc(i.pageUrl)}</a>`] : null,
  ].filter(Boolean);
  return rows.map(([k, v]) => `<span>${k}</span><span>${v}</span>`).join('');
}
function detailActions(i) {
  const a = [];
  if (i.status === 'completed') a.push(['open', 'open', 'Open'], ['folder', 'folder_open', 'Show in folder']);
  else if (ACTIVE.includes(i.status)) a.push(['pause', 'pause', 'Pause'], ['progress', 'window_new', 'Progress window']);
  else a.push(['resume', 'play', i.status === 'error' ? 'Retry' : 'Resume'], ['folder', 'folder_open', 'Folder']);
  a.push(['copy', 'link', 'Copy link'], ['delete', 'delete', 'Delete']);
  return a.map(([x, ic, l]) => `<button class="btn sm" data-d="${x}">${icon(ic)} ${l}</button>`).join('');
}
function renderDetails() {
  const d = $('#details'), side = $('#side');
  const sel = selItems();
  side.hidden = true;
  if (sel.length !== 1) { d.hidden = true; return; }
  const i = sel[0];
  loadMeta(i);
  d.hidden = false;
  const segs = i.segments && i.segments.length && i.status !== 'completed'
    ? i.segments.map(([s, p, e, live]) => `<i class="${live ? 'live' : ''}" style="left:${s * 100}%;width:${Math.max(0, (p - s) * 100)}%"></i><u style="left:${s * 100}%"></u>`).join('')
    : `<i style="left:0;width:${i.status === 'completed' ? 100 : pct(i)}%"></i>`;
  const meta = S.meta.get(i.id) || {};
  d.innerHTML = `<div style="min-width:0">
      <div class="row2">${S.thumbs.get(i.id) ? `<img class="dthumb" src="${fileUrl(S.thumbs.get(i.id))}" alt="">` : fileIcon(i, true)}<div style="min-width:0"><h3 title="${esc(i.fileName)}">${esc(i.fileName)}</h3><div class="url" title="${esc(i.url)}">${esc(i.url)}</div></div></div>
      <div class="segbar" title="Download map — each block is one connection">${segs}</div>
      <div class="actions">${detailActions(i)}</div>
    </div>
    <div class="kv">
      <span>Type</span><span>${typeName(i)}</span>
      <span>Size</span><span>${fmtBytes(i.size)}</span>
      <span>Downloaded</span><span>${fmtBytes(i.downloaded)}${i.size > 0 ? ` (${pct(i).toFixed(1)}%)` : ''}</span>
      <span>Speed</span><span>${ACTIVE.includes(i.status) ? fmtSpeed(i.speed) || '—' : '—'}</span>
      <span>Time left</span><span>${i.status === 'downloading' ? fmtEta(i.eta) || 'Calculating…' : '—'}</span>
      <span>Connections</span><span>${i.kind === 'media' ? 'Media engine' : (i.connections || (i.segments || []).length || 1)}</span>
      <span>Date added</span><span>${fmtDate(i.created)}</span>
      <span>Completed</span><span>${i.completedAt ? fmtDate(i.completedAt) : '—'}</span>
      ${meta.width ? `<span>Dimensions</span><span>${meta.width} × ${meta.height}</span>` : ''}
      ${meta.duration && isFinite(meta.duration) ? `<span>Length</span><span>${fmtClock(meta.duration)}</span>` : ''}
      <span>Resume</span><span>${i.resumable ? 'Supported' : 'Not supported'}</span>
      <span>Saved to</span><span title="${esc(i.savePath)}">${esc(i.dir)}</span>
    </div>`;
}
function onDetailClick(e) {
  const c = e.target.closest('[data-copy]');
  if (c) { api.invoke('copy', c.dataset.copy); toast('Link copied', 'ok'); return; }
  const x = e.target.closest('[data-ext]');
  if (x) { api.invoke('open-external', x.dataset.ext); return; }
  const b = e.target.closest('[data-d]');
  const i = selItems()[0];
  if (!b || !i) return;
  ({
    open: () => api.invoke('open-file', i.savePath),
    folder: () => api.invoke('show-in-folder', i.savePath),
    pause: () => api.invoke('pause', [i.id]),
    resume: () => api.invoke('start', [i.id]),
    progress: () => api.invoke('show-progress', i.id),
    copy: () => { api.invoke('copy', i.url); toast('Link copied', 'ok'); },
    delete: () => deleteDialog([i.id]),
  })[b.dataset.d]();
}
$('#details').addEventListener('click', onDetailClick);
$('#side').addEventListener('click', onDetailClick);

// ---------- status bar ----------
function renderStatus() {
  const active = [...S.items.values()].filter((i) => ACTIVE.includes(i.status)).length;
  $('#statusbar').innerHTML = `
    <span class="it">${icon('top_speed')} ${active ? fmtSpeed(S.speed) || '0 B/s' : 'Idle'}</span>
    <span class="it">${icon('arrow_download')} ${active} active</span>
    <span class="it">${icon('text_bullet_list_square')} Queue ${S.queueRunning ? 'running' : 'stopped'}</span>
    <span class="grow"></span>
    <span class="it"><span class="dot ${S.port ? 'on' : ''}"></span>${S.port ? 'Browser link on port ' + S.port : 'Browser link offline'}</span>
    <span class="it">${S.tools.ytdlp ? '<span class="dot on"></span>Media engine ready' : '<a class="link" data-s="engine">Install media engine</a>'}</span>`;
}
$('#statusbar').addEventListener('click', (e) => { if (e.target.closest('[data-s]')) optionsDialog('engine'); });

function renderAll() { renderCommands(); renderNav(); renderList(); renderStatus(); }

// ---------- menus ----------
function contextMenu(x, y) {
  closeMenus();
  const sel = selItems();
  if (!sel.length) return;
  const one = sel.length === 1 ? sel[0] : null;
  const items = [];
  if (one && one.status === 'completed') items.push(['open', 'open', 'Open', 'Enter'], ['folder', 'folder_open', 'Show in folder']);
  if (sel.some((i) => !ACTIVE.includes(i.status) && i.status !== 'completed')) items.push(['resume', 'play', 'Resume']);
  if (sel.some((i) => ACTIVE.includes(i.status))) items.push(['pause', 'pause', 'Pause']);
  if (one && one.status !== 'completed') items.push(['progress', 'window_new', 'Show progress window'], ['folder', 'folder_open', 'Open save folder']);
  items.push('-');
  if (one) items.push(['copy', 'link', 'Copy download link'], ['rename', 'rename', 'Rename…']);
  if (one && (one.status === 'completed' || one.status === 'error')) items.push(['redo', 'arrow_clockwise', 'Download again']);
  items.push(sel.every((i) => i.inQueue) ? ['unqueue', 'dismiss', 'Remove from queue'] : ['queue', 'text_bullet_list_square', 'Add to queue']);
  items.push('-', ['delete', 'delete', 'Delete…', 'Del', 'danger']);
  const m = document.createElement('div');
  m.className = 'menu';
  m.innerHTML = items.map((it) => it === '-' ? '<hr>' : `<div class="mi ${it[4] || ''}" data-m="${it[0]}">${icon(it[1])}<span>${it[2]}</span>${it[3] ? `<kbd>${it[3]}</kbd>` : ''}</div>`).join('');
  document.body.appendChild(m);
  const r = m.getBoundingClientRect();
  m.style.left = Math.min(x, innerWidth - r.width - 8) + 'px';
  m.style.top = Math.min(y, innerHeight - r.height - 8) + 'px';
  m.addEventListener('click', (e) => {
    const t = e.target.closest('[data-m]');
    if (!t) return;
    closeMenus();
    const ids = sel.map((i) => i.id);
    ({
      open: () => api.invoke('open-file', one.savePath),
      folder: () => api.invoke('show-in-folder', one.savePath),
      resume: () => api.invoke('start', ids),
      pause: () => api.invoke('pause', ids),
      copy: () => { api.invoke('copy', one.url); toast('Link copied', 'ok'); },
      rename: () => renameDialog(one),
      progress: () => api.invoke('show-progress', one.id),
      redo: () => api.invoke('redownload', one.id),
      queue: () => { api.invoke('set-queued', ids, true); toast(`Added ${ids.length} to the main queue`, 'ok'); },
      unqueue: () => api.invoke('set-queued', ids, false),
      delete: () => deleteDialog(ids),
    })[t.dataset.m]();
  });
}
function closeMenus() { $$('.menu').forEach((m) => m.remove()); }
document.addEventListener('mousedown', (e) => { if (!e.target.closest('.menu')) closeMenus(); });
window.addEventListener('blur', closeMenus);

// ---------- toasts ----------
function toast(msg, kind = 'info', ms = 3800) {
  const t = document.createElement('div');
  t.className = 'toast ' + kind;
  t.innerHTML = `${icon(kind === 'ok' ? 'checkmark_circle_f' : kind === 'err' ? 'error_circle_f' : 'info_f', 'lg')}<span>${esc(msg)}</span>`;
  $('#toasts').appendChild(t);
  setTimeout(() => t.remove(), ms);
}

// ---------- dialog helper ----------
function openDialog(html, { wide = false, onClose, dismissable = true, xbutton = false } = {}) {
  closeMenus();
  const smoke = document.createElement('div');
  smoke.className = 'smoke';
  smoke.innerHTML = `<div class="dialog ${wide ? 'wide' : ''}" role="dialog">${xbutton ? `<button class="xclose" data-close title="Close (Esc)">${icon('dismiss')}</button>` : ''}${html}</div>`;
  $('#layer').appendChild(smoke);
  const dlg = smoke.firstElementChild;
  const close = () => { smoke.remove(); onClose && onClose(); };
  dlg.close = close;
  // click outside: close (or a small "bump" for dialogs that hold unsaved input)
  smoke.addEventListener('mousedown', (e) => {
    if (e.target !== smoke) return;
    if (dismissable) close();
    else dlg.animate([{ transform: 'scale(1)' }, { transform: 'scale(1.015)' }, { transform: 'scale(1)' }], 180);
  });
  dlg.addEventListener('keydown', (e) => { if (e.key === 'Escape') close(); });
  $$('[data-close]', dlg).forEach((b) => b.addEventListener('click', close));
  setTimeout(() => { const f = $('[autofocus]', dlg) || $('input,button', dlg); f && f.focus(); }, 30);
  return dlg;
}
function confirmDialog(title, text, okLabel, onOk) {
  const d = openDialog(`<div class="dbody"><h2>${esc(title)}</h2><p style="margin:0;color:var(--text-2)">${esc(text)}</p></div>
    <div class="dfoot"><button class="btn accent" data-ok>${esc(okLabel)}</button><button class="btn" data-close>Cancel</button></div>`);
  $('[data-ok]', d).onclick = () => { d.close(); onOk(); };
}
function deleteDialog(ids) {
  if (!ids.length) return;
  const items = ids.map((id) => S.items.get(id)).filter(Boolean);
  const anyDone = items.some((i) => i.status === 'completed');
  const d = openDialog(`<div class="dbody"><h2>Delete ${items.length === 1 ? 'download' : items.length + ' downloads'}?</h2>
    <p style="margin:0 0 12px;color:var(--text-2)">${items.length === 1 ? esc(items[0].fileName) : 'The selected items'} will be removed from the list. Unfinished parts are always cleaned up.</p>
    ${anyDone ? '<label class="check"><input type="checkbox" id="delfiles"> Also delete the downloaded files from disk</label>' : ''}</div>
    <div class="dfoot"><button class="btn accent" data-ok>Delete</button><button class="btn" data-close>Cancel</button></div>`);
  $('[data-ok]', d).onclick = async () => {
    const withFiles = !!($('#delfiles', d) || {}).checked;
    d.close();
    releasePreviews(ids);
    S.sel.clear();
    await new Promise((r) => setTimeout(r, 150));
    const res = await api.invoke('remove', ids, withFiles);
    if (res && res.errors && res.errors.length) toast('Some files could not be deleted: ' + res.errors.join(', '), 'err', 8000);
    else if (withFiles) toast(`Moved ${ids.length > 1 ? ids.length + ' files' : 'the file'} to the Recycle Bin`, 'ok');
  };
}
function renameDialog(i) {
  const d = openDialog(`<div class="dbody"><h2>Rename</h2><div class="field"><input class="input" id="nn" value="${esc(i.fileName)}" spellcheck="false"></div></div>
    <div class="dfoot"><button class="btn accent" data-ok>Rename</button><button class="btn" data-close>Cancel</button></div>`);
  const inp = $('#nn', d);
  setTimeout(() => { inp.focus(); const dot = i.fileName.lastIndexOf('.'); inp.setSelectionRange(0, dot > 0 ? dot : i.fileName.length); }, 40);
  const ok = () => { api.invoke('rename', i.id, inp.value.trim()); d.close(); };
  $('[data-ok]', d).onclick = ok;
  inp.onkeydown = (e) => { if (e.key === 'Enter') ok(); };
}

// ---------- add URL / new download ----------
function catOptions(sel) {
  return (S.settings.categories || []).filter((c) => c.enabled !== false || c.id === sel).map((c) => `<option value="${c.id}" ${c.id === sel ? 'selected' : ''}>${esc(c.name)}</option>`).join('');
}
function dirFor(cat) {
  const s = S.settings;
  if (!s.useCategoryFolders) return s.downloadRoot;
  const c = s.categories.find((x) => x.id === cat);
  return joinPath(s.downloadRoot, c ? c.folder : 'Other');
}

async function addUrlDialog(prefill, info) {
  if (!prefill && !info) {
    const clip = (await api.invoke('read-clipboard')).trim();
    if (/^https?:\/\/\S+$/i.test(clip)) prefill = clip;
  }
  const fromBrowser = !!info;
  const d = openDialog(`<div class="dbody">
      <h2>${fromBrowser ? 'New download' : 'Add URL'}</h2>
      <div class="field"><label>Address</label>
        <div class="row2"><input class="input grow" id="u" placeholder="https://example.com/file.zip" value="${esc(info ? info.url : prefill || '')}" spellcheck="false" ${fromBrowser ? 'readonly' : 'autofocus'}>
        ${fromBrowser ? '' : `<button class="btn" id="go" style="min-width:0">${icon('search')}</button>`}</div></div>
      <div id="res"></div>
    </div>
    <div class="dfoot">
      <button class="btn left ghost" id="later" disabled>${icon('text_bullet_list_square')} Download later</button>
      <button class="btn accent" id="start" disabled>${icon('arrow_download')} Download</button>
      <button class="btn" data-close>Cancel</button>
    </div>`, { dismissable: false });
  const res = $('#res', d), start = $('#start', d), later = $('#later', d), u = $('#u', d);
  let cur = null, mode = 'file', fmts = [], pick = null, seq = 0;

  const showFile = (x) => {
    cur = x; mode = 'file';
    const isPage = /text\/html/.test(x.mime || '') || x.probeError;
    res.innerHTML = `
      ${x.probeError ? `<div class="infobar warn">${icon('warning')}<div>Couldn’t check this link (${esc(x.probeError)}). You can still try to download it.</div></div>` : ''}
      <div class="filecard">${fileIcon({ category: x.category, status: 'completed' }, true)}<div class="meta"><b id="fnShow">${esc(x.fileName)}</b>
        <small>${x.size > 0 ? fmtBytes(x.size) : 'Unknown size'} · ${x.resumable ? 'Resume supported' : 'No resume support'}${x.mime ? ' · ' + esc(x.mime) : ''}</small></div></div>
      ${isPage ? `<div class="infobar">${icon('video')}<div style="flex:1">This link looks like a web page. ODM can look for videos or audio on it.</div><button class="btn sm" id="findm">Find media</button></div>` : ''}
      <div class="field"><label>File name</label><input class="input" id="fn" value="${esc(x.fileName)}" spellcheck="false"></div>
      <div class="row2" style="align-items:flex-end">
        <div class="field" style="width:170px"><label>Category</label><select class="input" id="cat">${catOptions(x.category)}</select></div>
        <div class="field grow"><label>Save to</label><div class="row2"><input class="input grow" id="dir" value="${esc(x.dir)}" spellcheck="false"><button class="btn" id="browse" style="min-width:0">${icon('folder_open')}</button></div></div>
      </div>`;
    start.disabled = false; later.disabled = false;
    $('#fn', d).oninput = (e) => ($('#fnShow', d).textContent = e.target.value);
    $('#cat', d).onchange = (e) => { $('#dir', d).value = dirFor(e.target.value); $('.filecard .ficon', d).outerHTML = fileIcon({ category: e.target.value, status: 'completed' }, true); };
    $('#browse', d).onclick = async () => { const p = await api.invoke('choose-folder', $('#dir', d).value); if (p) $('#dir', d).value = p; };
    if (isPage) $('#findm', d).onclick = () => findMedia(x.url);
  };

  const findMedia = async (url) => {
    mode = 'media'; pick = null; start.disabled = true; later.disabled = true;
    res.innerHTML = `<div class="row2" style="padding:18px 0;color:var(--text-2)"><div class="spinner"></div> Analyzing the page for media… this can take a few seconds.</div>`;
    try {
      const r = await api.invoke('probe-media', url);
      fmts = r.formats;
      if (!fmts.length) throw new Error('No downloadable media found on this page');
      res.innerHTML = `<div class="filecard">${r.thumbnail ? `<img src="${esc(r.thumbnail)}" style="width:96px;height:54px;object-fit:cover;border-radius:6px">` : fileIcon({ category: 'video', status: 'completed' }, true)}
        <div class="meta"><b>${esc(r.title)}</b><small>${esc(r.extractor)}${r.duration ? ' · ' + fmtEta(r.duration) : ''}</small></div></div>
        <div class="formats">${fmts.map((f, k) => `<div class="fmt" data-k="${k}">${icon(f.kind === 'audio' ? 'music_note_2' : 'video', 'lg')}
          <div class="grow"><b style="font-weight:600">${esc(f.label)}</b> ${f.tag ? `<span class="chip">${esc(f.tag)}</span>` : ''}<br><small>${esc(f.ext.toUpperCase())}${f.convert ? ' · converted' : ''}</small></div>
          <small>${f.size ? (f.approx ? '≈ ' : '') + fmtBytes(f.size) : ''}</small></div>`).join('')}</div>`;
      cur = { ...cur, url: r.source || url, title: r.title };
      $$('.fmt', d).forEach((el) => el.onclick = () => {
        $$('.fmt', d).forEach((x) => x.classList.remove('on'));
        el.classList.add('on');
        pick = fmts[+el.dataset.k];
        start.disabled = false; later.disabled = false;
      });
    } catch (e) {
      res.innerHTML = `<div class="infobar warn">${icon('warning')}<div>${esc(e.message.replace(/^Error invoking remote method '[^']+': (Error: )?/, ''))}${S.tools.ytdlp ? '' : ' — install the media engine in Options first.'}</div></div>`;
    }
  };

  const analyze = async () => {
    const url = u.value.trim();
    if (!/^https?:\/\//i.test(url)) { res.innerHTML = url ? `<div class="infobar warn">${icon('warning')}<div>Enter a link that starts with http:// or https://</div></div>` : ''; start.disabled = true; later.disabled = true; return; }
    const my = ++seq;
    res.innerHTML = `<div class="row2" style="padding:18px 0;color:var(--text-2)"><div class="spinner"></div> Checking the link…</div>`;
    const x = await api.invoke('describe', url);
    if (my === seq) showFile(x);
  };

  const submit = (queue) => {
    if (mode === 'media') {
      if (!pick) return;
      api.invoke('add', {
        kind: pick.direct ? 'http' : 'media', url: pick.direct ? pick.url : cur.url, formatId: pick.id, convert: pick.convert,
        ext: pick.ext, fileName: `${cur.title}.${pick.ext}`, size: pick.size, description: pick.label, height: pick.height, kindHint: pick.kind,
        category: pick.kind === 'audio' ? 'audio' : 'video', queue, start: !queue,
      });
    } else {
      const fn = $('#fn', d).value.trim() || cur.fileName;
      api.invoke('add', {
        url: cur.url, fileName: fn, dir: $('#dir', d).value.trim(), category: $('#cat', d).value,
        size: cur.size, referrer: cur.referrer, pageUrl: cur.pageUrl, cookies: cur.cookies, userAgent: cur.userAgent,
        mime: cur.mime, queue, start: !queue,
      });
    }
    toast(queue ? 'Added to the main queue' : 'Download started', 'ok');
    d.close();
  };
  start.onclick = () => submit(false);
  later.onclick = () => submit(true);
  if (!fromBrowser) {
    let t;
    u.oninput = () => { clearTimeout(t); t = setTimeout(analyze, 600); };
    u.onkeydown = (e) => { if (e.key === 'Enter') { clearTimeout(t); if (!start.disabled && cur && cur.url === u.value.trim()) submit(false); else analyze(); } };
    $('#go', d).onclick = analyze;
    if (prefill) analyze();
  } else {
    showFile(info);
    setTimeout(() => start.focus(), 50);
  }
}

// ---------- scheduler ----------
function schedulerDialog() {
  const sc = JSON.parse(JSON.stringify(S.settings.scheduler));
  const days = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
  const queued = [...S.items.values()].filter((i) => i.inQueue && i.status !== 'completed');
  const d = openDialog(`<div class="dbody"><h2>Scheduler</h2>
    <div class="toggle"><div class="t">${icon('calendar_clock', 'lg')}<div>Start the main queue automatically<small>Great for night-time downloading.</small></div></div>
      <label class="switch"><input type="checkbox" id="en" ${sc.enabled ? 'checked' : ''}><span></span></label></div>
    <div id="opts" style="margin-top:14px">
      <div class="row2"><div class="field" style="width:160px"><label>Repeat</label><select class="input" id="mode"><option value="daily">On these days</option><option value="once">Once</option></select></div>
        <div class="field" style="width:130px"><label>Start at</label><input type="time" class="input" id="st" value="${sc.startTime}"></div>
        <div class="field grow" id="dateF"><label>Date</label><input type="date" class="input" id="dt" value="${sc.date || new Date().toISOString().slice(0, 10)}"></div></div>
      <div class="field" id="daysF"><div class="days">${days.map((n, k) => `<label><input type="checkbox" value="${k}" ${sc.days.includes(k) ? 'checked' : ''}>${n}</label>`).join('')}</div></div>
      <div class="row2"><label class="check" style="width:160px"><input type="checkbox" id="se" ${sc.stopEnabled ? 'checked' : ''}> Stop at</label>
        <input type="time" class="input" id="sp" value="${sc.stopTime}" style="width:130px"></div>
      <div class="row2" style="margin-top:14px"><div class="field grow"><label>Downloads at the same time</label><select class="input" id="mx">${[1, 2, 3, 4, 5, 6, 8, 10].map((n) => `<option ${n === S.settings.maxActive ? 'selected' : ''}>${n}</option>`).join('')}</select></div>
        <div class="field grow"><label>When the queue finishes</label><select class="input" id="ad">
          <option value="nothing">Do nothing</option><option value="exit">Close ODM</option><option value="sleep">Put the PC to sleep</option><option value="shutdown">Shut down the PC</option></select></div></div>
    </div>
    <h4 style="margin:6px 0 8px;font-size:14px">In the queue (${queued.length})</h4>
    <div style="max-height:130px;overflow:auto;font-size:13px;color:var(--text-2)">${queued.length ? queued.map((i) => `<div class="row2" style="height:28px">${icon((CAT[i.category] || CAT.other).icon)} <span class="grow" style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${esc(i.fileName)}</span></div>`).join('') : 'Nothing queued. Use “Download later”, or right-click a download → Add to queue.'}</div>
  </div>
  <div class="dfoot"><button class="btn left" id="now">${icon('play_circle')} Start queue now</button><button class="btn accent" data-ok>Save</button><button class="btn" data-close>Cancel</button></div>`, { xbutton: true });
  $('#mode', d).value = sc.mode || 'daily';
  $('#ad', d).value = sc.afterDone || 'nothing';
  const sync = () => {
    const once = $('#mode', d).value === 'once';
    $('#dateF', d).style.visibility = once ? 'visible' : 'hidden';
    $('#daysF', d).style.display = once ? 'none' : '';
    $('#opts', d).style.opacity = $('#en', d).checked ? 1 : 0.5;
  };
  $('#mode', d).onchange = sync; $('#en', d).onchange = sync; sync();
  $('#now', d).onclick = () => { api.invoke('start-queue'); d.close(); };
  $('[data-ok]', d).onclick = async () => {
    const scheduler = {
      enabled: $('#en', d).checked, mode: $('#mode', d).value, startTime: $('#st', d).value, date: $('#dt', d).value,
      days: $$('#daysF input:checked', d).map((x) => +x.value), stopEnabled: $('#se', d).checked, stopTime: $('#sp', d).value,
      afterDone: $('#ad', d).value,
    };
    S.settings = await api.invoke('save-settings', { scheduler, maxActive: +$('#mx', d).value });
    toast(scheduler.enabled ? `Queue scheduled for ${scheduler.startTime}` : 'Schedule saved', 'ok');
    d.close();
  };
}

// ---------- options ----------
const TABS = [['general', 'settings', 'General'], ['connection', 'top_speed', 'Connections'], ['save', 'folder', 'Save locations'],
  ['engine', 'video', 'Media engine'], ['browser', 'puzzle_piece', 'Browser extension'], ['updates', 'arrow_sync', 'Updates'], ['about', 'info', 'About']];

function optionsDialog(tab = 'general') {
  const d = openDialog(`<div class="settings"><div class="tabs"><h2>Options</h2>${TABS.map(([k, ic, l]) =>
    `<div class="nav-item" data-tab="${k}">${icon(ic, 'lg')}<span>${l}</span></div>`).join('')}</div>
    <div class="pane" id="pane"></div></div>
    <div class="dfoot"><button class="btn accent" data-close>Done</button></div>`, { wide: true, xbutton: true });
  const show = (k) => {
    $$('[data-tab]', d).forEach((x) => x.classList.toggle('active', x.dataset.tab === k));
    PANES[k]($('#pane', d), d);
  };
  $$('[data-tab]', d).forEach((x) => (x.onclick = () => show(x.dataset.tab)));
  show(tab);
}
const save = async (patch) => { S.settings = await api.invoke('save-settings', patch); C.setCategories(S.settings.categories); };
const tg = (key, ic, title, sub) => `<div class="toggle"><div class="t">${icon(ic, 'lg')}<div>${title}<small>${sub}</small></div></div>
  <label class="switch"><input type="checkbox" data-key="${key}" ${S.settings[key] ? 'checked' : ''}><span></span></label></div>`;
const bindToggles = (p) => $$('[data-key]', p).forEach((x) => (x.onchange = () => save({ [x.dataset.key]: x.checked })));

const PANES = {
  async updates(p) {
    const draw = (u) => {
      if (!p.isConnected) return;
      const l = u.latest;
      const busy = ['checking', 'downloading', 'installing'].includes(u.status);
      const line = {
        disabled: 'Updates are not set up in this build yet.',
        idle: 'ODM can check GitHub for new versions.',
        checking: 'Checking GitHub for a new version…',
        uptodate: `You're up to date — ODM ${esc(u.current)} is the latest version.`,
        none: 'No release has been published on GitHub yet.',
        available: `ODM ${esc(l && l.version)} is available. You have ${esc(u.current)}.`,
        downloading: `Downloading ODM ${esc(l && l.version)}… ${Math.round((u.progress || 0) * 100)}%`,
        installing: 'Installing — ODM will restart in a moment.',
        error: 'Couldn’t check for updates: ' + esc(u.error),
      }[u.status] || '';
      p.innerHTML = `<h3>Updates</h3>
        <div class="tool">${icon(u.status === 'available' ? 'arrow_download' : u.status === 'uptodate' ? 'checkmark_circle_f' : 'arrow_sync', 'xl')}
          <div class="grow"><b>${line}</b><small>Current version ${esc(u.current)}${u.checkedAt ? ' · last checked ' + fmtDate(u.checkedAt) : ''}${S.repo ? ` · <a class="link" data-gh>github.com/${esc(S.repo)}</a>` : ''}</small>
          ${u.status === 'downloading' ? `<div class="progress" style="margin-top:8px"><i style="width:${Math.round((u.progress || 0) * 100)}%"></i></div>` : ''}</div>
          ${u.status === 'available' && l && (l.asset || l.patch) ? `<button class="btn accent" data-up="install" ${busy ? 'disabled' : ''}>${icon('arrow_download')} ${l.patch ? `Update (${fmtBytes(l.patch.size)})` : 'Download & install'}</button>`
            : `<button class="btn" data-up="check" ${busy || u.status === 'disabled' ? 'disabled' : ''}>${busy ? '<div class="spinner" style="width:16px;height:16px"></div>' : icon('arrow_sync')} Check now</button>`}</div>
        ${l && u.status === 'available' ? `<h4>What's new in ${esc(l.name)}</h4><div class="notes">${esc(l.notes || 'No release notes.')}</div>
          <p style="font-size:12px;color:var(--text-3)">The update installs for your account only — no administrator rights needed. Your downloads and settings are kept.</p>` : ''}
        ${tg('autoCheckUpdates', 'arrow_sync', 'Check for updates automatically', 'At start-up and every hour. You’ll get a notification when a new version is out.')}`;
      bindToggles(p);
      $$('[data-up]', p).forEach((b) => (b.onclick = async () => {
        try { if (b.dataset.up === 'check') await api.invoke('update-check'); else await api.invoke('update-install'); }
        catch (e) { toast(e.message.replace(/^Error invoking[^:]+: (Error: )?/, ''), 'err', 7000); }
      }));
      const gh = $('[data-gh]', p); if (gh) gh.onclick = () => api.invoke('open-external', 'https://github.com/' + S.repo);
    };
    PANES._updDraw = draw;
    draw(await api.invoke('update-state'));
  },
  general(p) {
    p.innerHTML = `<h3>General</h3>
      <div class="toggle"><div class="t">${icon('paint_brush', 'lg')}<div>App theme<small>Follows your Windows setting by default.</small></div></div>
        <select class="input" id="theme" style="width:150px"><option value="system">Use system setting</option><option value="light">Light</option><option value="dark">Dark</option></select></div>
      ${tg('confirmNew', 'window_new', 'Ask before downloading from the browser', 'Shows the “Download file info” window so you can rename or change the folder.')}
      ${tg('showProgressWindow', 'window_new', 'Show a progress window for each download', 'Live progress, speed, time left and connections — like IDM.')}
      ${tg('closeProgressOnComplete', 'dismiss', 'Close the progress window when finished', 'Otherwise it shows “Download complete” with Open / Open folder.')}
      ${tg('notifyOnComplete', 'checkmark_circle', 'Notify me when a download finishes', 'Windows notification — click it to open the folder.')}
      ${tg('minimizeToTray', 'arrow_download', 'Keep running in the system tray', 'Closing the window keeps ODM catching browser downloads.')}
      ${tg('startWithWindows', 'play_circle', 'Start with Windows', 'Starts quietly in the tray.')}
      ${tg('preventSleep', 'shield_checkmark', 'Keep the PC awake while downloading', 'The PC won’t go to sleep in the middle of a download.')}
      ${tg('clipboardWatch', 'clipboard_paste', 'Watch the clipboard', 'When you copy a link to a file (zip, mp4, exe…), ODM offers to download it.')}`;
    $('#theme', p).value = S.settings.theme;
    $('#theme', p).onchange = (e) => save({ theme: e.target.value });
    bindToggles(p);
  },
  connection(p) {
    const s = S.settings;
    p.innerHTML = `<h3>Connections</h3>
      <div class="field"><label>Connections per download: <b id="cv">${s.connections}</b></label>
        <input type="range" class="slider" id="cn" min="1" max="32" value="${s.connections}">
        <span class="hint">ODM splits each file into parts and downloads them at the same time, then a free connection takes over half of the slowest part. 8–16 is a good choice.</span></div>
      <div class="row2"><div class="field grow"><label>Downloads at the same time (queue)</label><select class="input" id="mx">${[1, 2, 3, 4, 5, 6, 8, 10].map((n) => `<option ${n === s.maxActive ? 'selected' : ''}>${n}</option>`).join('')}</select></div>
      <div class="field grow"><label>Speed limit (KB/s, 0 = unlimited)</label><input type="number" min="0" class="input" id="sl" value="${s.speedLimitKB}"></div>
      <div class="field grow"><label>Retries per connection</label><input type="number" min="0" max="50" class="input" id="rt" value="${s.retries}"></div></div>`;
    $('#cn', p).oninput = (e) => ($('#cv', p).textContent = e.target.value);
    $('#cn', p).onchange = (e) => save({ connections: +e.target.value });
    $('#mx', p).onchange = (e) => save({ maxActive: +e.target.value });
    $('#sl', p).onchange = (e) => save({ speedLimitKB: Math.max(0, +e.target.value || 0) });
    $('#rt', p).onchange = (e) => save({ retries: Math.max(0, +e.target.value || 0) });
  },
  save(p) {
    const s = S.settings;
    p.innerHTML = `<h3>Save locations</h3>
      <div class="field"><label>Main download folder</label><div class="row2"><input class="input grow" id="root" value="${esc(s.downloadRoot)}" spellcheck="false">
        <button class="btn" id="br">${icon('folder_open')} Browse</button><button class="btn" id="op" style="min-width:0" title="Open">${icon('open')}</button></div></div>
      ${tg('useCategoryFolders', 'folder', 'Sort into folders by type', 'Videos, Audio, Images, 3D Models, PDF, Documents, Compressed, Programs…')}
      <h4>Categories</h4>
      <div class="tool">${icon('library', 'xl')}<div class="grow"><b>Folders, file types and custom categories</b><small>Add categories from the library (Photoshop, Blender, Unity, Movies, Music…) or make your own.</small></div>
        <button class="btn sm accent" id="mcat">${icon('edit')} Manage categories</button></div>`;
    bindToggles(p);
    $('#root', p).onchange = (e) => save({ downloadRoot: e.target.value.trim() });
    $('#br', p).onclick = async () => { const r = await api.invoke('choose-folder', s.downloadRoot); if (r) { $('#root', p).value = r; save({ downloadRoot: r }); } };
    $('#op', p).onclick = () => api.invoke('open-path', S.settings.downloadRoot);
    $('#mcat', p).onclick = () => { $('.smoke:last-child [data-close]')?.click(); categoryManager(); };
  },
  async engine(p) {
    const draw = (t) => {
      const row = (k, name, desc) => {
        const busy = t.busy && t.busy[k];
        const pr = t.progress && t.progress[k];
        return `<div class="tool">${icon(k === 'ytdlp' ? 'video' : k === 'ffmpeg' ? 'branch_fork' : 'globe', 'xl')}<div class="grow"><b>${name}</b><small>${desc}</small></div>
          ${busy ? `<span style="width:150px"><div class="progress"><i style="width:${Math.round((pr || 0) * 100)}%"></i></div><small style="font-size:11px">${Math.round((pr || 0) * 100)}%</small></span>`
          : t[k] ? `<span class="ok row2">${icon('checkmark_circle_f')} Installed</span><button class="btn sm" data-inst="${k}">Update</button>` : `<button class="btn sm accent" data-inst="${k}">Install</button>`}</div>`;
      };
      p.innerHTML = `<h3>Media engine</h3>
        <p style="color:var(--text-2);margin:0 0 14px">To catch videos and audio from YouTube and thousands of other sites in every quality, ODM uses these free open-source tools. They are downloaded once into ODM’s own folder (about 200 MB in total).</p>
        ${row('ytdlp', 'yt-dlp', 'Finds every quality on a page and downloads streams (HLS, DASH). Update it now and then when a site stops working.')}
        ${row('ffmpeg', 'FFmpeg', 'Joins separate video and audio, and converts to MP3.')}
        ${row('deno', 'Deno', 'JavaScript runtime that yt-dlp now needs for YouTube.')}
        <div class="row2" style="margin-top:14px">${!(t.ytdlp && t.ffmpeg && t.deno) ? `<button class="btn accent" data-inst="all">${icon('arrow_download')} Install everything</button>` : ''}
          <button class="btn" id="tf">${icon('folder_open')} Open tools folder</button></div>`;
      $$('[data-inst]', p).forEach((b) => (b.onclick = async () => {
        try { await api.invoke('tools-install', b.dataset.inst); toast('Media engine updated', 'ok'); }
        catch (e) { toast('Install failed: ' + e.message.replace(/^Error invoking[^:]+: /, ''), 'err', 7000); }
      }));
      $('#tf', p).onclick = () => api.invoke('open-path', t.dir);
    };
    PANES._engineDraw = (t) => { if (p.isConnected) draw(t); };
    draw(S.tools);
  },
  async browser(p) {
    p.innerHTML = `<h3>Browser extension</h3><div class="row2" style="color:var(--text-2)"><div class="spinner"></div> Looking for browsers…</div>`;
    const list = await api.invoke('browsers');
    const logo = { chrome: 'globe', edge: 'globe', opera: 'globe', operagx: 'globe', brave: 'shield_checkmark', vivaldi: 'globe', firefox: 'globe' };
    p.innerHTML = `<h3>Browser extension</h3>
      <p style="color:var(--text-2);margin:0 0 14px">The extension catches downloads, shows a download button on videos and audio, a small icon on images and a 3D-model finder. It talks to ODM on <code>127.0.0.1:${S.port || 6812}</code>.</p>
      <div id="guide"></div>
      ${list.map((b) => `<div class="tool">${icon(logo[b.id] || 'globe', 'xl')}<div class="grow"><b>${esc(b.name)}</b><small>${b.installed ? 'Installed on this PC' : 'Not found on this PC'}</small></div>
        <button class="btn sm ${b.installed ? 'accent' : ''}" data-b="${b.id}">${icon('puzzle_piece')} Install extension</button></div>`).join('')}
      <div id="paired"></div>`;
    const drawPaired = (l) => {
      $('#paired', p).innerHTML = l.length ? `<div class="tool">${icon('shield_checkmark', 'xl')}<div class="grow"><b>Connected browsers</b><small>${esc([...new Set(l.map((x) => x.browser))].join(', '))}</small></div><button class="btn sm" id="unpair">Disconnect all</button></div>` : '';
      const u = $('#unpair', p);
      if (u) u.onclick = async () => { drawPaired(await api.invoke('unpair-all')); toast('Browsers disconnected. ODM asks again the next time one connects.', 'ok'); };
    };
    drawPaired(await api.invoke('paired'));
    $$('[data-b]', p).forEach((btn) => (btn.onclick = async () => {
      const r = await api.invoke('browser-install', btn.dataset.b);
      const ff = r.engine === 'firefox';
      $('#guide', p).innerHTML = `<div class="infobar">${icon('info')}<div style="flex:1"><b>Almost done — finish in ${esc(r.name)}</b>
        <ol class="steps">${ff
          ? `<li>${r.launched ? 'Firefox opened' : 'Open Firefox and go to'} <code>${esc(r.page)}</code></li><li>Click <b>Load Temporary Add-on…</b></li><li>Paste the path (already copied) and pick <code>manifest.json</code></li><li>Firefox removes temporary add-ons when it restarts — see the README for keeping it permanently.</li>`
          : `<li>${r.launched ? 'The extensions page just opened' : 'Open'} <code>${esc(r.page)}</code></li><li>Turn on <b>Developer mode</b></li><li>Click <b>Load unpacked</b> and paste the folder path (already copied to your clipboard):</li>`}
        </ol><div class="row2" style="margin-top:8px"><code style="flex:1;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${esc(r.target)}</code><button class="btn sm" id="cp">${icon('copy')} Copy</button></div></div></div>`;
      $('#cp', p).onclick = () => { api.invoke('copy', r.target); toast('Path copied', 'ok'); };
    }));
  },
  about(p) {
    p.innerHTML = `<div style="display:flex;gap:18px;align-items:center;margin-bottom:18px"><img src="../assets/icon.png" style="width:72px;height:72px">
      <div><h3 style="margin:0">Omni Download Manager</h3><div style="color:var(--text-2)">Version ${esc(S.version)} · created by <b>Omar Chereef</b></div></div></div>
      <p style="color:var(--text-2)">Fast multi-connection downloads, smart folders, a scheduler and browser integration, in a Windows 11 style app. Free and open source.</p>
      <div class="row2" style="margin:4px 0 8px"><button class="btn accent" id="ab-sup">${icon('heart_f')} Support ODM</button>${S.repo ? `<button class="btn" id="ab-gh">${icon('star')} GitHub</button>` : ''}</div>
      <h4>Built with</h4><p style="color:var(--text-2);font-size:13px">${api.fileUrl ? 'Rust · Tauri' : 'Electron'} · yt-dlp · FFmpeg · Deno · Fluent UI System Icons (MIT)</p>
      <h4>Keyboard shortcuts</h4><div class="kv" style="font-size:13px"><span>Ctrl + N</span><span>Add URL</span><span>Ctrl + V</span><span>Add the copied link</span><span>Ctrl + A</span><span>Select all</span><span>Space</span><span>Pause / resume</span><span>Enter</span><span>Open file</span><span>Delete</span><span>Delete</span></div>`;
    $('#ab-sup', p).onclick = () => supportDialog();
    const gh = $('#ab-gh', p); if (gh) gh.onclick = () => api.invoke('open-external', 'https://github.com/' + S.repo);
  },
};


// ---------- support ----------
function supportDialog() {
  const d = openDialog(`<div class="dbody support-dlg">
      <img src="../assets/icon.png" alt="">
      <h2>Thank you for using ODM 💜</h2>
      <p>Omni Download Manager is free and open source. I build it in my spare time — design, code and late nights.</p>
      <p>If it saves you time, you can support its development with a small tip on <b>Ba9chich</b>. Every bit helps me keep improving it and making new free tools.</p>
      <p class="muted">Can't donate? A star on GitHub or sharing ODM with a friend helps a lot too.</p>
      <p class="sig">— Omar Chereef, creator of ODM</p>
    </div>
    <div class="dfoot">${S.repo ? `<button class="btn left ghost" data-gh>${icon('star')} Star on GitHub</button>` : ''}
      <button class="btn accent" data-tip>${icon('heart_f')} Support me on Ba9chich</button><button class="btn" data-close>Maybe later</button></div>`, { xbutton: true });
  $('[data-tip]', d).onclick = () => { api.invoke('open-external', S.supportUrl); d.close(); toast('Thank you so much! 💜', 'ok'); };
  const gh = $('[data-gh]', d);
  if (gh) gh.onclick = () => api.invoke('open-external', 'https://github.com/' + S.repo);
}

// ---------- category manager ----------
let CATLIB = null;
async function categoryManager(tab = 'mine') {
  if (!CATLIB) CATLIB = await api.invoke('categories-library');
  let list = JSON.parse(JSON.stringify(S.settings.categories || []));
  const commit = async () => { await save({ categories: list }); renderAll(); };
  const d = openDialog(`<div class="settings"><div class="tabs"><h2>Categories</h2>
      <div class="nav-item" data-ctab="mine">${icon('text_bullet_list_square', 'lg')}<span>My categories</span></div>
      <div class="nav-item" data-ctab="library">${icon('library', 'lg')}<span>Library</span></div>
      <div class="nav-item" data-ctab="new">${icon('add_circle', 'lg')}<span>New category</span></div>
      <p style="font-size:12px;color:var(--text-3);margin:18px 12px 0;line-height:17px">The most specific category wins: a .psd goes to “Photoshop” when you have it, otherwise to “Images”.</p>
    </div><div class="pane" id="cpane"></div></div>
    <div class="dfoot"><button class="btn accent" data-close>Done</button></div>`, { wide: true, xbutton: true });
  const pane = $('#cpane', d);
  const tile = (c) => `<span class="ficon" style="--c:${c.color || '#8a8886'};width:40px;height:40px">${C.glyph({ icon: c.icon, badge: c.badge }, 'lg')}</span>`;
  const rule = (c) => [c.minMB != null ? `≥ ${c.minMB} MB` : '', c.maxMB != null ? `≤ ${c.maxMB} MB` : ''].filter(Boolean).join(' · ');
  const extTxt = (c) => (c.ext || []).slice(0, 8).map((x) => '.' + x).join(' ') + ((c.ext || []).length > 8 ? ` +${c.ext.length - 8}` : '');
  const show = (t, arg) => { tab = t; $$('[data-ctab]', d).forEach((x) => x.classList.toggle('active', x.dataset.ctab === t)); ({ mine, library, new: editor })[t](arg); };

  function mine() {
    pane.innerHTML = `<h3>My categories</h3>
      <p style="color:var(--text-2);margin:-6px 0 14px;font-size:13px">Shown in the sidebar in this order. Hide the ones you don't need, or add more from the library.</p>
      ${list.map((c, i) => `<div class="tool cat-row ${c.enabled === false ? 'off' : ''}">${tile(c)}
        <div class="grow" style="min-width:0"><b>${esc(c.name)}</b>${c.core ? '' : ' <span class="chip">Custom</span>'}
          <small style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${esc(c.folder)}${c.id === 'other' ? ' · everything else' : ' · ' + esc(extTxt(c))}${rule(c) ? ' · ' + rule(c) : ''}</small></div>
        ${c.id === 'other' ? '' : `
        <button class="ib" data-a="up" data-i="${i}" title="Move up" ${i === 0 ? 'disabled' : ''}>${icon('arrow_up')}</button>
        <button class="ib" data-a="down" data-i="${i}" title="Move down" ${i >= list.length - 2 ? 'disabled' : ''}>${icon('arrow_down')}</button>
        <button class="ib" data-a="toggle" data-i="${i}" title="${c.enabled === false ? 'Show' : 'Hide'}">${icon(c.enabled === false ? 'eye_off' : 'eye')}</button>`}
        <button class="ib" data-a="edit" data-i="${i}" title="Edit">${icon('edit')}</button>
        ${c.core ? '' : `<button class="ib danger" data-a="del" data-i="${i}" title="Remove">${icon('delete')}</button>`}</div>`).join('')}`;
    $$('[data-a]', pane).forEach((b) => (b.onclick = async () => {
      const i = +b.dataset.i, c = list[i];
      const a = b.dataset.a;
      if (a === 'up' && i > 0) [list[i - 1], list[i]] = [list[i], list[i - 1]];
      if (a === 'down' && i < list.length - 2) [list[i + 1], list[i]] = [list[i], list[i + 1]];
      if (a === 'toggle') c.enabled = c.enabled === false;
      if (a === 'del') list.splice(i, 1);
      if (a === 'edit') return show('new', c.id);
      await commit(); mine();
    }));
  }

  function library() {
    const groups = {};
    for (const p of CATLIB.library) (groups[p.group] = groups[p.group] || []).push(p);
    pane.innerHTML = `<h3>Library</h3><p style="color:var(--text-2);margin:-6px 0 6px;font-size:13px">Ready-made categories for designers, 3D artists, game developers, musicians and more. Add one and its files get their own folder.</p>
      ${Object.entries(groups).map(([g, ps]) => `<h4>${esc(g)}</h4><div class="lib-grid">${ps.map((p) => {
        const has = list.some((c) => c.id === p.id);
        return `<div class="lib-card">${tile(p)}<div style="min-width:0;flex:1"><b>${esc(p.name)}</b><small>${esc(extTxt(p))}${rule(p) ? ' · ' + rule(p) : ''}</small></div>
          <button class="btn sm ${has ? '' : 'accent'}" data-add="${p.id}" ${has ? 'disabled' : ''}>${has ? icon('checkmark') + ' Added' : icon('add') + ' Add'}</button></div>`;
      }).join('')}</div>`).join('')}`;
    $$('[data-add]', pane).forEach((b) => (b.onclick = async () => {
      const p = CATLIB.library.find((x) => x.id === b.dataset.add);
      const c = { ...JSON.parse(JSON.stringify(p)), enabled: true, core: false };
      delete c.group;
      const at = list.findIndex((x) => x.core);
      list.splice(at < 0 ? list.length - 1 : at, 0, c); // custom ones on top: they are more specific
      await commit(); library();
      toast(`“${p.name}” added — new ${p.name} files go to its own folder`, 'ok');
    }));
  }

  function editor(id) {
    const editing = id ? list.find((c) => c.id === id) : null;
    const c = editing ? JSON.parse(JSON.stringify(editing)) : { id: 'c' + Date.now().toString(36), name: '', folder: '', ext: [], icon: 'star', color: '#5b6ef5', badge: '', enabled: true, core: false };
    pane.innerHTML = `<h3>${editing ? 'Edit category' : 'New category'}</h3>
      <div class="row2" style="align-items:flex-start;gap:18px">
        <div id="pv" style="padding-top:22px"></div>
        <div class="grow">
          <div class="row2"><div class="field grow"><label>Name</label><input class="input" id="cn" value="${esc(c.name)}" placeholder="e.g. Client projects" spellcheck="false"></div>
            <div class="field" style="width:120px"><label>Badge <span style="color:var(--text-3)">(optional)</span></label><input class="input" id="cb" maxlength="5" value="${esc(c.badge || '')}" placeholder="PSD"></div></div>
          <div class="field"><label>Folder</label><div class="row2"><input class="input grow" id="cf" value="${esc(c.folder)}" placeholder="Folder name inside Downloads, or a full path" spellcheck="false"><button class="btn" id="cbr" style="min-width:0">${icon('folder_open')}</button></div></div>
        </div>
      </div>
      ${c.id === 'other' ? '' : `<div class="field"><label>File extensions</label><input class="input" id="ce" value="${esc((c.ext || []).join(', '))}" placeholder="psd, psb, ai" spellcheck="false"><span class="hint">Separate with commas. A file goes to the most specific matching category.</span></div>
      <div class="row2"><div class="field" style="width:200px"><label>Only files bigger than (MB)</label><input class="input" type="number" min="0" id="cmin" value="${c.minMB ?? ''}" placeholder="any"></div>
        <div class="field" style="width:200px"><label>Only files smaller than (MB)</label><input class="input" type="number" min="0" id="cmax" value="${c.maxMB ?? ''}" placeholder="any"></div></div>`}
      <div class="field"><label>Icon</label><div class="icon-pick">${CATLIB.icons.map((n) => `<button class="${n === c.icon ? 'on' : ''}" data-ic="${n}" title="${n.replace(/_/g, ' ')}">${icon(n)}</button>`).join('')}</div></div>
      <div class="field"><label>Color</label><div class="color-pick">${CATLIB.colors.map((x) => `<button class="${x === c.color ? 'on' : ''}" data-col="${x}" style="--sw:${x}"></button>`).join('')}</div></div>
      <div class="row2" style="margin-top:6px"><button class="btn accent" id="csave">${icon('checkmark')} ${editing ? 'Save' : 'Create category'}</button><button class="btn" id="ccancel">Cancel</button></div>`;
    const pv = () => { $('#pv', pane).innerHTML = tile({ ...c, badge: $('#cb', pane).value.trim() }); };
    pv();
    $('#cb', pane).oninput = pv;
    $$('[data-ic]', pane).forEach((b) => (b.onclick = () => { c.icon = b.dataset.ic; $$('[data-ic]', pane).forEach((x) => x.classList.toggle('on', x === b)); pv(); }));
    $$('[data-col]', pane).forEach((b) => (b.onclick = () => { c.color = b.dataset.col; $$('[data-col]', pane).forEach((x) => x.classList.toggle('on', x === b)); pv(); }));
    $('#cbr', pane).onclick = async () => { const r = await api.invoke('choose-folder', C.joinPath(S.settings.downloadRoot, $('#cf', pane).value || '')); if (r) $('#cf', pane).value = r; };
    $('#ccancel', pane).onclick = () => show('mine');
    $('#csave', pane).onclick = async () => {
      c.name = $('#cn', pane).value.trim();
      c.badge = $('#cb', pane).value.trim().toUpperCase().slice(0, 5);
      c.folder = $('#cf', pane).value.trim() || c.name;
      if (c.id !== 'other') {
        c.ext = $('#ce', pane).value.split(/[\s,;]+/).map((x) => x.replace(/^\*?\./, '').toLowerCase()).filter(Boolean);
        const mn = $('#cmin', pane).value, mx = $('#cmax', pane).value;
        c.minMB = mn === '' ? undefined : Math.max(0, +mn);
        c.maxMB = mx === '' ? undefined : Math.max(0, +mx);
      }
      if (!c.name) { $('#cn', pane).focus(); toast('Give the category a name', 'err'); return; }
      if (c.id !== 'other' && !c.ext.length) { $('#ce', pane).focus(); toast('Add at least one file extension', 'err'); return; }
      if (editing) list[list.indexOf(editing)] = c;
      else { const at = list.findIndex((x) => x.core); list.splice(at < 0 ? list.length - 1 : at, 0, c); }
      await commit();
      toast(editing ? 'Category saved' : `“${c.name}” created`, 'ok');
      show('mine');
    };
  }

  $$('[data-ctab]', d).forEach((x) => (x.onclick = () => show(x.dataset.ctab)));
  show(tab);
}

// ---------- keyboard / drop ----------
document.addEventListener('keydown', (e) => {
  if ($('#layer').children.length) return;
  const typing = /INPUT|TEXTAREA|SELECT/.test(document.activeElement.tagName);
  if (e.ctrlKey && e.key.toLowerCase() === 'n') { e.preventDefault(); addUrlDialog(); }
  if (typing) return;
  if (e.ctrlKey && e.key.toLowerCase() === 'v') { e.preventDefault(); addUrlDialog(); }
  else if (e.ctrlKey && e.key.toLowerCase() === 'a') { e.preventDefault(); visible().forEach((i) => S.sel.add(i.id)); refreshSel(); }
  else if (e.key === 'Delete') deleteDialog([...S.sel]);
  else if (e.key === 'Enter') { const i = selItems()[0]; if (i && i.status === 'completed') api.invoke('open-file', i.savePath); }
  else if (e.key === ' ') {
    e.preventDefault();
    const sel = selItems();
    if (sel.some((i) => ACTIVE.includes(i.status))) api.invoke('pause', sel.map((i) => i.id)); else api.invoke('start', sel.map((i) => i.id));
  } else if (e.key === 'Escape') { S.sel.clear(); refreshSel(); }
});
document.addEventListener('dragover', (e) => e.preventDefault());
document.addEventListener('drop', (e) => {
  e.preventDefault();
  const t = e.dataTransfer.getData('text/uri-list') || e.dataTransfer.getData('text/plain');
  const url = (t || '').split('\n').map((x) => x.trim()).find((x) => /^https?:\/\//i.test(x));
  if (url) addUrlDialog(url);
});
$('#search').addEventListener('input', (e) => { S.search = e.target.value.trim(); renderList(); });
$('.search-ic').innerHTML = icon('search');

// ---------- events from main ----------
let ticking = false;
function scheduleCmds() { if (ticking) return; ticking = true; setTimeout(() => { ticking = false; renderCommands(); renderNav(); renderStatus(); }, 250); }
api.on('items', (list) => {
  const before = new Set(S.items.keys());
  S.items = new Map(list.map((i) => [i.id, i]));
  for (const id of [...S.sel]) if (!S.items.has(id)) S.sel.delete(id);
  const structural = list.length !== before.size || list.some((i) => !before.has(i.id));
  if (structural) renderAll();
  else { list.forEach(patchRow); renderDetails(); scheduleCmds(); renderHead(); }
});
api.on('progress', ({ list, speed }) => {
  S.speed = speed;
  for (const v of list) { S.items.set(v.id, v); patchRow(v); }
  const sel = selItems();
  if (sel.length === 1 && list.some((v) => v.id === sel[0].id)) renderDetails();
  scheduleCmds();
});
api.on('queue', (r) => { S.queueRunning = r; renderCommands(); renderStatus(); if (S.view === 'queue') renderHead(); });
api.on('tools', (t) => { S.tools = t; renderStatus(); PANES._engineDraw && PANES._engineDraw(t); });
api.on('port', (p) => { S.port = p; renderStatus(); });
api.on('theme', ({ dark }) => applyTheme(dark));
api.on('accent', (c) => applyTheme(document.documentElement.classList.contains('dark'), c));
api.on('new-download', (info) => addUrlDialog(null, info));
// blue strip at the top of the list when a new version is out
let bannerDismissed = '';
function renderUpdBanner(u) {
  const el = $('#upd-banner');
  if (!el || !u) return;
  const v = u.latest && u.latest.version;
  const show = !!v && ((u.status === 'available' && bannerDismissed !== v) || u.status === 'downloading' || u.status === 'installing' || (u.status === 'error' && !!el.dataset.busy));
  if (!show) { el.hidden = true; return; }
  el.hidden = false;
  if (u.status === 'downloading' || u.status === 'installing') {
    el.dataset.busy = '1';
    el.innerHTML = `<span class="ub-ic">${icon('arrow_download')}</span><span class="ub-t"><b>${u.status === 'installing' ? 'Installing update…' : 'Downloading update…'}</b><span class="ub-v">v${esc(v)}</span></span>
      <span class="ub-bar"><i style="width:${Math.round((u.progress || 0) * 100)}%"></i></span><button class="ub-go" disabled>${Math.round((u.progress || 0) * 100)}%</button>`;
    return;
  }
  const failed = u.status === 'error';
  if (!failed) delete el.dataset.busy;
  el.innerHTML = `<span class="ub-ic">${icon('arrow_sync')}</span><span class="ub-t"><b>${failed ? 'Update failed — try again' : 'New update available'}</b><span class="ub-v">v${esc(v)}</span>${u.latest.patch ? `<span class="ub-s">· ${fmtBytes(u.latest.patch.size)}</span>` : ''}</span>
    <button class="ub-more" data-ub="notes">What’s new</button><button class="ub-go" data-ub="install">${failed ? 'Retry' : 'Update now'}</button><button class="ub-x" data-ub="x" title="Later">${icon('dismiss')}</button>`;
}
$('#upd-banner').addEventListener('click', async (e) => {
  const b = e.target.closest('[data-ub]');
  if (!b) return;
  if (b.dataset.ub === 'x') { const u = await api.invoke('update-state'); bannerDismissed = u.latest && u.latest.version; $('#upd-banner').hidden = true; }
  else if (b.dataset.ub === 'notes') optionsDialog('updates');
  else { b.disabled = true; $('#upd-banner').dataset.busy = '1'; try { await api.invoke('update-install'); } catch (err) { toast('Update failed: ' + (err.message || err), 'err'); } }
});
api.on('update-state', (u) => {
  renderUpdBanner(u);
  const had = !!S.update;
  S.update = u.status === 'available' || u.status === 'downloading' || u.status === 'installing' ? u.latest : null;
  if (had !== !!S.update) renderCommands();
  if (PANES._updDraw) PANES._updDraw(u);
});
api.on('open-updates', () => optionsDialog('updates'));

// ---------- boot ----------
(async () => {
  const st = await api.invoke('state');
  S.items = new Map(st.items.map((i) => [i.id, i]));
  S.repo = st.repo; S.supportUrl = st.supportUrl; S.update = st.update && st.update.status === 'available' ? st.update.latest : null; renderUpdBanner(st.update);
  S.settings = st.settings; C.setCategories(S.settings.categories); S.queueRunning = st.queueRunning; S.tools = st.tools; S.port = st.port; S.version = st.version;
  document.documentElement.classList.toggle('mica', !!st.win11);
  applyTheme(st.dark, st.accent);
  if (st.beta) $('.brand span').textContent += ' Beta';
  renderAll();
  if (!st.tools.ytdlp && !localStorage.getItem('odm-engine-asked')) {
    localStorage.setItem('odm-engine-asked', '1');
    setTimeout(() => {
      const d = openDialog(`<div class="dbody"><h2>Set up video downloads?</h2><p style="color:var(--text-2);margin:0">To download videos and audio from YouTube and other sites in every quality, ODM needs its free media engine (yt-dlp, FFmpeg, Deno — about 200 MB). Normal file downloads work without it.</p></div>
        <div class="dfoot"><button class="btn accent" data-ok>Install now</button><button class="btn" data-close>Later</button></div>`);
      $('[data-ok]', d).onclick = () => { d.close(); optionsDialog('engine'); api.invoke('tools-install', 'all').then(() => toast('Media engine ready', 'ok')).catch((e) => toast('Install failed: ' + e.message, 'err', 7000)); };
    }, 700);
  }
})();
