// Segmented multi-connection HTTP downloader (IDM-style dynamic segmentation).
const fs = require('fs');
const fsp = fs.promises;
const path = require('path');
const { EventEmitter } = require('events');
const { request } = require('./net');

const MIN_SPLIT = 1024 * 1024;       // don't split remaining parts smaller than 1 MB
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

class RateLimiter {
  constructor() { this.limit = 0; this.allowance = 0; this.last = Date.now(); }
  setLimit(bytesPerSec) { this.limit = Math.max(0, bytesPerSec | 0); this.allowance = this.limit; }
  async take(n) {
    if (!this.limit) return;
    for (;;) {
      const now = Date.now();
      this.allowance = Math.min(this.limit, this.allowance + ((now - this.last) / 1000) * this.limit);
      this.last = now;
      if (this.allowance >= n || this.allowance >= this.limit) { this.allowance -= n; return; }
      await sleep(Math.min(250, ((n - this.allowance) / this.limit) * 1000));
    }
  }
}

class HttpTask extends EventEmitter {
  constructor(item, opts) {
    super();
    this.item = item;              // persisted record (mutated in place)
    this.opts = opts;              // { connections, retries, limiter }
    this.running = false;
    this.workers = new Set();
    this.speed = 0;
    this._samples = [];
  }

  get downloaded() {
    const it = this.item;
    if (it.segments && it.segments.length) {
      return it.segments.reduce((a, s) => a + Math.max(0, Math.min(s.pos, s.end + 1) - s.start), 0);
    }
    return it.downloaded || 0;
  }

  headers() {
    const h = { ...(this.item.headers || {}) };
    if (this.item.referrer && !h.Referer) h.Referer = this.item.referrer;
    return h;
  }

  _request(url, headers) { return request(url, { headers, cookies: this.item.cookies }); }

  // True when the file on the server is not the one we started downloading.
  // Some servers give a different ETag on each mirror, so the date must differ too (when both are known).
  _changed(h) {
    const it = this.item;
    const total = /\/(\d+)\s*$/.exec(h['content-range'] || '');
    if (total && it.size > 0 && +total[1] !== it.size) return true;
    if (this.restarted) return false;
    const etag = h.etag || '', modified = h['last-modified'] || '';
    const etagDiffers = !!(it.etag && etag && it.etag !== etag);
    const bothDates = !!(it.lastModified && modified);
    if (bothDates) return it.lastModified !== modified && (etagDiffers || !it.etag || !etag);
    return etagDiffers;
  }

  // Opens the first connection. This request IS the download (no separate test request),
  // so links that only work once (WeTransfer, some cloud drives) are not wasted.
  async _openFirst() {
    const it = this.item;
    const url = it.finalUrl || it.url;
    let { res, url: finalUrl } = await this._request(url, { ...this.headers(), Range: 'bytes=0-' });
    if (res.statusCode >= 400 && res.statusCode !== 416) {
      // some servers refuse Range on the first request → try a plain GET
      res.resume();
      ({ res, url: finalUrl } = await this._request(url, this.headers()));
    }
    if (res.statusCode >= 400) {
      res.resume();
      const hint = [401, 403, 404, 410].includes(res.statusCode) ? ' — the link may have expired; start the download again from the website' : '';
      throw Object.assign(new Error(`Server replied ${res.statusCode}${hint}`), { status: res.statusCode });
    }
    const h = res.headers;
    let size = -1, resumable = false;
    if (res.statusCode === 206) {
      const m = /\/(\d+)\s*$/.exec(h['content-range'] || '');
      if (m) { size = parseInt(m[1], 10); resumable = true; }
    } else if (h['content-length']) size = parseInt(h['content-length'], 10);
    it.finalUrl = finalUrl;
    it.size = size;
    it.resumable = resumable && size > 0;
    it.mime = it.mime || String(h['content-type'] || '').split(';')[0].trim();
    it.etag = h.etag || '';
    it.lastModified = h['last-modified'] || '';
    it.probed = true;
    const { fileNameFrom, parseContentDisposition } = require('./net');
    this.emit('probed', { finalUrl, size, resumable, mime: it.mime, fileName: fileNameFrom(finalUrl, h), fromHeader: !!parseContentDisposition(h['content-disposition']) });
    return res;
  }

  async start() {
    if (this.running) return;
    this.running = true;
    this.aborted = false;
    this.noExtra = false;
    this.restarted = false;
    const it = this.item;
    it.error = '';
    it.status = 'connecting';
    this.emit('update');
    try {
      while (await this._attempt() === 'restart' && !this.aborted);
    } finally {
      this.running = false;
      clearInterval(this.timer);
      this.speed = 0;
      if (this.fh) { await this.fh.close().catch(() => {}); this.fh = null; }
      this.emit('stopped');
    }
  }

