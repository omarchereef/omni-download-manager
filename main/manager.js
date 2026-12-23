// Download manager: list, persistence, queue, events.
const fs = require('fs');
const path = require('path');
const { EventEmitter } = require('events');
const { HttpTask, RateLimiter } = require('./engine');
const { MediaTask, outputsFor, findOutput } = require('./media');
const { categorize, extOf } = require('./categories');
const { sanitizeFileName, uniquePath, fileNameFrom } = require('./net');

let seq = Date.now();
const newId = () => (seq++).toString(36);

class Manager extends EventEmitter {
  constructor({ dataDir, settings, tools, trash, vault }) {
    super();
    // vault: { seal(text) → string|null, open(string) → text } encrypts cookies on disk; without it they aren't saved
    this.vault = vault || { seal: () => null, open: () => '' };
    // trash(path) → Promise; moves a file to the Recycle Bin (falls back to deleting)
    this.trash = trash || ((p) => fs.promises.rm(p, { force: true }));
    this.dataDir = dataDir;
    this.settings = settings;
    this.tools = tools;
    this.file = path.join(dataDir, 'downloads.json');
    this.items = new Map();
    this.tasks = new Map();
    this.limiter = new RateLimiter();
    this.queueRunning = false;
    this.applySettings();
    this.load();
    this._progTimer = setInterval(() => this._emitProgress(), 500);
    this._saveTimer = setInterval(() => { if (this.tasks.size) this.save(); }, 5000);
  }

  applySettings() {
    this.limiter.setLimit((this.settings.speedLimitKB || 0) * 1024);
  }

  load() {
    try {
      const arr = JSON.parse(fs.readFileSync(this.file, 'utf8'));
      for (const it of arr) {
        if (['downloading', 'connecting', 'merging', 'queued'].includes(it.status)) it.status = 'paused';
        this._importCookies(it);
        this.items.set(it.id, it);
      }
    } catch {}
  }

  // Lists written by ODM 1.5.0 and older kept cookies as plain text, mixed into one header.
  _importCookies(it) {
    const old = it.headers && it.headers.Cookie;
    if (!old) return;
    delete it.headers.Cookie;
    // image batches could hold cookies of several sites that can't be told apart any more → drop them
    if (it.status === 'completed' || (it.category === 'image' && it.inQueue)) return;
    let domain = '';
    try { domain = new URL(it.url).hostname; } catch { return; }
    it.cookies = old.split('; ').map((p) => { const i = p.indexOf('='); return { name: p.slice(0, i), value: p.slice(i + 1), domain, hostOnly: true, path: '/' }; });
  }

  // What is written to disk for one item: cookies only in encrypted form
  _record(it) {
    const { cookies, ...c } = it;
    if (cookies && cookies.length) {
      if (it.cookies !== it._sealedFrom) {
        let sealed = null;
        try { sealed = this.vault.seal(JSON.stringify(cookies)); } catch {}
        Object.defineProperty(it, '_sealedFrom', { value: cookies, writable: true, configurable: true, enumerable: false });
        it.cookiesSealed = sealed || undefined;
      }
      c.cookiesSealed = it.cookiesSealed;
    }
    const t = this.tasks.get(it.id);
    if (t) c.downloaded = t.downloaded;
    if (c.segments) c.segments = c.segments.map(({ start, end, pos }) => ({ start, end, pos }));
    return c;
  }

  _openCookies(it) {
    if (it.cookies || !it.cookiesSealed) return;
    try { it.cookies = JSON.parse(this.vault.open(it.cookiesSealed)); } catch { it.cookies = []; }
  }

  _write() {
    fs.mkdirSync(this.dataDir, { recursive: true });
    const tmp = this.file + '.tmp';
    fs.writeFileSync(tmp, JSON.stringify([...this.items.values()].map((it) => this._record(it))));
    fs.renameSync(tmp, this.file);
  }

  save() {
    clearTimeout(this._saveDebounce);
    this._saveDebounce = setTimeout(() => {
      this._write();
    }, 400);
  }

  takenPaths(exceptId) {
    return new Set([...this.items.values()].filter((x) => x.id !== exceptId && x.status !== 'completed').map((x) => x.savePath));
  }

