/* HasaraMd — UI logic. Talks to the Rust core through window.ipc. */
'use strict';

const $ = (s, r = document) => r.querySelector(s);
const $$ = (s, r = document) => Array.from(r.querySelectorAll(s));
const root = document.documentElement;
const app = $('#app');

const post = (cmd, data = {}) => {
  const msg = JSON.stringify({ cmd, ...data });
  if (window.ipc && window.ipc.postMessage) window.ipc.postMessage(msg);
  else console.debug('[ipc]', msg);
};

const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
const svg = (id, cls = '') => `<svg class="${cls}"><use href="#i-${id}"/></svg>`;

const state = {
  settings: {
    mode: 'light', fontSize: 16, zoom: 1, contentWidth: 'normal', viewMode: 'reader',
    rawHtml: true, softBreaks: false, animations: true, editorPreview: true, sidebarOpen: true, sidebarTab: 'outline', liveReload: true,
  },
  recent: [],
  docs: new Map(),
  order: [],
  active: null,
  registered: false,
  version: '',
  sampleKey: '',
  folderDir: null,
  hl: { text: null, lines: [] }, // heading line numbers of the last text scanned
  find: { query: '', ranges: [], index: -1, matchCase: false },
};

/* ---------------------------------------------------------------- helpers */
const fmtBytes = (n) => (n < 1024 ? `${n} B` : n < 1048576 ? `${(n / 1024).toFixed(1)} KB` : `${(n / 1048576).toFixed(1)} MB`);
const fmtNum = (n) => n.toLocaleString();
function timeAgo(ms) {
  if (!ms) return '';
  const s = Math.max(0, (Date.now() - ms) / 1000);
  if (s < 60) return 'just now';
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
  if (s < 86400 * 7) return `${Math.floor(s / 86400)} d ago`;
  return new Date(ms).toLocaleDateString();
}
const baseName = (p) => String(p).split(/[\\/]/).pop();
const dirName = (p) => { const i = Math.max(p.lastIndexOf('\\'), p.lastIndexOf('/')); return i > 0 ? p.slice(0, i) : ''; };
const reduceMotion = () => !state.settings.animations || matchMedia('(prefers-reduced-motion: reduce)').matches;

function toast(text, kind = 'info', ms = 3200) {
  const el = document.createElement('div');
  el.className = `toast ${kind}`;
  el.textContent = text;
  $('#toasts').append(el);
  setTimeout(() => { el.classList.add('out'); setTimeout(() => el.remove(), 320); }, ms);
}

async function copyText(text) {
  try { await navigator.clipboard.writeText(text); return true; } catch (_) { /* fall back */ }
  const ta = document.createElement('textarea');
  ta.value = text; ta.style.position = 'fixed'; ta.style.opacity = '0';
  document.body.append(ta); ta.select();
  let ok = false;
  try { ok = document.execCommand('copy'); } catch (_) { ok = false; }
  ta.remove();
  return ok;
}

/* ---------------------------------------------------------------- settings / theme */
function isDark() {
  const m = state.settings.mode;
  return m === 'dark' || (m === 'system' && matchMedia('(prefers-color-scheme: dark)').matches);
}

function applyAppearance(animate = false) {
  const s = state.settings;
  const apply = () => {
    if (isDark()) root.setAttribute('data-dark', ''); else root.removeAttribute('data-dark');
    root.classList.toggle('no-anim', !s.animations);
    app.dataset.width = s.contentWidth;
    root.style.setProperty('--doc-size', `${(s.fontSize * s.zoom).toFixed(2)}px`);
    app.classList.toggle('no-side', !s.sidebarOpen);
    $('#btn-sidebar').classList.toggle('on', s.sidebarOpen);
    $('#st-zoom').textContent = `${Math.round(s.zoom * 100)}%`;
    setSeg('#seg-view', s.viewMode);
    setSideTab(s.sidebarTab, false);
    $('#docview').dataset.view = s.viewMode;
    $('#st-live').classList.toggle('on', s.liveReload);
    $('#docview').classList.toggle('no-preview', isEditing() && !s.editorPreview);
    $('#btn-preview').classList.toggle('on', s.editorPreview);
    if (ed) ed.view.requestMeasure();
  };
  if (animate && document.startViewTransition && !reduceMotion()) document.startViewTransition(apply);
  else apply();
}

let settingsTimer = 0;
let settingsPatch = {};
function saveSettings(patch, animate = false) {
  Object.assign(state.settings, patch);
  applyAppearance(animate);
  // Sliders and Ctrl+wheel fire quickly; write the file once they settle.
  Object.assign(settingsPatch, patch);
  clearTimeout(settingsTimer);
  settingsTimer = setTimeout(() => { post('settings', { settings: settingsPatch }); settingsPatch = {}; }, 60);
  syncSettingsDialog();
}

function setSeg(sel, val) {
  const seg = $(sel);
  if (!seg) return;
  let on = null;
  $$('button', seg).forEach((b) => { const m = b.dataset.val === val; b.classList.toggle('on', m); if (m) on = b; });
  const ind = $('.seg-ind', seg);
  if (on && ind) { ind.style.width = `${on.offsetWidth}px`; ind.style.transform = `translateX(${on.offsetLeft}px)`; }
}

/* ---------------------------------------------------------------- sidebar */
function setSideTab(tab, persist = true) {
  const btns = $$('.side-tabs button');
  let on = null;
  btns.forEach((b) => { const m = b.dataset.tab === tab; b.classList.toggle('on', m); if (m) on = b; });
  $$('.side-panel').forEach((p) => p.classList.toggle('on', p.dataset.panel === tab));
  const ind = $('.side-ind');
  if (on) { ind.style.width = `${on.offsetWidth}px`; ind.style.transform = `translateX(${on.offsetLeft - 8}px)`; }
  if (persist && state.settings.sidebarTab !== tab) saveSettings({ sidebarTab: tab });
  if (tab === 'files') refreshFolder();
}

function refreshFolder() {
  const d = state.docs.get(state.active);
  const dir = state.folderDir || (d && d.dir);
  if (dir) post('listFolder', { dir });
  else $('#folder').innerHTML = '<div class="side-empty">Open a file to browse the Markdown files next to it.</div>';
}

function renderFolder(m) {
  state.folderDir = m.dir;
  const active = state.active;
  let html = `<div class="crumb">${svg('folder')}<span title="${esc(m.dir)}">${esc(m.dir)}</span></div>`;
  if (m.parent) html += `<button class="list-item" data-dir="${esc(m.parent)}">${svg('up')}<span class="li-text"><span class="li-name">..</span></span></button>`;
  for (const d of m.dirs) html += `<button class="list-item" data-dir="${esc(d.path)}">${svg('folder')}<span class="li-text"><span class="li-name">${esc(d.name)}</span></span></button>`;
  for (const f of m.files) {
    const on = active && active.toLowerCase() === f.path.toLowerCase();
    html += `<button class="list-item${on ? ' on' : ''}" data-open="${esc(f.path)}" title="${esc(f.path)}">${svg('file')}<span class="li-text"><span class="li-name">${esc(f.name)}</span></span></button>`;
  }
  if (!m.files.length && !m.dirs.length) html += '<div class="side-empty">No Markdown files here.</div>';
  $('#folder').innerHTML = html;
}

function renderRecent() {
  const items = state.recent;
  const make = (compact) => {
    if (!items.length) return '<div class="empty">Files you open will show up here.</div>';
    return items.slice(0, compact ? 20 : 8).map((r) => `
      <div class="list-item" role="button" tabindex="0" data-open="${esc(r.path)}" title="${esc(r.path)}">
        ${svg('file')}
        <span class="li-text"><span class="li-name">${esc(baseName(r.path))}</span><span class="li-sub">${esc(dirName(r.path))} · ${esc(timeAgo(r.opened))}</span></span>
        <button class="li-x" data-forget="${esc(r.path)}" title="Remove from list">${svg('close')}</button>
      </div>`).join('');
  };
  $('#recent-welcome').innerHTML = make(false);
  $('#recent-side').innerHTML = make(true);
}

/* ---------------------------------------------------------------- tabs */
function tabEl(path) { return $$('#tabs .tab').find((t) => t.dataset.path === path); }

