// yt-dlp integration: list every quality of a page/stream and download the chosen one.
const fs = require('fs');
const os = require('os');
const path = require('path');
const { spawn } = require('child_process');
const { EventEmitter } = require('events');
const { sanitizeFileName } = require('./net');

const IS_WIN = process.platform === 'win32';

function writeCookieFile(cookies) {
  if (!cookies || !cookies.length) return null;
  const lines = ['# Netscape HTTP Cookie File'];
  for (const c of cookies) {
    const domain = c.hostOnly ? c.domain : (c.domain.startsWith('.') ? c.domain : '.' + c.domain);
    lines.push([
      domain, c.hostOnly ? 'FALSE' : 'TRUE', c.path || '/', c.secure ? 'TRUE' : 'FALSE',
      Math.floor(c.expirationDate || 0), c.name, c.value,
    ].join('\t'));
  }
  const f = path.join(os.tmpdir(), `odm-cookies-${process.pid}-${Date.now()}-${Math.random().toString(36).slice(2)}.txt`);
  fs.writeFileSync(f, lines.join('\n') + '\n');
  return f;
}

function baseArgs(tools, opts = {}) {
  const a = ['--no-warnings', '--no-playlist', '--no-colors'];
  if (fs.existsSync(tools.deno)) a.push('--js-runtimes', 'deno:' + tools.deno);
  if (fs.existsSync(tools.ffmpeg)) a.push('--ffmpeg-location', path.dirname(tools.ffmpeg));
  if (opts.userAgent) a.push('--user-agent', opts.userAgent);
  if (opts.referrer) a.push('--referer', opts.referrer);
  if (opts.cookieFile) a.push('--cookies', opts.cookieFile);
  return a;
}

const UTF8_ENV = { ...process.env, PYTHONIOENCODING: 'utf-8', PYTHONUTF8: '1' };

function run(bin, args, { timeout = 60000 } = {}) {
  return new Promise((resolve, reject) => {
    const p = spawn(bin, args, { windowsHide: true, env: UTF8_ENV });
    p.stdout.setEncoding('utf8');
    p.stderr.setEncoding('utf8');
    let out = '', err = '';
    const t = setTimeout(() => { killTree(p); reject(new Error('Timed out while analyzing the media')); }, timeout);
    p.stdout.on('data', (d) => (out += d));
    p.stderr.on('data', (d) => (err += d));
    p.on('error', (e) => { clearTimeout(t); reject(e); });
    p.on('close', (code) => {
      clearTimeout(t);
      if (code === 0) resolve(out);
      else reject(new Error((err.match(/ERROR:.*$/m) || [err.trim().split('\n').pop() || 'yt-dlp failed'])[0]));
    });
  });
}

function killTree(p) {
  if (!p || p.exitCode !== null) return;
  if (IS_WIN) spawn('taskkill', ['/pid', String(p.pid), '/T', '/F'], { windowsHide: true });
  else p.kill('SIGTERM');
}

const sizeOf = (f, dur) =>
  f.filesize || f.filesize_approx || (f.tbr && dur ? Math.round((f.tbr * 1000 / 8) * dur) : 0);