  categoryDir(catId) {
    const root = this.settings.downloadRoot;
    if (!this.settings.useCategoryFolders) return root;
    const c = (this.settings.categories || []).find((x) => x.id === catId);
    const P = process.env.ODM_WINPATHS ? path.win32 : path; // (screenshots made on Linux show Windows paths)
    return P.resolve(root, c ? c.folder : 'Other'); // a folder can also be an absolute path
  }

  // Where a file would go — used by the "new download" dialog too.
  suggest(fileName, mime, size) {
    const category = categorize(fileName, mime, this.settings, size);
    const dir = this.categoryDir(category);
    return { category, dir, fileName: sanitizeFileName(fileName) };
  }

  add(o) {
    const id = newId();
    const kind = o.kind === 'media' ? 'media' : 'http';
    let fileName = sanitizeFileName(o.fileName || (kind === 'media' ? `${o.stem || 'media'}.${o.ext || 'mp4'}` : fileNameFrom(o.url)));
    const category = o.category || categorize(fileName, o.mime, this.settings, o.size);
    const dir = o.dir || this.categoryDir(category);
    const savePath = uniquePath(path.join(dir, fileName), this.takenPaths());
    fileName = path.basename(savePath);
    const headers = { ...(o.headers || {}) };
    if (o.userAgent) headers['User-Agent'] = o.userAgent;
    const it = {
      id, kind, url: o.url, finalUrl: null, fileName, savePath, dir, category,
      size: o.size > 0 ? o.size : -1, downloaded: 0, status: 'paused', error: '',
      created: Date.now(), completedAt: 0, resumable: false, probed: false, segments: [],
      referrer: o.referrer || '', headers, pageUrl: o.pageUrl || '', description: o.description || '',
      inQueue: !!o.queue, userNamed: !!o.fileName, userDir: !!o.dir,
      thumbnail: o.thumbnail || '', mime: o.mime || '', startedAt: 0, activeMs: 0, cookies: o.cookies || [],
    };
    if (kind === 'media') {
      Object.assign(it, {
        formatId: o.formatId, convert: o.convert || '', ext: o.ext || 'mp4', height: o.height || 0, audioOnly: o.kindHint === 'audio' && !o.convert,
        section: o.section && o.section.end > o.section.start ? { start: +o.section.start, end: +o.section.end } : null, preciseCut: o.preciseCut !== false,
        stem: path.basename(fileName, path.extname(fileName)),
        userAgent: o.userAgent || '', sizeFixed: false,
      });
    }
    this.items.set(id, it);
    this.save();
    this.emit('changed');
    if (o.start !== false && !o.queue) this.start(id);
    else if (o.queue && this.queueRunning) this._fillQueue();
    return it;
  }

  // Something ODM produced itself (e.g. a saved web page) → shows in the list as completed
  addCompleted({ url, savePath, category, pageUrl, description }) {
    const id = newId();
    let size = 0;
    try { size = fs.statSync(savePath).size; } catch {}
    const now = Date.now();
    this.items.set(id, {
      id, kind: 'http', url, finalUrl: null, fileName: path.basename(savePath), savePath, dir: path.dirname(savePath), category,
      size, downloaded: size, status: 'completed', error: '', created: now, completedAt: now, startedAt: now, resumable: false,
      probed: true, segments: [], referrer: pageUrl || '', headers: {}, pageUrl: pageUrl || '', description: description || '', inQueue: false,
    });
    this.save();
    this.emit('changed');
    this.emit('completed', this.items.get(id));
    return this.items.get(id);
  }

  start(id) {
    const it = this.items.get(id);
    if (!it || it.status === 'completed' || this.tasks.has(id)) return;
    this._openCookies(it);
    const task = it.kind === 'media'
      ? new MediaTask(it, { tools: this.tools, connections: this.settings.connections, limitBps: (this.settings.speedLimitKB || 0) * 1024 })
      : new HttpTask(it, { connections: this.settings.connections, retries: this.settings.retries, limiter: this.limiter });
    this.tasks.set(id, task);
    if (!it.startedAt) it.startedAt = Date.now();
    const runStart = Date.now();
    task.on('update', () => { this.save(); this.emit('changed'); });
    task.on('probed', (p) => {
      // fix the file name/extension using what the server says, if the user didn't pick one
      if (!it.userNamed && p.fileName && extOf(p.fileName) && p.fileName !== it.fileName &&
          (!extOf(it.fileName) || p.fromHeader)) {
        if (!it.userDir) {
          it.category = categorize(p.fileName, p.mime, this.settings, p.size);
          it.dir = this.categoryDir(it.category);
        }
        const np = uniquePath(path.join(it.dir, p.fileName), this.takenPaths(it.id));
        it.savePath = np; it.fileName = path.basename(np);
      }
    });
    task.on('done', () => this.emit('completed', it));
    task.on('error', () => this.emit('failed', it));
    task.on('stopped', () => {
      it.activeMs = (it.activeMs || 0) + (Date.now() - runStart);
      this.tasks.delete(id);
      this.save();
      this.emit('changed');
      if (this.queueRunning) setTimeout(() => this._fillQueue(), 300);
    });
    task.start();
  }

