//! Build script: embeds Windows resources (assets/HasaraMd.ico,
//! version info, manifest) into HasaraMd.exe.
//!
//! * MSVC toolchain: uses `winresource` (needs rc.exe from the Windows SDK).
//! * GNU toolchain: writes a COFF `.rsrc` object directly, so no `windres`
//!   is needed — Rust's bundled MinGW linker is enough.

use std::{env, fs, path::PathBuf};

const ICON: &str = "assets/HasaraMd.ico"; // made by tools/make-icon.mjs
const VERSION: (u16, u16, u16) = (2, 1, 0);

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="HasaraSoft.HasaraMd" version="2.0.0.0"/>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0"
        processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security>
  </trustInfo>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application>
  </compatibility>
</assembly>
"#;

const STRINGS: &[(&str, &str)] = &[
    ("CompanyName", "HasaraSoft"),
    ("FileDescription", "HasaraMd - Markdown Viewer"),
    ("FileVersion", "2.1.0"),
    ("InternalName", "HasaraMd"),
    ("LegalCopyright", "Copyright (c) 2026 HasaraSoft"),
    ("OriginalFilename", "HasaraMd.exe"),
    ("ProductName", "HasaraMd"),
    ("ProductVersion", "2.1.0"),
];

fn main() {
    println!("cargo:rerun-if-changed={ICON}");
    println!("cargo:rerun-if-changed=build.rs");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon(ICON);
        for (k, v) in STRINGS {
            res.set(k, v);
        }
        res.set_manifest(MANIFEST);
        if let Err(e) = res.compile() {
            println!("cargo:warning=could not embed Windows resources: {e}");
        }
    } else {
        let obj = out.join("hasara_resources.o");
        fs::write(&obj, resource_object()).unwrap();
        println!("cargo:rustc-link-arg-bins={}", obj.display());
    }
}

/* ------------------------------------------------------------------ resources */

fn utf16z(s: &str) -> Vec<u8> {
    s.encode_utf16().chain(std::iter::once(0)).flat_map(|u| u.to_le_bytes()).collect()
}

fn pad4(v: &mut Vec<u8>) {
    while v.len() % 4 != 0 {
        v.push(0);
    }
}

/// One VS_VERSIONINFO-style block: header, key, value, children.
fn ver_block(key: &str, value: &[u8], value_len: u16, text: bool, children: &[Vec<u8>]) -> Vec<u8> {
    let mut b = vec![0u8; 6];
    b.extend(utf16z(key));
    pad4(&mut b);
    b.extend_from_slice(value);
    for c in children {
        pad4(&mut b);
        b.extend_from_slice(c);
    }
    let len = b.len() as u16;
    b[0..2].copy_from_slice(&len.to_le_bytes());
    b[2..4].copy_from_slice(&value_len.to_le_bytes());
    b[4..6].copy_from_slice(&(text as u16).to_le_bytes());
    b
}

fn version_info() -> Vec<u8> {
    let (ma, mi, pa) = VERSION;
    let ms = ((ma as u32) << 16) | mi as u32;
    let ls = (pa as u32) << 16;
    let mut fixed = Vec::new();
    for v in [0xFEEF04BDu32, 0x0001_0000, ms, ls, ms, ls, 0x3F, 0, 0x0004_0004, 1, 0, 0, 0] {
        fixed.extend_from_slice(&v.to_le_bytes());
    }
    let strings: Vec<Vec<u8>> = STRINGS
        .iter()
        .map(|(k, v)| {
            let val = utf16z(v);
            ver_block(k, &val, (val.len() / 2) as u16, true, &[])
        })
        .collect();
    let table = ver_block("040904B0", &[], 0, true, &strings);
    let sfi = ver_block("StringFileInfo", &[], 0, true, &[table]);
    let mut tr = Vec::new();
    tr.extend_from_slice(&0x0409u16.to_le_bytes());
    tr.extend_from_slice(&0x04B0u16.to_le_bytes());
    let var = ver_block("Translation", &tr, 4, false, &[]);
    let vfi = ver_block("VarFileInfo", &[], 0, true, &[var]);
    ver_block("VS_VERSION_INFO", &fixed, fixed.len() as u16, false, &[sfi, vfi])
}

struct Res {
    ty: u32,
    id: u32,
    data: Vec<u8>,
}

fn resources() -> Vec<Res> {
    let mut res = Vec::new();
    // .ico directory entries and RT_GROUP_ICON entries differ only in their
    // last field: a file offset versus the id of an RT_ICON resource.
    let ico = fs::read(ICON).expect("missing icon file");
    let u32_at = |at: usize| u32::from_le_bytes(ico[at..at + 4].try_into().unwrap()) as usize;
    let count = u16::from_le_bytes([ico[4], ico[5]]);
    let mut group = ico[..6].to_vec();
    for i in 0..count {
        let entry = 6 + 16 * i as usize;
        let (len, offset) = (u32_at(entry + 8), u32_at(entry + 12));
        group.extend_from_slice(&ico[entry..entry + 12]);
        group.extend_from_slice(&(i + 1).to_le_bytes());
        res.push(Res { ty: 3, id: (i + 1) as u32, data: ico[offset..offset + len].to_vec() });
    }
    res.push(Res { ty: 14, id: 1, data: group });
    res.push(Res { ty: 16, id: 1, data: version_info() });
    res.push(Res { ty: 24, id: 1, data: MANIFEST.as_bytes().to_vec() });
    res.sort_by_key(|r| (r.ty, r.id));
    res
}