// Turn yt-dlp's raw format list into a short, clean menu: one entry per resolution + audio choices.
function normalize(info) {
  const dur = info.duration || 0;
  const fmts = (info.formats || (info.url ? [info] : [])).filter(
    (f) => f.url && !/^(mhtml|sb\d)/.test(f.format_id || '') && f.ext !== 'mhtml' && f.protocol !== 'mhtml'
  );
  const AUD = ['mp3', 'm4a', 'aac', 'ogg', 'oga', 'opus', 'wav', 'flac', 'weba'];
  const audioOnly = (f) => f.vcodec === 'none' || (!f.vcodec && AUD.includes(f.ext)) || (f.resolution === 'audio only');
  const audios = fmts.filter((f) => audioOnly(f) && f.acodec !== 'none');
  const bestAudio = audios.slice().sort((a, b) => (b.abr || b.tbr || 0) - (a.abr || a.tbr || 0))[0];
  const bestM4a = audios.filter((a) => a.ext === 'm4a').sort((a, b) => (b.abr || b.tbr || 0) - (a.abr || a.tbr || 0))[0] || bestAudio;

  const videos = fmts.filter((f) => !audioOnly(f));
  const byHeight = new Map();
  const score = (f) => (f.ext === 'mp4' ? 1e7 : 0) + (/avc|h264/.test(f.vcodec || '') ? 5e6 : 0) + (f.acodec && f.acodec !== 'none' ? 1e6 : 0) + (f.tbr || 0);
  for (const f of videos) {
    const h = f.height || 0;
    const cur = byHeight.get(h);
    if (!cur || score(f) > score(cur)) byHeight.set(h, f);
  }
  const out = [];
  [...byHeight.entries()].sort((a, b) => b[0] - a[0]).forEach(([h, f]) => {
    const needsAudio = f.acodec === 'none' && bestAudio;
    const audio = needsAudio ? (f.ext === 'mp4' ? bestM4a : bestAudio) : null;
    const size = sizeOf(f, dur) + (audio ? sizeOf(audio, dur) : 0);
    const fps = f.fps && f.fps > 30 ? Math.round(f.fps) : '';
    const label = h ? `${h}p${fps}` : (f.format_note && !/^(unknown|default)$/i.test(f.format_note) ? f.format_note : 'Best quality');
    const tag = h >= 2160 ? '4K' : h >= 1440 ? '2K' : h >= 720 ? 'HD' : '';
    out.push({
      kind: 'video',
      id: needsAudio ? `${f.format_id}+${audio.format_id}` : f.format_id,
      label, tag,
      ext: needsAudio ? 'mp4' : (f.ext || 'mp4'),
      size, approx: !f.filesize,
      height: h,
    });
  });
  if (bestAudio) {
    out.push({ kind: 'audio', id: bestAudio.format_id, label: 'MP3 audio', tag: 'Best', ext: 'mp3', convert: 'mp3', size: sizeOf(bestAudio, dur), approx: true });
    out.push({ kind: 'audio', id: bestAudio.format_id, label: `Original audio${bestAudio.abr ? ' ' + Math.round(bestAudio.abr) + 'k' : ''}`, ext: bestAudio.ext, size: sizeOf(bestAudio, dur), approx: !bestAudio.filesize });
  } else if (out.length && videos.some((v) => v.acodec !== 'none')) {
    // muxed-only sources (HLS etc): offer audio extraction from best stream
    out.push({ kind: 'audio', id: 'best', label: 'MP3 audio', tag: 'Extract', ext: 'mp3', convert: 'mp3', size: 0, approx: true });
  }
  return {
    title: info.title || info.id || 'media',
    thumbnail: info.thumbnail || '',
    duration: dur,
    extractor: info.extractor_key || info.extractor || '',
    webpage: info.webpage_url || '',
    formats: out,
  };
}

async function probeMedia(tools, url, opts = {}) {
  const cookieFile = writeCookieFile(opts.cookies);
  try {
    const json = await run(tools.ytdlp, [...baseArgs(tools, { ...opts, cookieFile }), '-J', url], { timeout: opts.timeout || 45000 });
    const info = JSON.parse(json);
    let entry = info;
    if (info._type === 'playlist' && info.entries && info.entries.length) {
      const AUD = /^(mp3|m4a|aac|ogg|opus|wav|flac)$/;
      const isVid = (e) => (e.formats || [e]).some((f) => f.vcodec !== 'none' && !AUD.test(f.ext || ''));
      entry = (opts.preferAudio ? info.entries.find((e) => !isVid(e)) : info.entries.find(isVid)) || info.entries[0];
    }
    const r = normalize(entry);
    const fm = entry.formats || [];
    // a page with several files: download the chosen file directly
    r.source = entry !== info && fm.length <= 1 && /^https?:/.test((fm[0] || entry).url || '') ? (fm[0] || entry).url : url;
    return r;
  } finally {
    if (cookieFile) fs.unlink(cookieFile, () => {});
  }
}

// Files yt-dlp produced for a stem ("Title.mp4", "Title.f137.mp4.part"…)
function outputsFor(dir, stem) {
  try {
    return fs.readdirSync(dir).filter((f) => f === stem || f.startsWith(stem + '.')).map((f) => path.join(dir, f));
  } catch { return []; }
}
function findOutput(dir, stem) {
  const list = outputsFor(dir, stem).filter((f) => !/\.(part|ytdl|temp|f\d+\.\w+)$/i.test(f) && !/\.f\d+\./.test(path.basename(f)));
  list.sort((a, b) => { try { return fs.statSync(b).size - fs.statSync(a).size; } catch { return 0; } });
  return list[0] || null;
}

