// ODM extension — in-page UI: video/audio download button, image icon, 3D-model dock.
(() => {
  if (window.__odmLoaded) return;
  window.__odmLoaded = true;
  const B = globalThis.browser || globalThis.chrome;
  const I = window.ODM_ICONS || {};
  const ic = (n, s = 16) => `<svg width="${s}" height="${s}" viewBox="0 0 20 20" fill="currentColor" aria-hidden="true">${I[n] || ''}</svg>`;
  const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
  const TOP = window === window.top;
  const safeDecode = (v) => { try { return decodeURIComponent(v); } catch { return v; } };
  // After the extension is updated/reloaded, scripts already in open tabs lose their connection
  // ("Extension context invalidated"). Detect it and ask for a page refresh instead of failing.
  const INVALID = { error: 'ODM was updated — refresh this page (F5) to use it again.', invalidated: true };
  const alive = () => { try { return !!(globalThis.chrome || B).runtime?.id; } catch { return false; } };
  const send = (msg) => new Promise((res) => {
    if (!alive()) return res(INVALID);
    try {
      (globalThis.chrome || B).runtime.sendMessage(msg, (r) => {
        const err = (globalThis.chrome || B).runtime.lastError;
        if (err && /context invalidated|receiving end/i.test(err.message || '')) return res(INVALID);
        res(r || { error: 'No answer from the extension' });
      });
    } catch (e) { res(/context invalidated/i.test(e.message) ? INVALID : { error: e.message }); }
  });

  let S = { enabled: true, video: true, audio: true, images: true, models: true, disabledSites: [] };
  const host = (() => { try { return (location.ancestorOrigins && location.ancestorOrigins.length) ? new URL(location.ancestorOrigins[location.ancestorOrigins.length - 1]).hostname : location.hostname; } catch { return location.hostname; } })();
  const on = (k) => S.enabled && S[k] && !S.disabledSites.includes(host);
  // "show on page" (eye in the popup): hides the buttons/bubble only; detection keeps working
  const show = (k) => on(k) && S['show_' + k] !== false;
  B.storage.local.get('settings').then((r) => { S = { ...S, ...(r.settings || {}) }; refresh(); });
  B.storage.onChanged.addListener((ch, a) => { if (a === 'local' && ch.settings) { S = { ...S, ...ch.settings.newValue }; refresh(); } });

  function fmtBytes(n) {
    if (!(n > 0)) return '';
    const u = ['B', 'KB', 'MB', 'GB']; let i = 0;
    while (n >= 1024 && i < 3) { n /= 1024; i++; }
    return `${n >= 100 || !i ? Math.round(n) : n.toFixed(1)} ${u[i]}`;
  }

  // ---------- shadow root ----------
  const rootEl = document.createElement('odm-root');
  rootEl.style.cssText = 'all:initial;position:fixed;inset:0;pointer-events:none;z-index:2147483647;';
  const shadow = rootEl.attachShadow({ mode: 'closed' });
  shadow.innerHTML = `<style>
    :host { all: initial; }
    * { box-sizing: border-box; font-family: "Segoe UI Variable Text", "Segoe UI", system-ui, -apple-system, sans-serif; }
    .layer { position: fixed; inset: 0; pointer-events: none; }
    .grab {
      position: fixed; pointer-events: auto; display: flex; align-items: center; gap: 6px; height: 28px; padding: 0 4px 0 6px;
      border-radius: 14px; cursor: pointer; color: #fff; font-size: 12px; font-weight: 600; white-space: nowrap; letter-spacing: .1px;
      background: rgba(30, 30, 38, .5); backdrop-filter: blur(16px) saturate(1.8); -webkit-backdrop-filter: blur(16px) saturate(1.8);
      border: 1px solid rgba(255,255,255,.22); box-shadow: 0 1px 2px rgba(0,0,0,.12);
      text-shadow: 0 1px 2px rgba(0,0,0,.35); transition: background .18s, border-color .18s, opacity .25s, box-shadow .18s;
    }
    .grab .lbl { padding: 0 2px; }
    .grab:hover { background: linear-gradient(135deg, #2E9BFF 0%, #3D5BF5 55%, #6A2EE8 100%); border-color: rgba(255,255,255,.35); box-shadow: 0 3px 10px rgba(40,30,140,.28); text-shadow: none; }
    .grab.dim { opacity: .82; }
    .grab:hover { opacity: 1 !important; }
    .grab .logo { width: 18px; height: 18px; border-radius: 50%; background: rgba(255,255,255,.18); display: grid; place-items: center; }
    .grab .hide { width: 20px; height: 20px; border-radius: 10px; display: grid; place-items: center; color: rgba(255,255,255,.75); margin-left: 2px; }
    .grab .hide:hover { background: rgba(255,255,255,.2); color: #fff; }
    .grab.small { height: 26px; font-size: 11.5px; }
    .grab .cam { width: 22px; height: 22px; border-radius: 11px; display: grid; place-items: center; margin-right: 1px; }
    .grab .cam:hover { background: rgba(255,255,255,.22); }
    .grab .vsep { width: 1px; height: 14px; background: rgba(255,255,255,.3); margin: 0 3px 0 1px; }
    .flash { position: fixed; pointer-events: none; background: #fff; opacity: .75; animation: flash .35s ease-out forwards; border-radius: 4px; }
    @keyframes flash { to { opacity: 0; } }
    .clip { border-top: 1px solid rgba(255,255,255,.08); padding: 8px 12px 10px; }
    .clip-t { display: flex; align-items: center; gap: 8px; font-size: 13px; cursor: pointer; color: rgba(255,255,255,.9); }
    .clip-t input, .clip-p input { accent-color: #4cc2ff; width: 15px; height: 15px; margin: 0; }
    .clip-ui { margin-top: 10px; }
    .tl { position: relative; height: 30px; border-radius: 6px; background: rgba(255,255,255,.08); cursor: pointer; touch-action: none; }
    .tl-sel { position: absolute; top: 0; bottom: 0; background: rgba(76,194,255,.28); border-top: 2px solid #4cc2ff; border-bottom: 2px solid #4cc2ff; }
    .tl-play { position: absolute; top: -3px; bottom: -3px; width: 2px; background: #fff; border-radius: 1px; box-shadow: 0 0 4px rgba(0,0,0,.6); pointer-events: none; }
    .h { position: absolute; top: -4px; bottom: -4px; width: 12px; margin-left: -6px; border-radius: 4px; background: #4cc2ff; cursor: ew-resize; box-shadow: 0 1px 4px rgba(0,0,0,.4); }
    .h::after { content: ""; position: absolute; left: 5px; top: 9px; bottom: 9px; width: 2px; background: rgba(0,0,0,.45); border-radius: 1px; }
    .tl-row { display: flex; align-items: center; gap: 4px; margin-top: 10px; font-size: 12px; }
    .tm { width: 62px; min-width: 0; height: 28px; border-radius: 5px; border: 1px solid rgba(255,255,255,.14); background: rgba(0,0,0,.25); color: #fff; font: 11.5px/1 "Cascadia Code", Consolas, monospace; text-align: center; outline: none; }
    .tm:focus { border-color: #4cc2ff; }
    .now { height: 28px; padding: 0 6px; border-radius: 5px; background: rgba(255,255,255,.08); color: rgba(255,255,255,.85); display: grid; place-items: center; cursor: pointer; font-size: 11px; white-space: nowrap; }
    .now:hover { background: rgba(255,255,255,.16); }
    .len { flex: 1; text-align: center; color: #7fd4ff; font-weight: 600; }
    .clip-p { display: flex; align-items: center; gap: 8px; margin-top: 8px; font-size: 12px; color: rgba(255,255,255,.65); cursor: pointer; }
    .panel {
      position: fixed; pointer-events: auto; width: 330px; max-height: 420px; display: flex; flex-direction: column; color: #fff;
      background: rgba(32, 32, 36, .94); backdrop-filter: blur(24px) saturate(1.4); border: 1px solid rgba(255,255,255,.1);
      border-radius: 10px; box-shadow: 0 18px 48px rgba(0,0,0,.45); overflow: hidden; animation: pin .16s cubic-bezier(.1,.9,.2,1);
    }
    @keyframes pin { from { transform: translateY(-6px); opacity: 0; } }
    .ph { display: flex; gap: 10px; align-items: center; padding: 12px 12px 10px; border-bottom: 1px solid rgba(255,255,255,.08); }
    .ph img { width: 64px; height: 36px; border-radius: 5px; object-fit: cover; background: #111; flex: none; }
    .ph .tt { flex: 1; min-width: 0; font-size: 13px; font-weight: 600; line-height: 17px; display: -webkit-box; -webkit-line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
    .x { width: 28px; height: 28px; border-radius: 5px; display: grid; place-items: center; cursor: pointer; color: rgba(255,255,255,.7); flex: none; }
    .x:hover { background: rgba(255,255,255,.08); color: #fff; }
    .pb { overflow-y: auto; padding: 6px; }
    .sec { font-size: 11px; font-weight: 600; letter-spacing: .4px; text-transform: uppercase; color: rgba(255,255,255,.5); padding: 8px 8px 4px; }
    .f { display: flex; align-items: center; gap: 10px; height: 40px; padding: 0 8px; border-radius: 6px; cursor: pointer; font-size: 13px; }
    .f:hover { background: rgba(255,255,255,.07); }
    .f .q { font-weight: 600; min-width: 64px; }
    .f .tag { font-size: 10px; font-weight: 700; padding: 1px 5px; border-radius: 4px; background: rgba(76,194,255,.18); color: #7fd4ff; }
    .f .ext { color: rgba(255,255,255,.55); font-size: 12px; flex: 1; }
    .f .sz { color: rgba(255,255,255,.75); font-size: 12px; }
    .f .dl { width: 28px; height: 28px; border-radius: 14px; display: grid; place-items: center; background: rgba(255,255,255,.08); color: #7fd4ff; }
    .f:hover .dl { background: #4cc2ff; color: #000; }
    .f.sent .dl { background: #6ccb5f; color: #000; }
    .msg { padding: 16px; font-size: 13px; color: rgba(255,255,255,.8); line-height: 19px; display: flex; gap: 10px; align-items: flex-start; }
    .msg .btn { margin-top: 10px; display: inline-flex; height: 30px; align-items: center; padding: 0 12px; border-radius: 5px; background: #4cc2ff; color: #000; font-weight: 600; cursor: pointer; }
    .spin { width: 18px; height: 18px; border-radius: 50%; border: 2px solid rgba(255,255,255,.15); border-top-color: #4cc2ff; animation: sp .8s linear infinite; flex: none; }
    @keyframes sp { to { transform: rotate(360deg); } }
    .pf { padding: 8px 12px; border-top: 1px solid rgba(255,255,255,.08); font-size: 11px; color: rgba(255,255,255,.45); display: flex; align-items: center; gap: 6px; }
    .img-btn {
      position: fixed; pointer-events: auto; width: 30px; height: 30px; border-radius: 15px; display: grid; place-items: center; cursor: pointer; color: #fff;
      background: rgba(30, 30, 38, .42); backdrop-filter: blur(14px) saturate(1.7); -webkit-backdrop-filter: blur(14px) saturate(1.7);
      border: 1px solid rgba(255,255,255,.3); box-shadow: 0 1px 2px rgba(0,0,0,.12);
      transition: transform .12s, opacity .15s, background .15s; opacity: 0; transform: scale(.85);
    }
    .img-btn.show { opacity: 1; transform: scale(1); }
    .img-btn:hover { background: linear-gradient(135deg, #2E9BFF, #6A2EE8); border-color: rgba(255,255,255,.4); transform: scale(1.06); }
    .img-btn.done { background: #2ea271; }
    .voice-btn {
      position: fixed; pointer-events: auto; width: 28px; height: 28px; border-radius: 14px; display: grid; place-items: center; cursor: pointer; color: currentColor;
      background: rgba(127,127,140,.16); backdrop-filter: blur(10px); -webkit-backdrop-filter: blur(10px); border: 1px solid rgba(127,127,140,.28);
      transition: background .15s, color .15s, transform .12s;
    }
    .voice-btn svg { color: #8a8a96; }
    .voice-btn:hover { background: linear-gradient(135deg, #2E9BFF, #6A2EE8); border-color: transparent; transform: scale(1.06); }
    .voice-btn:hover svg { color: #fff; }
    .voice-btn.done { background: #2ea271; border-color: transparent; } .voice-btn.done svg { color: #fff; }
    .dock { position: fixed; right: 22px; bottom: 22px; pointer-events: auto; display: flex; flex-direction: column; align-items: flex-end; gap: 10px; }
    .orb {
      width: 52px; height: 52px; border-radius: 26px; display: grid; place-items: center; cursor: pointer; color: #fff; position: relative;
      background: linear-gradient(135deg, #2E9BFF 0%, #3D5BF5 55%, #6A2EE8 100%); border: 1px solid rgba(255,255,255,.3);
      box-shadow: 0 10px 26px rgba(30,20,110,.5), inset 0 1px 0 rgba(255,255,255,.3); animation: orbin .35s cubic-bezier(.2,1.4,.4,1);
    }
    @keyframes orbin { from { transform: scale(.3); opacity: 0; } }
    .orb:hover { transform: scale(1.06); }
    .orb .n { position: absolute; top: -4px; right: -4px; min-width: 20px; height: 20px; padding: 0 5px; border-radius: 10px; background: #fff; color: #3D5BF5; font-size: 11px; font-weight: 700; display: grid; place-items: center; box-shadow: 0 2px 6px rgba(0,0,0,.25); }
    .orb .dx { position: absolute; top: -4px; left: -4px; width: 20px; height: 20px; border-radius: 10px; display: grid; place-items: center;
      background: rgba(32,32,38,.92); color: #fff; border: 1px solid rgba(255,255,255,.25); box-shadow: 0 2px 6px rgba(0,0,0,.3);
      opacity: 0; transform: scale(.6); transition: opacity .15s, transform .15s; }
    .orb:hover .dx { opacity: 1; transform: scale(1); }
    .orb .dx:hover { background: #c42b1c; border-color: transparent; }
    .dock .panel { position: static; width: 340px; }
    .panel .pb::-webkit-scrollbar { width: 6px; } .panel .pb::-webkit-scrollbar-track { background: transparent; }
    .panel .pb::-webkit-scrollbar-thumb { background: rgba(255,255,255,.18); border-radius: 3px; }
    .panel .pb::-webkit-scrollbar-thumb:hover { background: rgba(255,255,255,.32); }
    .panel .pb { scrollbar-width: thin; scrollbar-color: rgba(255,255,255,.2) transparent; }
    .toast { position: fixed; left: 50%; bottom: 28px; transform: translateX(-50%); pointer-events: none; background: rgba(32,32,36,.95); color: #fff; font-size: 13px; padding: 10px 16px; border-radius: 8px; box-shadow: 0 10px 30px rgba(0,0,0,.4); display: flex; gap: 8px; align-items: center; animation: pin .2s; }
    .toast svg { color: #6ccb5f; }
  </style><div class="layer" id="L"></div>`;
  const L = shadow.getElementById('L');
  // clicks on ODM's own widgets: close the quality panel unless the click was inside it / on its button
  L.addEventListener('mousedown', (e) => {
    const path = e.composedPath();
    if (openPanel && !path.includes(openPanel.node) && !path.some((n) => n.classList && n.classList.contains('grab'))) closePanel();
  });
  const mount = () => {
    const fs = document.fullscreenElement;
    const parent = fs && fs.tagName !== 'VIDEO' && fs.tagName !== 'IFRAME' ? fs : document.documentElement;
    if (rootEl.parentNode !== parent) parent.appendChild(rootEl);
  };
  document.addEventListener('fullscreenchange', mount);

  function toast(text) {
    const t = document.createElement('div');
    t.className = 'toast';
    t.innerHTML = `${ic('checkmark_circle_f')}<span>${esc(text)}</span>`;
    L.appendChild(t);
    setTimeout(() => t.remove(), 2400);
  }

  // ---------- video / audio buttons ----------
  const tracked = new Map(); // element → { btn, kind, hoverT, panel }
  let mouse = { x: -1, y: -1 };
  let openPanel = null;

  function qualifies(el) {
    if (!el.isConnected) return false;
    const r = el.getBoundingClientRect();
    if (el.tagName === 'VIDEO') {
      if (!show('video')) return false;
      if (r.width < 200 || r.height < 110) return false;
      if (el.duration && isFinite(el.duration) && el.duration < 5) return false;
      // GIF-like hover previews: small, muted, looping and very short
      if (el.muted && el.loop && !el.controls && el.duration && el.duration < 8 && r.width < 420) return false;
      if (!el.currentSrc && !el.src && !el.querySelector('source') && el.readyState === 0) return false;
      return true;
    }
    if (!show('audio')) return false;
    return r.width >= 120 && r.height >= 20;
  }
  const fsActive = () => !!document.fullscreenElement;
  const visibleRect = (r) => r.bottom > 0 && r.right > 0 && r.top < innerHeight && r.left < innerWidth && r.width > 0;

  function track(el) {
    if (tracked.has(el)) return;
    const kind = el.tagName === 'VIDEO' ? 'video' : 'audio';
    const btn = document.createElement('div');
    btn.className = 'grab' + (kind === 'audio' ? ' small' : '');
    btn.innerHTML = `${kind === 'video' ? `<span class="cam" title="Screenshot of this frame">${ic('camera', 14)}</span><span class="vsep"></span>` : ''}<span class="logo">${ic('arrow_download_f', 13)}</span><span class="lbl">${kind === 'audio' ? 'Download audio' : 'Download this video'}</span><span class="hide" title="Hide for this video">${ic('dismiss', 12)}</span>`;
    btn.style.display = 'none';
    const st = { btn, kind, seen: 0, played: !el.paused };
    btn.addEventListener('click', (e) => {
      e.stopPropagation(); e.preventDefault();
      const path = e.composedPath();
      if (path.some((n) => n.classList && n.classList.contains('hide'))) { st.hidden = true; st.btn.style.display = 'none'; if (openPanel && openPanel.el === el) closePanel(); return; }
      if (path.some((n) => n.classList && n.classList.contains('cam'))) { takeShot(el); return; }
      togglePanel(el, st);
    });
    btn.addEventListener('mousedown', (e) => e.stopPropagation());
    el.addEventListener('play', () => { st.played = true; st.seen = Date.now(); prefetch(el, st); });
    L.appendChild(btn);
    tracked.set(el, st);
    if (!el.paused) prefetch(el, st);
  }

  function position() {
    for (const [el, st] of tracked) {
      if (!el.isConnected) { st.btn.remove(); tracked.delete(el); if (openPanel && openPanel.el === el) closePanel(); continue; }
      const ok = qualifies(el);
      const r = el.getBoundingClientRect();
      if (!ok || !visibleRect(r)) { st.btn.style.display = 'none'; continue; }
      const hover = mouse.x >= r.left && mouse.x <= r.right && mouse.y >= r.top && mouse.y <= r.bottom;
      if (hover) st.seen = Date.now();
      const show = !st.hidden && (st.played || hover || (openPanel && openPanel.el === el));
      if (!show) { st.btn.style.display = 'none'; continue; }
      st.btn.style.display = 'flex';
      const bw = st.btn.offsetWidth || 150, bh = st.btn.offsetHeight || 28;
      // like IDM: sit just above the video's top-right corner; go inside the corner only when there's no room
      let top = r.top - bh - 4;
      if (top < 4 || fsActive()) top = r.top + 8;
      top = Math.min(innerHeight - bh - 4, top);
      const left = Math.max(4, Math.min(innerWidth - bw - 4, r.right - bw));
      st.btn.style.top = top + 'px';
      st.btn.style.left = left + 'px';
      st.btn.classList.toggle('dim', !hover && Date.now() - st.seen > 4000 && !(openPanel && openPanel.el === el));
      if (openPanel && openPanel.el === el) placePanel(st.btn);
    }
  }

  function scan() {
    if (!show('video') && !show('audio')) return;
    document.querySelectorAll('video, audio').forEach((el) => track(el));
    // shadow roots of common players (one level)
    document.querySelectorAll('*').length < 6000 && document.querySelectorAll('[id],[class]').forEach((n) => {
      if (n.shadowRoot) n.shadowRoot.querySelectorAll('video, audio').forEach((el) => track(el));
    });
  }

  // In feeds the page URL is the feed, not the video. Find the post link next to the video.
  const POST_RE = [
    /instagram\.com\/(?:[\w.]+\/)?(p|reel|reels|tv)\/[\w-]+/i,
    /facebook\.com\/(?:[^/]+\/videos\/|watch\/?\?v=|reel\/|share\/[vr]\/|[^/]+\/posts\/|story\.php)/i,
    /fb\.watch\/\w+/i,
    /tiktok\.com\/@[\w.-]+\/video\/\d+/i,
    /(twitter|x)\.com\/[\w]+\/status\/\d+/i,
    /youtube\.com\/(watch\?v=|shorts\/)/i,
  ];
  const isPost = (u) => POST_RE.some((re) => re.test(u || ''));
  function postUrlFor(el) {
    if (isPost(location.href)) return location.href;
    let n = el;
    for (let depth = 0; n && depth < 30; depth++, n = n.parentElement || (n.getRootNode && n.getRootNode().host)) {
      if (!n.querySelectorAll) continue;
      for (const a of n.querySelectorAll('a[href]')) {
        const h = a.href;
        if (isPost(h) && !/\/(liked_by|comments)\//.test(h)) return h.split('#')[0];
      }
    }
    return location.href;
  }

  const cache = new Map();
  function probeFor(el, st) {
    const src = el.currentSrc || el.src || '';
    const pageUrl = postUrlFor(el);
    st.pageUrl = pageUrl;
    const key = pageUrl + '|' + (src.startsWith('blob:') ? '' : src);
    if (!cache.has(key)) {
      const p = send({ type: 'probe', pageUrl, srcUrl: /^https?:/.test(src) ? src : '', title: document.title, mediaKind: st.kind });
      cache.set(key, p);
      p.then((r) => { if (r && r.error) cache.delete(key); });
    }
    return cache.get(key);
  }
  const prefetch = (el, st) => { if (on(st.kind)) setTimeout(() => probeFor(el, st), 400); };

  function placePanel(btn) {
    if (!openPanel) return;
    const b = btn.getBoundingClientRect();
    const p = openPanel.node;
    const h = p.offsetHeight || 300;
    let top = b.bottom + 8;
    if (top + h > innerHeight - 8) top = Math.max(8, b.top - h - 8);
    p.style.top = top + 'px';
    p.style.left = Math.max(8, Math.min(innerWidth - 338, b.right - 330)) + 'px';
  }
  function closePanel() { if (openPanel) { openPanel.node.remove(); openPanel = null; } }

  async function togglePanel(el, st) {
    if (openPanel && openPanel.el === el) return closePanel();
    closePanel();
    const node = document.createElement('div');
    node.className = 'panel';
    node.addEventListener('mousedown', (e) => e.stopPropagation());
    L.appendChild(node);
    openPanel = { el, node };
    const head = (title, thumb) => `<div class="ph">${thumb ? `<img src="${esc(thumb)}" referrerpolicy="no-referrer">` : ''}<div class="tt">${esc(title || document.title)}</div><div class="x" data-x>${ic('dismiss')}</div></div>`;
    node.innerHTML = head(document.title) + `<div class="msg"><div class="spin"></div><div>Finding every quality…</div></div>`;
    node.querySelector('[data-x]').onclick = closePanel;
    placePanel(st.btn);
    const r = await probeFor(el, st);
    if (!openPanel || openPanel.node !== node) return;
    if (!r || r.error) {
      const offline = r && r.offline, inv = r && r.invalidated;
      node.innerHTML = head(document.title) + `<div class="msg">${ic(offline ? 'plug_disconnected' : 'warning', 20)}<div>${offline ? 'Omni Download Manager isn’t running.' : esc((r && r.error) || 'Nothing found')}<br>
        ${inv ? `<span class="btn" data-reload>Refresh page</span>` : offline || (r && r.engineMissing) ? `<span class="btn" data-open>Open ODM</span>` : ''}</div></div>`;
      const rl = node.querySelector('[data-reload]');
      if (rl) rl.onclick = () => location.reload();
      node.querySelector('[data-x]').onclick = closePanel;
      const o = node.querySelector('[data-open]');
      if (o) o.onclick = () => { send({ type: 'open-app' }); closePanel(); };
      cache.clear();
      return;
    }
    const fm = r.formats.filter((f) => st.kind === 'audio' ? f.kind === 'audio' : true);
    const vids = fm.filter((f) => f.kind === 'video'), auds = fm.filter((f) => f.kind === 'audio');
    const row = (f, i) => `<div class="f" data-i="${i}">${ic(f.kind === 'audio' ? 'music_note_2' : 'video')}<span class="q">${esc(f.label)}</span>${f.tag ? `<span class="tag">${esc(f.tag)}</span>` : ''}
      <span class="ext">${esc((f.ext || '').toUpperCase())}</span><span class="sz">${f.size ? (f.approx ? '≈' : '') + fmtBytes(f.size) : ''}</span><span class="dl">${ic('arrow_download')}</span></div>`;
    const all = [...vids, ...auds];
    const D = r.duration || (isFinite(el.duration) ? el.duration : 0);
    node.innerHTML = head(r.title, r.thumbnail) + `<div class="pb">
      ${vids.length ? `<div class="sec">Video</div>${vids.map((f) => row(f, all.indexOf(f))).join('')}` : ''}
      ${auds.length ? `<div class="sec">Audio</div>${auds.map((f) => row(f, all.indexOf(f))).join('')}` : ''}
      ${!all.length ? '<div class="msg">No matching formats.</div>' : ''}
      </div>
      ${D > 2 ? `<div class="clip"><label class="clip-t"><input type="checkbox" data-clip> ${ic('cut', 14)} Download only a part</label>
        <div class="clip-ui" hidden>
          <div class="tl" data-tl><div class="tl-sel"></div><div class="tl-play"></div><div class="h" data-h="s" title="Start"></div><div class="h" data-h="e" title="End"></div></div>
          <div class="tl-row"><input class="tm" data-tm="s" spellcheck="false"><span class="now" data-now="s" title="Start at the current frame">⟵ now</span>
            <span class="len"></span><span class="now" data-now="e" title="End at the current frame">now ⟶</span><input class="tm" data-tm="e" spellcheck="false"></div>
          <label class="clip-p" title="Without re-encoding the clip is ready faster, but it starts between keyframes, so the first seconds can look blocky."><input type="checkbox" data-fast> Fast cut — no re-encoding (first seconds may look blocky)</label>
        </div></div>` : ''}
      <div class="pf">${ic('arrow_download', 12)} Omni Download Manager</div>`;
    node.querySelector('[data-x]').onclick = closePanel;
    // ----- part of the video: timeline with two handles -----
    const clip = { on: false, s: 0, e: D };
    const cb = node.querySelector('[data-clip]');
    if (cb) {
      const ui = node.querySelector('.clip-ui'), tl = node.querySelector('[data-tl]');
      const pct = (t) => (Math.max(0, Math.min(D, t)) / D) * 100;
      const sizes = () => node.querySelectorAll('[data-i]').forEach((rowEl) => {
        const f = all[+rowEl.dataset.i];
        const k = clip.on ? (clip.e - clip.s) / D : 1;
        rowEl.querySelector('.sz').textContent = f.size ? '≈' + fmtBytes(f.size * k) : '';
      });
      const draw = () => {
        tl.querySelector('.tl-sel').style.cssText = `left:${pct(clip.s)}%;width:${pct(clip.e) - pct(clip.s)}%`;
        tl.querySelector('[data-h="s"]').style.left = pct(clip.s) + '%';
        tl.querySelector('[data-h="e"]').style.left = pct(clip.e) + '%';
        tl.querySelector('.tl-play').style.left = pct(el.currentTime) + '%';
        if (document.activeElement !== node.querySelector('[data-tm="s"]')) node.querySelector('[data-tm="s"]').value = clock(clip.s);
        if (document.activeElement !== node.querySelector('[data-tm="e"]')) node.querySelector('[data-tm="e"]').value = clock(clip.e);
        node.querySelector('.len').textContent = clock(clip.e - clip.s);
        sizes();
      };
      const set = (which, t) => {
        t = Math.max(0, Math.min(D, t));
        if (which === 's') clip.s = Math.min(t, clip.e - 1); else clip.e = Math.max(t, clip.s + 1);
        draw();
      };
      cb.onchange = () => {
        clip.on = cb.checked; ui.hidden = !cb.checked;
        if (clip.on && clip.s === 0 && clip.e === D && el.currentTime > 0) { clip.s = Math.max(0, el.currentTime); clip.e = Math.min(D, clip.s + Math.min(60, D - clip.s)); if (clip.e - clip.s < 1) { clip.s = 0; clip.e = D; } }
        draw(); placePanel(st.btn);
      };
      let drag = null;
      tl.addEventListener('pointerdown', (e) => {
        const r = tl.getBoundingClientRect();
        const t = ((e.clientX - r.left) / r.width) * D;
        drag = e.target.dataset.h || (Math.abs(t - clip.s) < Math.abs(t - clip.e) ? 's' : 'e');
        tl.setPointerCapture(e.pointerId);
        set(drag, t);
      });
      tl.addEventListener('pointermove', (e) => { if (!drag) return; const r = tl.getBoundingClientRect(); set(drag, ((e.clientX - r.left) / r.width) * D); });
      tl.addEventListener('pointerup', () => { if (drag) { try { el.currentTime = drag === 's' ? clip.s : Math.max(clip.s, clip.e - 2); } catch {} } drag = null; });
      node.querySelectorAll('[data-now]').forEach((b) => (b.onclick = () => set(b.dataset.now, el.currentTime)));
      node.querySelectorAll('[data-tm]').forEach((inp) => (inp.onchange = () => { const t = parseClock(inp.value); if (!isNaN(t)) set(inp.dataset.tm, t); else draw(); }));
      const tick = () => { if (openPanel && openPanel.node === node) { if (clip.on) tl.querySelector('.tl-play').style.left = pct(el.currentTime) + '%'; requestAnimationFrame(tick); } };
      requestAnimationFrame(tick);
    }
    node.querySelectorAll('[data-i]').forEach((rowEl) => (rowEl.onclick = async () => {
      const f = all[+rowEl.dataset.i];
      rowEl.querySelector('.dl').innerHTML = '<div class="spin" style="width:14px;height:14px"></div>';
      const part = clip.on ? { start: clip.s, end: clip.e } : null;
      const res = await send({ type: 'download-format', format: f, title: r.title, source: r.source, pageUrl: st.pageUrl || location.href, thumbnail: r.thumbnail,
        section: part, preciseCut: !(node.querySelector('[data-fast]') || {}).checked, duration: D });
      if (res && !res.error) {
        rowEl.classList.add('sent');
        rowEl.querySelector('.dl').innerHTML = ic('checkmark');
        toast(`Sent to ODM — ${f.label}${part ? ` · ${clock(part.start)}–${clock(part.end)}` : ''}`);
        setTimeout(closePanel, 900);
      } else {
        rowEl.querySelector('.dl').innerHTML = ic('warning');
        rowEl.title = (res && res.error) || 'Failed';
      }
    }));
    placePanel(st.btn);
  }

  // ---------- video frame screenshot ----------
  const clock = (t, sep = ':') => { t = Math.max(0, Math.floor(t || 0)); const h = Math.floor(t / 3600), m = Math.floor((t % 3600) / 60), x = t % 60; return [h, m, x].map((v) => String(v).padStart(2, '0')).join(sep); };
  const parseClock = (v) => { const p = String(v).trim().split(':').map(Number); if (p.some(isNaN)) return NaN; return p.reduce((a, b) => a * 60 + b, 0); };
  // where the picture really is inside the <video> box (letterboxing removed)
  function pictureRect(el) {
    const r = el.getBoundingClientRect();
    const vw = el.videoWidth, vh = el.videoHeight;
    if (!vw || !vh) return { x: r.left, y: r.top, w: r.width, h: r.height };
    const s = Math.min(r.width / vw, r.height / vh);
    const w = vw * s, h = vh * s;
    return { x: r.left + (r.width - w) / 2, y: r.top + (r.height - h) / 2, w, h };
  }
  async function takeShot(el) {
    const t = el.currentTime;
    let dataUrl = null;
    // full quality: the decoded frame itself (works unless the site blocks it)
    try {
      if (el.videoWidth) {
        const c = document.createElement('canvas');
        c.width = el.videoWidth; c.height = el.videoHeight;
        c.getContext('2d').drawImage(el, 0, 0);
        dataUrl = c.toDataURL('image/png');
      }
    } catch { dataUrl = null; }
    const pr = pictureRect(el);
    let rect = null;
    if (!dataUrl) {
      // protected video: capture what's on screen instead (our buttons hidden for a moment)
      L.style.visibility = 'hidden';
      await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
      rect = pr;
    }
    const base = (document.title || 'Video').replace(/\s*[-|–]\s*YouTube$/i, '').slice(0, 80);
    const res = await send({ type: 'screenshot', dataUrl, rect, dpr: devicePixelRatio, fileName: `${base} - ${clock(t, '.')}`, pageUrl: location.href });
    L.style.visibility = '';
    const f = document.createElement('div');
    f.className = 'flash';
    Object.assign(f.style, { left: pr.x + 'px', top: pr.y + 'px', width: pr.w + 'px', height: pr.h + 'px' });
    L.appendChild(f); setTimeout(() => f.remove(), 400);
    if (res && !res.error) toast(`Screenshot saved — ${clock(t)}${rect ? '' : ` · ${el.videoWidth}×${el.videoHeight}`}`);
    else toast(res && res.offline ? 'ODM isn’t running' : (res && res.error) || 'Screenshot failed');
  }

  // ---------- image icon ----------
  const imgBtn = document.createElement('div');
  imgBtn.className = 'img-btn';
  imgBtn.innerHTML = ic('arrow_download_f', 16);
  imgBtn.title = 'Download image with ODM';
  imgBtn.style.display = 'none';
  L.appendChild(imgBtn);
  let curImg = null, hideT = null;

  function bestSrc(img) {
    let best = img.currentSrc || img.src, bw = 0;
    const set = img.srcset || (img.parentElement && img.parentElement.tagName === 'PICTURE' ? [...img.parentElement.querySelectorAll('source')].map((s) => s.srcset).join(',') : '');
    if (set) {
      for (const part of set.split(/,\s+(?=\S)/)) {
        const [u, d] = part.trim().split(/\s+/);
        const w = d ? parseFloat(d) * (d.endsWith('x') ? 1000 : 1) : 0;
        if (u && w > bw) { bw = w; best = new URL(u, location.href).href; }
      }
    }
    return best;
  }
  function imageAt(x, y) {
    const els = document.elementsFromPoint(x, y).slice(0, 8);
    for (const el of els) {
      if (el === rootEl) continue;
      if (el.tagName === 'IMG') return el;
    }
    return null;
  }
  function imgOk(img) {
    const r = img.getBoundingClientRect();
    return r.width >= 90 && r.height >= 90 && (img.naturalWidth || 0) >= 90 && (img.currentSrc || img.src);
  }
  function showImgBtn(img) {
    curImg = img;
    const r = img.getBoundingClientRect();
    imgBtn.style.display = 'grid';
    imgBtn.style.top = Math.max(4, r.top + 8) + 'px';
    imgBtn.style.left = Math.min(innerWidth - 38, r.right - 38) + 'px';
    imgBtn.classList.remove('done');
    imgBtn.innerHTML = ic('arrow_download_f', 16);
    requestAnimationFrame(() => imgBtn.classList.add('show'));
  }
  function hideImgBtn() { imgBtn.classList.remove('show'); curImg = null; setTimeout(() => { if (!curImg) imgBtn.style.display = 'none'; }, 150); }

  let mmT = 0;
  document.addEventListener('mousemove', (e) => {
    mouse = { x: e.clientX, y: e.clientY };
    if (!show('images') && !show('video')) return;
    const now = Date.now();
    if (now - mmT < 70) return;
    mmT = now;
    const ib = imgBtn.getBoundingClientRect();
    if (curImg && e.clientX >= ib.left - 4 && e.clientX <= ib.right + 4 && e.clientY >= ib.top - 4 && e.clientY <= ib.bottom + 4) return;
    if (show('video')) {
      for (const el of document.elementsFromPoint(e.clientX, e.clientY).slice(0, 12)) if (el.tagName === 'VIDEO') { track(el); kick(); break; }
    }
    const img = show('images') ? imageAt(e.clientX, e.clientY) : null;
    if (img && imgOk(img)) { clearTimeout(hideT); if (img !== curImg) showImgBtn(img); }
    else if (curImg) { clearTimeout(hideT); hideT = setTimeout(hideImgBtn, 250); }
  }, { passive: true, capture: true });
  imgBtn.addEventListener('mousedown', (e) => e.stopPropagation());
  imgBtn.addEventListener('click', async (e) => {
    e.stopPropagation(); e.preventDefault();
    if (!curImg) return;
    const url = bestSrc(curImg);
    imgBtn.innerHTML = '<div class="spin" style="width:14px;height:14px;border-top-color:#fff"></div>';
    const r = await send({ type: 'download-url', url, category: 'image', pageUrl: location.href, fileName: curImg.alt && url.startsWith('data:') ? curImg.alt.slice(0, 60) + '.png' : undefined });
    if (r && !r.error) { imgBtn.classList.add('done'); imgBtn.innerHTML = ic('checkmark', 16); toast('Image sent to ODM'); }
    else { imgBtn.innerHTML = ic('warning', 16); toast(r && r.offline ? 'ODM isn’t running' : (r && r.error) || 'Failed'); }
  });

  // ---------- voice messages (Messenger, Facebook, Instagram DMs, WhatsApp Web…) ----------
  const CHAT = /(^|\.)(messenger\.com|facebook\.com|instagram\.com|whatsapp\.com|web\.telegram\.org|discord\.com)$/.test(location.hostname);
  const voices = new Map(); // bubble element → { btn, audio }
  const PLAY_LABEL = /^(play|play audio|play voice message|play voice clip|lire|écouter|reproducir|تشغيل|تشغيل الصوت|oynat|abspielen)$/i;
  function bubbleOf(el) {
    // smallest ancestor that looks like a voice-message bubble
    let n = el;
    for (let i = 0; n && i < 8; i++, n = n.parentElement) {
      const r = n.getBoundingClientRect();
      if (r.width >= 110 && r.width <= 460 && r.height >= 26 && r.height <= 110) {
        const txt = n.textContent || '';
        if (/\b\d{1,2}:\d{2}\b/.test(txt) || n.querySelector('audio, [role="slider"], [aria-valuemax], svg rect, canvas')) return n;
      }
    }
    return null;
  }
  function scanVoices() {
    if (!CHAT || !show('audio')) return;
    const found = new Set();
    document.querySelectorAll('[aria-label]').forEach((b) => {
      const l = (b.getAttribute('aria-label') || '').trim();
      if (!PLAY_LABEL.test(l) && !/voice (message|clip|note)|audio (message|clip)/i.test(l)) return;
      if (b.closest('video')) return;
      const bub = bubbleOf(b);
      if (bub && !bub.querySelector('video')) found.add(bub);
    });
    document.querySelectorAll('audio').forEach((a) => { const bub = bubbleOf(a.parentElement || a); if (bub) found.add(bub); });
    for (const bub of found) {
      if (voices.has(bub)) continue;
      const btn = document.createElement('div');
      btn.className = 'voice-btn';
      btn.title = 'Download voice message with ODM';
      btn.innerHTML = ic('arrow_download', 15);
      btn.addEventListener('mousedown', (e) => e.stopPropagation());
      btn.addEventListener('click', (e) => { e.stopPropagation(); e.preventDefault(); grabVoice(bub, btn); });
      L.appendChild(btn);
      voices.set(bub, { btn });
    }
  }
  function positionVoices() {
    for (const [bub, v] of voices) {
      if (!bub.isConnected || !show('audio')) { v.btn.remove(); voices.delete(bub); continue; }
      const r = bub.getBoundingClientRect();
      if (!visibleRect(r)) { v.btn.style.display = 'none'; continue; }
      v.btn.style.display = 'grid';
      // beside the bubble, on the side with room (left for your own messages, right for others)
      const right = r.right + 36 < innerWidth && r.left + r.width / 2 < innerWidth / 2;
      v.btn.style.left = (right ? r.right + 6 : Math.max(4, r.left - 34)) + 'px';
      v.btn.style.top = (r.top + r.height / 2 - 14) + 'px';
    }
  }
  // what the page itself started playing (from hook.js, which can see detached Audio objects)
  const played = [];
  window.addEventListener('message', (e) => {
    if (e.source === window && e.data && e.data.__odm === 'media-play') { played.push({ src: e.data.src, kind: e.data.kind, t: Date.now() }); if (played.length > 30) played.shift(); }
  });
  const httpSrc = (m) => { const u = m && (m.currentSrc || m.src); return u && /^https?:/.test(u) ? u : ''; };
  async function grabVoice(bub, btn) {
    btn.innerHTML = '<div class="spin" style="width:13px;height:13px"></div>';
    let url = httpSrc(bub.querySelector('audio'));
    if (!url) {
      // the audio file is loaded only when played: press play, catch the file, pause again
      const t0 = Date.now();
      const before = new Set([...document.querySelectorAll('audio, video')].map(httpSrc).filter(Boolean));
      const play = [...bub.querySelectorAll('[aria-label], [role="button"]')].find((b) => PLAY_LABEL.test((b.getAttribute('aria-label') || '').trim())) || bub.querySelector('[role="button"]');
      if (play) play.click();
      for (let i = 0; i < 20 && !url; i++) {
        await new Promise((r) => setTimeout(r, 200));
        const hooked = played.filter((x) => x.t >= t0 - 200 && x.kind === 'audio').pop();
        if (hooked) { url = hooked.src; window.postMessage({ __odm: 'pause-all' }, '*'); break; }
        for (const m of document.querySelectorAll('audio, video')) {
          const u = httpSrc(m);
          if (u && (!before.has(u) || !m.paused)) { url = u; try { m.pause(); } catch {} break; }
        }
        if (!url && i % 4 === 3) {
          const r = await send({ type: 'tab-media' });
          const a = (r.items || []).filter((x) => x.type === 'audio' && x.t >= t0 - 500).sort((x, y) => y.t - x.t)[0];
          if (a) url = a.url;
        }
      }
      if (play && url) setTimeout(() => document.querySelectorAll('audio, video').forEach((m) => { if (httpSrc(m) === url) try { m.pause(); } catch {} }), 50);
    }
    if (!url) { btn.innerHTML = ic('warning', 15); toast('Couldn’t reach this voice message — play it once, then try again'); return; }
    const d = new Date();
    const stamp = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')} ${String(d.getHours()).padStart(2, '0')}.${String(d.getMinutes()).padStart(2, '0')}.${String(d.getSeconds()).padStart(2, '0')}`;
    const ext = (url.split(/[?#]/)[0].match(/\.(mp3|m4a|aac|ogg|opus|wav|mp4|webm)$/i) || [, 'm4a'])[1].toLowerCase().replace(/^(mp4|webm)$/, 'm4a');
    const r = await send({ type: 'download-url', url, category: 'audio', pageUrl: location.href, fileName: `Voice message ${stamp}.${ext}`, quick: false });
    if (r && !r.error) { btn.classList.add('done'); btn.innerHTML = ic('checkmark', 15); }
    else { btn.innerHTML = ic('warning', 15); toast(r && r.offline ? 'ODM isn’t running' : (r && r.error) || 'Failed'); }
  }

  // ---------- 3D models / background audio dock (top frame only) ----------
  const MODEL_RE = /\.(glb|gltf|fbx|obj|stl|usdz|usd|ply|3ds|dae|blend|3mf|vrm|abc)(\?|#|$)/i;
  let sniffed = [];
  let dock = null, dockOpen = false, dockClosed = false;
  function domModels() {
    const out = new Map();
    const add = (u, name) => {
      try { const abs = new URL(u, location.href).href; if (/^https?:/.test(abs) && MODEL_RE.test(abs)) out.set(abs, { url: abs, type: 'model', name: name || abs.split('/').pop().split(/[?#]/)[0], size: 0 }); } catch {}
    };
    document.querySelectorAll('a[href]').forEach((a) => { if (MODEL_RE.test(a.getAttribute('href'))) add(a.href, (a.getAttribute('download') || a.textContent || '').trim().slice(0, 80)); });
    document.querySelectorAll('model-viewer[src], [data-model], [data-src], [data-glb]').forEach((el) => {
      ['src', 'data-model', 'data-src', 'data-glb', 'ios-src'].forEach((k) => { const v = el.getAttribute(k); if (v && MODEL_RE.test(v)) add(v); });
    });
    return [...out.values()];
  }
  // ---- Sketchfab: models aren't in the page, they come from the site's own download button ----
  const SF = { uid: '', items: [], note: '' };
  const SF_HOST = /(^|\.)sketchfab\.com$/.test(location.hostname);
  function sfUid() {
    if (!SF_HOST) return '';
    const m = location.pathname.match(/\/(?:3d-models\/[^/]*-|models\/)([0-9a-f]{32})(?:[/?#]|$)/i);
    if (m) return m[1];
    // model opened in a popup over a list page: the viewer loads that model's files
    let uid = '';
    try {
      for (const e of performance.getEntriesByType('resource')) {
        const r = e.name.match(/sketchfab\.com\/(?:i\/)?models\/([0-9a-f]{32})\/(?!thumbnails)/i);
        if (r && !/thumbnails|\.(jpe?g|png|webp)(\?|$)/i.test(e.name)) uid = r[1];
      }
    } catch {}
    return uid;
  }
  async function sfCheck() {
    const uid = sfUid();
    if (uid === SF.uid) return;
    SF.uid = uid; SF.items = []; SF.note = uid ? 'Checking this model…' : '';
    renderDock(true);
    if (!uid) return;
    const info = await send({ type: 'sf-info', uid });
    if (SF.uid !== uid) return;
    if (!info || info.error) { SF.note = 'Couldn’t read this model' + (info && info.error ? ` (${info.error})` : '') + '.'; renderDock(true); return; }
    const name = (info.name || 'Sketchfab model').replace(/[\\/:*?"<>|]+/g, ' ').trim();
    if (!info.isDownloadable) { SF.note = `“${name}” — the author doesn’t allow downloads.`; renderDock(true); return; }
    try {
      const res = await fetch(`/i/models/${uid}/download`, { credentials: 'include', headers: { accept: 'application/json' } });
      if (SF.uid !== uid) return;
      if (res.ok) {
        const d = await res.json();
        const kinds = [['glb', `${name}.glb`, 'GLB'], ['gltf', `${name} (glTF).zip`, 'glTF'], ['usdz', `${name}.usdz`, 'USDZ'], ['source', `${name} (original).zip`, 'Original']];
        for (const [k, fileName, label] of kinds) if (d[k] && d[k].url) SF.items.push({ url: d[k].url, type: 'model', name: fileName, display: name, label, size: d[k].size || 0, sf: k });
      }
    } catch {}
    if (!SF.items.length) SF.note = `“${name}” is downloadable. Use Sketchfab’s Download button (signed in) — ODM catches the file automatically.`;
    else SF.note = '';
    renderDock(true);
  }
  function dockItems() {
    const map = new Map();
    if (on('models')) for (const m of SF.items) map.set(m.url, m);
    if (on('models')) {
      for (const m of domModels()) map.set(m.url, m);
      for (const s of sniffed) if (s.type === 'model') map.set(s.url, { url: s.url, type: 'model', name: s.name, size: s.size });
    }
    if (on('audio')) {
      const visibleAudio = [...tracked.keys()].some((el) => el.tagName === 'AUDIO' && qualifies(el));
      if (!visibleAudio) for (const s of sniffed) if (s.type === 'audio' && s.kind === 'file' && s.size) map.set(s.url, { url: s.url, type: 'audio', name: s.name, size: s.size });
    }
    return [...map.values()];
  }
  let dockSig = '';
  function renderDock(force) {
    if (!TOP) return;
    const items = dockClosed ? [] : dockItems().filter((x) => show(x.type === 'model' ? 'models' : 'audio'));
    const sig = dockOpen + '|' + items.map((x) => x.url + x.size).join(',');
    if (!force && sig === dockSig && (dock || !items.length)) return;
    dockSig = sig;
    const sfNote = !dockClosed && show('models') && SF.note;
    if (!items.length && !sfNote) { if (dock) { dock.remove(); dock = null; } return; }
    if (!dock) { dock = document.createElement('div'); dock.className = 'dock'; L.appendChild(dock); dock.addEventListener('mousedown', (e) => e.stopPropagation()); }
    const models = items.filter((x) => x.type === 'model'), audio = items.filter((x) => x.type === 'audio');
    const row = (x, i) => `<div class="f" data-d="${i}">${ic(x.type === 'model' ? 'cube' : 'music_note_2')}<span class="ext" style="color:#fff;font-size:13px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${esc(x.sf ? x.display : safeDecode(x.name || 'file'))}</span>${x.label ? `<span class="ext">${esc(x.label)}</span>` : ''}<span class="sz">${fmtBytes(x.size)}</span><span class="dl">${ic('arrow_download')}</span></div>`;
    dock.innerHTML = (dockOpen ? `<div class="panel"><div class="ph"><div class="tt">Found on this page</div><div class="x" data-x>${ic('dismiss')}</div></div><div class="pb">
        ${models.length ? `<div class="sec">3D models · ${models.length}</div>${models.map((x) => row(x, items.indexOf(x))).join('')}` : ''}
        ${sfNote ? `<div class="sec">Sketchfab</div><div class="msg">${esc(SF.note)}</div>` : ''}
        ${audio.length ? `<div class="sec">Audio · ${audio.length}</div>${audio.map((x) => row(x, items.indexOf(x))).join('')}` : ''}
        </div>${items.length > 1 ? `<div class="pf" style="justify-content:flex-end"><span class="f" data-all style="height:30px;color:#7fd4ff;font-weight:600">${ic('arrow_download')} Download all</span></div>` : ''}</div>` : '') +
      `<div class="orb" title="${models.length ? models.length + ' 3D model(s)' : ''}${models.length && audio.length ? ' · ' : ''}${audio.length ? audio.length + ' audio file(s)' : ''} — ODM">${ic(models.length || sfNote ? 'cube' : 'music_note_2', 24)}${items.length ? `<span class="n">${items.length}</span>` : ''}<span class="dx" title="Hide until the page is reloaded">${ic('dismiss', 10)}</span></div>`;
    dock.querySelector('.orb').onclick = (e) => {
      if (e.target.closest('.dx')) { dockClosed = true; dockOpen = false; renderDock(true); return; }
      dockOpen = !dockOpen; renderDock(true);
    };
    const x = dock.querySelector('[data-x]'); if (x) x.onclick = () => { dockOpen = false; renderDock(true); };
    const grab = async (it, rowEl) => {
      const r = await send({ type: 'download-url', url: it.url, category: it.type === 'model' ? 'model' : 'audio', pageUrl: location.href, ...(it.sf ? { fileName: it.name } : {}) });
      if (it.sf) setTimeout(() => { SF.uid = ''; sfCheck(); }, 1500); // signed links expire after a few minutes
      if (rowEl) { rowEl.classList.toggle('sent', !!(r && !r.error)); rowEl.querySelector('.dl').innerHTML = ic(r && !r.error ? 'checkmark' : 'warning'); }
      return r;
    };
    dock.querySelectorAll('[data-d]').forEach((el) => (el.onclick = async () => { const r = await grab(items[+el.dataset.d], el); if (r && !r.error) toast('Sent to ODM'); else if (r && r.offline) toast('ODM isn’t running'); }));
    const all = dock.querySelector('[data-all]');
    if (all) all.onclick = async () => { for (const it of items) await grab(it); toast(`Sent ${items.length} files to ODM`); };
  }

  if (TOP && SF_HOST) { sfCheck(); setInterval(sfCheck, 1200); }

  // ---------- Extract images / Save page (asked by the popup, top frame only) ----------
  const abs = (u) => { try { return new URL(u, document.baseURI).href; } catch { return ''; } };
  function bestFromSrcset(set) {
    let best = '', bw = 0;
    for (const part of String(set || '').split(/,\s+(?=\S)/)) {
      const [u, d] = part.trim().split(/\s+/);
      const w = d ? parseFloat(d) * (d.endsWith('x') ? 1000 : 1) : 1;
      if (u && w >= bw) { bw = w; best = abs(u); }
    }
    return best;
  }
  function collectImages() {
    const out = new Map();
    const add = (url, extra) => {
      if (!url || url.length > 200000) return;
      if (!/^(https?:|data:image\/)/.test(url)) return;
      if (/^data:image\/(gif|png);base64,.{0,200}$/.test(url)) return; // tiny spacers
      const prev = out.get(url);
      out.set(url, { url, ...(prev || {}), ...extra });
    };
    document.querySelectorAll('img').forEach((img) => {
      const lazy = img.getAttribute('data-src') || img.getAttribute('data-original') || img.getAttribute('data-lazy-src');
      const best = bestFromSrcset(img.srcset || img.getAttribute('data-srcset')) || img.currentSrc || img.src || (lazy && abs(lazy));
      add(best, { w: img.naturalWidth || 0, h: img.naturalHeight || 0, alt: (img.alt || '').trim().slice(0, 120), kind: 'img' });
    });
    document.querySelectorAll('picture source[srcset]').forEach((s) => add(bestFromSrcset(s.srcset), { kind: 'img' }));
    document.querySelectorAll('meta[property="og:image"], meta[name="twitter:image"], meta[property="og:image:url"]').forEach((m) => add(abs(m.content), { kind: 'meta' }));
    document.querySelectorAll('a[href]').forEach((a) => { if (/\.(jpe?g|png|webp|gif|avif|bmp|svg|tiff?)(\?|#|$)/i.test(a.getAttribute('href'))) add(a.href, { kind: 'link' }); });
    document.querySelectorAll('video[poster]').forEach((v) => add(abs(v.getAttribute('poster')), { kind: 'poster' }));
    const all = document.querySelectorAll('body, body *');
    for (let i = 0; i < all.length && i < 6000; i++) {
      const bg = getComputedStyle(all[i]).backgroundImage;
      if (bg && bg !== 'none') for (const m of bg.matchAll(/url\(["']?([^"')]+)["']?\)/g)) add(abs(m[1]), { kind: 'background' });
    }
    return [...out.values()];
  }
  function snapshotPage() {
    const clone = document.documentElement.cloneNode(true);
    // make every reference absolute so the app can fetch it
    clone.querySelectorAll('[src]').forEach((e) => { const v = e.getAttribute('src'); if (v && !/^(data|blob|javascript):/i.test(v)) e.setAttribute('src', abs(v)); });
    clone.querySelectorAll('[href]').forEach((e) => { const v = e.getAttribute('href'); if (v && !/^(#|data:|javascript:|mailto:|tel:)/i.test(v)) e.setAttribute('href', abs(v)); });
    clone.querySelectorAll('[srcset]').forEach((e) => {
      e.setAttribute('srcset', e.getAttribute('srcset').split(/,\s+(?=\S)/).map((p) => { const [u, d] = p.trim().split(/\s+/); return abs(u) + (d ? ' ' + d : ''); }).join(', '));
    });
    clone.querySelectorAll('[style]').forEach((e) => e.setAttribute('style', e.getAttribute('style').replace(/url\(["']?([^"')]+)["']?\)/g, (m, u) => /^data:/.test(u) ? m : `url("${abs(u)}")`)));
    clone.querySelectorAll('img').forEach((img) => { const lazy = img.getAttribute('data-src'); if (lazy && !img.getAttribute('src')) img.setAttribute('src', abs(lazy)); });
    clone.querySelectorAll('odm-root, base, meta[http-equiv="Content-Security-Policy" i]').forEach((e) => e.remove());
    // keep what the user typed in forms
    const live = document.querySelectorAll('input, textarea'), copies = clone.querySelectorAll('input, textarea');
    live.forEach((el, i) => { const c = copies[i]; if (!c) return; if (el.tagName === 'TEXTAREA') c.textContent = el.value; else if (el.type !== 'password') c.setAttribute('value', el.value); });
    // inline styles that live only in CSSOM (CSS-in-JS)
    let cssom = '';
    for (const sh of document.styleSheets) {
      if (sh.href) continue;
      try { const t = [...sh.cssRules].map((r) => r.cssText).join('\n'); if (sh.ownerNode && sh.ownerNode.textContent.trim().length < t.length / 2) cssom += t + '\n'; } catch {}
    }
    if (cssom) { const st = document.createElement('style'); st.setAttribute('data-odm', 'cssom'); st.textContent = cssom; (clone.querySelector('head') || clone).appendChild(st); }
    const dt = document.doctype ? `<!DOCTYPE ${document.doctype.name}>` : '<!DOCTYPE html>';
    return { html: dt + '\n' + clone.outerHTML, title: document.title, url: location.href, charset: document.characterSet };
  }

  B.runtime.onMessage.addListener((msg, _sender, reply) => {
    if (msg.type === 'media-update') { sniffed = msg.items || []; renderDock(); return; }
    if (!TOP) return;
    if (msg.type === 'collect-images') { reply({ title: document.title, url: location.href, images: collectImages() }); return; }
    if (msg.type === 'collect-page') { try { reply(snapshotPage()); } catch (e) { reply({ error: e.message }); } return; }
    if (msg.type === 'toast') toast(msg.text);
    if (msg.type === 'page-items') { reply({ items: dockItems().map(({ url, type, name, display, label, size }) => ({ url, type, name, display, label, size })), note: on('models') ? SF.note : '' }); return; }
  });

  // ---------- main loop ----------
  function refresh() {
    if (!S.enabled || S.disabledSites.includes(host)) {
      for (const st of tracked.values()) st.btn.style.display = 'none';
      closePanel(); hideImgBtn();
      if (dock) { dock.remove(); dock = null; }
      dockSig = '';
      return;
    }
    scan();
    renderDock();
  }
  let raf = 0;
  const loop = () => {
    raf = 0;
    if (tracked.size && S.enabled) position();
    if (voices.size) positionVoices();
    if (curImg && !curImg.isConnected) hideImgBtn();
    // keep positions in sync only while something moves (scroll, mouse, resize), then go idle
    if ((tracked.size || voices.size) && performance.now() - lastKick < 1200) raf = requestAnimationFrame(loop);
  };
  let lastKick = 0;
  const kick = () => { lastKick = performance.now(); if (!raf) raf = requestAnimationFrame(loop); };
  document.addEventListener('scroll', () => { kick(); if (curImg) showImgBtn(curImg); }, { passive: true, capture: true });
  addEventListener('resize', kick);
  document.addEventListener('mousemove', kick, { passive: true });
  document.addEventListener('play', (e) => { if (e.target && /VIDEO|AUDIO/.test(e.target.tagName)) { track(e.target); kick(); } }, true);
  document.addEventListener('mousedown', (e) => { if (openPanel && !e.composedPath().includes(rootEl)) closePanel(); if (dockOpen && !e.composedPath().includes(rootEl)) { dockOpen = false; renderDock(true); } }, true);
  document.addEventListener('keydown', (e) => { if (e.key === 'Escape') closePanel(); });

  const start = () => {
    mount();
    refresh();
    kick();
    setInterval(() => { scan(); scanVoices(); kick(); }, 1500);
    if (TOP) setInterval(renderDock, 4000);
    if (TOP) send({ type: 'tab-media' }).then((r) => { if (r && r.items) { sniffed = r.items; renderDock(); } });
  };
  if (document.documentElement) start(); else document.addEventListener('DOMContentLoaded', start);
})();
