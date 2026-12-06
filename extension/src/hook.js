// Runs in the page itself (MAIN world): reports which media file starts playing,
// even for audio objects that are never added to the page (voice messages).
(() => {
  if (window.__odmHook) return;
  window.__odmHook = true;
  const P = HTMLMediaElement.prototype;
  const orig = P.play;
  const live = new Set();
  window.addEventListener('message', (e) => {
    if (e.source === window && e.data && e.data.__odm === 'pause-all') for (const m of live) { try { m.pause(); } catch {} }
  });
  P.play = function () {
    live.add(this);
    try {
      const src = this.currentSrc || this.src || '';
      if (/^https?:/.test(src)) window.postMessage({ __odm: 'media-play', src, kind: this instanceof HTMLVideoElement ? 'video' : 'audio' }, '*');
    } catch {}
    return orig.apply(this, arguments);
  };
})();