  async _attempt() {
    const it = this.item;
    let first = null;
    try {
      const resuming = it.probed && it.resumable && it.size > 0 && it.segments && it.segments.length && fs.existsSync(it.savePath + '.odmpart');
      this.resumed = !!resuming;
      if (!resuming) first = await this._openFirst();
      if (this.aborted) { if (first) first.destroy(); return; }
      await fsp.mkdir(path.dirname(it.savePath), { recursive: true });
      this.tmp = it.savePath + '.odmpart';
      if (!it.resumable) {
        // single stream, the server can't resume → (re)start from zero
        it.segments = [];
        it.downloaded = 0;
        this.fh = await fsp.open(this.tmp, 'w');
        it.status = 'downloading';
        this.emit('update');
        this._tickTimer();
        await this._single(first);
      } else {
        if (!resuming) {
          // one open-ended connection; free connections then take over halves of it (IDM style)
          it.segments = [{ start: 0, end: it.size - 1, pos: 0 }];
          this.fh = await fsp.open(this.tmp, 'w');
          await this.fh.truncate(it.size).catch(() => {});
        } else {
          this.fh = await fsp.open(this.tmp, 'r+');
        }
        it.status = 'downloading';
        this.emit('update');
        this._tickTimer();
        await this._multi(first);
      }
      if (this.aborted) return;
      await this._finish();
    } catch (e) {
      if (first) { try { first.destroy(); } catch {} first = null; }
      if (!this.aborted && e.changed && !this.restarted) {
        // never mix two versions of a file: throw away the old part and start from zero, once
        this.restarted = true;
        clearInterval(this.timer);
        if (this.fh) { await this.fh.close().catch(() => {}); this.fh = null; }
        Object.assign(it, { segments: [], downloaded: 0, probed: false, finalUrl: null, size: -1, status: 'connecting' });
        this.emit('update');
        return 'restart';
      }
      if (!this.aborted) {
        it.status = 'error';
        it.error = e.message || String(e);
        this.emit('update');
        this.emit('error', e);
      }
    }
  }

  _tickTimer() {
    clearInterval(this.timer);
    this._samples = [{ t: Date.now(), b: this.downloaded }];
    this.timer = setInterval(() => {
      const now = Date.now(), b = this.downloaded;
      this._samples.push({ t: now, b });
      while (this._samples.length > 6) this._samples.shift();
      const f = this._samples[0];
      this.speed = now > f.t ? ((b - f.b) * 1000) / (now - f.t) : 0;
      this.item.downloaded = b;
      this.emit('progress');
    }, 500);
  }

  async _single(first) {
    const it = this.item;
    let res = first;
    if (!res) ({ res } = await this._request(it.finalUrl || it.url, this.headers()));
    this.workers.add(res);
    if (res.statusCode >= 400) throw new Error(`Server replied ${res.statusCode}`);
    let pos = 0;
    for await (const chunk of res) {
      if (this.aborted) break;
      await this.opts.limiter.take(chunk.length);
      await this.fh.write(chunk, 0, chunk.length, pos);
      pos += chunk.length;
      it.downloaded = pos;
    }
    this.workers.delete(res);
    if (!this.aborted) it.size = pos;
  }

  async _multi(first) {
    const it = this.item;
    const maxConn = Math.max(1, this.opts.connections || 8);
    const active = new Set();
    let failure = null;

    const launch = (seg, res) => {
      const p = this._worker(seg, res).catch((e) => {
        // an extra connection was refused (one-time links): give its part back to the connection before it
        if (e.fatal && seg.pos === seg.start && this._foldBack(seg)) { this.noExtra = true; return; }
        failure = failure || e;
      }).finally(() => active.delete(p));
      active.add(p);
    };

    if (first) launch(it.segments[0], first);
    for (const s of it.segments) if (s.pos <= s.end && !s.busy && active.size < maxConn) launch(s);

    // IDM-style: every free connection takes over half of the biggest remaining part.
    const fill = () => {
      while (active.size < (this.noExtra ? 1 : maxConn) && !this.aborted && !failure) {
        const pending = it.segments.find((s) => s.pos <= s.end && !s.busy);
        if (pending) { launch(pending); continue; }
        if (this.noExtra) break;
        let big = null;
        for (const s of it.segments) if (s.busy && s.end - s.pos > (big ? big.end - big.pos : 2 * MIN_SPLIT)) big = s;
        if (!big) break;
        const mid = big.pos + Math.floor((big.end - big.pos) / 2);
        const ns = { start: mid + 1, end: big.end, pos: mid + 1 };
        big.end = mid;
        it.segments.push(ns);
        it.segments.sort((a, b) => a.start - b.start);
        launch(ns);
      }
    };
    fill();
    while (active.size && !this.aborted) {
      await Promise.race(active);
      if (failure) break;
      fill();
    }
    if (failure && !this.aborted) {
      // stop other connections and report
      this._abortWorkers();
      await Promise.allSettled([...active]);
      throw failure;
    }
    await Promise.allSettled([...active]);
    if (!this.aborted) {
      const left = it.segments.some((s) => s.pos <= s.end);
      if (left) throw new Error('Download incomplete');
      // merge finished segments to keep the record tiny
      it.segments = [{ start: 0, end: it.size - 1, pos: it.size }];
    }
  }

