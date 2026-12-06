const B = globalThis.browser || globalThis.chrome;
const C = globalThis.chrome || B;
const I = window.ODM_ICONS || {};
const ic = (n) => `<svg viewBox="0 0 20 20" fill="currentColor">${I[n] || ''}</svg>`;
const $ = (s) => document.querySelector(s);
const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
const send = (msg) => new Promise((res) => C.runtime.sendMessage(msg, (r) => { void C.runtime.lastError; res(r || {}); }));
const key = new URLSearchParams(location.search).get('k');
let data = null, items = [], type = 'all';
const sel = new Set();

const typeOf = (u) => {
  if (u.startsWith('data:image/')) return (u.slice(11).split(/[;+]/)[0] || 'other').replace('jpeg', 'jpg');
  const m = u.split(/[?#]/)[0].toLowerCase().match(/\.(jpe?g|png|webp|gif|svg|avif|bmp|ico|tiff?)$/);
  return m ? m[1].replace('jpeg', 'jpg') : 'other';
};
const nameOf = (x) => {
  if (x.url.startsWith('data:')) return (x.alt || 'image').slice(0, 60);
  try { return decodeURIComponent(new URL(x.url).pathname.split('/').filter(Boolean).pop() || 'image'); } catch { return 'image'; }
};
function toast(t) { const el = $('#toast'); el.textContent = t; el.style.display = 'block'; clearTimeout(el._t); el._t = setTimeout(() => (el.style.display = 'none'), 2800); }

function visible() {
  const min = +$('#min').value, q = $('#q').value.trim().toLowerCase();
  return items.filter((x) => (type === 'all' || x.type === type) && (!x.loaded || Math.max(x.w, x.h) >= min) && (!q || (x.name + ' ' + (x.alt || '')).toLowerCase().includes(q)) && !x.broken);
}
function update() {
  const v = visible();
  $('#count').textContent = `${v.length} shown · ${sel.size} selected`;
  $('#dl').disabled = !sel.size;
  $('#dl').innerHTML = `${ic('arrow_download')} Download ${sel.size || ''} image${sel.size === 1 ? '' : 's'}`;
  for (const t of document.querySelectorAll('.tile')) {
    const x = items[+t.dataset.i];
    t.hidden = !v.includes(x);
    t.classList.toggle('on', sel.has(x.url));
  }
  if (!v.length && !$('.empty')) $('#grid').insertAdjacentHTML('beforeend', '<div class="empty">No images match these filters.</div>');
  else if (v.length && $('.empty')) $('.empty').remove();
}
function render() {
  const counts = {};
  for (const x of items) counts[x.type] = (counts[x.type] || 0) + 1;
  const types = ['all', ...Object.keys(counts).sort((a, b) => counts[b] - counts[a])];
  $('#types').innerHTML = types.map((t) => `<button data-t="${t}" class="${t === type ? 'on' : ''}">${t === 'all' ? 'All' : t.toUpperCase()} <span style="opacity:.6">${t === 'all' ? items.length : counts[t]}</span></button>`).join('');
  $('#grid').innerHTML = items.map((x, i) => `<div class="tile" data-i="${i}">
      <div class="im"><img loading="lazy" referrerpolicy="no-referrer" src="${esc(x.url)}" alt=""></div>
      <span class="tick">${ic('checkmark')}</span><a class="open" href="${esc(x.url)}" target="_blank" title="Open in a new tab">${ic('open')}</a>
      <span class="badge">${x.type.toUpperCase()}</span>
      <div class="info"><span title="${esc(x.name)}">${esc(x.name)}</span><span class="dim">${x.w ? x.w + '×' + x.h : ''}</span></div></div>`).join('');
  document.querySelectorAll('.tile img').forEach((im) => {
    const t = im.closest('.tile'), x = items[+t.dataset.i];
    im.onload = () => { x.w = im.naturalWidth; x.h = im.naturalHeight; x.loaded = true; t.querySelector('.dim').textContent = `${x.w}×${x.h}`; update(); };
    im.onerror = () => { x.broken = true; update(); };
  });
  update();
}

document.addEventListener('click', (e) => {
  const tb = e.target.closest('[data-t]');
  if (tb) { type = tb.dataset.t; document.querySelectorAll('[data-t]').forEach((b) => b.classList.toggle('on', b === tb)); update(); return; }
  if (e.target.closest('.open')) return;
  const t = e.target.closest('.tile');
  if (t) { const x = items[+t.dataset.i]; sel.has(x.url) ? sel.delete(x.url) : sel.add(x.url); update(); }
});
$('#min').onchange = update;
$('#q').oninput = update;
$('#all').onclick = () => { visible().forEach((x) => sel.add(x.url)); update(); };
$('#none').onclick = () => { sel.clear(); update(); };
$('#dl').onclick = async () => {
  const chosen = items.filter((x) => sel.has(x.url));
  $('#dl').disabled = true;
  const r = await send({
    type: 'download-images', pageUrl: data.url, subfolder: $('#folder').checked ? data.title : '',
    items: chosen.map((x) => ({ url: x.url, fileName: x.url.startsWith('data:') ? `${nameOf(x)}.${x.type === 'other' ? 'png' : x.type}` : undefined })),
  });
  $('#dl').disabled = false;
  if (r.error) toast(r.offline ? 'Omni Download Manager isn’t running — open it and try again.' : r.error);
  else { toast(`Sent ${r.count} image${r.count === 1 ? '' : 's'} to ODM`); sel.clear(); update(); }
};

(async () => {
  data = await send({ type: 'get-extract', key });
  if (!data) { $('#grid').innerHTML = '<div class="empty">This list has expired. Open Extract images again from the ODM button.</div>'; return; }
  let host = '';
  try { host = new URL(data.url).hostname; } catch {}
  document.title = `Images — ${data.title || host}`;
  $('#title').textContent = data.title || host;
  $('#sub').textContent = `${host} · ${data.images.length} images found`;
  $('#folderLbl').textContent = `Save in a folder named “${(data.title || host).slice(0, 40)}”`;
  items = data.images.map((x) => ({ ...x, type: typeOf(x.url), name: '' }));
  items.forEach((x) => (x.name = nameOf(x)));
  render();
})();
