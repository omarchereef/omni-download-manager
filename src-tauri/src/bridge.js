// Runs before every page: gives the pages the same `window.odm` they always had, and draws the title bar buttons.
(() => {
  if (window.odm) return;
  const T = () => window.__TAURI__;
  const invoke = (channel, ...args) =>
    T().core.invoke('odm', { channel, args }).catch((e) => { throw e instanceof Error ? e : new Error(String(e)); });
  window.odm = {
    invoke,
    on: (channel, cb) => {
      const off = T().event.listen(channel, (e) => cb(e.payload));
      return () => off.then((f) => f());
    },
    fileUrl: (path) => T().core.convertFileSrc(path, 'odmfile'),
  };

  const svg = (d) => `<svg width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor">${d}</svg>`;
  const BUTTONS = {
    min: ['Minimize', svg('<path d="M0 5.5h10"/>')],
    max: ['Maximize', svg('<rect x=".5" y=".5" width="9" height="9" rx="1.5"/>')],
    close: ['Close', svg('<path d="M.5.5l9 9M9.5.5l-9 9"/>')],
  };
  const STYLE = `
    html.solid body { background: var(--bg) !important; }
    .caption { position: fixed; top: 0; right: 0; z-index: 9999; display: flex; }
    .caption button { width: 46px; height: 36px; border: 0; padding: 0; background: transparent; color: var(--text); display: grid; place-items: center; outline: none; }
    .caption.big button { height: 44px; }
    .caption button:hover { background: var(--subtle-hover); }
    .caption button:active { background: var(--subtle-press); }
    .caption button[data-w=close]:hover { background: #c42b1c; color: #fff; }
    .caption button[data-w=close]:active { background: #b3271a; color: #fff; }`;

  document.addEventListener('DOMContentLoaded', () => {
    const bar = document.querySelector('.titlebar, .mbar');
    if (!bar) return;
    const main = bar.classList.contains('titlebar');
    const style = document.createElement('style');
    style.textContent = STYLE;
    document.head.append(style);
    const caption = document.createElement('div');
    caption.className = 'caption' + (main ? ' big' : '');
    caption.innerHTML = (main ? ['min', 'max', 'close'] : ['min', 'close'])
      .map((k) => `<button data-w="${k}" tabindex="-1" title="${BUTTONS[k][0]}">${BUTTONS[k][1]}</button>`).join('');
    caption.addEventListener('click', (e) => {
      const b = e.target.closest('[data-w]');
      if (b) invoke('win-' + b.dataset.w);
    });
    document.body.append(caption);
    bar.addEventListener('mousedown', (e) => {
      if (e.button !== 0 || e.target.closest('input, button, .search')) return;
      e.preventDefault();
      if (document.activeElement) document.activeElement.blur();
      if (e.detail === 2) { if (main) invoke('win-max'); } else invoke('win-drag');
    });
  });

  // Windows doesn't draw its backdrop everywhere (some graphics drivers, virtual machines) and leaves white instead:
  // unreadable in dark mode. ODM looks at the screen, and the pages get a background of their own if needed.
  const checkBackdrop = () => setTimeout(async () => {
    if (await invoke('win-backdrop') === false) document.documentElement.classList.add('solid');
  }, 300);
  window.addEventListener('load', () => { checkBackdrop(); window.odm.on('theme', checkBackdrop); });

  // this is an app, not a web page: no reload, print, find or page menu
  document.addEventListener('keydown', (e) => {
    const k = e.key.toLowerCase();
    if (k === 'f5' || k === 'f3' || k === 'f7' || (e.ctrlKey && ['r', 'p', 'f', 'g', 'j', 'u', 's', 'o', '+', '-', '=', '0'].includes(k))) e.preventDefault();
  }, true);
  document.addEventListener('contextmenu', (e) => { if (!e.target.closest('input, textarea')) e.preventDefault(); });
  document.addEventListener('wheel', (e) => { if (e.ctrlKey) e.preventDefault(); }, { passive: false });
})();
