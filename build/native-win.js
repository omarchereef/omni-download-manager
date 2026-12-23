// Builds the version without web pages on Windows: dist/<name>/ and its installer.   node build/native-win.js
const { execFileSync } = require('child_process');
const fs = require('fs');
const path = require('path');

const ROOT = path.join(__dirname, '..');
const NAME = 'Omni Download Manager Preview';
const version = /^version = "(.+)"/m.exec(fs.readFileSync(path.join(ROOT, 'Cargo.toml'), 'utf8'))[1];
const run = (cmd, args) => execFileSync(cmd, args, { cwd: ROOT, stdio: 'inherit' });

run('node', ['build/extension.js']);
run('cargo', ['build', '--release', '--locked', '-p', 'odm-app']);

const dist = path.join(ROOT, 'dist');
const app = path.join(dist, NAME);
fs.rmSync(app, { recursive: true, force: true });
fs.mkdirSync(app, { recursive: true });
fs.copyFileSync(path.join(ROOT, 'target', 'release', 'ODM-Preview.exe'), path.join(app, 'ODM-Preview.exe'));
for (const n of ['chromium', 'firefox']) fs.cpSync(path.join(ROOT, 'extension', n), path.join(app, 'resources', 'extension', n), { recursive: true });

const out = path.join(dist, 'ODM-Preview-Setup-x64.exe');
const nsis = ['C:\\Program Files (x86)\\NSIS\\makensis.exe', 'C:\\Program Files\\NSIS\\makensis.exe'].find((p) => fs.existsSync(p)) || 'makensis';
run(nsis, ['-V2', '-DPREVIEW', `-DVERSION=${version}`, `-DNUMBERS=${version.split('-')[0]}`, `-DSRC=${app}`, `-DOUT=${out}`, path.join(__dirname, 'installer.nsi')]);
console.log('Installer:', out);
