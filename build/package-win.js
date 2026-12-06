// Packages ODM for Windows x64 → dist/ODM-win32-x64/ODM.exe (works from Windows, Linux or macOS).
const path = require('path');
const fs = require('fs');
const { packager } = require('@electron/packager');
const pkg = require('../package.json');
const ROOT = path.join(__dirname, '..');
const stage = path.join(ROOT, 'build', '.stage', 'extension');
fs.rmSync(stage, { recursive: true, force: true });
fs.mkdirSync(stage, { recursive: true });
for (const n of ['chromium', 'firefox']) fs.cpSync(path.join(ROOT, 'extension', n), path.join(stage, n), { recursive: true });

packager({
  dir: ROOT,
  out: path.join(ROOT, 'dist'),
  overwrite: true,
  platform: 'win32',
  arch: 'x64',
  name: 'ODM',
  executableName: 'ODM',
  icon: path.join(ROOT, 'assets', 'icon.ico'),
  appVersion: pkg.version,
  appCopyright: `© ${new Date().getFullYear()} Omar Chereef`,
  extraResource: [stage],
  asar: true,
  prune: true,
  win32metadata: { CompanyName: 'Omar Chereef', FileDescription: 'Omni Download Manager', ProductName: 'Omni Download Manager', InternalName: 'ODM', OriginalFilename: 'ODM.exe' },
  ignore: [/^\/(dist|build|extension|test|docs|\.github)(\/|$)/, /^\/node_modules\/@fluentui/, /\.md$/, /^\/\.git/],
}).then((p) => {
  // keep only a few UI languages of Chromium (saves ~45 MB)
  for (const dir of p) {
    const loc = path.join(dir, 'locales');
    for (const f of fs.readdirSync(loc)) if (!/^(en-US|en-GB|ar|fr)\.pak$/.test(f)) fs.rmSync(path.join(loc, f));
  }
  console.log('Packaged:', p.join(', '));
}).catch((e) => { console.error(e); process.exit(1); });
