// Builds the Rust app on Windows: dist/<name>/ and its installer.   node build/rust-win.js [--beta]
const { execFileSync } = require('child_process');
const fs = require('fs');
const path = require('path');

const ROOT = path.join(__dirname, '..');
const beta = process.argv.includes('--beta');
const version = /^version = "(.+)"/m.exec(fs.readFileSync(path.join(ROOT, 'Cargo.toml'), 'utf8'))[1];
const run = (cmd, args) => execFileSync(cmd, args, { cwd: ROOT, stdio: 'inherit' });

run('node', ['build/extension.js']);
run('cargo', ['build', '--release', '--locked', '-p', 'odm', '--features', beta ? 'custom-protocol,beta' : 'custom-protocol']);

const dist = path.join(ROOT, 'dist');
const app = path.join(dist, beta ? 'Omni Download Manager Beta' : 'Omni Download Manager');
fs.rmSync(app, { recursive: true, force: true });
fs.mkdirSync(path.join(app, 'resources', 'extension'), { recursive: true });
fs.copyFileSync(path.join(ROOT, 'target', 'release', 'ODM.exe'), path.join(app, beta ? 'ODM-Beta.exe' : 'ODM.exe'));
for (const n of ['chromium', 'firefox']) fs.cpSync(path.join(ROOT, 'extension', n), path.join(app, 'resources', 'extension', n), { recursive: true });

const out = path.join(dist, `ODM-${beta ? 'Beta-' : ''}Setup-${version}-x64.exe`);
const nsis = ['C:\\Program Files (x86)\\NSIS\\makensis.exe', 'C:\\Program Files\\NSIS\\makensis.exe'].find((p) => fs.existsSync(p)) || 'makensis';
const webview = path.join(dist, 'MicrosoftEdgeWebview2Setup.exe'); // put there by the workflow
run(nsis, ['-V2', `-DVERSION=${version}`, `-DNUMBERS=${version.split('-')[0]}`, `-DSRC=${app}`, `-DOUT=${out}`,
  ...(beta ? ['-DBETA'] : []), ...(fs.existsSync(webview) ? [`-DWEBVIEW2=${webview}`] : []), path.join(__dirname, 'installer.nsi')]);
console.log('Installer:', out);
