// Media engine: yt-dlp (+ ffmpeg for merging/converting, + deno for YouTube JS challenges).
// Downloaded on demand into the app data folder so they can be updated without rebuilding ODM.
const fs = require('fs');
const fsp = fs.promises;
const path = require('path');
const { spawn } = require('child_process');
const { request } = require('./net');

const IS_WIN = process.platform === 'win32';

const SOURCES = IS_WIN ? {
  ytdlp: { url: 'https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe', file: 'yt-dlp.exe' },
  ffmpeg: { url: 'https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip', zip: true, pick: ['ffmpeg.exe', 'ffprobe.exe'] },
  deno: { url: 'https://github.com/denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip', zip: true, pick: ['deno.exe'] },
} : {
  ytdlp: { url: 'https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_linux', file: 'yt-dlp' },
  ffmpeg: { url: 'https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-linux64-gpl.tar.xz', zip: true, pick: ['ffmpeg', 'ffprobe'] },
  deno: { url: 'https://github.com/denoland/deno/releases/latest/download/deno-x86_64-unknown-linux-gnu.zip', zip: true, pick: ['deno'] },
};

class Tools {
  constructor(dir) {
    this.dir = dir;
    this.busy = {};
    this.progress = {};
  }
  exe(name) { return path.join(this.dir, name + (IS_WIN ? '.exe' : '')); }
  get ytdlp() { return this.exe('yt-dlp'); }
  get ffmpeg() { return this.exe('ffmpeg'); }
  get deno() { return this.exe('deno'); }
  status() {
    return {
      ytdlp: fs.existsSync(this.ytdlp),
      ffmpeg: fs.existsSync(this.ffmpeg),
      deno: fs.existsSync(this.deno),
      busy: { ...this.busy },
      progress: { ...this.progress },
      dir: this.dir,
    };
  }
  ready() { const s = this.status(); return s.ytdlp && s.ffmpeg && s.deno; }

  async download(url, dest, key, onProgress) {
    const { res } = await request(url, { timeout: 60000 });
    if (res.statusCode >= 400) throw new Error(`HTTP ${res.statusCode} for ${url}`);
    const total = parseInt(res.headers['content-length'] || '0', 10);
    let got = 0;
    const out = fs.createWriteStream(dest);
    await new Promise((resolve, reject) => {
      res.on('data', (c) => { got += c.length; this.progress[key] = total ? got / total : 0; onProgress && onProgress(); });
      res.on('error', reject);
      out.on('error', reject);
      out.on('finish', resolve);
      res.pipe(out);
    });
  }

  extract(archive, outDir) {
    // Windows 10+ ships bsdtar which can extract .zip; Linux tar handles zip via bsdtar or .tar.xz
    return new Promise((resolve, reject) => {
      const p = spawn('tar', ['-xf', archive, '-C', outDir], { windowsHide: true });
      p.on('error', reject);
      p.on('close', (code) => (code === 0 ? resolve() : reject(new Error('Extraction failed (' + code + ')'))));
    });
  }

  async findFiles(dir, names) {
    const found = {};
    const walk = async (d) => {
      for (const e of await fsp.readdir(d, { withFileTypes: true })) {
        const p = path.join(d, e.name);
        if (e.isDirectory()) await walk(p);
        else if (names.includes(e.name)) found[e.name] = p;
      }
    };
    await walk(dir);
    return found;
  }

  async install(which, onProgress) {
    const src = SOURCES[which];
    if (!src) throw new Error('Unknown tool ' + which);
    if (this.busy[which]) return;
    this.busy[which] = true;
    this.progress[which] = 0;
    onProgress && onProgress();
    try {
      await fsp.mkdir(this.dir, { recursive: true });
      if (!src.zip) {
        const tmp = path.join(this.dir, src.file + '.download');
        await this.download(src.url, tmp, which, onProgress);
        await fsp.rm(path.join(this.dir, src.file), { force: true });
        await fsp.rename(tmp, path.join(this.dir, src.file));
        if (!IS_WIN) await fsp.chmod(path.join(this.dir, src.file), 0o755);
      } else {
        const work = path.join(this.dir, '_' + which);
        await fsp.rm(work, { recursive: true, force: true });
        await fsp.mkdir(work, { recursive: true });
        const arc = path.join(work, path.basename(new URL(src.url).pathname));
        await this.download(src.url, arc, which, onProgress);
        await this.extract(arc, work);
        const found = await this.findFiles(work, src.pick);
        for (const n of src.pick) {
          if (!found[n]) throw new Error(n + ' not found in archive');
          await fsp.rm(path.join(this.dir, n), { force: true });
          await fsp.rename(found[n], path.join(this.dir, n));
          if (!IS_WIN) await fsp.chmod(path.join(this.dir, n), 0o755);
        }
        await fsp.rm(work, { recursive: true, force: true });
      }
      this.progress[which] = 1;
    } finally {
      this.busy[which] = false;
      onProgress && onProgress();
    }
  }

  async installMissing(onProgress) {
    const s = this.status();
    const jobs = [];
    if (!s.ytdlp) jobs.push(this.install('ytdlp', onProgress));
    if (!s.ffmpeg) jobs.push(this.install('ffmpeg', onProgress));
    if (!s.deno) jobs.push(this.install('deno', onProgress));
    const r = await Promise.allSettled(jobs);
    const bad = r.find((x) => x.status === 'rejected');
    if (bad) throw bad.reason;
  }

  // Updates yt-dlp in place (sites change often).
  async updateYtdlp(onProgress) {
    return this.install('ytdlp', onProgress);
  }
}

module.exports = { Tools };