  _foldBack(seg) {
    const segs = this.item.segments;
    // merge into the part just before it; refused parts cascade back to the first (open-ended) connection
    const prev = segs.find((p) => p.end + 1 === seg.start && (p.busy || p.pos === p.start));
    if (!prev) return false;
    prev.end = seg.end;
    segs.splice(segs.indexOf(seg), 1);
    return true;
  }

  async _worker(seg, firstRes) {
    seg.busy = true;
    let attempt = 0;
    try {
      while (seg.pos <= seg.end && !this.aborted) {
        try {
          let res;
          if (firstRes) { res = firstRes; firstRes = null; seg.reqEnd = Infinity; }
          else {
            ({ res } = await this._request(this.item.finalUrl || this.item.url,
              { ...this.headers(), Range: `bytes=${seg.pos}-${seg.end}` }));
            seg.reqEnd = seg.end;
          }
          if (this.aborted) { res.destroy(); return; }
          if (res.statusCode === 403 || res.statusCode === 410 || res.statusCode === 404 || res.statusCode === 401) {
            res.resume();
            // signed link probably expired → re-resolve from original URL once
            if (this.item.finalUrl && this.item.finalUrl !== this.item.url && attempt < 1 && !this.noExtra) {
              this.item.finalUrl = null;
              attempt++;
              continue;
            }
            throw Object.assign(new Error(`Server replied ${res.statusCode}`), { fatal: true });
          }
          if (res.statusCode === 206 ? this._changed(res.headers) : (this.resumed && [200, 416].includes(res.statusCode))) {
            res.destroy();
            throw Object.assign(new Error('The file changed on the server'), { changed: true });
          }
          if (res.statusCode !== 206) {
            res.resume();
            throw Object.assign(new Error(`Server does not support ranges (${res.statusCode})`), { fatal: res.statusCode < 500 });
          }
          this.workers.add(res);
          for await (const chunk of res) {
            if (this.aborted) break;
            const room = seg.end - seg.pos + 1;
            if (room <= 0) break;
            const len = Math.min(room, chunk.length);
            await this.opts.limiter.take(len);
            await this.fh.write(chunk, 0, len, seg.pos);
            seg.pos += len;
            attempt = 0;
            if (seg.pos > seg.end) break;
          }
          this.workers.delete(res);
          res.destroy();
        } catch (e) {
          if (this.aborted) return;
          if (e.fatal || e.changed || ++attempt > (this.opts.retries ?? 8)) throw e;
          await sleep(Math.min(15000, 1000 * attempt * attempt));
        }
      }
    } finally {
      seg.busy = false;
    }
  }

  async _finish() {
    const it = this.item;
    await this.fh.close().catch(() => {});
    this.fh = null;
    let target = it.savePath;
    if (fs.existsSync(target)) {
      const { uniquePath } = require('./net');
      target = uniquePath(target);
      it.savePath = target;
      it.fileName = path.basename(target);
    }
    await fsp.rename(this.tmp, target);
    it.downloaded = it.size > 0 ? it.size : it.downloaded;
    it.status = 'completed';
    it.completedAt = Date.now();
    this.emit('update');
    this.emit('done');
  }

  _abortWorkers() {
    for (const r of this.workers) { try { r.destroy(); } catch {} }
    this.workers.clear();
  }

  pause() {
    if (!this.running) return;
    this.aborted = true;
    this._abortWorkers();
    this.item.status = 'paused';
    this.item.downloaded = this.downloaded;
    if (!this.item.resumable) this.item.downloaded = 0;
    this.emit('update');
  }
}

module.exports = { HttpTask, RateLimiter };
