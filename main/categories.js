// Categories: core set + a library of ready-made presets + the user's own custom ones.
// A category: { id, name, folder, ext[], icon, color, badge?, minMB?, maxMB?, core?, enabled?, group? }

const CORE = [
  { id: 'video', name: 'Videos', folder: 'Videos', icon: 'video', color: '#e8556d',
    ext: ['mp4','mkv','webm','avi','mov','wmv','flv','m4v','3gp','mpeg','mpg','m2ts','mts','ogv','vob','ts','rmvb'] },
  { id: 'audio', name: 'Audio', folder: 'Audio', icon: 'music_note_2', color: '#b455d4',
    ext: ['mp3','wav','flac','aac','m4a','ogg','oga','opus','wma','aiff','aif','alac','mid','midi','amr','ape'] },
  { id: 'image', name: 'Images', folder: 'Images', icon: 'image', color: '#2ea271',
    ext: ['jpg','jpeg','png','gif','webp','bmp','tif','tiff','svg','ico','heic','heif','avif','jfif','psd','raw','cr2','nef','dng','exr','hdr','tga'] },
  { id: 'model', name: '3D Models', folder: '3D Models', icon: 'cube', color: '#e7832a',
    ext: ['glb','gltf','fbx','obj','stl','blend','blend1','3ds','dae','ply','usd','usda','usdc','usdz','abc','max','c4d','ma','mb','x3d','3mf','vrm','spp','ztl','zpr','hip','lwo','dxf','step','stp','iges','igs','skp'] },
  { id: 'pdf', name: 'PDF', folder: 'PDF', icon: 'document_pdf', color: '#d9463b', ext: ['pdf'] },
  { id: 'document', name: 'Documents', folder: 'Documents', icon: 'document_text', color: '#2f7fd6',
    ext: ['doc','docx','docm','dot','dotx','xls','xlsx','xlsm','xlsb','xlt','xltx','csv','ppt','pptx','pptm','pps','ppsx','pot','potx','odt','ods','odp','rtf','txt','one','pub','vsd','vsdx','mpp','accdb','mdb','epub','md'] },
  { id: 'compressed', name: 'Compressed', folder: 'Compressed', icon: 'folder_zip', color: '#c9a100',
    ext: ['zip','rar','7z','tar','gz','tgz','bz2','tbz2','xz','txz','zst','lz','lzma','cab','iso','img','arj','z','001'] },
  { id: 'program', name: 'Programs', folder: 'Programs', icon: 'apps', color: '#6b6fd8',
    ext: ['exe','msi','msix','msixbundle','appx','appxbundle','bat','cmd','apk','xapk','aab','jar','dmg','pkg','deb','rpm','appimage','reg','ps1','vsix','crx','xpi'] },
  { id: 'webpage', name: 'Web Pages', folder: 'Web Pages', icon: 'globe', color: '#1ba39c', ext: ['html','htm','mhtml','mht','webarchive','maff'] },
  { id: 'other', name: 'Other', folder: 'Other', icon: 'document', color: '#8a8886', ext: [] },
].map((c) => ({ ...c, core: true, enabled: true }));

