//! Crash recovery: unsaved edits are copied to the app's data folder while you
//! type, and offered again after a crash or power cut.
//!
//! Every running window has its own folder with a lock file that Windows
//! releases when the process ends, however it ends. A folder whose lock is
//! free therefore belongs to a window that did not close normally.

use crate::doc;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Draft {
    /// Document key: a file path, or `untitled:N`.
    pub path: String,
    pub name: String,
    /// Revision of the file the edit started from.
    pub base: String,
    pub time: u64,
    pub text: String,
}

pub struct Drafts {
    root: PathBuf,
    /// Created with the first draft, so normal launches touch nothing.
    own: Option<(PathBuf, File)>,
}

fn lock(dir: &Path) -> io::Result<File> {
    let mut o = OpenOptions::new();
    o.write(true).create(true).truncate(false);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut o, 0);
    o.open(dir.join("lock"))
}

impl Drafts {
    pub fn new(root: PathBuf) -> Self {
        Self { root, own: None }
    }

    fn file(dir: &Path, key: &str) -> PathBuf {
        dir.join(format!("{:x}.json", doc::hash_text(&key.to_lowercase())))
    }

    pub fn save(&mut self, draft: &Draft) -> io::Result<()> {
        if self.own.is_none() {
            let dir = self.root.join(format!("{}-{}", std::process::id(), draft.time));
            fs::create_dir_all(&dir)?;
            let file = lock(&dir)?;
            self.own = Some((dir, file));
        }
        let dir = &self.own.as_ref().unwrap().0;
        doc::write_atomic(&Self::file(dir, &draft.path), &serde_json::to_vec(draft)?)
    }

    pub fn remove(&self, key: &str) {
        if let Some((dir, _)) = &self.own {
            let _ = fs::remove_file(Self::file(dir, key));
        }
    }

    /// Drafts left behind by windows that did not close normally.
    pub fn orphans(&self) -> Vec<(PathBuf, Draft)> {
        let mut out = Vec::new();
        for dir in fs::read_dir(&self.root).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
            if self.own.as_ref().is_some_and(|(own, _)| *own == dir) {
                continue;
            }
            let Ok(free) = lock(&dir) else { continue }; // still open elsewhere
            let found: Vec<_> = fs::read_dir(&dir)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "json"))
                .filter_map(|p| Some((p.clone(), serde_json::from_slice(&fs::read(&p).ok()?).ok()?)))
                .collect();
            drop(free);
            if found.is_empty() {
                let _ = fs::remove_dir_all(&dir);
            }
            out.extend(found);
        }
        out.sort_by(|a: &(PathBuf, Draft), b| a.1.time.cmp(&b.1.time));
        out
    }

    /// Delete a recovered or discarded draft. Only files listed by `orphans`.
    pub fn forget(&self, id: &str) {
        if let Some((file, _)) = self.orphans().into_iter().find(|(p, _)| p.display().to_string() == id) {
            let _ = fs::remove_file(file);
            self.orphans(); // clears folders that are now empty
        }
    }

    /// Normal exit: everything was saved or deliberately discarded.
    pub fn close(&mut self) {
        if let Some((dir, file)) = self.own.take() {
            drop(file);
            let _ = fs::remove_dir_all(dir);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(path: &str, text: &str) -> Draft {
        Draft { path: path.into(), name: "a.md".into(), base: "1".into(), time: 5, text: text.into() }
    }

    #[test]
    fn only_crashed_windows_leave_drafts() {
        let root = std::env::temp_dir().join(format!("hmd-drafts-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let mut a = Drafts::new(root.clone());
        a.save(&draft(r"C:\x\a.md", "one")).unwrap();
        a.save(&draft(r"c:\X\A.md", "two")).unwrap();
        a.save(&draft("untitled:1", "new")).unwrap();
        let b = Drafts::new(root.clone());
        assert!(b.orphans().is_empty(), "a window that is still open keeps its drafts");
        a.remove("untitled:1");
        a.own = None; // what Windows does when the process dies
        let left = b.orphans();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].1.text, "two");
        b.forget(r"C:\Windows\win.ini");
        assert_eq!(b.orphans().len(), 1);
        b.forget(&left[0].0.display().to_string());
        assert!(b.orphans().is_empty());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0, "folders are cleaned up");
        let mut c = Drafts::new(root.clone());
        c.save(&draft("untitled:1", "x")).unwrap();
        c.close();
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        fs::remove_dir_all(&root).unwrap();
    }
}
