// End-to-end test of text direction, find and remote content in the real app.
// Run from the project root after a release build:  node tests/e2e/viewer.mjs
import { launch, sleep, ok, done } from './driver.mjs';
import fs from 'node:fs';
import http from 'node:http';
const dir = process.env.TEMP + '\\hmd-e2e-viewer'; fs.rmSync(dir, { recursive: true, force: true }); fs.mkdirSync(dir, { recursive: true });
const J = JSON.stringify, shots = process.argv[2];
const png = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==', 'base64');
const hits = []; const srv = http.createServer((q, r) => { hits.push(q.url); r.setHeader('content-type', 'image/png'); r.end(png); }).listen(0, '127.0.0.1');
await new Promise((r) => srv.once('listening', r)); const H = `127.0.0.1:${srv.address().port}`;
fs.writeFileSync(dir + '\\local.png', png);
fs.writeFileSync(dir + '\\rtl.md', `# مرحبا بالعالم

هذا نص عربي مع كلمة English داخل السطر.

An English paragraph in between.

- عنصر أول
- عنصر ثان

> اقتباس عربي

> [!NOTE]
> ملاحظة مهمة

| الاسم | العدد |
|:-----:|------:|
| تفاح  | 3     |

\`\`\`js
const x = "نص";
\`\`\`
`);
fs.writeFileSync(dir + '\\find.md', 'Say hello **big** *wide* [world](x.md) now.\n\nhello big\nwide world\n\nhello big\n\nwide world\n\n| a | b |\n|:-:|--:|\n| 1 | 2 |\n\n`İstanbul` and **ISTAN**bul\n\n```rust\nlet hello_world = 1;\n```\n');
fs.writeFileSync(dir + '\\remote.md', `![logo](http://${H}/md.png) ![here](local.png)

<img src="http://${H}/html.png" srcset="http://${H}/set.png 2x"> <img src="//${H}/scheme.png"> <img src=" http://${H}/space.png">

<div style="background:url(http://${H}/css.png);width:50px;height:50px">x</div>
<style>.markdown{background:url(http://${H}/style.png)}</style>
<link rel="prefetch" href="http://${H}/link.png">
<svg width="10" height="10"><image href="http://${H}/svg.png" width="10" height="10"/></svg>
<video src="http://${H}/v.mp4" poster="http://${H}/poster.png"></video>
<picture><source srcset="http://${H}/pic.png"><img src="local.png"></picture>

[a link](http://${H}/page) text
`);
const a = await launch([dir + '\\rtl.md'], { tag: 'view', settings: { mode: 'light', blockRemote: true } }); const { ev, until, click } = a;
await until('painted&&state.active');
console.log('right-to-left text');
const at = (sel) => ev(`getComputedStyle(content.querySelector(${J(sel)})).direction`);
ok(await at('h1') === 'rtl' && await at('p') === 'rtl', 'Arabic heading and paragraph'); ok(await ev(`getComputedStyle([...content.querySelectorAll('p')].find(p=>p.textContent.startsWith('An English'))).direction`) === 'ltr', 'English paragraph stays left to right');
ok(await at('ul') === 'rtl' && await at('blockquote') === 'rtl' && await at('table') === 'rtl' && await at('.markdown-alert') === 'rtl', 'list, quote, alert and table'); ok(await at('pre') === 'ltr', 'code stays left to right');
ok(await ev(`(()=>{const li=content.querySelector('li'),u=li.parentElement,s=getComputedStyle(u);return parseFloat(s.paddingRight)>10&&parseFloat(s.paddingLeft)<2&&parseFloat(getComputedStyle(content.querySelector('blockquote')).borderRightWidth)===3})()`), 'bullets and quote bar on the right');
if (shots) await a.shot(shots + '/rtl.png');
await ev('enterEdit()'); await until('isEditing()&&ed.view.hasFocus'); await sleep(150); ok(await ev(`document.querySelectorAll('.cm-line[dir=rtl]').length>=6&&getComputedStyle([...document.querySelectorAll('.cm-line')].find(l=>l.textContent.startsWith('An English'))).direction==='ltr'`), 'editor lines follow their own direction'); if (shots) await a.shot(shots + '/rtl-edit.png'); await ev('exitEdit()');
console.log('find');
await ev(`post('open',{paths:[${J(dir + '\\find.md')}]})`); await until(`state.active.endsWith('find.md')`);
const find = (q) => ev(`(()=>{openFind();const i=$('#find-input');i.value=${J(q)};i.dispatchEvent(new Event('input'));return state.find.ranges.map(r=>r.toString().replace(/\\s/g,' ')).join('|')})()`);
ok(await find('hello big wide world') === 'hello big wide world|hello big wide world', 'matches across bold, italic, links and line breaks, not across paragraphs', await find('hello big wide world'));
ok(await find('BIG') === 'big|big|big', 'ignores case'); ok(await find('istanbul') === 'ISTANbul', 'part-bold word, with odd Unicode nearby', await find('istanbul')); ok(await find('hello_world') === 'hello_world', 'inside code'); ok(await find('zzz') === '', 'no false matches');
ok(await ev(`getComputedStyle(content.querySelectorAll('td')[0]).textAlign.includes('center')&&getComputedStyle(content.querySelectorAll('td')[1]).textAlign.includes('right')`), 'table column alignment is respected'); await ev('closeFind()');
console.log('remote content');
await ev(`post('open',{paths:[${J(dir + '\\remote.md')}]})`); await until(`state.active.endsWith('remote.md')`); await sleep(900);
ok(hits.length === 0, 'blocked: nothing at all is requested', hits.join()); ok(await ev(`content.querySelectorAll('.img-blocked').length`) === 4 && await ev(`[...content.querySelectorAll('img')].filter(i=>i.naturalWidth===1).length`) === 2, 'placeholders shown, local images still load'); if (shots) await a.shot(shots + '/blocked.png');
await ev('enterEdit()'); await until('isEditing()&&ed.view.hasFocus'); await ev(`ed.view.dispatch({changes:{from:0,insert:'![new](http://${H}/typed.png)\\n\\n'}})`); await until(`content.querySelectorAll('.img-blocked').length===5`); await sleep(300); ok(hits.length === 0, 'also while editing', hits.join()); await ev(`(activeDoc().edit=null,applyDocMode(activeDoc()),morph(activeDoc(),activeDoc().html),buildHead(activeDoc()),1)`);
await click('.img-blocked'); await sleep(400); ok(hits.join() === '/md.png', 'clicking one loads only that one', hits.join());
await click('#load-remote'); await sleep(700); ok(hits.includes('/html.png') || hits.includes('/set.png'), 'Load shows the rest'); ok(await ev(`!document.querySelector('.img-blocked')&&!$('#load-remote')`), 'no placeholders left');
hits.length = 0; await ev(`(state.docs.get(state.active).allowRemote=false,remount(),1)`); await sleep(300); hits.length = 0; await ev(`(openSettings(),$('#set-remote').click(),$('#settings-dlg').close(),1)`); await sleep(500); ok(await ev(`!state.settings.blockRemote&&!document.querySelector('.img-blocked')`), 'turning the setting on loads images');
ok(!a.errors.length, 'no script errors', a.errors.join('\n')); a.close(); srv.close(); done();