// A download handled by yt-dlp (streams, HLS/DASH, sites like YouTube). Same interface as HttpTask.
class MediaTask extends EventEmitter {
  constructor(item, opts) {
    super();
    this.item = item;
    this.opts = opts; // { tools, connections, limitBps }
    this.running = false;
    this.speed = 0;
  }
  get downloaded() { return this.item.downloaded || 0; }

  start() {
    if (this.running) return;
    const it = this.item, tools = this.opts.tools;
    if (!fs.existsSync(tools.ytdlp)) {
      it.status = 'error';
      it.error = 'Media engine not installed — open Options › Media engine';
      this.emit('update');
      this.emit('stopped');
      return;
    }
    this.running = true;
    this.aborted = false;
    it.status = 'connecting';
    it.error = '';
    this.emit('update');
    this.cookieFile = writeCookieFile(it.cookies);
    fs.mkdirSync(it.dir, { recursive: true });
    const stem = sanitizeFileName(it.stem || 'media').replace(/%/g, '％');
    const args = [
      ...baseArgs(tools, { userAgent: it.userAgent, referrer: it.referrer, cookieFile: this.cookieFile }),
      '--newline', '--continue', '--no-mtime',
      '-N', String(Math.max(1, Math.min(16, this.opts.connections || 8))),
      // --print makes yt-dlp quiet, --progress brings the progress lines back
      '--progress', '--encoding', 'utf-8',
      '--progress-template', 'download:ODMP %(progress.downloaded_bytes)s %(progress.total_bytes)s %(progress.total_bytes_estimate)s %(progress.speed)s %(progress.eta)s',
      '--print', 'after_move:ODMF %(filepath)s',
      '-o', path.join(it.dir, stem + '.%(ext)s'),
    ];
    if (this.opts.limitBps) args.push('-r', String(this.opts.limitBps));
    // only part of the video: yt-dlp fetches just that time range
    const clipLen = it.section && it.section.end > it.section.start ? it.section.end - it.section.start : 0;
    if (clipLen) {
      args.push('--download-sections', `*${it.section.start.toFixed(2)}-${it.section.end.toFixed(2)}`);
      // ffmpeg does this part, and it reports its progress (time written) instead of yt-dlp
      const ff = ['-progress', 'pipe:1', '-nostats'];
      const isVideo = !it.audioOnly && it.convert !== 'mp3';
      if (isVideo && it.preciseCut !== false) {
        // re-encode so the clip starts on a clean frame (a plain copy starts mid-GOP → blocky first seconds)
        args.push('--force-keyframes-at-cuts');
        if (it.ext === 'webm') ff.unshift('-c:v', 'libvpx-vp9', '-deadline', 'realtime', '-cpu-used', '8', '-row-mt', '1', '-crf', '30', '-b:v', '0', '-c:a', 'libopus', '-b:a', '160k');
        else ff.unshift('-c:v', 'libx264', '-preset', 'veryfast', '-crf', '18', '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-b:a', '192k');
      }
      args.push('--downloader-args', 'ffmpeg_o:' + ff.join(' '));
    }
    // chosen format first, then the closest equivalent (format ids can differ between page and stream URLs)
    const h = parseInt(it.height, 10) || 0;
    const fallback = h ? `bv*[height<=${h}]+ba/b[height<=${h}]/bv*+ba/b` : 'bv*+ba/b';
    if (it.convert === 'mp3') args.push('-f', it.formatId && it.formatId !== 'best' ? `${it.formatId}/bestaudio/best` : 'bestaudio/best', '-x', '--audio-format', 'mp3', '--audio-quality', '0');
    else if (it.audioOnly) args.push('-f', `${it.formatId}/bestaudio/best`);
    else {
      args.push('-f', it.formatId ? `${it.formatId}/${fallback}` : fallback);
      if (String(it.formatId).includes('+')) args.push('--merge-output-format', it.ext === 'webm' ? 'webm' : 'mp4');
    }
    args.push(it.url);

    // When video and audio are fetched separately we add up both phases.
    let phaseBase = 0, lastDl = 0, lastTotal = 0;
    let ffT0 = 0, ffBytes = 0;
    const p = (this.proc = spawn(tools.ytdlp, args, { windowsHide: true, env: UTF8_ENV }));
    p.stdout.setEncoding('utf8');
    p.stderr.setEncoding('utf8');
    let errText = '';
    const onLine = (line) => {
      line = line.trim();
      if (line.startsWith('ODMP ')) {
        const [, dl, tot, est, sp, eta] = line.split(' ');
        const d = parseFloat(dl) || 0;
        const t = parseFloat(tot) || parseFloat(est) || 0;
        if (d + 1024 < lastDl) { phaseBase += lastTotal || lastDl; }
        lastDl = d; lastTotal = t || lastTotal;
        it.downloaded = phaseBase + d;
        if (!it.sizeFixed) it.size = Math.max(it.size || 0, phaseBase + t);
        this.speed = parseFloat(sp) || 0;
        this.eta = parseFloat(eta) || 0;
        if (it.status !== 'downloading') { it.status = 'downloading'; this.emit('update'); }
        this.emit('progress');
      } else if (clipLen && line.startsWith('out_time_us=')) {
        // part of a video: progress = time written / length of the part
        const t = (parseInt(line.slice(12), 10) || 0) / 1e6;
        const frac = Math.max(0, Math.min(0.995, t / clipLen));
        const now = Date.now();
        if (!ffT0) ffT0 = now;
        const el = (now - ffT0) / 1000;
        if (!it.size) it.size = 0;
        it.downloaded = Math.round(frac * (it.size || 0));
        it.clipProgress = frac;
        this.speed = el > 0.5 ? (ffBytes || it.downloaded) / el : 0;
        this.eta = frac > 0.01 && el > 1 ? (el / frac) * (1 - frac) : 0;
        if (it.status !== 'downloading') { it.status = 'downloading'; this.emit('update'); }
        this.emit('progress');
      } else if (clipLen && line.startsWith('total_size=')) {
        ffBytes = parseInt(line.slice(11), 10) || ffBytes;
      } else if (line.startsWith('ODMF ')) {
        it.savePath = line.slice(5).trim();
        it.fileName = path.basename(it.savePath);
      } else if (/\[(Merger|ExtractAudio|VideoConvertor|FixupM3u8)\]/.test(line)) {
        it.status = 'merging';
        this.speed = 0;
        this.emit('update');
      } else if (/^ERROR:/.test(line)) {
        errText = line.replace(/^ERROR:\s*/, '');
      }
    };
    let buf = '';
    const feed = (d) => { buf += d; let i; while ((i = buf.indexOf('\n')) >= 0) { onLine(buf.slice(0, i)); buf = buf.slice(i + 1); } };
    p.stdout.on('data', feed);
    p.stderr.on('data', feed);
    p.on('error', (e) => { errText = e.message; });
    p.on('close', (code) => {
      this.running = false;
      this.speed = 0;
      if (this.cookieFile) fs.unlink(this.cookieFile, () => {});
      if (this.aborted) { it.status = 'paused'; }
      else if (code === 0) {
        it.status = 'completed';
        it.completedAt = Date.now();
        if (!it.savePath || !fs.existsSync(it.savePath)) {
          const found = findOutput(it.dir, stem);
          if (found) { it.savePath = found; it.fileName = path.basename(found); }
        }
        try { if (it.savePath && fs.existsSync(it.savePath)) { it.size = fs.statSync(it.savePath).size; it.downloaded = it.size; } } catch {}
        this.emit('done');
      } else {
        it.status = 'error';
        it.error = errText || 'yt-dlp exited with code ' + code;
        this.emit('error', new Error(it.error));
      }
      this.emit('update');
      this.emit('stopped');
    });
  }

  pause() {
    if (!this.running) return;
    this.aborted = true;
    this.speed = 0; this.eta = 0;
    killTree(this.proc);
    this.item.status = 'paused';
    this.emit('update');
  }
}

module.exports = { probeMedia, MediaTask, normalize, writeCookieFile, outputsFor, findOutput };
