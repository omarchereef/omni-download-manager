// Detect installed browsers and help install the ODM extension into them.
const fs = require('fs');
const path = require('path');
const { spawn } = require('child_process');

const env = (k) => process.env[k] || '';
const PF = env('ProgramFiles') || 'C:\\Program Files';
const PF86 = env('ProgramFiles(x86)') || 'C:\\Program Files (x86)';
const LAD = env('LOCALAPPDATA');

const BROWSERS = [
  { id: 'chrome', name: 'Google Chrome', engine: 'chromium', page: 'chrome://extensions',
    paths: [path.join(PF, 'Google/Chrome/Application/chrome.exe'), path.join(PF86, 'Google/Chrome/Application/chrome.exe'), path.join(LAD, 'Google/Chrome/Application/chrome.exe')] },
  { id: 'edge', name: 'Microsoft Edge', engine: 'chromium', page: 'edge://extensions',
    paths: [path.join(PF86, 'Microsoft/Edge/Application/msedge.exe'), path.join(PF, 'Microsoft/Edge/Application/msedge.exe')] },
  { id: 'opera', name: 'Opera', engine: 'chromium', page: 'opera://extensions',
    paths: [path.join(LAD, 'Programs/Opera/opera.exe'), path.join(LAD, 'Programs/Opera/launcher.exe'), path.join(PF, 'Opera/opera.exe')] },
  { id: 'operagx', name: 'Opera GX', engine: 'chromium', page: 'opera://extensions',
    paths: [path.join(LAD, 'Programs/Opera GX/opera.exe'), path.join(LAD, 'Programs/Opera GX/launcher.exe')] },
  { id: 'brave', name: 'Brave', engine: 'chromium', page: 'brave://extensions',
    paths: [path.join(PF, 'BraveSoftware/Brave-Browser/Application/brave.exe'), path.join(LAD, 'BraveSoftware/Brave-Browser/Application/brave.exe')] },
  { id: 'vivaldi', name: 'Vivaldi', engine: 'chromium', page: 'vivaldi://extensions',
    paths: [path.join(LAD, 'Vivaldi/Application/vivaldi.exe'), path.join(PF, 'Vivaldi/Application/vivaldi.exe')] },
  { id: 'firefox', name: 'Mozilla Firefox', engine: 'firefox', page: 'about:debugging#/runtime/this-firefox',
    paths: [path.join(PF, 'Mozilla Firefox/firefox.exe'), path.join(PF86, 'Mozilla Firefox/firefox.exe'), path.join(LAD, 'Mozilla Firefox/firefox.exe')] },
];

function detect() {
  return BROWSERS.map((b) => {
    const exe = process.platform === 'win32' ? b.paths.find((p) => p && fs.existsSync(p)) : null;
    return { id: b.id, name: b.name, engine: b.engine, installed: !!exe, exe: exe || '' };
  });
}

function copyDir(src, dst) {
  fs.rmSync(dst, { recursive: true, force: true });
  fs.mkdirSync(dst, { recursive: true });
  for (const e of fs.readdirSync(src, { withFileTypes: true })) {
    const s = path.join(src, e.name), d = path.join(dst, e.name);
    if (e.isDirectory()) copyDir(s, d); else fs.copyFileSync(s, d);
  }
}

// Copies the extension to a stable folder, opens the browser's extension page and the folder.
// Chromium browsers no longer allow silent installs of unpacked extensions, so the last click
// ("Load unpacked" → choose folder) is done by the user, guided by the app.
function install(id, { resourcesDir, dataDir, shell, clipboard }) {
  const b = BROWSERS.find((x) => x.id === id);
  if (!b) throw new Error('Unknown browser');
  const exe = detect().find((x) => x.id === id).exe;
  const src = path.join(resourcesDir, 'extension', b.engine === 'firefox' ? 'firefox' : 'chromium');
  const dst = path.join(dataDir, 'extension', b.engine === 'firefox' ? 'firefox' : 'chromium');
  copyDir(src, dst);
  const target = b.engine === 'firefox' ? path.join(dst, 'manifest.json') : dst;
  clipboard.writeText(target);
  if (exe) {
    const p = spawn(exe, [b.page], { detached: true, stdio: 'ignore' });
    p.on('error', () => {});
    p.unref();
  }
  shell.openPath(dst);
  return { folder: dst, target, page: b.page, engine: b.engine, launched: !!exe, name: b.name };
}

// After ODM is updated: refresh the copies made by install(), so browsers load the matching extension.
function refresh({ resourcesDir, dataDir, version }) {
  let updated = false;
  for (const kind of ['chromium', 'firefox']) {
    const src = path.join(resourcesDir, 'extension', kind), dst = path.join(dataDir, 'extension', kind);
    try {
      if (JSON.parse(fs.readFileSync(path.join(dst, 'manifest.json'), 'utf8')).version === version || !fs.existsSync(src)) continue;
      copyDir(src, dst);
      updated = true;
    } catch {} // never installed from ODM
  }
  return updated;
}

module.exports = { detect, install, refresh, BROWSERS };
