'use strict';
(async () => {
  const api = window.odm, C = window.ODMC, $ = (s) => document.querySelector(s);
  const token = new URLSearchParams(location.search).get('t');
  const r = await api.invoke('info-get', token);
  C.applyTheme(r.dark, r.accent, r.win11);
  api.on('theme', ({ dark }) => C.applyTheme(dark));
  const info = r.info, settings = r.settings;
  if (!info) { api.invoke('win-close'); return; }
  C.setCategories(settings.categories);

  const dirFor = (cat) => {
    if (!settings.useCategoryFolders) return settings.downloadRoot;
    const c = settings.categories.find((x) => x.id === cat);
    return C.joinPath(settings.downloadRoot, c ? c.folder : 'Other');
  };
  const preview = () => {
    const cat = $('#cat').value;
    const ext = ($('#name').value.match(/\.([a-z0-9]{1,6})$/i) || [, ''])[1].toUpperCase();
    const thumb = info.thumbnail && /^https?:/.test(info.thumbnail)
      ? `<img src="${C.esc(info.thumbnail)}" referrerpolicy="no-referrer" style="width:100px;height:72px;object-fit:cover;border-radius:10px" onerror="this.remove()">` : C.fileIcon({ category: cat }, 'xl');
    $('#preview').innerHTML = `${thumb}<b>${info.size > 0 ? (info.kind === 'media' ? '≈ ' : '') + C.fmtBytes(info.size) : 'Size unknown'}</b>
      <small>${ext || 'File'}${info.kind === 'media' ? '<br>' + C.esc(info.description || '') : info.resumable === true ? '<br>Resume supported' : info.resumable === false ? '<br>No resume' : ''}</small>`;
    $('#rememberLbl').textContent = `Always save ${C.CAT[cat]?.name || 'this category'} here`;
  };

  $('#url').value = info.url;
  $('#url').title = info.url;
  $('#name').value = info.fileName;
  $('#cat').innerHTML = settings.categories.filter((c) => c.enabled !== false || c.id === info.category).map((c) => `<option value="${c.id}" ${c.id === info.category ? 'selected' : ''}>${C.esc(c.name)}</option>`).join('');
  $('#dir').value = info.dir;
  $('#browse').innerHTML = icon('folder_open');
  $('#later').innerHTML = `${icon('text_bullet_list_square')} Download later`;
  $('#start').innerHTML = `${icon('arrow_download')} Start download`;
  document.title = `Download file info — ${info.fileName}`;
  preview();

  $('#cat').onchange = () => { $('#dir').value = dirFor($('#cat').value); preview(); };
  $('#name').oninput = preview;
  $('#browse').onclick = async () => { const p = await api.invoke('choose-folder', $('#dir').value); if (p) $('#dir').value = p; };
  const submit = (later) => api.invoke('info-submit', token, {
    fileName: $('#name').value.trim() || info.fileName, dir: $('#dir').value.trim(), category: $('#cat').value,
    description: $('#desc').value.trim(), rememberDir: $('#remember').checked, later,
  });
  $('#start').onclick = () => submit(false);
  $('#later').onclick = () => submit(true);
  $('#cancel').onclick = () => api.invoke('win-close');
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') api.invoke('win-close');
    if (e.key === 'Enter' && document.activeElement.tagName !== 'BUTTON') submit(false);
  });
  $('#start').focus();
})();