function addTab(d) {
  const t = document.createElement('div');
  t.className = reduceMotion() || !painted ? 'tab' : 'tab enter';
  t.setAttribute('role', 'tab');
  t.dataset.path = d.path;
  t.title = d.virtual ? d.name : d.path;
  t.innerHTML = `${svg('file', 'ficon')}<span class="tname"></span><span class="dot"></span><button class="tclose" title="Close (Ctrl+W)">${svg('close')}</button>`;
  $('.tname', t).textContent = d.name;
  $('#tabs').append(t);
  t.scrollIntoView({ inline: 'nearest', block: 'nearest', behavior: reduceMotion() ? 'auto' : 'smooth' });
}

async function closeDoc(path) {
  const d = state.docs.get(path);
  if (!d) return;
  if (isDirty(d)) { if (state.active !== path) activate(path); if (!(await settle(d, 'close it')) || !state.docs.has(d.path)) return; path = d.path; }
  d.edit = null;
  const idx = state.order.indexOf(path);
  state.order.splice(idx, 1);
  state.docs.delete(path);
  post('close', { path });
  if (mounted === d) { content.replaceChildren(); mounted = null; }
  const t = tabEl(path);
  if (t) {
    if (reduceMotion()) t.remove();
    else { t.style.maxWidth = `${t.offsetWidth}px`; requestAnimationFrame(() => t.classList.add('closing')); setTimeout(() => t.remove(), 260); }
  }
  if (state.active === path) {
    state.active = null;
    updateDirtyFlag();
    const next = state.order[Math.min(idx, state.order.length - 1)];
    if (next) activate(next); else showWelcome();
  }
}

function updateDirtyFlag() {
  const any = [...state.docs.values()].some(isDirty);
  if (any !== anyDirty) { anyDirty = any; post('dirty', { on: any }); }
}

function cycleTab(dir) {
  if (state.order.length < 2) return;
  const i = state.order.indexOf(state.active);
  activate(state.order[(i + dir + state.order.length) % state.order.length]);
}

/* ---------------------------------------------------------------- documents */
const content = $('#content');
const viewingSource = () => state.settings.viewMode === 'source' && !isEditing();
const reader = $('#reader-pane');
const srcPane = $('#source-pane');

function showWelcome() {
  state.active = null;
  applyDocMode(null);
  $('#docview').hidden = true;
  $('#welcome').hidden = false;
  $('#outline').innerHTML = '<div class="side-empty">The outline of the open document appears here.</div>';
  spy.hs = []; spy.tops = []; spy.links = []; spy.cur = -2;
  $('#st-path').textContent = 'Ready';
  $('#st-stats').textContent = '';
  $('#progress span').style.transform = 'scaleX(0)';
  post('setTitle', { title: 'HasaraMd' });
  closeFind();
  renderRecent();
}

function saveScroll() {
  const d = state.docs.get(state.active);
  stashEditor(d);
  if (d) { d.scroll = reader.scrollTop; d.srcScroll = srcPane.scrollTop; }
}

function activate(path, anchor) {
  const d = state.docs.get(path);
  if (!d) return;
  const same = state.active === path && mounted === d;
  if (!same) {
    if (state.active) saveScroll();
    state.spyForce = null;
    state.active = path;
    $$('#tabs .tab').forEach((t) => t.classList.toggle('active', t.dataset.path === path));
    const t = tabEl(path);
    if (t) t.scrollIntoView({ inline: 'nearest', block: 'nearest', behavior: reduceMotion() || !painted ? 'auto' : 'smooth' });
    $('#welcome').hidden = true;
    $('#docview').hidden = false;
    renderDoc(d);
    reader.scrollTop = d.scroll || 0;
    srcPane.scrollTop = d.srcScroll || 0;
    post('setTitle', { title: `${isDirty(d) ? '● ' : ''}${d.name} — HasaraMd` });
    if (!d.virtual && d.dir && (!state.folderDir || state.folderDir.toLowerCase() !== d.dir.toLowerCase())) state.folderDir = d.dir;
    if (state.settings.sidebarTab === 'files') refreshFolder();
  }
  if (anchor) scrollToAnchor(anchor);
  onScroll();
}

/* The rendered nodes of inactive tabs are kept, so switching back is instant. */
let mounted = null;
function renderDoc(d) {
  if (mounted !== d) {
    if (mounted) { mounted.frag = document.createDocumentFragment(); mounted.frag.append(...content.childNodes); }
    content.replaceChildren();
    mounted = d;
    if (d.frag && d.shown === currentHtml(d)) {
      content.append(d.frag);
    } else {
      content.innerHTML = currentHtml(d);
      d.shown = currentHtml(d);
      d.keys = null;
      postProcess(content, d);
    }
    d.frag = null;
    applyHighlights(content);
    updateScrollers();
    if (painted && !reduceMotion()) { content.classList.remove('enter'); void content.offsetWidth; content.classList.add('enter'); }
  }
  buildHead(d);
  buildOutline();
  indexHeadings();
  updateStats(d);
  srcShown = null;
  renderSource();
  applyDocMode(d);
  if (state.find.query && $('#findbar').classList.contains('open')) runFind(false);
}

/* Top-level blocks of a rendered document, as [node, key] pairs. */
function blocksOf(html) {
  const t = document.createElement('template');
  t.innerHTML = html;
  return Array.from(t.content.childNodes).filter((n) => n.nodeType !== 3 || n.data.trim()).map((n) => [n, n.nodeType === 1 ? n.outerHTML : n.nodeType + n.data]);
}

/** Update the visible document in place, replacing only blocks that changed.
    Used by the live preview and live reload: no flicker, no lost scroll. */
function morph(d, html) {
  if (mounted !== d) { d.frag = null; return; }
  if (d.shown === html) return;
  d.keys ??= blocksOf(d.shown).map((b) => b[1]);
  const live = Array.from(content.childNodes).filter((n) => n.nodeType !== 3 || n.data.trim());
  const next = blocksOf(html);
  const keys = next.map((b) => b[1]);
  d.shown = html;
  if (live.length !== d.keys.length) {
    // Should not happen; fall back to a full replacement.
    content.innerHTML = html;
    postProcess(content, d);
  } else {
    let a = 0, z = 0;
    while (a < keys.length && a < d.keys.length && keys[a] === d.keys[a]) a++;
    while (z < keys.length - a && z < d.keys.length - a && keys[keys.length - 1 - z] === d.keys[d.keys.length - 1 - z]) z++;
    const holder = document.createElement('div');
    holder.append(...next.slice(a, next.length - z).map((b) => b[0]));
    postProcess(holder, d);
    const fresh = [...holder.childNodes];
    const before = live[live.length - z] || null;
    live.slice(a, live.length - z).forEach((n) => n.remove());
    fresh.forEach((n) => content.insertBefore(n, before));
  }
  d.keys = keys;
  applyHighlights(content);
  updateScrollers();
  buildOutline();
  indexHeadings();
  if (state.find.query && $('#findbar').classList.contains('open')) runFind(false);
  onScroll();
}

/* Colours for code blocks arrive after the text; same metrics, no reflow. */
const hlCache = new Map();
function applyHighlights(el) {
  for (const c of el.querySelectorAll('code[data-hl]')) {
    const html = hlCache.get(c.dataset.hl);
    if (html !== undefined) { c.innerHTML = html; c.removeAttribute('data-hl'); }
  }
}

/* The source pane is only filled while it is visible. */
let srcShown = null;
function renderSource() {
  const d = activeDoc();
  if (!d || d.edit || state.settings.viewMode === 'reader' || srcShown === d.rev + d.path) return;
  srcShown = d.rev + d.path;
  $('#source').innerHTML = d.sourceHtml;
  let g = '';
  for (let i = 1, n = d.source.split('\n').length; i <= n; i++) g += `${i}\n`;
  $('#gutter').textContent = g;
}

function buildHead(d) {
  const words = countWords(d.source);
  const mins = Math.max(1, Math.round(words / 230));
  $('#doc-head').innerHTML = `
    <span class="chip">${svg('file')}${esc(d.name)}</span>
    <span class="chip">${svg('clock')}${mins} min read</span>
    <span class="chip">${fmtNum(words)} words</span>
    ${d.virtual ? `<span class="chip">${svg('lock')}Feature tour · read-only</span>` : `<span class="chip" title="${esc(new Date(d.modified).toLocaleString())}">Modified ${esc(timeAgo(d.modified))}</span><span class="chip">${fmtBytes(d.size)}</span>`}
    ${d.virtual ? '' : `<span class="path" title="${esc(d.path)}">${esc(d.path)}</span>`}`;
}

