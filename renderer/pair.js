'use strict';
(async () => {
  const api = window.odm, C = window.ODMC, $ = (s) => document.querySelector(s);
  const r = await api.invoke('pair-get');
  C.applyTheme(r.dark, r.accent, r.win11);
  api.on('theme', ({ dark }) => C.applyTheme(dark));
  if (!r.who) { api.invoke('win-close'); return; }
  $('#q').textContent = `Connect ${r.who.browser} to ODM?`;
  $('#who').textContent = `Extension: ${r.who.origin || 'unknown'}`;
  $('#who').title = r.who.origin;
  const answer = (yes) => api.invoke('pair-answer', r.who.id, yes);
  $('#yes').onclick = () => answer(true);
  $('#no').onclick = () => answer(false);
  document.addEventListener('keydown', (e) => { if (e.key === 'Escape') answer(false); });
  $('#no').focus(); // Enter alone must not allow anything
})();
