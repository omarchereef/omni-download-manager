'use strict';
(async () => {
  const api = window.odm, C = window.ODMC, $ = (s) => document.querySelector(s);
  const id = new URLSearchParams(location.search).get('id');
  const W = 560, H_SMALL = 286, H_BIG = 520;
  const ACTIVE = ['downloading', 'connecting', 'merging'];
  let item = null, details = false, mode = '';

  const r = await api.invoke('progress-get', id);
  C.applyTheme(r.dark, r.accent, r.win11);
  api.on('theme', ({ dark }) => C.applyTheme(dark));
  item = r.item;
  if (!item) { api.invoke('win-close'); return; }

  function statusText(i) {
    return { downloading: 'Receiving data…', connecting: 'Connecting…', merging: 'Merging video and audio…', queued: 'Waiting in queue', paused: 'Paused', error: 'Error: ' + (i.error || 'failed'), completed: 'Completed' }[i.status] || i.status;
  }

  function renderDone(i) {
    mode = 'done';
    $('#bar').textContent = `Download complete — ${i.fileName}`;
    document.title = 'Download complete';
    $('#body').innerHTML = `<div class="done"><div class="ok-ic">${icon('checkmark_circle_f')}</div><b title="${C.esc(i.fileName)}">${C.esc(i.fileName)}</b>
      <small title="${C.esc(i.savePath)}">${C.esc(i.savePath)}</small><small>${C.fmtBytes(i.size)} · finished ${C.fmtDate(i.completedAt)}</small></div>`;
    $('#foot').innerHTML = `<button class="btn left ghost" data-a="folder">${icon('folder_open')} Open folder</button>
      <button class="btn accent" data-a="open">${icon('open')} Open</button><button class="btn" data-a="close">Close</button>`;
    api.invoke('win-size', W, H_SMALL);
  }

  function renderLive(i) {
    if (mode !== 'live') {
      mode = 'live';
      $('#body').innerHTML = `
        <div class="ptitle">${C.fileIcon(i)}<div style="min-width:0;flex:1"><b id="fn"></b><small id="url"></small></div></div>
        <div class="bigbar" id="bb"><i></i></div>
        <div class="pct"><b id="pc"></b><span id="st"></span></div>
        <div class="pkv">
          <div><small>Downloaded</small><span id="k-dl"></span></div>
          <div><small>File size</small><span id="k-sz"></span></div>
          <div><small>Transfer rate</small><span id="k-sp"></span></div>
          <div><small>Time left</small><span id="k-eta"></span></div>
        </div>
        <div class="pdetails" id="det" hidden>
          <div class="row2" style="justify-content:space-between;font-size:12px;color:var(--text-2)"><span>Start positions and progress by connection</span><span id="resume"></span></div>
          <div class="segbar" id="seg" style="margin:8px 0 4px"></div>
          <div class="conn-wrap"><table class="conn"><thead><tr><th>N.</th><th>Downloaded</th><th>Info</th></tr></thead><tbody id="tb"></tbody></table></div>
        </div>`;
      $('#foot').innerHTML = `<button class="btn left ghost" data-a="details"></button>
        <button class="btn" data-a="toggle" id="tg"></button><button class="btn" data-a="cancel">Cancel</button>`;
    }
    const p = C.pct(i);
    const known = i.size > 0;
    $('#fn').textContent = i.fileName; $('#fn').title = i.savePath;
    $('#url').textContent = i.url; $('#url').title = i.url;
    $('#bar').textContent = `${known ? p.toFixed(0) + '% ' : ''}${i.fileName}`;
    document.title = `${known ? p.toFixed(0) + '% ' : ''}${i.fileName}`;
    const bb = $('#bb');
    bb.className = 'bigbar' + (i.status === 'paused' || i.status === 'queued' ? ' paused' : i.status === 'error' ? ' error' : (!known || i.status === 'connecting' || i.status === 'merging') && ACTIVE.includes(i.status) ? ' indet' : '');
    bb.firstElementChild.style.width = p + '%';
    $('#pc').textContent = known ? p.toFixed(1) + '%' : C.fmtBytes(i.downloaded);
    $('#st').textContent = statusText(i);
    $('#k-dl').textContent = C.fmtBytes(i.downloaded);
    $('#k-sz').textContent = known ? C.fmtBytes(i.size) : 'Unknown';
    $('#k-sp').textContent = ACTIVE.includes(i.status) ? (C.fmtSpeed(i.speed) || '0 B/s') : '—';
    $('#k-eta').textContent = i.status === 'downloading' ? (C.fmtEta(i.eta) || 'Calculating…') : '—';
    $('#tg').innerHTML = ACTIVE.includes(i.status) || i.status === 'queued' ? `${icon('pause')} Pause` : `${icon('play')} ${i.status === 'error' ? 'Retry' : 'Resume'}`;
    $('[data-a="details"]').innerHTML = `${icon('chevron_down')} ${details ? 'Hide details' : 'Show details'}`;
    $('#det').hidden = !details;
    if (details) {
      $('#resume').textContent = i.kind === 'media' ? 'Media engine (yt-dlp)' : i.resumable ? 'Resume supported' : 'Resume not supported';
      const segs = i.segments || [];
      $('#seg').innerHTML = segs.length ? segs.map(([s, q, e, live]) => `<i class="${live ? 'live' : ''}" style="left:${s * 100}%;width:${Math.max(0, (q - s) * 100)}%"></i><u style="left:${s * 100}%"></u>`).join('')
        : `<i class="live" style="left:0;width:${p}%"></i>`;
      $('#tb').innerHTML = segs.length ? segs.map(([s, q, e, live], n) => {
        const got = (q - s) * i.size, total = (e - s) * i.size;
        const info = q >= e - 1e-9 ? 'Completed' : live ? 'Receiving data…' : ACTIVE.includes(i.status) ? 'Waiting' : 'Paused';
        return `<tr><td>${n + 1}</td><td>${C.fmtBytes(got)} / ${C.fmtBytes(total)}</td><td>${info}</td></tr>`;
      }).join('') : `<tr><td>1</td><td>${C.fmtBytes(i.downloaded)}</td><td>${i.kind === 'media' ? 'Handled by the media engine' : 'Single connection'}</td></tr>`;
    }
  }

  function render() {
    if (!item) return;
    if (item.status === 'completed') { if (mode !== 'done') renderDone(item); }
    else renderLive(item);
  }

  document.addEventListener('click', (e) => {
    const b = e.target.closest('[data-a]');
    if (!b) return;
    const a = b.dataset.a;
    if (a === 'details') { details = !details; api.invoke('win-size', W, details ? H_BIG : H_SMALL); render(); }
    if (a === 'toggle') api.invoke(ACTIVE.includes(item.status) || item.status === 'queued' ? 'pause' : 'start', [id]);
    if (a === 'cancel') { if (ACTIVE.includes(item.status)) api.invoke('pause', [id]); api.invoke('win-close'); }
    if (a === 'open') { api.invoke('open-file', item.savePath); api.invoke('win-close'); }
    if (a === 'folder') { api.invoke('show-in-folder', item.savePath); api.invoke('win-close'); }
    if (a === 'close') api.invoke('win-close');
  });
  document.addEventListener('keydown', (e) => { if (e.key === 'Escape') api.invoke('win-close'); });

  api.on('progress', ({ list }) => { const v = list.find((x) => x.id === id); if (v) { item = v; render(); } });
  api.on('items', (list) => {
    const v = list.find((x) => x.id === id);
    if (!v) { api.invoke('win-close'); return; }
    item = v; render();
  });
  render();
})();