/// Build a COFF object holding a `.rsrc` section (what windres/cvtres emit).
fn resource_object() -> Vec<u8> {
    const LANG: u32 = 0x0409;
    let res = resources();
    let mut types: Vec<u32> = res.iter().map(|r| r.ty).collect();
    types.dedup();

    let dir_size = |n: usize| 16 + 8 * n;
    // Layout: root dir, then per-type name dirs, then per-resource lang dirs,
    // then data entries, then the data blobs.
    let root_size = dir_size(types.len());
    let mut name_dir_off = Vec::new();
    let mut off = root_size;
    for t in &types {
        name_dir_off.push(off);
        off += dir_size(res.iter().filter(|r| r.ty == *t).count());
    }
    let mut lang_dir_off = Vec::new();
    for _ in &res {
        lang_dir_off.push(off);
        off += dir_size(1);
    }
    let mut entry_off = Vec::new();
    for _ in &res {
        entry_off.push(off);
        off += 16;
    }
    let mut data_off = Vec::new();
    for r in &res {
        off = (off + 7) & !7;
        data_off.push(off);
        off += r.data.len();
    }
    let total = (off + 7) & !7;

    let mut sec = vec![0u8; total];
    let put32 = |s: &mut Vec<u8>, at: usize, v: u32| s[at..at + 4].copy_from_slice(&v.to_le_bytes());
    let put16 = |s: &mut Vec<u8>, at: usize, v: u16| s[at..at + 2].copy_from_slice(&v.to_le_bytes());
    let header = |s: &mut Vec<u8>, at: usize, n: usize| {
        put16(s, at + 12, 0);
        put16(s, at + 14, n as u16);
    };

    header(&mut sec, 0, types.len());
    for (i, t) in types.iter().enumerate() {
        put32(&mut sec, 16 + i * 8, *t);
        put32(&mut sec, 16 + i * 8 + 4, 0x8000_0000 | name_dir_off[i] as u32);
        let members: Vec<usize> = res.iter().enumerate().filter(|(_, r)| r.ty == *t).map(|(j, _)| j).collect();
        header(&mut sec, name_dir_off[i], members.len());
        for (k, j) in members.iter().enumerate() {
            let at = name_dir_off[i] + 16 + k * 8;
            put32(&mut sec, at, res[*j].id);
            put32(&mut sec, at + 4, 0x8000_0000 | lang_dir_off[*j] as u32);
        }
    }
    let mut relocs = Vec::new();
    for (j, r) in res.iter().enumerate() {
        header(&mut sec, lang_dir_off[j], 1);
        put32(&mut sec, lang_dir_off[j] + 16, LANG);
        put32(&mut sec, lang_dir_off[j] + 20, entry_off[j] as u32);
        put32(&mut sec, entry_off[j], data_off[j] as u32); // RVA, fixed up by relocation
        put32(&mut sec, entry_off[j] + 4, r.data.len() as u32);
        relocs.push(entry_off[j] as u32);
        sec[data_off[j]..data_off[j] + r.data.len()].copy_from_slice(&r.data);
    }

    // COFF file
    let mut o = Vec::new();
    let raw_ptr = 20 + 40;
    let reloc_ptr = raw_ptr + sec.len();
    let sym_ptr = reloc_ptr + relocs.len() * 10;
    o.extend_from_slice(&0x8664u16.to_le_bytes()); // AMD64
    o.extend_from_slice(&1u16.to_le_bytes()); // sections
    o.extend_from_slice(&0u32.to_le_bytes()); // timestamp
    o.extend_from_slice(&(sym_ptr as u32).to_le_bytes());
    o.extend_from_slice(&1u32.to_le_bytes()); // symbols
    o.extend_from_slice(&0u16.to_le_bytes()); // optional header
    o.extend_from_slice(&0u16.to_le_bytes()); // characteristics
    o.extend_from_slice(b".rsrc\0\0\0");
    o.extend_from_slice(&0u32.to_le_bytes());
    o.extend_from_slice(&0u32.to_le_bytes());
    o.extend_from_slice(&(sec.len() as u32).to_le_bytes());
    o.extend_from_slice(&(raw_ptr as u32).to_le_bytes());
    o.extend_from_slice(&(reloc_ptr as u32).to_le_bytes());
    o.extend_from_slice(&0u32.to_le_bytes());
    o.extend_from_slice(&(relocs.len() as u16).to_le_bytes());
    o.extend_from_slice(&0u16.to_le_bytes());
    o.extend_from_slice(&0x4000_0040u32.to_le_bytes()); // INITIALIZED_DATA | MEM_READ
    o.extend_from_slice(&sec);
    for r in relocs {
        o.extend_from_slice(&r.to_le_bytes());
        o.extend_from_slice(&0u32.to_le_bytes()); // symbol 0 = .rsrc
        o.extend_from_slice(&3u16.to_le_bytes()); // IMAGE_REL_AMD64_ADDR32NB
    }
    o.extend_from_slice(b".rsrc\0\0\0");
    o.extend_from_slice(&0u32.to_le_bytes());
    o.extend_from_slice(&1i16.to_le_bytes());
    o.extend_from_slice(&0u16.to_le_bytes());
    o.push(3); // IMAGE_SYM_CLASS_STATIC
    o.push(0);
    o.extend_from_slice(&4u32.to_le_bytes()); // empty string table
    o
}
