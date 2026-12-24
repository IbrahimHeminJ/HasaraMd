// End-to-end test of diagrams, crash recovery and restoring tabs.
// Run from the project root after a release build:  node tests/e2e/session.mjs
import { launch, sleep, ok, done } from './driver.mjs';
import fs from 'node:fs';
const inline = '<svg width="200" height="40"><rect width="200" height="40" fill="red"/></svg>';
const T = process.env.TEMP, dir = T + '\\hmd-e2e-session', data = T + '\\hmd-sess'; for (const d of [dir, data + '\\drafts']) fs.rmSync(d, { recursive: true, force: true }); fs.mkdirSync(dir, { recursive: true });
const J = JSON.stringify, shots = process.argv[2], P = (n) => `${dir}\\${n}.md`;
const gone = async (a) => { for (let i = 0; i < 100 && !a.exited(); i++) await sleep(50); await sleep(900); };
fs.writeFileSync(P('plain'), '# Plain\n\ntext\n\n' + inline + '\n');
fs.writeFileSync(P('dia'), '# Diagrams\n\n```mermaid\nflowchart LR\n  A[Start] --> B{OK?}\n  B -- yes --> C[Done]\n```\n\n```mermaid\nsequenceDiagram\n  Ann->>Bob: Hello <script>alert(1)</script>\n  Bob-->>Ann: Hi\n```\n\n```mermaid\nflowchart LR\n  A --> [broken\n```\n\n' + 'filler paragraph\n\n'.repeat(120) + '```mermaid\npie title Pets\n  "Dogs" : 3\n  "Cats" : 2\n```\n');
for (let i = 1; i <= 4; i++) fs.writeFileSync(P('t' + i), `# Tab ${i}\n\n` + 'line of text\n\n'.repeat(150));
const go = (files, o = {}) => launch(files, { tag: 'sess', args: [], ...o });

