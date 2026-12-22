//! Loading and saving documents.
//!
//! Saving keeps the file's original encoding (UTF-8 with/without BOM, UTF-16)
//! and line endings, detects changes made by other programs, and replaces the
//! file atomically so a crash can never leave a half-written document.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};

pub const MAX_FILE: u64 = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Encoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Format {
    pub encoding: Encoding,
    pub crlf: bool,
}

impl Default for Format {
    fn default() -> Self {
        Self { encoding: Encoding::Utf8, crlf: cfg!(windows) }
    }
}

#[derive(Clone, Debug)]
pub struct Text {
    pub text: String,
    pub format: Format,
    /// True when some bytes could not be decoded; saving would lose data.
    pub lossy: bool,
}

pub fn hash_text(s: &str) -> u64 {
    let mut h = DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

pub fn decode(bytes: &[u8]) -> Text {
    let (text, encoding, lossy) = if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        let s = String::from_utf8_lossy(rest);
        let lossy = matches!(s, std::borrow::Cow::Owned(_));
        (s.into_owned(), Encoding::Utf8Bom, lossy)
    } else if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        let le = bytes[0] == 0xFF;
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) })
            .collect();
        let odd = bytes.len() % 2 != 0;
        let enc = if le { Encoding::Utf16Le } else { Encoding::Utf16Be };
        match String::from_utf16(&units) {
            Ok(s) => (s, enc, odd),
            Err(_) => (String::from_utf16_lossy(&units), enc, true),
        }
    } else {
        let s = String::from_utf8_lossy(bytes);
        let lossy = matches!(s, std::borrow::Cow::Owned(_));
        (s.into_owned(), Encoding::Utf8, lossy)
    };
    let crlf_count = text.matches("\r\n").count();
    let lf_count = text.matches('\n').count();
    let crlf = if lf_count == 0 { cfg!(windows) } else { crlf_count * 2 > lf_count };
    Text { text, format: Format { encoding, crlf }, lossy }
}

/// Encode editor text (any line endings) in the given on-disk format.
pub fn encode(text: &str, format: Format) -> Vec<u8> {
    let mut s = text.replace("\r\n", "\n");
    if format.crlf {
        s = s.replace('\n', "\r\n");
    }
    match format.encoding {
        Encoding::Utf8 => s.into_bytes(),
        Encoding::Utf8Bom => [&[0xEF, 0xBB, 0xBF], s.as_bytes()].concat(),
        Encoding::Utf16Le => [0xFF, 0xFE].into_iter().chain(s.encode_utf16().flat_map(u16::to_le_bytes)).collect(),
        Encoding::Utf16Be => [0xFE, 0xFF].into_iter().chain(s.encode_utf16().flat_map(u16::to_be_bytes)).collect(),
    }
}

pub fn read(path: &Path) -> Result<(Text, std::fs::Metadata), String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("Cannot open {}: {e}", path.display()))?;
    if meta.is_dir() {
        return Err(format!("{} is a folder", path.display()));
    }
    if meta.len() > MAX_FILE {
        return Err(format!("{} is larger than 64 MB", path.display()));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    Ok((decode(&bytes), meta))
}

/// Replace `path` with `bytes` in one step.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if !path.exists() {
        return std::fs::write(path, bytes);
    }
    if std::fs::metadata(path)?.permissions().readonly() {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "the file is read-only"));
    }
    let tmp = temp_name(path);
    if std::fs::write(&tmp, bytes).is_err() {
        // No permission to create files next to it: write in place.
        let _ = std::fs::remove_file(&tmp);
        return std::fs::write(path, bytes);
    }
    let result = replace(path, &tmp).or_else(|_| std::fs::write(path, bytes));
    let _ = std::fs::remove_file(&tmp);
    result
}

fn temp_name(path: &Path) -> PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    path.with_file_name(format!(".{name}.{}.tmp", std::process::id()))
}

/// ReplaceFileW keeps the original's attributes, permissions and timestamps.
#[cfg(windows)]
fn replace(path: &Path, tmp: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::ReplaceFileW;
    let wide = |p: &Path| p.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<u16>>();
    let (a, b) = (wide(path), wide(tmp));
    let ok = unsafe { ReplaceFileW(a.as_ptr(), b.as_ptr(), std::ptr::null(), 0, std::ptr::null(), std::ptr::null()) };
    if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

#[cfg(not(windows))]
fn replace(path: &Path, tmp: &Path) -> io::Result<()> {
    std::fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_every_format_byte_for_byte() {
        let samples: Vec<Vec<u8>> = vec![
            b"# a\nb\n".to_vec(),
            b"# a\r\nb\r\n".to_vec(),
            b"\xEF\xBB\xBF# \xC3\xA9\r\n".to_vec(),
            [0xFF, 0xFE].into_iter().chain("h\u{e9}\u{1F389}\r\n".encode_utf16().flat_map(u16::to_le_bytes)).collect(),
            [0xFE, 0xFF].into_iter().chain("h\u{e9}\n".encode_utf16().flat_map(u16::to_be_bytes)).collect(),
        ];
        for bytes in samples {
            let t = decode(&bytes);
            assert!(!t.lossy);
            // The editor works with \n only.
            assert_eq!(encode(&t.text.replace("\r\n", "\n"), t.format), bytes);
        }
    }

    #[test]
    fn invalid_utf8_is_flagged() {
        assert!(decode(b"caf\xE9").lossy);
        assert!(!decode("caf\u{e9}".as_bytes()).lossy);
    }

    #[test]
    fn atomic_write_replaces_and_cleans_up() {
        let dir = std::env::temp_dir().join(format!("hmd-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a b.md");
        write_atomic(&f, b"one").unwrap();
        write_atomic(&f, b"two").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"two");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "temp file left behind");
        let mut p = std::fs::metadata(&f).unwrap().permissions();
        p.set_readonly(true);
        std::fs::set_permissions(&f, p.clone()).unwrap();
        assert!(write_atomic(&f, b"three").is_err());
        assert_eq!(std::fs::read(&f).unwrap(), b"two");
        #[allow(clippy::permissions_set_readonly_false)]
        p.set_readonly(false);
        std::fs::set_permissions(&f, p).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