// Ready-made categories the user can add (icons are ours, never brand logos; the badge shows the file type)
const L = (group, id, name, icon, color, ext, extra = {}) => ({ group, id, name, folder: extra.folder || name, icon, color, ext, ...extra });
const LIBRARY = [
  L('Design', 'psd', 'Photoshop', 'paint_brush', '#2f9be8', ['psd', 'psb'], { badge: 'PSD' }),
  L('Design', 'ai', 'Illustrator', 'pen', '#f29b1d', ['ai', 'eps'], { badge: 'AI' }),
  L('Design', 'indd', 'InDesign', 'book_open', '#e0457b', ['indd', 'idml', 'indt', 'indb'], { badge: 'INDD' }),
  L('Design', 'xd', 'Adobe XD', 'shapes', '#c24bd8', ['xd'], { badge: 'XD' }),
  L('Design', 'fig', 'Figma', 'design_ideas', '#a259ff', ['fig', 'jam'], { badge: 'FIG' }),
  L('Design', 'sketch', 'Sketch', 'diamond', '#f7b500', ['sketch'], { badge: 'SKT' }),
  L('Design', 'affinity', 'Affinity', 'layer', '#4f8df5', ['afdesign', 'afphoto', 'afpub'], { badge: 'AF' }),
  L('Design', 'fonts', 'Fonts', 'text_font', '#6b6fd8', ['ttf', 'otf', 'woff', 'woff2', 'fon', 'eot'], { badge: 'Aa' }),
  L('Design', 'brushes', 'Brushes & Presets', 'paint_bucket', '#d9774b', ['abr', 'pat', 'asl', 'grd', 'aco', 'ase', 'tpl', 'atn', 'xmp', 'lrtemplate', 'dcp']),
  L('Design', 'luts', 'Color LUTs', 'color', '#e85a9b', ['cube', '3dl', 'look', 'lut', 'csp'], { badge: 'LUT' }),
  L('Design', 'vectors', 'Vectors', 'pen', '#2ea271', ['svg', 'eps', 'cdr', 'emf', 'wmf'], { badge: 'SVG' }),

  L('Motion & Video', 'aep', 'After Effects', 'wand', '#8f72ff', ['aep', 'aet', 'ffx', 'mogrt', 'aepx'], { badge: 'AE' }),
  L('Motion & Video', 'prproj', 'Premiere Pro', 'video_clip', '#7b6cff', ['prproj', 'prel', 'sqpreset', 'epr'], { badge: 'PR' }),
  L('Motion & Video', 'resolve', 'DaVinci Resolve', 'filmstrip', '#e2814a', ['drp', 'drt', 'dra', 'drfx', 'setting'], { badge: 'DR' }),
  L('Motion & Video', 'movies', 'Movies', 'movies_and_tv', '#e04f5f', ['mp4', 'mkv', 'avi', 'mov', 'm4v', 'webm', 'wmv', 'ts'], { minMB: 700 }),
  L('Motion & Video', 'subs', 'Subtitles', 'subtitles', '#5b8def', ['srt', 'ass', 'ssa', 'vtt', 'sub', 'sbv'], { badge: 'SRT' }),

  L('3D', 'blender', 'Blender', 'cube_rotate', '#ea7600', ['blend', 'blend1'], { badge: 'BLEND' }),
  L('3D', 'maya', 'Maya', 'cube_tree', '#37a5cc', ['ma', 'mb', 'mel'], { badge: 'MA' }),
  L('3D', 'max', '3ds Max', 'cube', '#2ab3a6', ['max', '3ds', 'ms', 'mzp'], { badge: 'MAX' }),
  L('3D', 'c4d', 'Cinema 4D', 'cube', '#2d6cdf', ['c4d', 'lib4d'], { badge: 'C4D' }),
  L('3D', 'zbrush', 'ZBrush', 'paint_brush', '#c9a227', ['ztl', 'zpr', 'zbr', 'zmt'], { badge: 'ZTL' }),
  L('3D', 'houdini', 'Houdini', 'sparkle', '#ff6b2c', ['hip', 'hiplc', 'hipnc', 'hda', 'otl', 'bgeo', 'vdb'], { badge: 'HIP' }),
  L('3D', 'substance', 'Substance', 'paint_bucket', '#9ec43c', ['spp', 'sbsar', 'sbs', 'spsm'], { badge: 'SBS' }),
  L('3D', 'textures', 'Textures & HDRI', 'image', '#7a8b99', ['hdr', 'exr', 'tx', 'dds', 'ktx2', 'ktx'], { badge: 'HDR' }),
  L('3D', 'print3d', '3D Printing', 'box', '#16a085', ['stl', '3mf', 'gcode', 'gco', 'amf'], { badge: 'STL' }),

  L('Game Dev', 'unity', 'Unity', 'xbox_controller', '#6e7681', ['unitypackage', 'unity', 'prefab', 'asset'], { badge: 'U' }),
  L('Game Dev', 'unreal', 'Unreal Engine', 'games', '#4a4f5a', ['uasset', 'umap', 'uproject', 'upk', 'pak'], { badge: 'UE' }),
  L('Game Dev', 'godot', 'Godot', 'developer_board', '#478cbf', ['pck', 'tscn', 'tres', 'gd', 'godot'], { badge: 'GD' }),
  L('Game Dev', 'roms', 'Game ROMs & Mods', 'trophy', '#b14bd8', ['nes', 'sfc', 'smc', 'gba', 'gb', 'nds', '3ds', 'n64', 'z64', 'iso', 'cso', 'wbfs', 'nsp', 'xci', 'esp', 'esm']),

  L('Music', 'music', 'Music', 'headphones', '#c547b6', ['mp3', 'flac', 'm4a', 'aac', 'ogg', 'opus', 'wav', 'alac', 'aiff'], { minMB: 1 }),
  L('Music', 'flstudio', 'FL Studio', 'music_note_2', '#f28c28', ['flp', 'fst', 'zip'], { badge: 'FLP', ext: ['flp', 'fst'] }),
  L('Music', 'ableton', 'Ableton Live', 'music_note_2', '#5a5a5a', ['als', 'alp', 'adg', 'adv', 'amxd'], { badge: 'ALS' }),
  L('Music', 'midi', 'MIDI', 'music_note_2', '#e6a23c', ['mid', 'midi', 'kar'], { badge: 'MID' }),
  L('Music', 'samples', 'Samples & Presets', 'mic', '#9b59b6', ['fxp', 'fxb', 'nmsv', 'vital', 'h2p', 'serumpreset', 'nki', 'sf2', 'sfz', 'rx2', 'wav'], { maxMB: 30 }),
  L('Music', 'plugins', 'Audio Plugins', 'puzzle_piece', '#34495e', ['vst3', 'clap', 'aaxplugin', 'component'], { badge: 'VST' }),

  L('Documents', 'ebooks', 'Ebooks & Comics', 'book', '#8e6e53', ['epub', 'mobi', 'azw', 'azw3', 'fb2', 'djvu', 'cbz', 'cbr', 'cb7'], { badge: 'EPUB' }),
  L('Documents', 'sheets', 'Spreadsheets', 'table', '#1f8f4e', ['xls', 'xlsx', 'xlsm', 'xlsb', 'csv', 'ods', 'numbers'], { badge: 'XLS' }),
  L('Documents', 'slides', 'Presentations', 'slide_text', '#d35230', ['ppt', 'pptx', 'pptm', 'pps', 'ppsx', 'odp', 'key'], { badge: 'PPT' }),
  L('Documents', 'word', 'Word documents', 'document_text', '#2b5797', ['doc', 'docx', 'docm', 'odt', 'rtf', 'pages'], { badge: 'DOC' }),

  L('System & Dev', 'android', 'Android Apps', 'phone', '#3ddc84', ['apk', 'xapk', 'apks', 'aab', 'apkm'], { badge: 'APK' }),
  L('System & Dev', 'diskimages', 'Disk Images', 'hard_drive', '#607d8b', ['iso', 'img', 'vhd', 'vhdx', 'vmdk', 'vdi', 'qcow2', 'dmg'], { badge: 'ISO' }),
  L('System & Dev', 'torrents', 'Torrents', 'cloud', '#4caf50', ['torrent'], { badge: 'TOR' }),
  L('System & Dev', 'code', 'Code & Projects', 'code', '#455a64', ['js', 'ts', 'py', 'java', 'c', 'cpp', 'cs', 'go', 'rs', 'php', 'rb', 'json', 'xml', 'yml', 'yaml', 'ipynb', 'sql']),
  L('System & Dev', 'database', 'Databases', 'database', '#795548', ['db', 'sqlite', 'sqlite3', 'mdb', 'accdb', 'bak', 'dump']),
].map((c) => ({ ...c, ext: c.ext }));

