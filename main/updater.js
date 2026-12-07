// Updates from GitHub Releases.
// Small update: when the new version uses the same Electron, only the app code (app.asar + the browser extension,
// a few MB) is downloaded and swapped after ODM closes. Otherwise the full installer is run silently.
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
  constructor({ repo, currentVersion, packaged, resourcesDir, exe, workDir }) {
    super();
    this.repo = repo;
    Object.assign(this, { packaged, resourcesDir, exe, workDir });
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
      // ODM-update-<version>-electron-<electron version>.zip → only usable if our Electron is the same
      let patch = null;
      for (const a of rel.assets || []) {
        const m = a.name.match(/^ODM-update-.+-electron-(.+)\.zip$/i);
        if (m && m[1] === process.versions.electron) patch = { name: a.name, url: a.browser_download_url, size: a.size };
      }
      if (!this.canPatch()) patch = null;
      const latest = { version, name: rel.name || 'ODM ' + version, notes: rel.body || '', url: rel.html_url, date: rel.published_at,
        asset: asset ? { name: asset.name, url: asset.browser_download_url, size: asset.size } : null, patch };
      this.set({ latest, status: newer(version, this.current) ? 'available' : 'uptodate', checkedAt: Date.now() });
    } catch (e) {
      this.set({ status: 'error', error: e.message });
    }
    return this.state;
  }

  canPatch() {
    if (process.platform !== 'win32' || !this.packaged || !this.resourcesDir) return false;
    try { fs.accessSync(this.resourcesDir, fs.constants.W_OK); return true; } catch { return false; }
  }

  async fetchTo(asset, file) {
    const { res } = await request(asset.url, { headers: { 'User-Agent': 'ODM-Updater' }, timeout: 60000 });
    if (res.statusCode >= 400) throw new Error('Download failed (' + res.statusCode + ')');
    const total = parseInt(res.headers['content-length'] || asset.size || 0, 10);
    let got = 0;
    await new Promise((resolve, reject) => {
      const out = fs.createWriteStream(file);
      res.on('data', (c) => { got += c.length; if (total) this.set({ progress: got / total }); });
      res.on('error', reject); out.on('error', reject); out.on('finish', resolve);
      res.pipe(out);
    });
    if (total && got < total) throw new Error('Download incomplete');
  }

  // swap app.asar + extension after ODM has exited, then start it again (falls back to the old files on failure)
  async applyPatch(l, quit) {
    fs.mkdirSync(this.workDir, { recursive: true });
    const zip = path.join(this.workDir, 'odm-update.zip');
    const stage = path.join(this.workDir, 'stage');
    await this.fetchTo(l.patch, zip);
    const res = this.resourcesDir, ver = String(l.version).replace(/[^0-9A-Za-z.-]/g, '');
    const cmd = [
      '@echo off', 'chcp 65001 >nul', 'setlocal',
      `set "RES=${res}"`, `set "ZIP=${zip}"`, `set "STAGE=${stage}"`, `set "EXE=${this.exe}"`,
      ':wait', `tasklist /FI "PID eq ${process.pid}" /NH 2>nul | find " ${process.pid} " >nul && (timeout /t 1 /nobreak >nul & goto wait)`,
      'timeout /t 1 /nobreak >nul',
      'rmdir /s /q "%STAGE%" 2>nul',
      'powershell -NoProfile -ExecutionPolicy Bypass -Command "Expand-Archive -LiteralPath $env:ZIP -DestinationPath $env:STAGE -Force"',
      'if not exist "%STAGE%\\app.asar" goto done',
      'copy /y "%RES%\\app.asar" "%RES%\\app.asar.bak" >nul',
      'copy /y "%STAGE%\\app.asar" "%RES%\\app.asar" >nul || goto restore',
      'if exist "%STAGE%\\extension" robocopy "%STAGE%\\extension" "%RES%\\extension" /MIR /NFL /NDL /NJH /NJS /NP >nul',
      `reg add "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\OmniDownloadManager" /v DisplayVersion /d ${ver} /f >nul 2>&1`,
      'del "%RES%\\app.asar.bak" >nul 2>&1',
      'goto done',
      ':restore', 'copy /y "%RES%\\app.asar.bak" "%RES%\\app.asar" >nul',
      ':done', 'start "" "%EXE%"',
      'rmdir /s /q "%STAGE%" 2>nul', 'del "%ZIP%" >nul 2>&1',
      '(goto) 2>nul & del "%~f0"',
    ].join('\r\n');
    const script = path.join(this.workDir, 'apply-update.cmd');
    fs.writeFileSync(script, cmd, 'utf8');
    this.set({ status: 'installing', progress: 1 });
    const p = spawn('cmd.exe', ['/d', '/c', script], { detached: true, stdio: 'ignore', windowsHide: true });
    p.on('error', () => {});
    p.unref();
    setTimeout(quit, 400);
  }

  async downloadAndInstall(quit) {
    const l = this.state.latest;
    if (!l || (!l.asset && !l.patch)) throw new Error('This release has no installer attached');
    if (process.platform !== 'win32') throw new Error('Automatic install works on Windows only');
    this.set({ status: 'downloading', progress: 0, error: '' });
    if (l.patch) {
      try { return await this.applyPatch(l, quit); } catch (e) {
        if (!l.asset) { this.set({ status: 'error', error: e.message }); throw e; }
        this.set({ status: 'downloading', progress: 0 }); // small update failed → full installer
      }
    }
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