  pause(id) {
    const t = this.tasks.get(id);
    if (t) t.pause();
    else {
      const it = this.items.get(id);
      if (it && it.status === 'queued') { it.status = 'paused'; this.emit('changed'); }
    }
  }

  pauseAll() {
    this.queueRunning = false;
    for (const id of [...this.tasks.keys()]) this.pause(id);
    for (const it of this.items.values()) if (it.status === 'queued') it.status = 'paused';
    this.emit('changed');
    this.emit('queue', false);
  }

  startQueue() {
    this.queueRunning = true;
    for (const it of this.items.values()) if (it.inQueue && it.status !== 'completed' && !this.tasks.has(it.id)) it.status = 'queued';
    this.emit('queue', true);
    this._fillQueue();
  }

  stopQueue() {
    this.queueRunning = false;
    for (const it of this.items.values()) {
      if (!it.inQueue) continue;
      if (this.tasks.has(it.id)) this.pause(it.id);
      else if (it.status === 'queued') it.status = 'paused';
    }
    this.emit('changed');
    this.emit('queue', false);
  }

  _fillQueue() {
    if (!this.queueRunning) return;
    const max = Math.max(1, this.settings.maxActive || 3);
    let active = [...this.tasks.keys()].filter((id) => this.items.get(id)?.inQueue).length;
    const waiting = [...this.items.values()].filter((x) => x.inQueue && x.status === 'queued').sort((a, b) => a.created - b.created);
    for (const it of waiting) {
      if (active >= max) break;
      this.start(it.id);
      active++;
    }
    const left = [...this.items.values()].some((x) => x.inQueue && (x.status === 'queued' || this.tasks.has(x.id)));
    if (!left) {
      this.queueRunning = false;
      this.emit('queue', false);
      this.emit('queueDone');
    }
    this.emit('changed');
  }

  setQueued(ids, inQueue) {
    for (const id of ids) {
      const it = this.items.get(id);
      if (!it) continue;
      it.inQueue = inQueue;
      if (inQueue && this.queueRunning && it.status !== 'completed' && !this.tasks.has(id)) it.status = 'queued';
    }
    this.save();
    if (this.queueRunning) this._fillQueue();
    this.emit('changed');
  }

  // Files that belong to an item (final file + any leftovers)
  filesOf(it) {
    const set = new Set();
    if (it.savePath) { set.add(it.savePath); set.add(it.savePath + '.odmpart'); }
    if (it.kind === 'media' && it.status === 'completed' && it.savePath && !fs.existsSync(it.savePath)) {
      const stem = it.stem || path.basename(it.savePath, path.extname(it.savePath));
      const f = findOutput(it.dir || path.dirname(it.savePath), stem);
      if (f) set.add(f);
    }
    if (it.kind === 'media') {
      // only yt-dlp leftovers of this exact stem (Title.f137.mp4, Title.mp4.part, Title.temp.mp4…)
      const stem = it.stem || path.basename(it.savePath || '', path.extname(it.savePath || ''));
      for (const f of outputsFor(it.dir || path.dirname(it.savePath), stem)) {
        const rest = path.basename(f).slice(stem.length);
        if (/^(\.f[\w-]+)?\.\w+(\.part(-frag\d+)?|\.ytdl)$|^\.f[\w-]+\.\w+$|^\.temp\.\w+$/i.test(rest)) set.add(f);
      }
    }
    return [...set].filter((f) => { try { return fs.existsSync(f); } catch { return false; } });
  }

