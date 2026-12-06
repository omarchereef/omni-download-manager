// Generates renderer/icons.js from Fluent UI System Icons (MIT).
const fs=require('fs'),path=require('path');
const D=path.join(__dirname,'../node_modules/@fluentui/svg-icons/icons');
const names=['add','arrow_download','play','pause','pause_circle','record_stop','delete','delete_dismiss','settings','calendar_clock','play_circle','stop','search','folder_open','open','copy','link','arrow_clockwise','rename','info','video','music_note_2','image','cube','document_pdf','document','folder_zip','apps','document_text','arrow_sync','checkmark_circle','clock','dismiss','chevron_down','chevron_right','globe','puzzle_piece','top_speed','paint_brush','arrow_download_off','more_horizontal','checkmark','warning','error_circle','folder','arrow_up_right','list','clipboard_paste','board','question_circle','arrow_sort','window_new','shield_checkmark','branch_fork','text_bullet_list_square'];
const { ICON_CHOICES, LIBRARY } = require('../main/categories');
for (const n of [...ICON_CHOICES, ...LIBRARY.map((c) => c.icon), 'edit', 'heart', 'heart_pulse', 'arrow_sync_circle', 'arrow_clockwise_dashes', 'cloud_arrow_down', 'branch_fork', 'star', 'arrow_up', 'arrow_down', 'eye', 'eye_off', 'library', 'add_circle', 'reorder_dots_vertical']) if (!names.includes(n)) names.push(n);
const out={};
for(const n of names){
  for(const v of ['regular','filled']){
    const f=path.join(D,`${n}_20_${v}.svg`);
    if(!fs.existsSync(f)){ if(v==='regular') console.warn('missing',n); continue; }
    out[v==='filled'?n+'_f':n]=fs.readFileSync(f,'utf8').replace(/<svg[^>]*>/,'').replace('</svg>','').replace(/fill="#212121"/g,'');
  }
}
fs.writeFileSync(path.join(__dirname,'../renderer/icons.js'),'window.ICONS='+JSON.stringify(out)+';\nwindow.icon=(n,cls="")=>`<svg class="ic ${cls}" viewBox="0 0 20 20" fill="currentColor" aria-hidden="true">${window.ICONS[n]||""}</svg>`;\n');
console.log('icons',Object.keys(out).length);
