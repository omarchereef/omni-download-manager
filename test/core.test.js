// npm test: the parts of ODM that must never break (cookies, resume, local API). No Electron needed.
const test = require('node:test');
const assert = require('node:assert');
const http = require('http');
const fs = require('fs');
const os = require('os');
const path = require('path');
const crypto = require('crypto');
const { Manager } = require('../main/manager');
const { CATEGORIES } = require('../main/categories');
const { cookieHeader } = require('../main/net');
const { startServer } = require('../main/server');
const { Pairing } = require('../main/pairing');

const wait = async (fn, ms = 15000) => { const end = Date.now() + ms; while (!fn()) { if (Date.now() > end) throw new Error('timed out'); await new Promise((r) => setTimeout(r, 20)); } };
const listen = (handler) => new Promise((r) => { const s = http.createServer(handler).listen(0, () => r({ s, port: s.address().port })); });
const vault = { seal: (t) => Buffer.from(t).toString('base64'), open: (b) => Buffer.from(b, 'base64').toString() };
function newManager(t, dir = fs.mkdtempSync(path.join(os.tmpdir(), 'odm-test-'))) {
  const m = new Manager({ dataDir: dir, tools: {}, vault, settings: { downloadRoot: dir, useCategoryFolders: true, categories: CATEGORIES, connections: 6, retries: 2, maxActive: 3 } });
  t.after(() => m.shutdown());
  return { m, dir };
}
const cookie = (domain, value, extra = {}) => ({ name: 'sid', value, domain, path: '/', hostOnly: true, ...extra });

test('cookies follow browser rules', () => {
  const c = [cookie('a.test', '1'), cookie('.b.test', '2', { hostOnly: false }), cookie('s.test', '3', { secure: true }), cookie('p.test', '4', { path: '/in' })];
  assert.equal(cookieHeader(c, 'http://a.test/x'), 'sid=1');
  assert.equal(cookieHeader(c, 'http://sub.a.test/x'), '');
  assert.equal(cookieHeader(c, 'http://cdn.b.test/x'), 'sid=2');
  assert.equal(cookieHeader(c, 'http://notb.test/x'), '');
  assert.equal(cookieHeader(c, 'http://s.test/'), '');
  assert.equal(cookieHeader(c, 'https://s.test/'), 'sid=3');
  assert.equal(cookieHeader(c, 'http://p.test/inside'), '');
  assert.equal(cookieHeader(c, 'http://p.test/in/x'), 'sid=4');
});

test('a redirect to another site gets no cookies, and none are stored in plain text', async (t) => {
  const seen = {};
  const { s, port } = await listen((q, r) => {
    seen[q.headers.host.split(':')[0] + q.url] = q.headers.cookie || '';
    if (q.url === '/go.png') { r.writeHead(302, { location: `http://127.0.0.1:${port}/file.png` }); return r.end(); }
    r.end('x');
  });
  t.after(() => s.close());
  const { m, dir } = newManager(t);
  const it = m.add({ url: `http://localhost:${port}/go.png`, cookies: [cookie('localhost', 'topsecret')] });
  await wait(() => it.status === 'completed');
  assert.equal(seen['localhost/go.png'], 'sid=topsecret');
  assert.equal(seen['127.0.0.1/file.png'], '');
  m._write();
  const raw = fs.readFileSync(path.join(dir, 'downloads.json'), 'utf8');
  assert.ok(!raw.includes('topsecret'));
  const again = newManager(t, dir).m.items.get(it.id);
  assert.equal(again.cookies, undefined);
  m._openCookies(again);
  assert.equal(again.cookies[0].value, 'topsecret');
});

test('lists of 1.5.0 are imported without plain-text cookies', (t) => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'odm-test-'));
  const old = (id, o) => ({ id, kind: 'http', url: 'https://a.test/f.zip', status: 'paused', category: 'compressed', headers: { Cookie: 'x=old1; y=a=b' }, savePath: path.join(dir, id), ...o });
  fs.writeFileSync(path.join(dir, 'downloads.json'), JSON.stringify([old('1'), old('2', { category: 'image', inQueue: true }), old('3', { status: 'completed' })]));
  const { m } = newManager(t, dir);
  assert.equal(cookieHeader(m.items.get('1').cookies, 'https://a.test/f.zip'), 'x=old1; y=a=b');
  assert.equal(m.items.get('2').cookies, undefined);
  m._write();
  assert.ok(!fs.readFileSync(path.join(dir, 'downloads.json'), 'utf8').includes('old1'));
});

