// Builds extension/chromium (Chrome, Edge, Opera, Brave, Vivaldi) and extension/firefox from extension/src.
const fs = require('fs'), path = require('path');
const pkg = require('../package.json');
const SRC = path.join(__dirname, '../extension/src');
const OUT = path.join(__dirname, '../extension');
const D = path.join(__dirname, '../node_modules/@fluentui/svg-icons/icons');
const ICONS = ['arrow_download', 'arrow_download_f', 'video', 'music_note_2', 'image', 'cube', 'checkmark', 'checkmark_circle_f', 'dismiss', 'warning', 'globe', 'open', 'plug_disconnected', 'camera', 'cut', 'eye', 'eye_off'];
const icons = {};
for (const n of ICONS) {
  const [base, f] = n.endsWith('_f') ? [n.slice(0, -2), 'filled'] : [n, 'regular'];
  icons[n] = fs.readFileSync(path.join(D, `${base}_20_${f}.svg`), 'utf8').replace(/<svg[^>]*>/, '').replace('</svg>', '').replace(/fill="#212121"/g, '');
}
const common = {
  manifest_version: 3,
  name: 'Omni Download Manager',
  short_name: 'ODM',
  version: pkg.version,
  description: 'Send downloads to Omni Download Manager. Download buttons for videos, audio, images and 3D models on any site.',
  icons: { 16: 'icons/icon16.png', 32: 'icons/icon32.png', 48: 'icons/icon48.png', 128: 'icons/icon128.png' },
  action: { default_popup: 'popup.html', default_title: 'Omni Download Manager', default_icon: { 16: 'icons/icon16.png', 32: 'icons/icon32.png', 48: 'icons/icon48.png' } },
  permissions: ['downloads', 'storage', 'unlimitedStorage', 'webRequest', 'cookies', 'tabs'],
  host_permissions: ['<all_urls>'],
  content_scripts: [
    { matches: ['<all_urls>'], js: ['hook.js'], all_frames: true, run_at: 'document_start', world: 'MAIN' },
    { matches: ['<all_urls>'], js: ['icons.js', 'content.js'], all_frames: true, run_at: 'document_idle' },
  ],
};
const targets = {
  chromium: { ...common, background: { service_worker: 'background.js' }, minimum_chrome_version: '116' },
  firefox: { ...common, background: { scripts: ['background.js'] },
    browser_specific_settings: { gecko: { id: 'odm@omni-download-manager', strict_min_version: '128.0', data_collection_permissions: { required: ['none'] } } } },
};
function copy(src, dst) {
  fs.mkdirSync(dst, { recursive: true });
  for (const e of fs.readdirSync(src, { withFileTypes: true })) {
    if (e.name.startsWith('manifest')) continue;
    const s = path.join(src, e.name), d = path.join(dst, e.name);
    e.isDirectory() ? copy(s, d) : fs.copyFileSync(s, d);
  }
}
for (const [name, manifest] of Object.entries(targets)) {
  const dir = path.join(OUT, name);
  fs.rmSync(dir, { recursive: true, force: true });
  copy(SRC, dir);
  fs.writeFileSync(path.join(dir, 'manifest.json'), JSON.stringify(manifest, null, 2));
  fs.writeFileSync(path.join(dir, 'icons.js'), 'window.ODM_ICONS=' + JSON.stringify(icons) + ';\n');
  console.log('built', name);
}
