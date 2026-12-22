// Builds assets/HasaraMd.ico and the setup wizard's pictures from the
// two SVGs in assets/.
// Run from the project root after a build:  node tools/make-icon.mjs
// The app's own WebView2 does the rasterizing, so no extra tools are needed.
import { launch } from '../tests/e2e/driver.mjs';
import fs from 'node:fs';
const small = fs.readFileSync('assets/HasaraMd-small.svg', 'utf8');
const full = fs.readFileSync('assets/HasaraMd.svg', 'utf8');
const sizes = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256];
const a = await launch([], { tag: 'icon' });
await a.until('painted');
const images = [];
for (const n of sizes) {
  // Draw at 4x and step down for clean edges at tiny sizes.
  const r = JSON.parse(await a.ev(`(async()=>{const s=${JSON.stringify(n <= 48 ? small : full)}.replace(/width="\\d+" height="\\d+"/,'width="${n * 4}" height="${n * 4}"');
    const i=new Image();i.src='data:image/svg+xml;charset=utf-8,'+encodeURIComponent(s);await i.decode();
    const mk=(w,src)=>{const c=document.createElement('canvas');c.width=c.height=w;const x=c.getContext('2d');x.imageSmoothingQuality='high';x.drawImage(src,0,0,w,w);return c};
    const c=mk(${n},mk(${n * 2},mk(${n * 4},i)));const d=c.getContext('2d').getImageData(0,0,${n},${n}).data;
    let b='';for(let k=0;k<d.length;k++)b+=String.fromCharCode(d[k]);return JSON.stringify({rgba:btoa(b),png:c.toDataURL('image/png').split(',')[1]})})()`));
  if (n >= 256) { images.push(Buffer.from(r.png, 'base64')); continue; }
  const px = Buffer.from(r.rgba, 'base64');
  const mask = Math.ceil(n / 32) * 4;
  const b = Buffer.alloc(40 + n * n * 4 + mask * n);
  b.writeUInt32LE(40, 0); b.writeInt32LE(n, 4); b.writeInt32LE(n * 2, 8); b.writeUInt16LE(1, 12); b.writeUInt16LE(32, 14);
  for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) {
    const s = ((n - 1 - y) * n + x) * 4, t = 40 + (y * n + x) * 4;
    b[t] = px[s + 2]; b[t + 1] = px[s + 1]; b[t + 2] = px[s]; b[t + 3] = px[s + 3];
  }
  images.push(b);
}
// Setup wizard pictures (24-bit BMP): [file, width, height, icon size, icon y].
for (const [name, w, h, k, y] of [['wizard-164', 164, 314, 112, 84], ['wizard-328', 328, 628, 224, 168], ['wizard-small-55', 55, 55, 51, 2], ['wizard-small-110', 110, 110, 102, 4]]) {
  const wide = h > w;
  const px = Buffer.from(await a.ev(`(async()=>{const i=new Image();i.src='data:image/svg+xml;charset=utf-8,'+encodeURIComponent(${JSON.stringify(full)});await i.decode();
    const c=document.createElement('canvas');c.width=${w};c.height=${h};const x=c.getContext('2d');x.imageSmoothingQuality='high';x.fillStyle='#fff';x.fillRect(0,0,${w},${h});
    if(${wide}){const g=x.createLinearGradient(0,0,${w * 0.6},${h});g.addColorStop(0,'#0D0C16');g.addColorStop(.5,'#160B52');g.addColorStop(1,'#331571');x.fillStyle=g;x.fillRect(0,0,${w},${h});}
    x.drawImage(i,${(w - k) / 2},${y},${k},${k});
    if(${wide}){x.fillStyle='#ECEBF7';x.textAlign='center';x.font='600 ${w / 10.5}px "Segoe UI"';x.fillText('HasaraMd',${w / 2},${y + k + w / 7});}
    const d=x.getImageData(0,0,${w},${h}).data;let b='';for(let q=0;q<d.length;q++)b+=String.fromCharCode(d[q]);return btoa(b)})()`), 'base64');
  const row = Math.ceil((w * 3) / 4) * 4, b = Buffer.alloc(54 + row * h);
  b.write('BM'); b.writeUInt32LE(b.length, 2); b.writeUInt32LE(54, 10); b.writeUInt32LE(40, 14); b.writeInt32LE(w, 18); b.writeInt32LE(h, 22); b.writeUInt16LE(1, 26); b.writeUInt16LE(24, 28);
  for (let r = 0; r < h; r++) for (let q = 0; q < w; q++) { const f = ((h - 1 - r) * w + q) * 4, t = 54 + r * row + q * 3; b[t] = px[f + 2]; b[t + 1] = px[f + 1]; b[t + 2] = px[f]; }
  fs.writeFileSync(`tools/installer/${name}.bmp`, b);
}
a.close();
const head = Buffer.alloc(6 + 16 * sizes.length);
head.writeUInt16LE(1, 2); head.writeUInt16LE(sizes.length, 4);
let at = head.length;
sizes.forEach((n, i) => { const o = 6 + 16 * i; head[o] = head[o + 1] = n & 255; head.writeUInt16LE(1, o + 4); head.writeUInt16LE(32, o + 6); head.writeUInt32LE(images[i].length, o + 8); head.writeUInt32LE(at, o + 12); at += images[i].length; });
fs.writeFileSync('assets/HasaraMd.ico', Buffer.concat([head, ...images]));
console.log(`assets/HasaraMd.ico: ${sizes.join(', ')} px, ${Math.round(at / 1024)} KB`);
process.exit(0);