console.log('diagrams');
let a = await go([P('plain')], { settings: { mode: 'light' } }); await a.until('painted'); await sleep(300);
ok(await a.ev(`!window.HasaraMermaid&&!document.querySelector('script[src="/mermaid.js"]')`), 'library is not loaded for documents without diagrams'); ok(await a.ev(`content.querySelector('svg').getBoundingClientRect().width`) === 200, 'inline SVG keeps its size');
await a.ev(`post('open',{paths:[${J(P('dia'))}]})`); await a.until(`content.querySelectorAll('.diagram.ready .dg-view>svg').length===2&&content.querySelector('.dg-error')`);
ok(await a.ev(`[...content.querySelectorAll('.dg-view>svg')].every(s=>s.getBoundingClientRect().width>200&&s.getBoundingClientRect().height>60)`), 'flowchart and sequence diagram are drawn at a readable size'); ok(await a.ev(`/error/i.test($('.dg-error',content).textContent)&&getComputedStyle(content.querySelectorAll('.diagram')[2].querySelector('pre')).display!=='none'`), 'a broken diagram shows its code and the reason');
ok(await a.ev(`!content.querySelector('.dg-view script')&&content.querySelectorAll('.diagram')[3].dataset.state==='waiting'`), 'no scripts inside; diagrams far below wait'); if (shots) { await a.ev(`toast('')||0`).catch(() => {}); await a.shot(shots + '/diagrams.png'); }
const light = await a.ev(`content.querySelector('.dg-view').innerHTML`); await a.ev(`saveSettings({mode:'dark'})`); await a.until(`content.querySelectorAll('.diagram.ready').length>=2&&content.querySelector('.dg-view').innerHTML!==${J(light)}`); ok(true, 'redrawn for dark mode'); if (shots) await a.shot(shots + '/diagrams-dark.png');
await a.ev(`content.querySelector('.dg-toggle').click()`); ok(await a.ev(`getComputedStyle(content.querySelector('.diagram pre')).display!=='none'`), 'Code shows the source'); await a.ev(`content.querySelector('.dg-toggle').click()`);
await a.ev(`content.querySelector('.dg-zoom').click()`); ok(await a.ev(`$('#zoom-dlg').open&&$('.zoom-view svg').getBoundingClientRect().width>content.querySelector('.dg-view svg').getBoundingClientRect().width`), 'Enlarge opens a bigger view'); if (shots) await a.shot(shots + '/zoom.png'); await a.key('escape');
await a.ev('enterEdit()'); await a.until('isEditing()&&ed.view.hasFocus'); await a.ev(`(()=>{const t=ed.text(),i=t.indexOf('Start');window.__blank=0;new MutationObserver(()=>{const v=content.querySelector('.dg-view');if(!v||!v.querySelector('svg'))__blank++}).observe(content,{childList:true,subtree:true});ed.view.dispatch({changes:{from:i,to:i+5,insert:'Begin'}})})()`);
await a.until(`content.querySelector('.dg-view').textContent.includes('Begin')`); ok(await a.ev('__blank') === 0, 'live preview updates without going blank'); await a.ev(`(ed.replace(activeDoc().source),1)`); await sleep(200); await a.ev('exitEdit()');
const html = await a.ev(`(async()=>{const f=eval('('+exportHtml.toString().replace("post('exportHtml', ",'window.__x=(')+')');await f();return __x.html})()`); ok((html.match(/<svg[^>]*id="dg/g) || []).length === 3 && !html.includes('dg-tools"'), 'export contains all diagrams as pictures');

console.log('restoring tabs');
await a.ev(`post('open',{paths:[1,2,3,4].map(i=>${J(dir)}+'\\\\t'+i+'.md')})`); await a.until('state.docs.size===6'); await a.ev(`activate(${J(P('t3'))})`); await a.ev(`(reader.scrollTop=900,1)`); await sleep(600); await a.ev(`doAction('sample')`); await a.until('state.active===state.sampleKey'); await a.ev(`(closeDoc(state.active),activate(${J(P('t3'))}),closeDoc(${J(P('plain'))}),1)`); await sleep(500); await a.ev(`post('quit')`).catch(() => {}); await gone(a); ok(a.exited(), 'closed normally');
fs.rmSync(P('t2'));
a = await go([], { keep: true }); await a.until('painted&&!session.restoring'); const names = await a.ev(`[...document.querySelectorAll('#tabs .tname')].map(x=>x.textContent).join()`);
ok(names === 'dia.md,t1.md,t3.md,t4.md', 'same tabs in the same order, minus a deleted file', names); ok((await a.ev('state.active')).endsWith('t3.md') && Math.abs(await a.ev('reader.scrollTop') - 900) < 3, 'same tab and scroll position', await a.ev('state.active+" "+reader.scrollTop')); ok(await a.ev(`/One file from last time/.test($('#toasts').textContent)`), 'mentions the missing file');

console.log('crash recovery');
await a.ev('enterEdit()'); await a.until('isEditing()&&ed.view.hasFocus'); await a.key('ctrl+home'); await a.type('UNSAVED WORK '); await sleep(1500);
await a.key('ctrl+n'); await a.until('activeDoc().untitled&&ed.view.hasFocus'); await a.type('brand new notes'); await sleep(1500); const before = fs.readFileSync(P('t3'), 'utf8');
a.p.kill(); await gone(a); ok(fs.readFileSync(P('t3'), 'utf8') === before && !before.includes('UNSAVED'), 'killed while editing; file itself untouched');
a = await go([], { keep: true }); await a.until(`painted&&$('#ask-dlg').open`); ok((await a.ev('state.active')).endsWith('t3.md'), 'returns to the last real file, not the draft'); ok(await a.ev(`/t3\\.md/.test($('#ask-dlg p').textContent)&&/Untitled-1\\.md/.test($('#ask-dlg p').textContent)`), 'offers both documents after restart'); if (shots) await a.shot(shots + '/recover.png');
await a.click('#ask-dlg [value=yes]'); await a.until(`[...state.docs.values()].filter(d=>d.edit&&isDirty(d)).length===2`); await sleep(300);
ok(await a.ev(`[...state.docs.values()].filter(d=>d.edit).map(d=>(d===activeDoc()?ed.view.state:d.edit.state).doc.toString().slice(0,16)).sort().join('|')`) === 'UNSAVED WORK # T|brand new notes', 'text is back, still unsaved'); ok(!fs.readFileSync(P('t3'), 'utf8').includes('UNSAVED'), 'nothing is written to the file without asking');
await a.ev(`activate(${J(P('t3'))})`); await a.key('ctrl+s'); await a.until('!isDirty(activeDoc())'); ok(fs.readFileSync(P('t3'), 'utf8').startsWith('UNSAVED WORK # Tab 3'), 'and saves normally');
await a.ev(`post('quit')`).catch(() => {}); await gone(a); a = await go([], { keep: true }); await a.until('painted'); await sleep(600); ok(!(await a.ev(`$('#ask-dlg').open`)), 'no offer after a normal close');
ok(!fs.existsSync(data + '\\drafts') || fs.readdirSync(data + '\\drafts').length === 0, 'no drafts left on disk'); ok(!a.errors.length, 'no script errors', a.errors.join('\n'));
await a.ev(`post('quit')`).catch(() => {}); await gone(a);
a = await go([P('plain')], { keep: true }); await a.until('painted'); await sleep(500); ok(await a.ev('state.docs.size') === 1, 'opening a file directly shows just that file'); a.close(); done();
