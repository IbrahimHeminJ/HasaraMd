// Collects the licences of everything shipped in the app into
// dist/THIRD-PARTY-NOTICES.txt. Called by build.ps1 -Installer.
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const meta = JSON.parse(execFileSync('cargo', ['metadata', '--format-version', '1', '--locked', '--filter-platform', 'x86_64-pc-windows-gnu'], { cwd: root, maxBuffer: 1 << 28, stdio: ['ignore', 'pipe', 'ignore'] }));
// Only what ends up in the program: follow normal dependencies, not build tools.
const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n])), seen = new Set();
const walk = (id) => { if (seen.has(id)) return; seen.add(id); for (const d of nodes.get(id).deps) if (d.dep_kinds.some((k) => k.kind === null)) walk(d.pkg); };
walk(meta.resolve.root); seen.delete(meta.resolve.root);
const items = meta.packages.filter((p) => seen.has(p.id)).map((p) => ({ name: p.name, version: p.version, license: p.license, url: p.repository || `https://crates.io/crates/${p.name}`, authors: p.authors, dir: path.dirname(p.manifest_path) }));
for (const tool of ['tools/editor', 'tools/mermaid']) {
  const nm = path.join(root, tool, 'node_modules');
  const pkg = (name) => JSON.parse(fs.readFileSync(path.join(nm, name, 'package.json'), 'utf8'));
  const names = new Set();
  const visit = (name) => { if (names.has(name) || !fs.existsSync(path.join(nm, name))) return; names.add(name); Object.keys(pkg(name).dependencies || {}).forEach(visit); };
  Object.keys(JSON.parse(fs.readFileSync(path.join(root, tool, 'package.json'), 'utf8')).dependencies).filter((d) => d !== 'esbuild').forEach(visit);
  for (const name of names) {
    const j = pkg(name);
    if (items.some((i) => i.name === name && i.version === j.version)) continue;
    items.push({ name, version: j.version, license: typeof j.license === 'string' ? j.license : j.license?.type, url: (j.repository?.url || j.repository || '').replace(/^git\+/, ''), authors: [].concat(j.author || []).map((a) => a.name || a), dir: path.join(nm, name) });
  }
}
items.sort((a, b) => a.name.localeCompare(b.name));
const texts = new Map();
const missing = [];
for (const it of items) {
  const files = fs.readdirSync(it.dir).filter((f) => /^(licen[cs]e|copying|notice|unlicense)/i.test(f) && fs.statSync(path.join(it.dir, f)).isFile());
  if (!files.length) missing.push(it);
  for (const f of files) { const t = fs.readFileSync(path.join(it.dir, f), 'utf8').replace(/\r\n/g, '\n').trim(); if (!texts.has(t)) texts.set(t, []); texts.get(t).push(`${it.name} ${it.version}`); }
}
const line = '='.repeat(78);
let out = `HasaraMd includes the third-party software listed below, under the\nlicences shown. The source code of each is available at its address.\n\n${items.map((i) => `${i.name} ${i.version}\n    ${i.license || 'see licence text'}  ${i.url}${missing.includes(i) && i.authors.length ? `\n    Copyright (c) ${i.authors.join(', ')}` : ''}`).join('\n')}\n`;
out += `\nMicrosoft WebView2 Loader (WebView2Loader.dll)\n    Copyright (C) Microsoft Corporation. All rights reserved.\n    ${fs.readFileSync(path.join(root, 'tools/installer/webview2-license.txt'), 'utf8').trim().replace(/\n/g, '\n    ')}\n`;
for (const [t, who] of texts) out += `\n${line}\nApplies to: ${who.join(', ')}\n${line}\n\n${t}\n`;
const tmp = path.join(root, 'target/syntax-licenses.md');
execFileSync(path.join(root, 'target/release/HasaraMd.exe'), ['--dump-syntax-licenses', tmp]);
out += `\n${line}\nSyntax definitions used for code highlighting\n${line}\n\n${fs.readFileSync(tmp, 'utf8').replace(/\r\n/g, '\n').trim()}\n`;
fs.writeFileSync(path.join(root, 'dist/THIRD-PARTY-NOTICES.txt'), out.replace(/\r?\n/g, '\r\n'));
console.log(`licences: ${items.length} components, ${texts.size} texts; without their own licence file: ${missing.map((m) => `${m.name} (${m.license})`).join(', ') || 'none'}`);
