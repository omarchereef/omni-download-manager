// Builds dist/ODM-Setup-<version>-x64.exe with NSIS.
// Needs makensis: Windows "choco install nsis", Linux "apt install nsis".
const { execFileSync } = require('child_process');
const fs = require('fs');
const path = require('path');
const pkg = require('../package.json');

const dist = path.join(__dirname, '..', 'dist');
let src = path.join(dist, 'ODM-win32-x64');
if (!fs.existsSync(src)) src = path.join(dist, 'Omni Download Manager');
const out = path.join(dist, `ODM-Setup-${pkg.version}-x64.exe`);

const winPaths = ['C:\\Program Files (x86)\\NSIS\\makensis.exe', 'C:\\Program Files\\NSIS\\makensis.exe'];
const bin = winPaths.find((p) => fs.existsSync(p)) || 'makensis';

execFileSync(bin, ['-V2', `-DVERSION=${pkg.version}`, `-DSRC=${src}`, `-DOUT=${out}`, path.join(__dirname, 'installer.nsi')], { stdio: 'inherit' });
console.log('Installer:', out);
