// Updates from GitHub Releases: check the latest release, download the installer, run it silently, restart.
const fs = require('fs');
const os = require('os');
const path = require('path');
const { spawn } = require('child_process');
const { EventEmitter } = require('events');
const { request } = require('./net');

const newer = (a, b) => {
  const pa = String(a).replace(/^v/i, '').split(/[.-]/).map((x) => parseInt(x, 10) || 0);
  const pb = String(b).replace(/^v/i, '').split(/[.-]/).map((x) => parseInt(x, 10) || 0);
  for (let i = 0; i < 3; i++) { if ((pa[i] || 0) > (pb[i] || 0)) return true; if ((pa[i] || 0) < (pb[i] || 0)) return false; }
  return false;
};

class Updater extends EventEmitter {
  constructor({ repo, currentVersion }) {
    super();
    this.repo = repo;
    this.current = currentVersion;
    this.state = { status: repo ? 'idle' : 'disabled', current: currentVersion, latest: null, progress: 0, error: '' };
  }
  set(patch) { Object.assign(this.state, patch); this.emit('state', { ...this.state }); }

  async check() {
    if (!this.repo) { this.set({ status: 'disabled' }); return this.state; }
    this.set({ status: 'checking', error: '' });
    try {
      const { res } = await request(`https://api.github.com/repos/${this.repo}/releases/latest`, {
        headers: { Accept: 'application/vnd.github+json', 'User-Agent': 'ODM-Updater', 'X-GitHub-Api-Version': '2022-11-28' }, timeout: 20000,
      });
      let raw = '';
      for await (const c of res) raw += c;
      if (res.statusCode === 404) { this.set({ status: 'none', latest: null }); return this.state; }
      if (res.statusCode >= 400) throw new Error('GitHub replied ' + res.statusCode);
      const rel = JSON.parse(raw);
      const version = String(rel.tag_name || '').replace(/^v/i, '');
      const asset = (rel.assets || []).find((a) => /ODM-Setup-.*\.exe$/i.test(a.name)) || null;
      const latest = { version, name: rel.name || 'ODM ' + version, notes: rel.body || '', url: rel.html_url, date: rel.published_at,
        asset: asset ? { name: asset.name, url: asset.browser_download_url, size: asset.size } : null };
      this.set({ latest, status: newer(version, this.current) ? 'available' : 'uptodate', checkedAt: Date.now() });
    } catch (e) {
      this.set({ status: 'error', error: e.message });
    }
    return this.state;
  }

  async downloadAndInstall(quit) {
    const l = this.state.latest;
    if (!l || !l.asset) throw new Error('This release has no installer attached');
    if (process.platform !== 'win32') throw new Error('Automatic install works on Windows only');
    this.set({ status: 'downloading', progress: 0, error: '' });
    const file = path.join(os.tmpdir(), l.asset.name);
    try {
      const { res } = await request(l.asset.url, { headers: { 'User-Agent': 'ODM-Updater' }, timeout: 60000 });
      if (res.statusCode >= 400) throw new Error('Download failed (' + res.statusCode + ')');
      const total = parseInt(res.headers['content-length'] || l.asset.size || 0, 10);
      let got = 0;
      await new Promise((resolve, reject) => {
        const out = fs.createWriteStream(file);
        res.on('data', (c) => { got += c.length; if (total) this.set({ progress: got / total }); });
        res.on('error', reject); out.on('error', reject); out.on('finish', resolve);
        res.pipe(out);
      });
      if (total && got < total) throw new Error('Download incomplete');
    } catch (e) {
      this.set({ status: 'error', error: e.message });
      throw e;
    }
    this.set({ status: 'installing', progress: 1 });
    // silent per-user install; the installer closes ODM, replaces the files and starts the new version
    const p = spawn(file, ['/S'], { detached: true, stdio: 'ignore' });
    p.unref();
    setTimeout(quit, 600);
  }
}

module.exports = { Updater, newer };
