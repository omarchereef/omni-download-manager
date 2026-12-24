// Builds ODM on Windows: dist/Omni Download Manager/ and its installer.   node build/windows.js
const { execFileSync } = require('child_process');
const fs = require('fs');
const path = require('path');
const version = require('./version');

const ROOT = path.join(__dirname, '..');
const run = (cmd, args) => execFileSync(cmd, args, { cwd: ROOT, stdio: 'inherit' });

run('node', ['build/extension.js']);
run('cargo', ['build', '--release', '--locked', '-p', 'odm-app']);

const dist = path.join(ROOT, 'dist');
const app = path.join(dist, 'Omni Download Manager');
fs.rmSync(app, { recursive: true, force: true });
fs.mkdirSync(app, { recursive: true });
fs.copyFileSync(path.join(ROOT, 'target', 'release', 'ODM.exe'), path.join(app, 'ODM.exe'));
for (const n of ['chromium', 'firefox']) fs.cpSync(path.join(ROOT, 'extension', n), path.join(app, 'resources', 'extension', n), { recursive: true });

const out = path.join(dist, `ODM-Setup-${version}-x64.exe`);
const nsis = ['C:\\Program Files (x86)\\NSIS\\makensis.exe', 'C:\\Program Files\\NSIS\\makensis.exe'].find((p) => fs.existsSync(p)) || 'makensis';
run(nsis, ['-V2', `-DVERSION=${version}`, `-DSRC=${app}`, `-DOUT=${out}`, path.join(__dirname, 'installer.nsi')]);
console.log('Installer:', out);