  async remove(ids, withFiles = false) {
    const errors = [];
    const jobs = [];
    for (const id of ids) {
      const it = this.items.get(id);
      if (!it) continue;
      const t = this.tasks.get(id);
      const stopped = t ? new Promise((r) => { t.once('stopped', r); setTimeout(r, 4000); }) : Promise.resolve();
      if (t) t.pause();
      this.items.delete(id);
      jobs.push(stopped.then(async () => {
        this.tasks.delete(id);
        await new Promise((r) => setTimeout(r, 250)); // let Windows release file handles
        for (const f of this.filesOf(it)) {
          const partial = f.endsWith('.odmpart') || f.endsWith('.part') || f.endsWith('.ytdl') || it.status !== 'completed';
          if (!withFiles && !partial) continue;
          try {
            if (partial) await fs.promises.rm(f, { force: true });
            else await this.trash(f);
          } catch (e) {
            try { await fs.promises.rm(f, { force: true }); } catch (e2) { errors.push(`${path.basename(f)}: ${e2.code === 'EBUSY' || e2.code === 'EPERM' ? 'file is open in another program' : e2.message}`); }
          }
        }
      }));
    }
    this.save();
    this.emit('changed');
    await Promise.all(jobs);
    return { errors };
  }

  removeCompleted() {
    this.remove([...this.items.values()].filter((x) => x.status === 'completed').map((x) => x.id));
  }

  redownload(id) {
    const it = this.items.get(id);
    if (!it) return;
    if (this.tasks.has(id)) return;
    try { fs.rmSync(it.savePath + '.odmpart', { force: true }); } catch {}
    Object.assign(it, { status: 'paused', downloaded: 0, segments: [], probed: false, finalUrl: null, completedAt: 0, error: '' });
    this.start(id);
  }

  rename(id, newName) {
    const it = this.items.get(id);
    if (!it || this.tasks.has(id) || !newName) return;
    newName = sanitizeFileName(newName);
    const np = path.join(path.dirname(it.savePath), newName);
    if (it.status === 'completed' && fs.existsSync(it.savePath)) fs.renameSync(it.savePath, np);
    else if (fs.existsSync(it.savePath + '.odmpart')) fs.renameSync(it.savePath + '.odmpart', np + '.odmpart');
    it.savePath = np; it.fileName = newName; it.userNamed = true;
    this.save();
    this.emit('changed');
  }

  view(it) {
    const t = this.tasks.get(it.id);
    const downloaded = t ? t.downloaded : it.downloaded;
    const speed = t ? t.speed : 0;
    const remaining = it.size > 0 ? it.size - downloaded : 0;
    const eta = t && t.eta > 0 ? t.eta : (speed > 0 && remaining > 0 ? remaining / speed : 0);
    return {
      id: it.id, kind: it.kind, url: it.url, fileName: it.fileName, savePath: it.savePath, dir: it.dir || path.dirname(it.savePath),
      category: it.category, size: it.size, downloaded, status: it.status, error: it.error,
      created: it.created, completedAt: it.completedAt, resumable: it.resumable || it.kind === 'media',
      speed, eta, inQueue: !!it.inQueue, thumbnail: it.thumbnail || '', mime: it.mime || '',
      startedAt: it.startedAt || 0, activeMs: (it.activeMs || 0) + (t && it.startedAt ? 0 : 0), finalUrl: it.finalUrl || '',
      referrer: it.referrer, pageUrl: it.pageUrl, description: it.description || '',
      segments: it.size > 0 && it.segments ? it.segments.map((s) => [s.start / it.size, (Math.min(s.pos, s.end + 1)) / it.size, (s.end + 1) / it.size, s.busy ? 1 : 0]) : [],
      connections: it.segments ? it.segments.filter((s) => s.busy).length : 0,
    };
  }

  list() { return [...this.items.values()].map((it) => this.view(it)); }

  _emitProgress() {
    if (!this.tasks.size) return;
    const out = [];
    for (const id of this.tasks.keys()) { const it = this.items.get(id); if (it) out.push(this.view(it)); }
    this.emit('progress', out);
  }

  totalSpeed() { let s = 0; for (const t of this.tasks.values()) s += t.speed || 0; return s; }
  activeCount() { return this.tasks.size; }

  shutdown() {
    for (const t of this.tasks.values()) t.pause();
    clearInterval(this._progTimer);
    clearInterval(this._saveTimer);
    clearTimeout(this._saveDebounce);
    try { this._write(); } catch {}
  }
}

module.exports = { Manager };