function countWords(src) {
  const m = src.replace(/```[\s\S]*?```/g, ' ').match(/[\p{L}\p{N}][\p{L}\p{N}'’_-]*/gu);
  return m ? m.length : 0;
}

function showStats(text) {
  $('#st-stats').textContent = `${fmtNum(text.split('\n').length)} lines · ${fmtNum(countWords(text))} words · ${fmtNum(text.length)} chars`;
}
function updateStats(d) {
  showStats(d.edit ? d.edit.text ?? d.source : d.source);
  $('#st-path').textContent = d.virtual || d.untitled ? d.name : d.path;
  $('#st-path').title = d.path;
}

const isAbsUrl = (u) => /^[a-z][a-z0-9+.-]*:/i.test(u) && !/^[a-z]:[\\/]/i.test(u);

function postProcess(el, d) {
  // Wrap tables for horizontal scrolling and rounded borders.
  for (const t of el.querySelectorAll('table')) {
    if (t.parentElement.classList.contains('table-wrap')) continue;
    const w = document.createElement('div');
    w.className = 'table-wrap';
    t.replaceWith(w);
    w.append(t);
  }
  // Resolve local images relative to the document.
  for (const img of el.querySelectorAll('img, video[src], audio[src], source[src]')) {
    const src = img.getAttribute('src') || '';
    if (!src || src.startsWith('#') || src.startsWith('//')) continue;
    if (/^[a-z]:[\\/]/i.test(src) || src.startsWith('\\\\')) img.setAttribute('src', `/file?p=${encodeURIComponent(src)}`);
    else if (!isAbsUrl(src) && d.dir) img.setAttribute('src', `/file?base=${encodeURIComponent(d.dir)}&p=${encodeURIComponent(decodeURIComponentSafe(src.split(/[?#]/)[0]))}`);
    if (img.tagName === 'IMG') {
      img.loading = 'lazy';
      img.addEventListener('error', () => img.classList.add('broken'), { once: true });
    }
  }
  for (const a of el.querySelectorAll('a[href]')) {
    const href = a.getAttribute('href');
    if (isAbsUrl(href) && !href.startsWith('#')) a.title = a.title || href;
  }
  // Task list checkboxes are read-only.
  for (const cb of el.querySelectorAll('input[type=checkbox]')) cb.disabled = true;
}

/* Mark only genuinely overflowing blocks as horizontal scrollers. */
function updateScrollers(el = content) {
  const items = el.querySelectorAll('pre, .table-wrap, .math-block');
  const over = Array.from(items, (x) => x.scrollWidth > x.clientWidth + 1); // one layout pass
  items.forEach((x, i) => x.classList.toggle('scroll-x', over[i]));
}

function decodeURIComponentSafe(s) { try { return decodeURIComponent(s); } catch (_) { return s; } }

function headingsOf(el) { return Array.from(el.querySelectorAll('h1, h2, h3, h4, h5, h6')); }
function headingId(h) {
  if (h.id) return h.id;
  const a = h.querySelector('a.anchor[id], a[id]');
  return a ? a.id : '';
}

function buildOutline() {
  const hs = headingsOf(content);
  if (!hs.length) { $('#outline').innerHTML = '<div class="side-empty">This document has no headings.</div>'; return; }
  const min = Math.min(...hs.map((h) => +h.tagName[1]));
  $('#outline').innerHTML = hs.map((h, i) => {
    const lvl = +h.tagName[1] - min + 1;
    return `<a href="#" class="l${lvl}" data-idx="${i}" title="${esc(h.textContent.trim())}">${esc(h.textContent.trim())}</a>`;
  }).join('');
}

function scrollToEl(target, flash = true) {
  if (!target) return;
  const top = target.getBoundingClientRect().top - reader.getBoundingClientRect().top + reader.scrollTop - 14;
  reader.scrollTo({ top, behavior: reduceMotion() ? 'auto' : 'smooth' });
  state.spyForce = target; // keep the outline on the jumped-to heading even if the page cannot scroll that far
  if (flash && /^H\d$/.test(target.tagName)) { target.classList.remove('flash'); void target.offsetWidth; target.classList.add('flash'); }
}

function scrollToAnchor(anchor) {
  const id = decodeURIComponentSafe(anchor.replace(/^#/, ''));
  let target = document.getElementById(id) || document.getElementById(id.toLowerCase());
  if (!target) return;
  if (target.matches('a.anchor')) target = target.closest('h1,h2,h3,h4,h5,h6') || target;
  if (viewingSource()) saveSettings({ viewMode: 'reader' });
  scrollToEl(target);
}

/* scroll spy + progress
   Heading positions are measured once per layout change and binary-searched
   on scroll, so long documents (hundreds of headings) scroll smoothly. */
const spy = { hs: [], tops: [], links: [], cur: -2 };
function indexHeadings() {
  spy.hs = headingsOf(content);
  spy.links = $$('#outline a');
  spy.cur = -2;
  measureHeadings();
}
function measureHeadings() {
  const base = reader.getBoundingClientRect().top - reader.scrollTop;
  spy.tops = spy.hs.map((h) => h.getBoundingClientRect().top - base);
}
let roRaf = 0;
new ResizeObserver(() => {
  if (!state.active || roRaf) return;
  roRaf = requestAnimationFrame(() => { roRaf = 0; updateScrollers(); measureHeadings(); spy.cur = -2; onScroll(); });
}).observe(content);

let scrollRaf = 0;
function onScroll() {
  if (scrollRaf) return;
  scrollRaf = requestAnimationFrame(() => {
    scrollRaf = 0;
    const el = viewingSource() ? srcPane : reader;
    const max = el.scrollHeight - el.clientHeight;
    $('#progress span').style.transform = `scaleX(${max > 0 ? Math.min(1, el.scrollTop / max) : 0})`;
    $('#to-top').classList.toggle('show', el.scrollTop > 600);
    const y = reader.scrollTop + 90;
    let lo = 0, hi = spy.tops.length - 1, cur = spy.tops.length ? 0 : -1;
    while (lo <= hi) { const mid = (lo + hi) >> 1; if (spy.tops[mid] <= y) { cur = mid; lo = mid + 1; } else hi = mid - 1; }
    if (state.spyForce) { const f = spy.hs.indexOf(state.spyForce); if (f >= 0) cur = f; }
    if (cur === spy.cur) return;
    if (spy.links[spy.cur]) spy.links[spy.cur].classList.remove('on');
    spy.cur = cur;
    const on = spy.links[cur];
    if (!on) return;
    on.classList.add('on');
    if (state.settings.sidebarOpen) {
      const box = on.parentElement.parentElement;
      const r = on.getBoundingClientRect(), bb = box.getBoundingClientRect();
      if (r.top < bb.top + 10 || r.bottom > bb.bottom - 10) box.scrollTop += r.top - bb.top - bb.height / 2;
    }
  });
}

/* split view scroll sync */
function syncScroll(from, to) {
  if (state.settings.viewMode !== 'split' || isEditing()) return;
  if ((from === reader) !== (scrollOwner === 'reader')) return;
  const fm = from.scrollHeight - from.clientHeight;
  const tm = to.scrollHeight - to.clientHeight;
  to.scrollTop = fm > 0 ? (from.scrollTop / fm) * tm : 0;
}

/* ---------------------------------------------------------------- editor mode
   Viewing is the default. Nothing is editable until a document is explicitly
   opened in the editor (Edit button / Ctrl+Shift+E), and the built-in feature
   tour can never be edited (enforced here and again in the Rust core). */
let ed = null;            // the single CodeMirror instance, created on first use
let edLoading = null;
let untitledCount = 0;
let scrollOwner = 'reader'; // the pane the user is driving; the other one follows

const activeDoc = () => state.docs.get(state.active);
const isEditing = () => !!activeDoc()?.edit;
const currentHtml = (d) => (d.edit ? d.edit.html : d.html);

function loadEditor() {
  edLoading ??= new Promise((resolve, reject) => {
    const s = document.createElement('script');
    s.src = '/editor.js';
    s.onload = () => {
      ed = window.MdEditor.create($('#edit-pane'), { onChange: onEdit, onSelect: updateEditStatus, onScroll: () => { if (scrollOwner === 'edit') syncFromEditor(); } });
      resolve();
    };
    s.onerror = () => { edLoading = null; reject(new Error('editor failed to load')); };
    document.head.append(s);
  });
  return edLoading;
}

async function enterEdit(d = activeDoc()) {
  if (!d || d.edit) return;
  if (!d.editable) {
    toast(d.virtual ? 'The feature tour is read-only. Open or create a file to edit.' : 'This file is not valid UTF-8 or UTF-16 text, so editing it could damage it.', 'warn', 4200);
    return;
  }
  const line = lineAtReader();
  await loadEditor();
  if (d.edit || state.active !== d.path) return;
  const st = ed.newState(d.source);
  d.edit = { state: st, saved: st.doc, rev: d.rev, html: d.html, previewRev: 0, top: line };
  closeFind();
  applyDocMode(d);
  updateDirty(d);
}

/** Show the editor or the viewer, depending on the active document. */
function applyDocMode(d) {
  const on = !!(d && d.edit);
  const dv = $('#docview');
  dv.classList.toggle('editing', on);
  app.classList.toggle('editing', on);
  dv.classList.toggle('no-preview', on && !state.settings.editorPreview);
  $('#btn-preview').classList.toggle('on', state.settings.editorPreview);
  const be = $('#btn-edit');
  be.disabled = !d || on;
  be.classList.toggle('locked', !!d && !d.editable);
  be.title = !d ? 'Edit' : d.editable ? 'Open in the editor (Ctrl+Shift+E)' : d.virtual ? 'The feature tour is read-only' : 'This file cannot be edited safely';
  if (on) {
    ed.view.setState(d.edit.state);
    ed.view.requestMeasure();
    scrollOwner = 'edit';
    requestAnimationFrame(() => {
      if (activeDoc() !== d || !d.edit) return;
      ed.scrollToLine(Math.floor(d.edit.top || 1), (d.edit.top || 1) % 1);
      ed.view.focus();
      syncFromEditor();
    });
    updateEditStatus();
  }
  updateNote(d);
}

function stashEditor(d) {
  if (d && d.edit && ed) { d.edit.top = ed.topLine(); d.edit.state = ed.view.state; }
}

const isDirty = (d) => !!d.edit && !(d === activeDoc() ? ed.view.state : d.edit.state).doc.eq(d.edit.saved);

let anyDirty = false;
function updateDirty(d) {
  const dirty = isDirty(d);
  tabEl(d.path)?.classList.toggle('dirty', dirty);
  if (d === activeDoc()) {
    $('#btn-save').disabled = !dirty && !d.untitled;
    post('setTitle', { title: `${dirty ? '● ' : ''}${d.name} — HasaraMd` });
  }
  const any = [...state.docs.values()].some(isDirty);
  if (any !== anyDirty) { anyDirty = any; post('dirty', { on: any }); }
}

let previewTimer = 0;
function onEdit() {
  const d = activeDoc();
  if (!d || !d.edit) return;
  scrollOwner = 'edit';
  updateDirty(d);
  clearTimeout(previewTimer);
  // Rendering happens off the UI thread; longer documents get a longer pause.
  previewTimer = setTimeout(() => requestPreview(d), Math.min(400, 70 + ed.view.state.doc.length / 2000));
}
function requestPreview(d) {
  if (!d.edit || activeDoc() !== d) return;
  const text = ed.text();
  d.edit.text = text;
  post('preview', { path: d.path, text, rev: ++d.edit.previewRev });
  showStats(text);
}

function updateNote(d) {
  const n = $('#edit-note');
  n.hidden = !(d && d.edit && d.edit.changedOnDisk);
}
function updateEditStatus() {
  if (!ed || !isEditing()) return;
  const s = ed.status();
  $('#st-pos').textContent = `Ln ${s.line}, Col ${s.col}${s.selected ? ` (${s.selected} selected)` : ''}`;
  $('#editbar [data-cmd=undo]').disabled = !s.canUndo;
  $('#editbar [data-cmd=redo]').disabled = !s.canRedo;
}

/** Save a document. Resolves to true once it is safely on disk. */
function saveDoc(d, { as = false, force = false } = {}) {
  if (!d || !d.edit) return Promise.resolve(false);
  if (d.edit.resolve) return Promise.resolve(false); // a save is already running
  if (!as && !force && !d.untitled && !isDirty(d)) return Promise.resolve(true);
  return new Promise((resolve) => {
    d.edit.resolve = resolve;
    d.edit.saving = (d === activeDoc() ? ed.view.state : d.edit.state).doc;
    post('save', { path: d.path, name: d.name, text: d.edit.saving.toString(), base: d.edit.rev, saveAs: as, force });
  });
}
function finishSave(d, ok) { const r = d.edit?.resolve; if (d.edit) { d.edit.resolve = null; d.edit.saving = null; } r?.(ok); }

function ask({ title, text, buttons }) {
  return new Promise((resolve) => {
    const dlg = $('#ask-dlg');
    $('h2', dlg).textContent = title;
    $('p', dlg).textContent = text;
    const row = $('.ask-buttons', dlg);
    row.replaceChildren(...buttons.map((b) => { const e = document.createElement('button'); e.className = `btn ${b.kind || ''}`; e.value = b.value; e.textContent = b.label; return e; }));
    dlg.returnValue = '';
    dlg.addEventListener('close', () => resolve(dlg.returnValue || 'cancel'), { once: true });
    dlg.showModal();
    row.querySelector('.primary')?.focus();
  });
}

/** Ask what to do with unsaved changes. Resolves to true if it is fine to go on. */
async function settle(d, verb) {
  if (!isDirty(d)) return true;
  const a = await ask({ title: `Save changes to ${d.name}?`, text: `Your changes will be lost if you ${verb} without saving.`,
    buttons: [{ value: 'save', label: 'Save', kind: 'primary' }, { value: 'discard', label: 'Don’t save', kind: 'danger' }, { value: 'cancel', label: 'Cancel', kind: 'ghost' }] });
  if (a === 'save') return saveDoc(d);
  return a === 'discard';
}

/** Leave the editor and go back to viewing. */
async function exitEdit(d = activeDoc()) {
  if (!d || !d.edit) return;
  const wasDirty = isDirty(d);
  if (!(await settle(d, 'leave the editor')) || !d.edit) return;
  if (d.untitled) { d.edit = null; closeDoc(d.path); return; }
  const saved = wasDirty && !isDirty(d);
  const line = ed.topLine();
  clearTimeout(previewTimer);
  d.edit = null;
  updateDirty(d);
  applyDocMode(d);
  // After a save the fresh render is already on its way; otherwise go back to
  // the version on disk.
  if (!saved || d.fresh) morph(d, d.html);
  updateStats(d);
  scrollOwner = 'reader';
  reader.scrollTop = yForLine(line);
  onScroll();
}

function newDoc() {
  const n = ++untitledCount;
  const path = `untitled:${n}`;
  handlers.doc({ path, name: `Untitled-${n}.md`, dir: null, virtual: false, editable: true, untitled: true, html: '', sourceHtml: '', source: '', modified: Date.now(), size: 0, rev: '', activate: true });
  enterEdit();
}

/* Scroll sync between editor and preview: headings are the fixed points, the
   space between them is interpolated. */
function headingLines(text) {
  if (state.hl.text === text) return state.hl.lines;
  const out = [];
  const lines = text.split('\n');
  let fence = null;
  let i = 0;
  if (/^---\s*$/.test(lines[0])) { let j = 1; while (j < lines.length && !/^---\s*$/.test(lines[j])) j++; if (j < lines.length) i = j + 1; }
  for (; i < lines.length; i++) {
    const l = lines[i];
    const f = l.match(/^ {0,3}(`{3,}|~{3,})(.*)$/);
    if (fence) { if (f && f[1][0] === fence[0] && f[1].length >= fence.length && !f[2].trim()) fence = null; continue; }
    if (f) { fence = f[1]; continue; }
    if (/^ {0,3}#{1,6}(\s|$)/.test(l)) out.push(i + 1);
    else if (i && /^ {0,3}(=+|-+)\s*$/.test(l) && /^ {0,3}[^\s>#|*+-]/.test(lines[i - 1])) out.push(i);
  }
  state.hl = { text, lines: out, count: lines.length };
  return out;
}
function syncPoints() {
  const d = activeDoc();
  const text = d.edit ? d.edit.text ?? d.source : d.source;
  const lines = headingLines(text);
  const pts = [[1, 0]];
  if (lines.length === spy.hs.length) lines.forEach((l, i) => { if (l > pts.at(-1)[0] && spy.tops[i] >= pts.at(-1)[1]) pts.push([l, Math.max(0, spy.tops[i] - 14)]); });
  pts.push([state.hl.count + 1, Math.max(content.offsetTop + content.offsetHeight, pts.at(-1)[1] + 1)]);
  return pts;
}
function interpolate(v, from, to) {
  const pts = syncPoints();
  let i = 0;
  while (i < pts.length - 2 && pts[i + 1][from] <= v) i++;
  const a = pts[i], b = pts[i + 1], span = b[from] - a[from];
  return a[to] + (span > 0 ? Math.min(1, Math.max(0, (v - a[from]) / span)) : 0) * (b[to] - a[to]);
}
const yForLine = (line) => (state.active ? interpolate(line, 0, 1) : 0);
const lineAtReader = () => (state.active ? interpolate(reader.scrollTop, 1, 0) : 1);
let syncRaf = 0;
function syncFromEditor() {
  if (syncRaf) return;
  syncRaf = requestAnimationFrame(() => {
    syncRaf = 0;
    if (!isEditing() || !state.settings.editorPreview) return;
    const s = ed.view.scrollDOM;
    const atEnd = s.scrollTop > 0 && s.scrollTop >= s.scrollHeight - s.clientHeight - 2;
    reader.scrollTop = atEnd ? content.offsetTop + content.offsetHeight - reader.clientHeight + 40 : yForLine(ed.topLine());
  });
}

/* ---------------------------------------------------------------- find */
function openFind() {
  if (!state.active) return;
  if (isEditing()) { ed.run('find'); return; }
  const fb = $('#findbar');
  fb.classList.add('open');
  fb.setAttribute('aria-hidden', 'false');
  const sel = String(window.getSelection() || '').trim();
  const input = $('#find-input');
  if (sel && sel.length < 80 && !sel.includes('\n')) input.value = sel;
  input.focus();
  input.select();
  runFind(false);
}

function closeFind() {
  const fb = $('#findbar');
  fb.classList.remove('open');
  fb.setAttribute('aria-hidden', 'true');
  if (window.CSS && CSS.highlights) { CSS.highlights.delete('hmd-find'); CSS.highlights.delete('hmd-find-cur'); }
  state.find.ranges = [];
}

function runFind(jump = true) {
  const q = $('#find-input').value;
  const f = state.find;
  f.query = q;
  f.ranges = [];
  const scope = viewingSource() ? $('#source') : content;
  if (q) {
    const needle = f.matchCase ? q : q.toLowerCase();
    const walker = document.createTreeWalker(scope, NodeFilter.SHOW_TEXT, {
      acceptNode: (n) => (n.parentElement && n.parentElement.closest('.code-head, .anchor') ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT),
    });
    let node;
    while ((node = walker.nextNode())) {
      const hay = f.matchCase ? node.data : node.data.toLowerCase();
      let i = hay.indexOf(needle);
      while (i !== -1 && f.ranges.length < 5000) {
        const r = new Range();
        r.setStart(node, i);
        r.setEnd(node, i + q.length);
        f.ranges.push(r);
        i = hay.indexOf(needle, i + Math.max(1, needle.length));
      }
    }
  }
  if (f.index >= f.ranges.length || !jump) f.index = f.ranges.length ? 0 : -1;
  if (!jump && f.ranges.length) {
    // start from the first match below the current scroll position
    const el = viewingSource() ? srcPane : reader;
    const top = el.getBoundingClientRect().top;
    const idx = f.ranges.findIndex((r) => r.getBoundingClientRect().top >= top);
    f.index = idx >= 0 ? idx : 0;
  }
  paintFind(jump);
}

function paintFind(scroll = true) {
  const f = state.find;
  $('#find-count').textContent = f.ranges.length ? `${f.index + 1}/${f.ranges.length}` : (f.query ? 'No results' : '0/0');
  $('#findbar').classList.toggle('nomatch', !!f.query && !f.ranges.length);
  if (!(window.CSS && CSS.highlights && window.Highlight)) return;
  CSS.highlights.set('hmd-find', new Highlight(...f.ranges));
  const cur = f.ranges[f.index];
  if (cur) {
    CSS.highlights.set('hmd-find-cur', new Highlight(cur));
    if (scroll) {
      const el = viewingSource() ? srcPane : reader;
      const r = cur.getBoundingClientRect(), b = el.getBoundingClientRect();
      if (r.top < b.top + 60 || r.bottom > b.bottom - 40) el.scrollTo({ top: el.scrollTop + r.top - b.top - b.height / 3, behavior: reduceMotion() ? 'auto' : 'smooth' });
    }
  } else CSS.highlights.delete('hmd-find-cur');
}

function findStep(dir) {
  const f = state.find;
  if (!f.ranges.length) return;
  f.index = (f.index + dir + f.ranges.length) % f.ranges.length;
  paintFind(true);
}

/* ---------------------------------------------------------------- menu */
function openMenu() {
  const m = $('#menu');
  if (!m.hidden) { closeMenu(); return; }
  const btn = $('#btn-menu').getBoundingClientRect();
  m.hidden = false;
  m.classList.remove('out');
  m.style.top = `${btn.bottom + 6}px`;
  m.style.right = `${Math.max(8, innerWidth - btn.right)}px`;
  $$('#menu [data-doc]').forEach((b) => { b.disabled = !state.active; });
  const d = state.docs.get(state.active);
  $('#menu [data-act=reveal]').disabled = !d || d.virtual;
  $('#menu [data-act=copyPath]').disabled = !d || d.virtual || d.untitled;
  $('#menu [data-act=reveal]').disabled ||= !!d?.untitled;
  $('#menu [data-act=edit]').disabled = !d || !d.editable || !!d.edit;
  $('#menu [data-act=reload]').disabled = !d || !!d.edit;
}
function closeMenu() {
  const m = $('#menu');
  if (m.hidden) return;
  if (reduceMotion()) { m.hidden = true; return; }
  m.classList.add('out');
  setTimeout(() => { m.hidden = true; m.classList.remove('out'); }, 140);
}

async function exportHtml() {
  const d = state.docs.get(state.active);
  if (!d) return;
  const [css, hl] = await Promise.all([fetch('/app.css').then((r) => r.text()), fetch('/hl.css').then((r) => r.text())]);
  const clone = content.cloneNode(true);
  clone.classList.remove('enter');
  // Embed local images so the exported file is self-contained.
  await Promise.all(Array.from(clone.querySelectorAll('img[src^="/file?"]'), async (img) => {
    try {
      const blob = await (await fetch(img.getAttribute('src'))).blob();
      const url = await new Promise((res, rej) => { const r = new FileReader(); r.onload = () => res(r.result); r.onerror = rej; r.readAsDataURL(blob); });
      img.setAttribute('src', url);
    } catch (_) { /* leave as is */ }
    img.removeAttribute('loading');
  }));
  for (const b of clone.querySelectorAll('.code-copy')) b.remove();
  const html = `<!DOCTYPE html>
<html lang="en"${isDark() ? ' data-dark' : ''}>
<head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="generator" content="HasaraMd ${esc(state.version)}">
<title>${esc(d.name)}</title>
<style>${css}\n${hl}\nhtml,body{height:auto;overflow:auto;user-select:text}body{padding:40px 0 80px}</style></head>
<body><article class="markdown">${clone.innerHTML}</article></body></html>`;
  post('exportHtml', { name: d.name, html });
}

function doAction(act) {
  const d = state.docs.get(state.active);
  switch (act) {
    case 'open': post('openDialog'); break;
    case 'openFolder': post('openFolderDialog'); break;
    case 'sample': post('openSample'); break;
    case 'new': newDoc(); break;
    case 'edit': enterEdit(); break;
    case 'reload': if (d && !d.edit) post('reload', { path: d.path }); break;
    case 'export': exportHtml(); break;
    case 'print': if (d) { if (viewingSource()) saveSettings({ viewMode: 'reader' }); setTimeout(() => window.print(), 60); } break;
    case 'copyPath': if (d) copyText(d.path).then((ok) => toast(ok ? 'Path copied' : 'Copy failed', ok ? 'ok' : 'error')); break;
    case 'copyMd': if (d) copyText(d.edit ? ed.text() : d.source).then((ok) => toast(ok ? 'Markdown source copied' : 'Copy failed', ok ? 'ok' : 'error')); break;
    case 'reveal': if (d) post('reveal', { path: d.path }); break;
    case 'fullscreen': post('fullscreen'); break;
    case 'settings': openSettings(); break;
    case 'about': $('#about-ver').textContent = `Version ${state.version}`; $('#about-dlg').showModal(); break;
    default: break;
  }
}

/* ---------------------------------------------------------------- settings dialog */
function syncSettingsDialog() {
  const s = state.settings;
  $('#set-mode').value = s.mode;
  $('#set-font').value = s.fontSize;
  $('#set-font-out').textContent = `${s.fontSize}px`;
  $('#set-width').value = s.contentWidth;
  $('#set-anim').checked = s.animations;
  $('#set-raw').checked = s.rawHtml;
  $('#set-breaks').checked = s.softBreaks;
  $('#set-live').checked = s.liveReload;
  $('#set-preview').checked = s.editorPreview;
  updateAssoc();
}
function openSettings() { syncSettingsDialog(); $('#settings-dlg').showModal(); }

function updateAssoc() {
  const on = state.registered;
  const el = $('#assoc-state');
  el.classList.toggle('on', on);
  el.textContent = on ? '✓ Registered — right-click a .md file › Open with › HasaraMd' : 'Not registered yet';
  $('#w-register').textContent = on ? 'Registered ✓ (refresh)' : 'Add to “Open with”';
  $('#set-assoc-state').textContent = on ? 'Registered for .md, .markdown and more' : 'Not registered';
}

/* ---------------------------------------------------------------- drag & drop overlay */
let dragHideTimer = 0;
function onDrag(m) {
  const ov = $('#drop-overlay');
  clearTimeout(dragHideTimer);
  if (m.state === 'enter') {
    const bad = m.usable === 0;
    ov.classList.toggle('bad', bad);
    $('.drop-title', ov).textContent = bad ? 'Not a Markdown file' : (m.count > 1 ? `Drop to open ${m.count} items` : 'Drop to open');
    const names = (m.names || []).join(', ') + (m.count > (m.names || []).length ? ' …' : '');
    $('#drop-names').textContent = names;
    ov.classList.add('show');
  } else {
    ov.classList.remove('show');
    dragHideTimer = setTimeout(() => ov.classList.remove('bad'), 250);
  }
}

/* ---------------------------------------------------------------- messages from Rust */
const handlers = {
  init(m) {
    performance.mark('init');
    Object.assign(state.settings, m.settings);
    state.recent = m.settings.recent || [];
    state.version = m.version;
    state.registered = m.registered;
    state.sampleKey = m.sampleKey;
    applyAppearance(false);
    syncSettingsDialog();
  },
  doc(m) {
    performance.mark('doc');
    let d = state.docs.get(m.path);
    const isNew = !d;
    if (isNew) { d = { scroll: 0, srcScroll: 0 }; state.docs.set(m.path, d); state.order.push(m.path); }
    const changed = d.rev !== m.rev;
    for (const k of ['path', 'name', 'dir', 'virtual', 'editable', 'untitled', 'html', 'sourceHtml', 'source', 'modified', 'size', 'rev']) d[k] = m[k];
    d.fresh = true;
    if (isNew) addTab(d);
    if (d.edit) {
      if (d.edit.rev !== m.rev && !d.edit.resolve) externalChange(d);
    } else if (state.active === m.path) {
      morph(d, d.html);
      srcShown = null;
      renderSource();
      buildHead(d);
      updateStats(d);
    }
    if (m.activate || (!state.active && !m.reload)) activate(m.path, m.anchor);
    if (m.reload && !isNew && changed && !d.edit) {
      const t = tabEl(m.path);
      if (t) { t.classList.remove('flash'); void t.offsetWidth; t.classList.add('flash'); }
      const live = $('#st-live');
      live.classList.remove('ping'); void live.offsetWidth; live.classList.add('ping');
    }
    firstPaint();
    performance.mark('doc-done');
  },
  activate(m) { activate(state.docs.has(m.path) ? m.path : [...state.docs.keys()].find((k) => k.toLowerCase() === m.path.toLowerCase()), m.anchor); },
  hl(m) {
    if (hlCache.size > 20000) hlCache.clear();
    for (const [id, html] of m.items) hlCache.set(id, html);
    applyHighlights(content);
  },
  preview(m) {
    const d = state.docs.get(m.path);
    if (!d || !d.edit || m.rev < d.edit.previewRev) return;
    d.edit.html = m.html;
    morph(d, m.html);
    if (d === activeDoc() && scrollOwner === 'edit') syncFromEditor();
  },
  saved(m) {
    const d = state.docs.get(m.old);
    if (!d) return;
    if (m.old !== m.path) rekey(d, m);
    d.fresh = false;
    if (d.edit) {
      d.edit.rev = m.rev;
      d.edit.changedOnDisk = false;
      if (d.edit.saving) d.edit.saved = d.edit.saving;
      updateNote(activeDoc());
      updateDirty(d);
      finishSave(d, true);
    }
    toast(`Saved ${d.name}`, 'ok', 1800);
  },
  saveCancelled(m) { const d = state.docs.get(m.path); if (d) finishSave(d, false); },
  async saveConflict(m) {
    const d = state.docs.get(m.path);
    if (!d || !d.edit) return;
    const resolve = d.edit.resolve;
    d.edit.resolve = null; d.edit.saving = null;
    const a = await ask({ title: `${d.name} changed on disk`, text: 'Another program changed this file after you started editing. Overwrite it with your version, or load the version on disk and lose your changes?',
      buttons: [{ value: 'over', label: 'Overwrite', kind: 'primary' }, { value: 'reload', label: 'Load from disk', kind: 'danger' }, { value: 'cancel', label: 'Cancel', kind: 'ghost' }] });
    if (a === 'over') { resolve?.(await saveDoc(d, { force: true })); return; }
    if (a === 'reload') { d.edit.takeDisk = true; post('reload', { path: d.path }); }
    resolve?.(false);
  },
  async confirmClose() {
    if ($('#ask-dlg').open) return;
    const dirty = [...state.docs.values()].filter(isDirty);
    if (!dirty.length) { post('quit'); return; }
    const one = dirty.length === 1;
    const a = await ask({ title: one ? `Save changes to ${dirty[0].name}?` : `Save changes to ${dirty.length} files?`, text: `Unsaved: ${dirty.map((d) => d.name).join(', ')}`,
      buttons: [{ value: 'save', label: one ? 'Save' : 'Save all', kind: 'primary' }, { value: 'discard', label: 'Don’t save', kind: 'danger' }, { value: 'cancel', label: 'Cancel', kind: 'ghost' }] });
    if (a === 'cancel') return;
    if (a === 'save') for (const d of dirty) if (!(await saveDoc(d))) return;
    post('quit');
  },
  openFailed() { if (!state.active) showWelcome(); firstPaint(); },
  missing(m) {
    if (state.docs.has(m.path)) toast(`${baseName(m.path)} was moved or deleted`, 'warn');
  },
  recent(m) { state.recent = m.recent || []; renderRecent(); },
  folder(m) { renderFolder(m); },
  toast(m) { toast(m.text, m.kind || 'info', m.kind === 'error' ? 5200 : 3200); },
  drag(m) { onDrag(m); },
  assoc(m) { state.registered = m.registered; updateAssoc(); },
  fullscreen(m) { app.classList.toggle('fullscreen', !!m.on); },
};

/** The file changed on disk while it is open in the editor. */
function externalChange(d) {
  if (isDirty(d) && !d.edit.takeDisk) {
    d.edit.changedOnDisk = true;
    updateNote(activeDoc());
    return;
  }
  d.edit.takeDisk = false;
  d.edit.changedOnDisk = false;
  d.edit.rev = d.rev;
  if (d === activeDoc()) { ed.replace(d.source); d.edit.saved = ed.view.state.doc; }
  else { d.edit.state = ed.newState(d.source); d.edit.saved = d.edit.state.doc; d.edit.html = d.html; }
  updateNote(activeDoc());
  updateDirty(d);
  toast(`${d.name} was updated from disk`, 'info');
}

/** Save as: the tab now belongs to another file. */
function rekey(d, m) {
  const other = state.docs.get(m.path);
  if (other && other !== d) {
    state.docs.delete(m.path);
    state.order = state.order.filter((p) => p !== m.path);
    tabEl(m.path)?.remove();
  }
  state.docs.delete(m.old);
  state.docs.set(m.path, d);
  state.order[state.order.indexOf(m.old)] = m.path;
  const t = tabEl(m.old);
  Object.assign(d, { path: m.path, name: m.name, dir: m.dir, untitled: false });
  if (t) { t.dataset.path = m.path; t.title = m.path; $('.tname', t).textContent = m.name; }
  if (state.active === m.old) state.active = m.path;
  state.folderDir = m.dir;
  buildHead(d);
  updateStats(d);
  if (state.settings.sidebarTab === 'files') refreshFolder();
}

/* The window stays hidden until the first complete frame exists. */
let painted = false;
let paintQueued = false;
function firstPaint() {
  if (paintQueued) return;
  paintQueued = true;
  const done = () => {
    if (painted) return;
    painted = true;
    post('painted');
    performance.mark('painted');
    // Transitions start after the content is on screen.
    setTimeout(() => { document.body.classList.remove('booting'); }, 50);
  };
  // Paint entries are reported once the frame has really been presented.
  const shown = () => requestAnimationFrame(() => requestAnimationFrame(done));
  if (performance.getEntriesByName('first-contentful-paint').length) shown();
  else new PerformanceObserver((l, o) => { if (l.getEntriesByName('first-contentful-paint').length) { o.disconnect(); shown(); } }).observe({ type: 'paint', buffered: true });
  setTimeout(done, 2000);
}

window.HMD = {
  receive(m) {
    try { (handlers[m.type] || (() => console.warn('unknown message', m.type)))(m); } catch (e) { console.error(e); }
  },
  state,
};

/* ---------------------------------------------------------------- events */
$('#btn-open').addEventListener('click', () => post('openDialog'));
$('#w-open').addEventListener('click', () => post('openDialog'));
$('#w-folder').addEventListener('click', () => post('openFolderDialog'));
$('#w-sample').addEventListener('click', () => post('openSample'));
$('#w-register').addEventListener('click', () => post('register'));
$('#w-defaults').addEventListener('click', () => post('defaultApps'));
$('#w-clear-recent').addEventListener('click', () => post('clearRecent'));
$('#set-register').addEventListener('click', () => post('register'));
$('#set-unregister').addEventListener('click', () => post('unregister'));
$('#set-defaults').addEventListener('click', () => post('defaultApps'));
$('#btn-find').addEventListener('click', () => ($('#findbar').classList.contains('open') ? closeFind() : openFind()));
$('#btn-sidebar').addEventListener('click', () => saveSettings({ sidebarOpen: !state.settings.sidebarOpen }));
$('#btn-mode').addEventListener('click', (e) => { e.currentTarget.classList.add('spin'); saveSettings({ mode: isDark() ? 'light' : 'dark' }, true); });
$('#btn-menu').addEventListener('click', (e) => { e.stopPropagation(); openMenu(); });
$('#st-zoom').addEventListener('click', () => saveSettings({ zoom: 1 }));
$('#to-top').addEventListener('click', () => {
  const el = viewingSource() ? srcPane : reader;
  el.scrollTo({ top: 0, behavior: reduceMotion() ? 'auto' : 'smooth' });
});

$('#seg-view').addEventListener('click', (e) => { const b = e.target.closest('button'); if (b) setView(b.dataset.val); });
function setView(v) {
  if (v === state.settings.viewMode || isEditing()) return;
  saveSettings({ viewMode: v });
  renderSource();
  if (state.find.query && $('#findbar').classList.contains('open')) runFind(false);
  onScroll();
}

$('.side-tabs').addEventListener('click', (e) => { const b = e.target.closest('button'); if (b) setSideTab(b.dataset.tab); });

$('#tabs').addEventListener('click', (e) => {
  const t = e.target.closest('.tab');
  if (!t) return;
  if (e.target.closest('.tclose')) { e.stopPropagation(); closeDoc(t.dataset.path); return; }
  activate(t.dataset.path);
});
$('#tabs').addEventListener('auxclick', (e) => { const t = e.target.closest('.tab'); if (t && e.button === 1) closeDoc(t.dataset.path); });
$('#tabs').addEventListener('dblclick', (e) => { if (!e.target.closest('.tab')) post('openDialog'); });
$('#tabs').addEventListener('wheel', (e) => { if (Math.abs(e.deltaY) > Math.abs(e.deltaX)) { $('#tabs').scrollLeft += e.deltaY; e.preventDefault(); } }, { passive: false });

$('#outline').addEventListener('click', (e) => {
  const a = e.target.closest('a');
  if (!a) return;
  e.preventDefault();
  if (viewingSource()) setView('reader');
  const i = +a.dataset.idx;
  if (isEditing()) {
    const lines = headingLines(ed.text());
    scrollOwner = 'outline';
    if (lines.length === spy.hs.length) ed.goto(lines[i]);
  }
  scrollToEl(headingsOf(content)[i]);
});

function onListClick(e) {
  const forget = e.target.closest('[data-forget]');
  if (forget) { e.stopPropagation(); post('removeRecent', { path: forget.dataset.forget }); return; }
  const dirBtn = e.target.closest('[data-dir]');
  if (dirBtn) { post('listFolder', { dir: dirBtn.dataset.dir }); return; }
  const open = e.target.closest('[data-open]');
  if (open) post('open', { paths: [open.dataset.open] });
}
$('#folder').addEventListener('click', onListClick);
$('#recent-side').addEventListener('click', onListClick);
$('#recent-welcome').addEventListener('click', onListClick);

$('#menu').addEventListener('click', (e) => { const b = e.target.closest('button[data-act]'); if (b) { closeMenu(); doAction(b.dataset.act); } });
document.addEventListener('click', (e) => { if (!e.target.closest('#menu')) closeMenu(); });

// Content: copy buttons and links.
content.addEventListener('click', async (e) => {
  const copy = e.target.closest('.code-copy');
  if (copy) {
    const code = copy.closest('.code-block').querySelector('pre code');
    const ok = await copyText(code.textContent);
    const label = copy.querySelector('span');
    copy.classList.toggle('copied', ok);
    label.textContent = ok ? 'Copied!' : 'Failed';
    setTimeout(() => { copy.classList.remove('copied'); label.textContent = 'Copy'; }, 1600);
    return;
  }
  const a = e.target.closest('a[href]');
  if (!a) return;
  const href = a.getAttribute('href');
  e.preventDefault();
  if (href.startsWith('#')) { scrollToAnchor(href); return; }
  if (/^(https?:|mailto:)/i.test(href)) { post('openExternal', { url: href }); return; }
  if (isAbsUrl(href)) { toast(`Blocked link: ${href}`, 'warn'); return; }
  const d = state.docs.get(state.active);
  if (d && d.virtual) { toast('Links to local files need a real document folder', 'warn'); return; }
  post('openRelative', { base: d ? d.dir : '', href });
});

// While a pane is scrolling, hover effects under the moving content would
// restyle and repaint every frame; suspend hit-testing until it settles.
let scrollIdle = 0;
function markScrolling() {
  if (!app.classList.contains('scrolling')) app.classList.add('scrolling');
  clearTimeout(scrollIdle);
  scrollIdle = setTimeout(() => app.classList.remove('scrolling'), 140);
}
reader.addEventListener('scroll', () => {
  markScrolling(); onScroll(); syncScroll(reader, srcPane);
  if (isEditing() && scrollOwner === 'reader') { const l = lineAtReader(); ed.scrollToLine(Math.floor(l), l % 1); }
}, { passive: true });
// A manual scroll releases the outline from the last jumped-to heading.
for (const ev of ['wheel', 'pointerdown', 'keydown', 'touchstart']) reader.addEventListener(ev, () => { state.spyForce = null; }, { passive: true });
document.addEventListener('keydown', (e) => { if (['PageUp', 'PageDown', 'ArrowUp', 'ArrowDown', 'Home', 'End', ' '].includes(e.key)) state.spyForce = null; }, true);
srcPane.addEventListener('scroll', () => { markScrolling(); onScroll(); syncScroll(srcPane, reader); }, { passive: true });

for (const [el, name] of [[reader, 'reader'], [srcPane, 'source'], [$('#edit-pane'), 'edit']]) {
  for (const ev of ['wheel', 'pointerdown', 'keydown']) el.addEventListener(ev, () => { scrollOwner = name; }, { passive: true, capture: true });
}

// Editor toolbar
$('#btn-edit').addEventListener('click', () => enterEdit());
$('#btn-done').addEventListener('click', () => exitEdit());
$('#btn-save').addEventListener('click', () => saveDoc(activeDoc()));
$('#btn-preview').addEventListener('click', () => { saveSettings({ editorPreview: !state.settings.editorPreview }); ed?.view.focus(); });
$('#editbar').addEventListener('mousedown', (e) => { if (e.target.closest('button')) e.preventDefault(); }); // keep the text selection
$('#editbar').addEventListener('click', (e) => { const b = e.target.closest('[data-cmd]'); if (b && ed) ed.run(b.dataset.cmd); });

// Splitter
(() => {
  const sp = $('#splitter');
  let dragging = false;
  sp.addEventListener('pointerdown', (e) => { dragging = true; sp.classList.add('drag'); sp.setPointerCapture(e.pointerId); });
  sp.addEventListener('pointermove', (e) => {
    if (!dragging) return;
    const r = $('#panes').getBoundingClientRect();
    const pct = Math.min(80, Math.max(20, ((e.clientX - r.left) / r.width) * 100));
    $('#docview').style.setProperty('--split', `${pct}%`);
  });
  const end = () => { dragging = false; sp.classList.remove('drag'); };
  sp.addEventListener('pointerup', end);
  sp.addEventListener('pointercancel', end);
})();

// Find bar
$('#find-input').addEventListener('input', () => runFind(false));
$('#find-input').addEventListener('keydown', (e) => {
  if (e.key === 'Enter') { e.preventDefault(); findStep(e.shiftKey ? -1 : 1); }
  if (e.key === 'Escape') { e.preventDefault(); closeFind(); }
});
$('#find-next').addEventListener('click', () => findStep(1));
$('#find-prev').addEventListener('click', () => findStep(-1));
$('#find-close').addEventListener('click', closeFind);
$('#find-case').addEventListener('click', () => { state.find.matchCase = !state.find.matchCase; $('#find-case').classList.toggle('on', state.find.matchCase); runFind(false); });

// Settings dialog
$('#set-mode').addEventListener('change', (e) => saveSettings({ mode: e.target.value }, true));
$('#set-font').addEventListener('input', (e) => saveSettings({ fontSize: +e.target.value }));
$('#set-width').addEventListener('change', (e) => saveSettings({ contentWidth: e.target.value }));
$('#set-anim').addEventListener('change', (e) => saveSettings({ animations: e.target.checked }));
$('#set-raw').addEventListener('change', (e) => saveSettings({ rawHtml: e.target.checked }));
$('#set-breaks').addEventListener('change', (e) => saveSettings({ softBreaks: e.target.checked }));
$('#set-preview').addEventListener('change', (e) => saveSettings({ editorPreview: e.target.checked }));
$('#set-live').addEventListener('change', (e) => saveSettings({ liveReload: e.target.checked }));
for (const dlg of $$('dialog')) dlg.addEventListener('click', (e) => { if (e.target === dlg) dlg.close(); });

matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => { if (state.settings.mode === 'system') applyAppearance(true); });
window.addEventListener('resize', () => { setSeg('#seg-view', state.settings.viewMode); });

// Zoom with Ctrl + wheel
$('#main').addEventListener('wheel', (e) => {
  if (!e.ctrlKey) return;
  e.preventDefault();
  zoomBy(e.deltaY < 0 ? 0.1 : -0.1);
}, { passive: false });
function zoomBy(delta) {
  const z = Math.round(Math.min(3, Math.max(0.5, state.settings.zoom + delta)) * 10) / 10;
  if (z !== state.settings.zoom) saveSettings({ zoom: z });
}

// Keyboard shortcuts
document.addEventListener('keydown', (e) => {
  if (e.defaultPrevented || document.querySelector('dialog[open]')) return; // handled by the editor or a dialog
  const ctrl = (e.ctrlKey || e.metaKey) && !e.altKey;
  const k = e.key.toLowerCase();
  const editing = isEditing();
  if (ctrl && k === 's') { e.preventDefault(); if (editing) saveDoc(activeDoc(), { as: e.shiftKey }); return; }
  if (ctrl && k === 'n') { e.preventDefault(); newDoc(); return; }
  if (ctrl && e.shiftKey && k === 'e') { e.preventDefault(); if (editing) exitEdit(); else enterEdit(); return; }
  if (ctrl && e.shiftKey && k === 'p' && editing) { e.preventDefault(); $('#btn-preview').click(); return; }
  if (ctrl && k === 'o') { e.preventDefault(); post(e.shiftKey ? 'openFolderDialog' : 'openDialog'); }
  else if (ctrl && k === 'f') { e.preventDefault(); openFind(); }
  else if (ctrl && k === 'w') { e.preventDefault(); if (state.active) closeDoc(state.active); }
  else if (ctrl && k === 'tab') { e.preventDefault(); cycleTab(e.shiftKey ? -1 : 1); }
  else if (ctrl && k === 'pagedown') { e.preventDefault(); cycleTab(1); }
  else if (ctrl && k === 'pageup') { e.preventDefault(); cycleTab(-1); }
  else if (ctrl && k === 'b') { e.preventDefault(); saveSettings({ sidebarOpen: !state.settings.sidebarOpen }); }
  else if (ctrl && e.shiftKey && k === 'l') { e.preventDefault(); saveSettings({ mode: isDark() ? 'light' : 'dark' }, true); }
  else if (ctrl && (k === '=' || k === '+')) { e.preventDefault(); zoomBy(0.1); }
  else if (ctrl && k === '-') { e.preventDefault(); zoomBy(-0.1); }
  else if (ctrl && k === '0') { e.preventDefault(); saveSettings({ zoom: 1 }); }
  else if (ctrl && ['1', '2', '3'].includes(k)) { e.preventDefault(); setView(['reader', 'split', 'source'][+k - 1]); }
  else if (ctrl && k === 'e') { e.preventDefault(); if (state.active) exportHtml(); }
  else if (ctrl && k === 'p') { e.preventDefault(); doAction('print'); }
  else if (ctrl && k === ',') { e.preventDefault(); openSettings(); }
  else if (ctrl && e.shiftKey && k === 'i') { post('devtools'); }
  else if (e.key === 'F5') { e.preventDefault(); doAction('reload'); }
  else if (e.key === 'F11') { e.preventDefault(); post('fullscreen'); }
  else if (e.key === 'F3') { e.preventDefault(); if ($('#findbar').classList.contains('open')) findStep(e.shiftKey ? -1 : 1); else openFind(); }
  else if (e.key === 'Escape') { closeMenu(); if ($('#findbar').classList.contains('open')) closeFind(); }
});

// Block the browser's own context menu outside of text so the app feels native.
document.addEventListener('contextmenu', (e) => {
  if (!e.target.closest('.markdown, .src, input, textarea')) e.preventDefault();
});

/* ---------------------------------------------------------------- boot */
const BOOT = window.__BOOT || {};
window.__BOOT = null;
if (BOOT.init) handlers.init(BOOT.init);
if (BOOT.doc) { renderRecent(); handlers.doc(BOOT.doc); }
else if (BOOT.opening) { renderRecent(); $('#welcome').hidden = true; }
else { showWelcome(); firstPaint(); }
performance.mark('ready');
post('ready');