// icons and colours offered when the user makes their own category (keeps the UI consistent)
const ICON_CHOICES = ['document', 'folder_zip', 'video', 'movies_and_tv', 'filmstrip', 'video_clip', 'music_note_2', 'headphones', 'mic', 'image', 'camera',
  'paint_brush', 'pen', 'paint_bucket', 'color', 'shapes', 'design_ideas', 'layer', 'text_font', 'cube', 'cube_rotate', 'cube_tree', 'box',
  'games', 'xbox_controller', 'trophy', 'code', 'developer_board', 'database', 'hard_drive', 'cloud', 'phone', 'apps', 'globe',
  'book', 'book_open', 'document_text', 'document_pdf', 'table', 'slide_text', 'subtitles', 'briefcase', 'star', 'heart', 'sparkle',
  'wand', 'rocket', 'lightbulb', 'gift', 'tag', 'pin', 'beaker', 'calculator', 'animal_cat', 'people', 'library', 'diamond', 'puzzle_piece'];
const COLOR_CHOICES = ['#e8556d', '#f28c28', '#e7832a', '#c9a100', '#9ec43c', '#2ea271', '#1ba39c', '#2f9be8', '#2f7fd6', '#5b6ef5', '#6b6fd8', '#8f72ff', '#b455d4', '#e85a9b', '#8e6e53', '#607d8b'];

const MIME_HINTS = [
  [/^video\//, 'video'], [/^audio\//, 'audio'], [/^image\//, 'image'], [/^model\//, 'model'],
  [/pdf/, 'pdf'], [/zip|rar|7z|x-tar|gzip|compressed/, 'compressed'],
  [/msdownload|x-msi|octet-stream.*exe|vnd\.microsoft\.portable-executable/, 'program'],
  [/msword|ms-excel|ms-powerpoint|officedocument|opendocument|rtf|text\/csv/, 'document'],
  [/text\/html/, 'webpage'],
];

function extOf(name) {
  const m = /\.([a-z0-9]{1,14})$/i.exec(String(name || '').split(/[?#]/)[0]);
  return m ? m[1].toLowerCase() : '';
}

// Picks the most specific enabled category: custom/library before core,
// size rules before plain lists, then the shortest extension list.
function categorize(fileName, mime, settings, size) {
  const ext = extOf(fileName);
  const cats = ((settings && settings.categories) || CORE).filter((c) => c.enabled !== false && c.id !== 'other');
  const mb = size > 0 ? size / 1048576 : null;
  const sizeOk = (c) => {
    if (c.minMB == null && c.maxMB == null) return true;
    if (mb == null) return false; // size unknown yet → decided again once the server tells us
    return (c.minMB == null || mb >= c.minMB) && (c.maxMB == null || mb <= c.maxMB);
  };
  if (ext) {
    const hits = cats.filter((c) => (c.ext || []).includes(ext) && sizeOk(c));
    if (hits.length) {
      const score = (c) => (c.core ? 0 : 1000) + (c.minMB != null || c.maxMB != null ? 500 : 0) - Math.min(400, (c.ext || []).length);
      hits.sort((a, b) => score(b) - score(a));
      return hits[0].id;
    }
  }
  if (mime) for (const [re, id] of MIME_HINTS) if (re.test(mime) && cats.some((c) => c.id === id)) return id;
  return 'other';
}

module.exports = { CORE, CATEGORIES: CORE, LIBRARY, ICON_CHOICES, COLOR_CHOICES, categorize, extOf };
