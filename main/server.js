// Local API (127.0.0.1 only) used by the browser extension.
const http = require('http');

const ALLOWED_ORIGIN = /^(chrome-extension|moz-extension|extension|ms-browser-extension|safari-web-extension):\/\//;

function startServer(port, handlers) {
  const server = http.createServer(async (req, res) => {
    const origin = req.headers.origin || '';
    // Web pages must never be able to drive ODM: only extension origins (or local tools without Origin).
    if (origin && !ALLOWED_ORIGIN.test(origin)) {
      res.writeHead(403); return res.end();
    }
    const cors = origin ? { 'Access-Control-Allow-Origin': origin, 'Access-Control-Allow-Headers': 'Content-Type', 'Access-Control-Allow-Methods': 'GET,POST,OPTIONS' } : {};
    if (req.method === 'OPTIONS') { res.writeHead(204, cors); return res.end(); }
    const send = (code, obj) => {
      res.writeHead(code, { 'Content-Type': 'application/json', ...cors });
      res.end(JSON.stringify(obj));
    };
    try {
      let body = {};
      if (req.method === 'POST') {
        let raw = '';
        for await (const c of req) { raw += c; if (raw.length > 120e6) throw new Error('Body too large'); }
        body = raw ? JSON.parse(raw) : {};
      }
      const route = req.url.split('?')[0];
      const h = handlers[route];
      if (!h) return send(404, { error: 'not found' });
      send(200, (await h(body, req)) || { ok: true });
    } catch (e) {
      send(500, { error: e.message || String(e) });
    }
  });
  return new Promise((resolve) => {
    let p = port;
    const tryListen = () => {
      server.once('error', (e) => {
        if (e.code === 'EADDRINUSE' && p < port + 4) { p++; tryListen(); } else resolve({ server, port: null, error: e });
      });
      server.listen(p, '127.0.0.1', () => resolve({ server, port: p }));
    };
    tryListen();
  });
}

module.exports = { startServer };
