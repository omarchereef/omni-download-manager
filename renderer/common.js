/* Helpers shared by the main window and the small windows */
'use strict';
window.ODMC = (() => {
  const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
  // Categories come from the user's settings (core + library + custom); 'all' is the virtual "All downloads".
  const CAT = { all: { name: 'All downloads', icon: 'arrow_download', color: 'var(--accent)' } };
  function setCategories(list) {
    for (const k of Object.keys(CAT)) if (k !== 'all') delete CAT[k];
    for (const c of list || []) CAT[c.id] = { name: c.name, icon: c.icon || 'document', color: c.color || '#8a8886', badge: c.badge || '', enabled: c.enabled !== false, core: !!c.core };
    if (!CAT.other) CAT.other = { name: 'Other', icon: 'document', color: '#8a8886', enabled: true, core: true };
  }
  setCategories([
    { id: 'video', name: 'Videos', icon: 'video', color: '#e8556d' }, { id: 'audio', name: 'Audio', icon: 'music_note_2', color: '#b455d4' },
    { id: 'image', name: 'Images', icon: 'image', color: '#2ea271' }, { id: 'model', name: '3D Models', icon: 'cube', color: '#e7832a' },
    { id: 'pdf', name: 'PDF', icon: 'document_pdf', color: '#d9463b' }, { id: 'document', name: 'Documents', icon: 'document_text', color: '#2f7fd6' },
    { id: 'compressed', name: 'Compressed', icon: 'folder_zip', color: '#c9a100' }, { id: 'program', name: 'Programs', icon: 'apps', color: '#6b6fd8' },
    { id: 'webpage', name: 'Web Pages', icon: 'globe', color: '#1ba39c' }, { id: 'other', name: 'Other', icon: 'document', color: '#8a8886' },
  ]);
  const catOf = (id) => CAT[id] || CAT.other;
  function fmtBytes(n) {
    if (!(n > 0)) return n === 0 ? '0 B' : '—';
    const u = ['B', 'KB', 'MB', 'GB', 'TB'];
    let i = 0;
    while (n >= 1024 && i < u.length - 1) { n /= 1024; i++; }
    return `${n >= 100 || i === 0 ? Math.round(n) : n.toFixed(n >= 10 ? 1 : 2)} ${u[i]}`;
  }
  const fmtExact = (n) => (n > 0 ? `${fmtBytes(n)} (${n.toLocaleString('en-US')} bytes)` : '—');
  const fmtSpeed = (b) => (b > 0 ? fmtBytes(b) + '/s' : '');
  function fmtEta(s) {
    if (!(s > 0) || !isFinite(s)) return '';
    s = Math.round(s);
    if (s < 60) return `${s} sec`;
    if (s < 3600) return `${Math.floor(s / 60)} min ${String(s % 60).padStart(2, '0')} sec`;
    return `${Math.floor(s / 3600)} h ${String(Math.floor((s % 3600) / 60)).padStart(2, '0')} min`;
  }
  const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
  // Full, exact date: "06 Dec 2026, 16:05"
  function fmtDate(t) {
    if (!t) return '';
    const d = new Date(t);
    return `${String(d.getDate()).padStart(2, '0')} ${MONTHS[d.getMonth()]} ${d.getFullYear()}, ${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
  }
  function fmtDuration(ms) {
    const s = Math.round(ms / 1000);
    if (!(s > 0)) return '—';
    if (s < 60) return `${s} sec`;
    if (s < 3600) return `${Math.floor(s / 60)} min ${s % 60} sec`;
    return `${Math.floor(s / 3600)} h ${Math.floor((s % 3600) / 60)} min`;
  }
  const pct = (i) => (i.size > 0 ? Math.min(100, (i.downloaded / i.size) * 100) : 0);
  function hexMix(hex, withHex, t) {
    const a = parseInt(hex, 16), b = parseInt(withHex, 16);
    const m = (s) => Math.round(((a >> s) & 255) * (1 - t) + ((b >> s) & 255) * t);
    return '#' + [16, 8, 0].map((s) => m(s).toString(16).padStart(2, '0')).join('');
  }
  function applyTheme(dark, accent, win11) {
    const root = document.documentElement;
    root.classList.toggle('dark', !!dark);
    if (win11 !== undefined) root.classList.toggle('mica', !!win11);
    if (accent !== undefined) window.__accent = accent;
    const a = window.__accent;
    if (a && /^[0-9a-f]{6}/i.test(a)) {
      const hex = a.slice(0, 6);
      root.style.setProperty('--accent', dark ? hexMix(hex, 'ffffff', 0.45) : hexMix(hex, '000000', 0.12));
    }
  }
  // tile with the category glyph, or its file-type badge (PSD, BLEND…) when it has one
  function glyph(m, size = '') {
    return m.badge ? `<span class="fbadge ${m.badge.length > 3 ? 'long' : ''}">${esc(m.badge)}</span>` : icon(m.icon, size);
  }
  function fileIcon(i, size = '') {
    const m = catOf(i.category);
    return `<span class="ficon" style="--c:${m.color}">${glyph(m, size)}</span>`;
  }
  const isAbs = (p) => /^([a-z]:[\\/]|[\\/])/i.test(p || '');
  const joinPath = (a, b) => (isAbs(b) ? b : a.replace(/[\\/]+$/, '') + (a.includes('\\') ? '\\' : '/') + b);
  return { esc, CAT, setCategories, catOf, glyph, fmtBytes, fmtExact, fmtSpeed, fmtEta, fmtDate, fmtDuration, pct, applyTheme, fileIcon, joinPath, isAbs };
})();
