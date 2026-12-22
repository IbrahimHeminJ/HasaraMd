//! Background rendering, so the window never waits for a document.
//!
//! One thread loads and renders documents in order. Code blocks whose
//! language grammar has not been compiled yet are sent as plain text first
//! (same layout, no colours) and a second thread colours them right after.

use crate::doc;
use crate::render::{self, Pending, RenderOptions};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug)]
pub enum Job {
    Load { key: String, reload: bool, force: bool, activate: bool, anchor: Option<String>, opts: RenderOptions },
    Preview { key: String, text: String, rev: u64, opts: RenderOptions },
}

#[derive(Debug)]
pub struct Loaded {
    pub key: String,
    pub reload: bool,
    /// Deliver even if the content did not change.
    pub force: bool,
    pub result: Result<LoadedDoc, String>,
}

#[derive(Debug)]
pub struct LoadedDoc {
    /// Serialized message for the UI.
    pub message: String,
    pub hash: u64,
    pub format: doc::Format,
}

#[derive(Debug)]
pub enum Output {
    Loaded(Loaded),
    /// A message to pass straight to the UI.
    Ui(String),
}

fn millis(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn load(key: &str, reload: bool, activate: bool, anchor: Option<&str>, opts: &RenderOptions) -> Result<(LoadedDoc, Vec<Pending>), String> {
    let is_sample = key == crate::SAMPLE_KEY;
    let (text, name, dir, modified, size) = if is_sample {
        let t = doc::Text { text: crate::SAMPLE_MD.to_string(), format: doc::Format::default(), lossy: false };
        (t, crate::SAMPLE_NAME.to_string(), Value::Null, millis(SystemTime::now()), crate::SAMPLE_MD.len() as u64)
    } else {
        let path = Path::new(key);
        let (text, meta) = doc::read(path)?;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let dir = path.parent().map(|d| Value::String(d.display().to_string())).unwrap_or(Value::Null);
        (text, name, dir, meta.modified().map(millis).unwrap_or(0), meta.len())
    };
    let (html, pending) = render::render_fast(&text.text, opts);
    let hash = doc::hash_text(&text.text);
    let message = json!({
        "type": "doc", "path": key, "name": name, "dir": dir, "virtual": is_sample,
        "editable": !is_sample && !text.lossy, "lossy": text.lossy,
        "html": html, "sourceHtml": render::render_source(&text.text), "source": text.text,
        "modified": modified, "size": size, "reload": reload, "activate": activate, "anchor": anchor,
        "rev": format!("{hash:x}"),
    })
    .to_string();
    Ok((LoadedDoc { message, hash, format: text.format }, pending))
}

pub type Emit = std::sync::Arc<dyn Fn(Output) + Send + Sync>;

pub fn start(emit: Emit) -> Sender<Job> {
    let (tx, rx) = channel::<Job>();
    let (hl_tx, hl_rx) = channel::<Vec<Pending>>();
    let hl_emit = emit.clone();
    std::thread::spawn(move || highlight_loop(hl_rx, hl_emit));
    std::thread::spawn(move || {
        let mut backlog = std::collections::VecDeque::new();
        loop {
            let job = match backlog.pop_front() {
                Some(j) => j,
                None => match rx.recv() {
                    Ok(j) => j,
                    Err(_) => return,
                },
            };
            backlog.extend(rx.try_iter());
            match job {
                Job::Load { key, reload, force, activate, anchor, opts } => {
                    let result = load(&key, reload, activate, anchor.as_deref(), &opts);
                    let (result, pending) = match result {
                        Ok((d, p)) => (Ok(d), p),
                        Err(e) => (Err(e), Vec::new()),
                    };
                    emit(Output::Loaded(Loaded { key, reload, force, result }));
                    if !pending.is_empty() {
                        let _ = hl_tx.send(pending);
                    }
                }
                Job::Preview { key, text, rev, opts } => {
                    // Typing fast: only the newest text of a document matters.
                    if backlog.iter().any(|j| matches!(j, Job::Preview { key: k, .. } if *k == key)) {
                        continue;
                    }
                    let (html, pending) = render::render_fast(&text, &opts);
                    emit(Output::Ui(json!({"type": "preview", "path": key, "rev": rev, "html": html}).to_string()));
                    if !pending.is_empty() {
                        let _ = hl_tx.send(pending);
                    }
                }
            }
        }
    });
    tx
}

fn highlight_loop(rx: Receiver<Vec<Pending>>, emit: Emit) {
    while let Ok(mut batch) = rx.recv() {
        batch.extend(rx.try_iter().flatten());
        // Group by language: the first block of a language compiles its grammar.
        let mut groups: Vec<(String, Vec<Pending>)> = Vec::new();
        for p in batch {
            match groups.iter_mut().find(|(l, _)| *l == p.lang) {
                Some((_, v)) => {
                    if !v.iter().any(|q| q.id == p.id) {
                        v.push(p)
                    }
                }
                None => groups.push((p.lang.clone(), vec![p])),
            }
        }
        let queue = std::sync::Mutex::new(groups.into_iter());
        std::thread::scope(|s| {
            for _ in 0..3 {
                let emit = emit.clone();
                let queue = &queue;
                s.spawn(move || {
                    loop {
                        let Some((_, items)) = queue.lock().unwrap().next() else { return };
                        for chunk in items.chunks(60) {
                            let done: Vec<Value> = chunk.iter().map(|p| json!([p.id, render::highlight_cached(&p.code, &p.lang).as_ref()])).collect();
                            emit(Output::Ui(json!({"type": "hl", "items": done}).to_string()));
                        }
                    }
                });
            }
        });
    }
}