// A server whose file can be replaced while a download is paused
async function fileServer(t) {
  const f = { data: crypto.randomBytes(6e6), etag: '"v1"', modified: 'Mon, 01 Dec 2025 10:00:00 GMT', starts: 0 };
  const { s, port } = await listen((q, r) => {
    const [, a, b] = /bytes=(\d+)-(\d*)/.exec(q.headers.range);
    const from = +a, to = b ? +b : f.data.length - 1, body = f.data;
    if (from === 0 && !b) f.starts++;
    if (from >= body.length) { r.writeHead(416); return r.end(); }
    r.writeHead(206, { 'content-range': `bytes ${from}-${to}/${body.length}`, 'content-length': to - from + 1, etag: f.etag, 'last-modified': f.modified });
    let p = from;
    const tick = setInterval(() => {
      if (r.destroyed || p > to) { clearInterval(tick); return r.end(); }
      r.write(body.subarray(p, Math.min(to + 1, p + 32768))); p += 32768;
    }, 4);
  });
  t.after(() => { s.closeAllConnections(); s.close(); });
  f.url = `http://127.0.0.1:${port}/file.bin`;
  return f;
}
async function pauseHalfway(m, f) {
  const it = m.add({ url: f.url });
  await wait(() => m.tasks.get(it.id).downloaded > 1e6);
  m.pause(it.id);
  await wait(() => !m.tasks.has(it.id));
  assert.equal(it.status, 'paused');
  return it;
}
const finish = async (m, it) => { m.start(it.id); await wait(() => ['completed', 'error'].includes(it.status)); assert.equal(it.error, ''); return fs.readFileSync(it.savePath); };

test('resume continues an unchanged file', async (t) => {
  const f = await fileServer(t), { m } = newManager(t);
  const it = await pauseHalfway(m, f);
  assert.ok((await finish(m, it)).equals(f.data));
  assert.equal(f.starts, 1);
});
test('a different ETag with the same date (server mirrors) still resumes', async (t) => {
  const f = await fileServer(t), { m } = newManager(t);
  const it = await pauseHalfway(m, f);
  f.etag = '"mirror"';
  assert.ok((await finish(m, it)).equals(f.data));
  assert.equal(f.starts, 1);
});
for (const [name, size] of [['same size', 6e6], ['smaller', 5e5], ['bigger', 7e6]]) {
  test(`a file replaced on the server is downloaded again from zero (${name})`, async (t) => {
    const f = await fileServer(t), { m } = newManager(t);
    const it = await pauseHalfway(m, f);
    Object.assign(f, { data: crypto.randomBytes(size), etag: '"v2"', modified: 'Tue, 02 Dec 2025 10:00:00 GMT' });
    assert.ok((await finish(m, it)).equals(f.data));
    assert.equal(f.starts, 2);
  });
}

test('the local API obeys only approved extensions', async (t) => {
  const list = [];
  let answer, asked = 0;
  const pairing = new Pairing({ list, save: () => {}, ask: () => { asked++; return new Promise((r) => (answer = r)); } });
  let opened = 0;
  const { server, port } = await startServer(16812, { '/api/ping': () => ({ app: 'ODM' }), '/api/open': () => { opened++; }, '/api/pair': (b, q) => pairing.request(b, q.headers.origin || '') }, { allowed: (x) => pairing.allowed(x) });
  t.after(() => server.close());
  const call = (p, { body, headers = {} } = {}) => new Promise((resolve, reject) => {
    const q = http.request({ host: '127.0.0.1', port, path: p, method: body ? 'POST' : 'GET', headers }, async (r) => { let s = ''; for await (const c of r) s += c; resolve({ code: r.statusCode, body: s ? JSON.parse(s) : null }); });
    q.on('error', reject); q.end(body ? JSON.stringify(body) : undefined);
  });
  const ext = { origin: 'chrome-extension://aaaa' }, evil = { origin: 'chrome-extension://bbbb' };
  const token = 'ab'.repeat(32), other = 'cd'.repeat(32);
  assert.equal((await call('/api/ping')).code, 200);
  assert.equal((await call('/api/open')).code, 401);
  assert.equal((await call('/api/open', { headers: { ...ext, 'x-odm-token': token } })).code, 401);
  assert.equal((await call('/api/ping', { headers: { origin: 'https://evil.test' } })).code, 403);
  assert.equal((await call('/api/ping', { headers: { host: 'evil.test' } })).code, 403);
  const pair = (tk, headers) => call('/api/pair', { body: { token: tk, browser: 'Chrome' }, headers }).then((r) => r.body.status);
  assert.equal(await pair(token, ext), 'pending');
  assert.equal(await pair(token, ext), 'pending');
  assert.equal(await pair(other, evil), 'busy');
  assert.equal(asked, 1);
  answer(true); await new Promise(setImmediate);
  assert.equal(await pair(token, ext), 'allowed');
  assert.equal((await call('/api/open', { headers: { ...ext, 'x-odm-token': token } })).code, 200);
  assert.equal(await pair(other, evil), 'pending');
  answer(false); await new Promise(setImmediate);
  assert.equal(await pair(other, evil), 'blocked');
  assert.equal(await pair('ef'.repeat(32), evil), 'blocked');
  assert.equal((await call('/api/open', { headers: { ...evil, 'x-odm-token': other } })).code, 401);
  assert.equal(opened, 1);
  assert.ok(!JSON.stringify(list).includes(token));
  pairing.clear();
  assert.equal((await call('/api/open', { headers: { ...ext, 'x-odm-token': token } })).code, 401);
});
