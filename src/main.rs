#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! HasaraMd - an advanced Markdown viewer.
//!
//! Rust core (parsing, highlighting, MathML, files, OS integration) with a
//! WebView2 dashboard UI that ships inside the executable.

mod assoc;
mod doc;
mod drafts;
mod render;
mod settings;
mod single;
mod worker;

use serde_json::{Value, json};
use settings::Settings;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use worker::{Job, Loaded, Output};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::{Fullscreen, Icon, Theme, Window, WindowBuilder};
use wry::http::{Request, Response, header::CONTENT_TYPE};
use wry::{DragDropEvent, WebContext, WebView, WebViewBuilder};

const INDEX_HTML: &str = include_str!("../ui/index.html");
const APP_CSS: &str = include_str!("../ui/app.css");
const APP_JS: &str = include_str!("../ui/app.js");
const LOGO: &str = include_str!("../assets/HasaraMd.svg");
const LOGO_SMALL: &str = include_str!("../assets/HasaraMd-small.svg");
const SAMPLE_MD: &str = include_str!("../ui/sample.md");
const EDITOR_JS: &str = include_str!("../ui/editor.js");
const MERMAID_JS: &str = include_str!("../ui/mermaid.js");
const SAMPLE_NAME: &str = "Welcome to HasaraMd.md";
const SAMPLE_KEY: &str = "hmd:sample/Welcome to HasaraMd.md";
/// Show the window after this long even if the page never reports ready.
const SHOW_FALLBACK: Duration = Duration::from_millis(3000);
const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug)]
enum UserEvent {
    Ipc(String),
    OpenPaths(Vec<PathBuf>),
    FileChanged(PathBuf),
    DragEnter(Vec<PathBuf>),
    DragLeave,
    Drop(Vec<PathBuf>),
    Worker(Output),
}

/// Data handed to the page with its very first request (`/boot.js`), so the
/// first frame already has the right theme and, usually, the document.
#[derive(Default)]
struct Boot {
    init: String,
    /// Key of the document the app was launched with.
    first: Option<String>,
    first_doc: Option<String>,
    served: bool,
    /// The first document went out with boot.js.
    delivered: bool,
    /// Servers of documents opened from network shares. Images may only be
    /// read from these: contacting any other server would reveal the user.
    shares: HashSet<String>,
}

/// Server name of a network path (`\\\\server\\share\\...`), in lower case.
fn share_host(p: &Path) -> Option<String> {
    let s = p.display().to_string().replace('/', "\\");
    let rest = s.strip_prefix(r"\\")?;
    let rest = rest.strip_prefix(r"?\UNC\").or_else(|| rest.strip_prefix(r"?\unc\")).unwrap_or(rest);
    Some(rest.split('\\').next().unwrap_or("").to_lowercase())
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Absolute path without the `\\?\` verbatim prefix.
fn absolute(p: &Path) -> PathBuf {
    let abs = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let s = abs.display().to_string();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        abs
    }
}

fn key_of(p: &Path) -> String {
    absolute(p).display().to_string()
}

fn same_path(a: &str, b: &str) -> bool {
    a.replace('/', "\\").eq_ignore_ascii_case(&b.replace('/', "\\"))
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |b: u8| (b as char).to_digit(16);
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_param(query: &str, name: &str) -> Option<String> {
    query.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        (k == name).then(|| percent_decode(v))
    })
}

fn mime_for(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" | "jfif" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "avif" => "image/avif",
        "apng" => "image/apng",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        "wav" => "audio/wav",
        _ => return None,
    })
}

fn respond(status: u16, mime: &str, body: Cow<'static, [u8]>) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .status(status)
        .header(CONTENT_TYPE, mime)
        .header("Cache-Control", "no-store")
        .body(body)
        .unwrap()
}

/// Runs in <head> before the first paint: applies the saved theme.
const BOOT_JS: &str = "(function(){var b=window.__BOOT.init;if(!b)return;var s=b.settings,r=document.documentElement;\
var d=s.mode==='dark'||(s.mode==='system'&&matchMedia('(prefers-color-scheme: dark)').matches);\
if(d)r.setAttribute('data-dark','');if(!s.animations)r.classList.add('no-anim');})();";

/// Serves the embedded UI and local media referenced by documents.
fn protocol(request: Request<Vec<u8>>, boot: &Mutex<Boot>) -> Response<Cow<'static, [u8]>> {
    let uri = request.uri();
    let path = uri.path();
    match path {
        "/" | "/index.html" => respond(200, "text/html; charset=utf-8", Cow::Borrowed(INDEX_HTML.as_bytes())),
        "/app.css" => respond(200, "text/css; charset=utf-8", Cow::Borrowed(APP_CSS.as_bytes())),
        "/app.js" => respond(200, "text/javascript; charset=utf-8", Cow::Borrowed(APP_JS.as_bytes())),
        "/editor.js" => respond(200, "text/javascript; charset=utf-8", Cow::Borrowed(EDITOR_JS.as_bytes())),
        "/mermaid.js" => respond(200, "text/javascript; charset=utf-8", Cow::Borrowed(MERMAID_JS.as_bytes())),
        "/boot.js" => {
            let mut b = boot.lock().unwrap();
            let doc = b.first_doc.take();
            b.served = true;
            b.delivered = doc.is_some();
            let js = format!(
                "window.__BOOT={{init:{},doc:{},opening:{}}};\n{}",
                if b.init.is_empty() { "null" } else { &b.init },
                doc.as_deref().unwrap_or("null"),
                b.first.is_some(),
                BOOT_JS
            );
            respond(200, "text/javascript; charset=utf-8", Cow::Owned(js.into_bytes()))
        }
        "/hl.css" => respond(200, "text/css; charset=utf-8", Cow::Borrowed(render::HIGHLIGHT_CSS.as_bytes())),
        "/logo.svg" => respond(200, "image/svg+xml", Cow::Borrowed(LOGO.as_bytes())),
        "/logo-small.svg" | "/favicon.ico" => respond(200, "image/svg+xml", Cow::Borrowed(LOGO_SMALL.as_bytes())),
        "/file" => {
            let q = uri.query().unwrap_or("");
            let Some(p) = query_param(q, "p") else { return respond(400, "text/plain", Cow::Borrowed(b"missing p")) };
            let target = match query_param(q, "base") {
                Some(base) if !Path::new(&p).is_absolute() => Path::new(&base).join(p.replace('/', "\\")),
                _ => PathBuf::from(&p),
            };
            let target = absolute(&target);
            if share_host(&target).is_some_and(|h| !boot.lock().unwrap().shares.contains(&h)) {
                return respond(403, "text/plain", Cow::Borrowed(b"other servers are not allowed"));
            }
            let Some(mime) = mime_for(&target) else { return respond(403, "text/plain", Cow::Borrowed(b"type not allowed")) };
            match std::fs::read(&target) {
                Ok(bytes) => respond(200, mime, Cow::Owned(bytes)),
                Err(_) => respond(404, "text/plain", Cow::Borrowed(b"not found")),
            }
        }
        _ => respond(404, "text/plain", Cow::Borrowed(b"not found")),
    }
}

fn open_shell(target: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", target])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("xdg-open").arg(target).spawn();
    }
}

fn reveal(path: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("explorer").raw_arg(format!("/select,\"{path}\"")).spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
}

struct App {
    settings: Settings,
    open: Vec<String>,
    /// Last content hash and file format sent to the UI, per document.
    known: HashMap<String, (u64, doc::Format)>,
    jobs: mpsc::Sender<Job>,
    boot: Arc<Mutex<Boot>>,
    /// Messages for the page; flushed after every event once it is ready.
    outbox: Vec<String>,
    ready: bool,
    /// The page has painted its first frame and the window may be shown.
    painted: bool,
    /// The editor holds unsaved changes.
    dirty: bool,
    quit: bool,
    /// Tabs from last time that have not finished loading yet.
    restoring: HashSet<String>,
    restore_failed: usize,
    /// Extra windows do not touch the saved tabs.
    keeps_session: bool,
    drafts: drafts::Drafts,
    watcher: Option<notify::RecommendedWatcher>,
    watched: HashMap<PathBuf, usize>,
    fullscreen: bool,
}

impl App {
    fn render_opts(&self) -> render::RenderOptions {
        render::RenderOptions { raw_html: self.settings.raw_html, soft_breaks: self.settings.soft_breaks }
    }

    fn send(&mut self, msg: Value) {
        self.outbox.push(msg.to_string());
    }

    fn toast(&mut self, kind: &str, text: &str) {
        self.send(json!({"type": "toast", "kind": kind, "text": text}));
    }

    fn flush(&mut self, wv: &WebView) {
        if self.ready {
            for msg in self.outbox.drain(..) {
                let _ = wv.evaluate_script(&format!("window.HMD&&HMD.receive({msg})"));
            }
        }
    }

    fn load(&self, key: &str, reload: bool, force: bool, activate: bool, anchor: Option<&str>) {
        if let Some(host) = share_host(Path::new(key)) {
            self.boot.lock().unwrap().shares.insert(host);
        }
        let _ = self.jobs.send(Job::Load {
            key: key.to_string(),
            reload,
            force,
            activate,
            anchor: anchor.map(str::to_string),
            opts: self.render_opts(),
        });
    }

    /// A document finished rendering on the worker thread.
    fn loaded(&mut self, l: Loaded) {
        let restored = !l.reload && self.restoring.remove(&l.key);
        let (key, failed) = (l.key.clone(), l.result.is_err());
        self.deliver(l, restored);
        if restored {
            if failed {
                self.restore_failed += 1;
                self.settings.session.files.retain(|f| f.path != key);
            }
            if self.restoring.is_empty() {
                self.finish_restore();
            }
        }
    }

    fn finish_restore(&mut self) {
        self.send(json!({"type": "restored"}));
        match std::mem::take(&mut self.restore_failed) {
            0 => {}
            1 => self.toast("warn", "One file from last time could not be opened"),
            n => self.toast("warn", &format!("{n} files from last time could not be opened")),
        }
    }

    /// Reopen the tabs from last time. The active one is rendered first; files
    /// on network shares go last, because an unreachable server takes a while.
    fn restore_session(&mut self) {
        let active = self.settings.session.active.clone();
        let mut keys: Vec<String> = self.settings.session.files.iter().map(|f| f.path.clone()).collect();
        keys.sort_by_key(|k| (share_host(Path::new(k)).is_some(), *k != active));
        self.restoring = keys.iter().cloned().collect();
        for key in keys {
            self.load(&key, false, false, key == active, None);
        }
    }

    fn deliver(&mut self, l: Loaded, restored: bool) {
        let is_open = self.open.iter().any(|k| same_path(k, &l.key));
        match l.result {
            Ok(d) => {
                if l.reload {
                    let unchanged = self.known.get(&l.key).is_some_and(|(h, _)| *h == d.hash);
                    if !is_open || (unchanged && !l.force) {
                        return;
                    }
                }
                self.known.insert(l.key.clone(), (d.hash, d.format));
                let delivered = {
                    let mut b = self.boot.lock().unwrap();
                    let hit = !l.reload && b.delivered && b.first.as_deref() == Some(&l.key);
                    b.first_doc = None;
                    hit && std::mem::replace(&mut b.delivered, false)
                };
                if !delivered {
                    self.outbox.push(d.message);
                }
                if !l.reload {
                    if !is_open {
                        self.open.push(l.key.clone());
                        self.watch(&l.key);
                    }
                    if l.key != SAMPLE_KEY && !restored {
                        self.settings.push_recent(&l.key, now_ms());
                        self.settings.save();
                        self.send_recent();
                    }
                }
            }
            Err(e) if !l.reload => {
                if !restored {
                    self.toast("error", &e);
                }
                self.send(json!({"type": "openFailed"}));
            }
            Err(e) => {
                if l.force {
                    self.toast("error", &e);
                } else if is_open && !Path::new(&l.key).exists() {
                    self.send(json!({"type": "missing", "path": l.key}));
                }
            }
        }
    }

    fn save_doc(&mut self, v: &Value, window: &Window) {
        let get = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let flag = |k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
        let (key, text, base) = (get("path"), get("text"), get("base"));
        if key == SAMPLE_KEY || key.is_empty() {
            self.toast("warn", "The feature tour is read-only");
            return;
        }
        let untitled = key.starts_with("untitled:");
        let target = if untitled || flag("saveAs") {
            let mut dlg = rfd::FileDialog::new().set_title("Save Markdown file").add_filter("Markdown", &["md", "markdown"]).add_filter("All files", &["*"]).set_parent(window);
            if untitled {
                dlg = dlg.set_file_name(get("name"));
            } else {
                let p = Path::new(&key);
                dlg = dlg.set_file_name(p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
                if let Some(d) = p.parent() {
                    dlg = dlg.set_directory(d);
                }
            }
            match dlg.save_file() {
                Some(p) if p.extension().is_none() => absolute(&p.with_extension("md")),
                Some(p) => absolute(&p),
                None => return self.send(json!({"type": "saveCancelled", "path": key})),
            }
        } else {
            PathBuf::from(&key)
        };
        let same = !untitled && same_path(&key, &key_of(&target));
        self.write_doc(&key, &target, &text, (same && !flag("force")).then_some(base.as_str()));
    }

    /// Write `text` to `target`. `base` is the revision the edit started from;
    /// if the file on disk is no longer that revision the user is asked first.
    fn write_doc(&mut self, key: &str, target: &Path, text: &str, base: Option<&str>) {
        let new_key = key_of(target);
        let on_disk = target.exists().then(|| doc::read(target));
        let mut format = self.known.get(key).map(|k| k.1).unwrap_or_default();
        if let Some(disk) = on_disk {
            match (disk, same_path(key, &new_key)) {
                (Ok((t, _)), true) => {
                    if t.lossy {
                        self.toast("error", "This file is not valid UTF-8/UTF-16, so saving could damage it. Use Save as instead.");
                        return self.send(json!({"type": "saveCancelled", "path": key}));
                    }
                    if base.is_some_and(|b| b != format!("{:x}", doc::hash_text(&t.text))) {
                        return self.send(json!({"type": "saveConflict", "path": key}));
                    }
                    format = t.format;
                }
                (Err(e), true) => {
                    self.toast("error", &e);
                    return self.send(json!({"type": "saveCancelled", "path": key}));
                }
                _ => {}
            }
        }
        let bytes = doc::encode(text, format);
        if let Err(e) = doc::write_atomic(target, &bytes) {
            self.toast("error", &format!("Could not save {}: {e}", target.display()));
            return self.send(json!({"type": "saveCancelled", "path": key}));
        }
        let hash = doc::hash_text(&doc::decode(&bytes).text);
        self.known.insert(new_key.clone(), (hash, format));
        if !same_path(key, &new_key) {
            self.close_key(key);
        }
        if !self.open.iter().any(|k| same_path(k, &new_key)) {
            self.open.push(new_key.clone());
            self.watch(&new_key);
        }
        self.settings.push_recent(&new_key, now_ms());
        self.settings.save();
        self.send_recent();
        self.send(json!({
            "type": "saved", "old": key, "path": new_key, "rev": format!("{hash:x}"),
            "name": target.file_name().map(|n| n.to_string_lossy().into_owned()),
            "dir": target.parent().map(|d| d.display().to_string()),
        }));
        self.load(&new_key, true, true, false, None);
    }

    fn close_key(&mut self, key: &str) {
        if let Some(i) = self.open.iter().position(|k| same_path(k, key)) {
            let k = self.open.remove(i);
            self.known.remove(&k);
            self.unwatch(&k);
        }
    }

    fn watch(&mut self, key: &str) {
        if key == SAMPLE_KEY {
            return;
        }
        let Some(dir) = Path::new(key).parent().map(Path::to_path_buf) else { return };
        let count = self.watched.entry(dir.clone()).or_insert(0);
        *count += 1;
        if *count == 1 {
            if let Some(w) = self.watcher.as_mut() {
                use notify::Watcher;
                let _ = w.watch(&dir, notify::RecursiveMode::NonRecursive);
            }
        }
    }

    fn unwatch(&mut self, key: &str) {
        let Some(dir) = Path::new(key).parent().map(Path::to_path_buf) else { return };
        if let Some(count) = self.watched.get_mut(&dir) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                self.watched.remove(&dir);
                if let Some(w) = self.watcher.as_mut() {
                    use notify::Watcher;
                    let _ = w.unwatch(&dir);
                }
            }
        }
    }

    fn send_recent(&mut self) {
        let recent = json!({"type": "recent", "recent": self.settings.recent});
        self.send(recent);
    }

    fn open_key(&mut self, key: String, activate: bool, anchor: Option<&str>) {
        if let Some(k) = self.open.iter().find(|k| same_path(k, &key)).cloned() {
            // Already open: switch at once, and pick up changes if there are any.
            if activate {
                self.send(json!({"type": "activate", "path": k, "anchor": anchor}));
            }
            self.load(&k, true, false, false, None);
        } else {
            self.load(&key, false, false, activate, anchor);
        }
    }

    /// Opens files and folders; the first one becomes the active tab.
    fn open_paths(&mut self, paths: Vec<PathBuf>, anchor: Option<&str>) {
        let mut keys = Vec::new();
        let mut skipped = Vec::new();
        for p in paths {
            let p = absolute(&p);
            if p.is_dir() {
                let mut files: Vec<PathBuf> = std::fs::read_dir(&p)
                    .map(|rd| rd.flatten().map(|e| e.path()).filter(|f| f.is_file() && assoc::is_markdown_path(f)).collect())
                    .unwrap_or_default();
                files.sort_by_key(|f| f.file_name().map(|n| n.to_string_lossy().to_lowercase()));
                if files.is_empty() {
                    self.toast("warn", &format!("No Markdown files in {}", p.display()));
                }
                keys.extend(files.iter().take(40).map(|f| key_of(f)));
            } else if assoc::is_text_path(&p) || !p.exists() || looks_like_text(&p) {
                keys.push(key_of(&p));
            } else {
                skipped.push(p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
            }
        }
        if !skipped.is_empty() {
            self.toast("warn", &format!("Not a Markdown/text file: {}", skipped.join(", ")));
        }
        for (i, key) in keys.into_iter().enumerate() {
            self.open_key(key, i == 0, if i == 0 { anchor } else { None });
        }
    }

    fn rerender_all(&self) {
        for key in &self.open {
            self.load(key, true, true, false, None);
        }
    }

    fn handle_ipc(&mut self, body: &str, _wv: &WebView, window: &Window) {
        let Ok(v) = serde_json::from_str::<Value>(body) else { return };
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        match v.get("cmd").and_then(Value::as_str).unwrap_or("") {
            "ready" => self.ready = true,
            "painted" => self.painted = true,
            "dirty" => self.dirty = v.get("on").and_then(Value::as_bool).unwrap_or(false),
            "quit" => self.quit = true,
            "save" => self.save_doc(&v, window),
            "preview" => {
                let _ = self.jobs.send(Job::Preview {
                    key: s("path"),
                    text: s("text"),
                    rev: v.get("rev").and_then(Value::as_u64).unwrap_or(0),
                    opts: self.render_opts(),
                });
            }
            "openDialog" => {
                let picked = rfd::FileDialog::new()
                    .set_title("Open Markdown files")
                    .add_filter("Markdown", &["md", "markdown", "mdown", "mkd", "mkdn", "mdwn", "mdtxt", "mdx"])
                    .add_filter("Text", &["txt", "text"])
                    .add_filter("All files", &["*"])
                    .set_parent(window)
                    .pick_files();
                if let Some(files) = picked {
                    self.open_paths(files, None);
                }
            }
            "openFolderDialog" => {
                if let Some(dir) = rfd::FileDialog::new().set_title("Open a folder of Markdown files").set_parent(window).pick_folder() {
                    self.open_paths(vec![dir], None);
                }
            }
            "open" => {
                let paths: Vec<PathBuf> = v
                    .get("paths")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).map(PathBuf::from).collect())
                    .unwrap_or_default();
                self.open_paths(paths, None);
            }
            "openSample" => {
                self.open_key(SAMPLE_KEY.to_string(), true, None);
            }
            "openRelative" => {
                let base = s("base");
                let href = s("href");
                let (path_part, anchor) = match href.split_once('#') {
                    Some((p, a)) => (p.to_string(), Some(a.to_string())),
                    None => (href.clone(), None),
                };
                let path_part = path_part.split('?').next().unwrap_or("").to_string();
                let decoded = percent_decode(&path_part).replace('/', "\\");
                let target = if Path::new(&decoded).is_absolute() || base.is_empty() {
                    PathBuf::from(&decoded)
                } else {
                    Path::new(&base).join(&decoded)
                };
                let target = absolute(&target);
                if target.is_dir() {
                    let readme = ["README.md", "readme.md", "index.md"].iter().map(|n| target.join(n)).find(|p| p.exists());
                    match readme {
                        Some(r) => self.open_paths(vec![r], anchor.as_deref()),
                        None => reveal(&target.display().to_string()),
                    }
                } else if assoc::is_text_path(&target) {
                    self.open_paths(vec![target], anchor.as_deref());
                } else if target.exists() {
                    reveal(&target.display().to_string());
                } else {
                    self.toast("error", &format!("Link target not found: {}", target.display()));
                }
                self.settings.save();
            }
            "close" => {
                self.close_key(&s("path"));
            }
            "reload" => {
                self.load(&s("path"), true, true, false, None);
            }
            "settings" => {
                if let Some(obj) = v.get("settings") {
                    let mut merged = serde_json::to_value(&self.settings).unwrap_or(json!({}));
                    if let (Some(m), Some(o)) = (merged.as_object_mut(), obj.as_object()) {
                        for (k, val) in o {
                            if k != "recent" && k != "session" {
                                m.insert(k.clone(), val.clone());
                            }
                        }
                    }
                    if let Ok(new) = serde_json::from_value::<Settings>(merged) {
                        let new = new.sanitized();
                        let rerender = new.raw_html != self.settings.raw_html || new.soft_breaks != self.settings.soft_breaks;
                        self.settings = new;
                        self.settings.save();
                        apply_window_theme(window, &self.settings);
                        if rerender {
                            self.rerender_all();
                        }
                    }
                }
            }
            "session" => {
                if let (true, Ok(new)) = (self.keeps_session, serde_json::from_value::<settings::Session>(v["session"].clone())) {
                    let tabs = |s: &settings::Session| (s.active.clone(), s.files.iter().map(|f| f.path.clone()).collect::<Vec<_>>());
                    let changed = tabs(&new) != tabs(&self.settings.session);
                    self.settings.session = new;
                    self.settings.session.files.truncate(settings::MAX_SESSION);
                    // Scroll positions alone are written when the app closes.
                    if changed {
                        self.settings.save();
                    }
                }
            }
            "draft" => {
                let d = drafts::Draft { path: s("path"), name: s("name"), base: s("base"), time: now_ms(), text: s("text") };
                if let Err(e) = self.drafts.save(&d) {
                    eprintln!("could not save draft: {e}");
                }
            }
            "dropDraft" => self.drafts.remove(&s("path")),
            "recover" => {
                let id = s("id");
                match self.drafts.orphans().into_iter().find(|(p, _)| p.display().to_string() == id) {
                    Some((_, d)) => self.send(json!({"type": "recovered", "id": id, "path": d.path, "name": d.name, "base": d.base, "text": d.text})),
                    None => self.send(json!({"type": "recovered", "id": id})),
                }
            }
            "forgetDraft" => self.drafts.forget(&s("id")),
            "openExternal" => {
                let url = s("url");
                let lower = url.to_ascii_lowercase();
                if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:") {
                    open_shell(&url);
                }
            }
            "reveal" => {
                let p = s("path");
                if !p.is_empty() && p != SAMPLE_KEY {
                    reveal(&p);
                }
            }
            "listFolder" => {
                let dir = s("dir");
                let mut files: Vec<(String, String)> = std::fs::read_dir(&dir)
                    .map(|rd| {
                        rd.flatten()
                            .map(|e| e.path())
                            .filter(|f| f.is_file() && assoc::is_markdown_path(f))
                            .map(|f| (f.file_name().unwrap().to_string_lossy().into_owned(), f.display().to_string()))
                            .collect()
                    })
                    .unwrap_or_default();
                files.sort_by_key(|(n, _)| n.to_lowercase());
                let subdirs: Vec<Value> = std::fs::read_dir(&dir)
                    .map(|rd| {
                        let mut d: Vec<(String, String)> = rd
                            .flatten()
                            .map(|e| e.path())
                            .filter(|f| f.is_dir() && !f.file_name().map(|n| n.to_string_lossy().starts_with('.')).unwrap_or(true))
                            .filter(|f| std::fs::read_dir(f).map(|r| r.flatten().any(|e| assoc::is_markdown_path(&e.path()))).unwrap_or(false))
                            .map(|f| (f.file_name().unwrap().to_string_lossy().into_owned(), f.display().to_string()))
                            .collect();
                        d.sort_by_key(|(n, _)| n.to_lowercase());
                        d.into_iter().map(|(n, p)| json!({"name": n, "path": p})).collect()
                    })
                    .unwrap_or_default();
                let parent = Path::new(&dir).parent().map(|p| p.display().to_string());
                self.send(
                    json!({
                        "type": "folder",
                        "dir": dir,
                        "parent": parent,
                        "files": files.into_iter().map(|(n, p)| json!({"name": n, "path": p})).collect::<Vec<_>>(),
                        "dirs": subdirs,
                    }),
                );
            }
            "exportHtml" => {
                let name = s("name");
                let stem = Path::new(&name).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "document".into());
                if let Some(target) = rfd::FileDialog::new()
                    .set_title("Export as HTML")
                    .set_file_name(format!("{stem}.html"))
                    .add_filter("HTML", &["html", "htm"])
                    .set_parent(window)
                    .save_file()
                {
                    match std::fs::write(&target, s("html")) {
                        Ok(()) => self.toast("ok", &format!("Exported to {}", target.display())),
                        Err(e) => self.toast("error", &format!("Export failed: {e}")),
                    }
                }
            }
            "register" => match assoc::register() {
                Ok(()) => {
                    self.toast("ok", "HasaraMd now appears in \"Open with\" for Markdown files");
                    self.send(json!({"type": "assoc", "registered": assoc::is_registered()}));
                }
                Err(e) => self.toast("error", &format!("Registration failed: {e}")),
            },
            "unregister" => match assoc::unregister() {
                Ok(()) => {
                    self.toast("ok", "Removed from \"Open with\"");
                    self.send(json!({"type": "assoc", "registered": assoc::is_registered()}));
                }
                Err(e) => self.toast("error", &format!("Could not unregister: {e}")),
            },
            "defaultApps" => open_shell("ms-settings:defaultapps"),
            "fullscreen" => {
                self.fullscreen = !self.fullscreen;
                window.set_fullscreen(if self.fullscreen { Some(Fullscreen::Borderless(None)) } else { None });
                self.send(json!({"type": "fullscreen", "on": self.fullscreen}));
            }
            "setTitle" => window.set_title(&s("title")),
            "clearRecent" => {
                self.settings.recent.clear();
                self.settings.save();
                self.send_recent();
            }
            "removeRecent" => {
                let p = s("path");
                self.settings.recent.retain(|r| !same_path(&r.path, &p));
                self.settings.save();
                self.send_recent();
            }
            "devtools" =>
            {
                #[cfg(debug_assertions)]
                _wv.open_devtools()
            }
            other => eprintln!("unknown ipc command: {other}"),
        }
    }

    fn file_changed(&self, path: &Path) {
        if !self.settings.live_reload {
            return;
        }
        let changed = key_of(path);
        for key in self.open.iter().filter(|k| same_path(k, &changed)) {
            self.load(key, true, false, false, None);
        }
    }
}

fn looks_like_text(p: &Path) -> bool {
    use std::io::Read;
    let Ok(mut f) = std::fs::File::open(p) else { return false };
    let mut buf = [0u8; 4096];
    let n = f.read(&mut buf).unwrap_or(0);
    let head = &buf[..n];
    if head.starts_with(&[0xFF, 0xFE]) || head.starts_with(&[0xFE, 0xFF]) {
        return true;
    }
    // No NUL bytes and almost no control characters => treat as text.
    let controls = head.iter().filter(|b| **b < 9 || (**b > 13 && **b < 32 && **b != 27)).count();
    !head.contains(&0) && controls * 100 <= n.max(1)
}

/// Keep a window live and composited but off screen (DWM cloaking). Revealing
/// it then shows a finished frame, never a blank or half-loaded one.
fn cloak(window: &Window, on: bool) {
    #[cfg(windows)]
    {
        use tao::platform::windows::WindowExtWindows;
        use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute};
        let value: i32 = on.into();
        unsafe { DwmSetWindowAttribute(window.hwnd() as _, DWMWA_CLOAK as _, (&raw const value).cast(), 4) };
    }
    #[cfg(not(windows))]
    let _ = (window, on);
}

/// Hold a named mutex for the life of the process, so setup and uninstall can
/// tell that the app is open (AppMutex in tools/installer/setup.iss).
fn announce_running() {
    #[cfg(windows)]
    {
        let name: Vec<u16> = "HasaraMd.Running\0".encode_utf16().collect();
        // Never closed on purpose: Windows releases it when the process ends.
        unsafe { windows_sys::Win32::System::Threading::CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    }
}

fn apply_window_theme(window: &Window, s: &Settings) {
    let theme = match s.mode.as_str() {
        "dark" => Some(Theme::Dark),
        "light" => Some(Theme::Light),
        _ => None,
    };
    window.set_theme(theme);
}

fn start_watcher(proxy: EventLoopProxy<UserEvent>) -> Option<notify::RecommendedWatcher> {
    let (tx, rx) = mpsc::channel::<PathBuf>();
    let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if let Ok(ev) = res {
            if matches!(ev.kind, notify::EventKind::Modify(_) | notify::EventKind::Create(_) | notify::EventKind::Remove(_)) {
                for p in ev.paths {
                    let _ = tx.send(p);
                }
            }
        }
    })
    .ok()?;
    // Debounce: editors often write a file several times in a row.
    std::thread::spawn(move || {
        while let Ok(first) = rx.recv() {
            let mut batch: HashSet<PathBuf> = HashSet::from([first]);
            while let Ok(p) = rx.recv_timeout(Duration::from_millis(140)) {
                batch.insert(p);
            }
            for p in batch {
                if proxy.send_event(UserEvent::FileChanged(p)).is_err() {
                    return;
                }
            }
        }
    });
    Some(watcher)
}

fn cli(args: &[String]) -> Option<i32> {
    let has = |f: &str| args.iter().any(|a| a.eq_ignore_ascii_case(f));
    let quiet = has("--quiet");
    let report = |title: &str, text: String| {
        println!("{text}");
        if !quiet {
            rfd::MessageDialog::new().set_title(title).set_description(&text).set_level(rfd::MessageLevel::Info).show();
        }
    };
    if has("--register") {
        match assoc::register() {
            Ok(()) => report("HasaraMd", "HasaraMd was added to \"Open with\" for Markdown files.".into()),
            Err(e) => report("HasaraMd", format!("Registration failed: {e}")),
        }
        return Some(0);
    }
    if has("--unregister") {
        match assoc::unregister() {
            Ok(()) => report("HasaraMd", "HasaraMd was removed from \"Open with\".".into()),
            Err(e) => report("HasaraMd", format!("Unregister failed: {e}")),
        }
        return Some(0);
    }
    if has("--render") {
        // Headless: HasaraMd --render in.md [out.html]
        let pos: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
        let Some(input) = pos.first() else {
            eprintln!("usage: HasaraMd --render <in.md> [out.html]");
            return Some(2);
        };
        let src = std::fs::read(input).map(|b| doc::decode(&b).text).unwrap_or_default();
        let html = render::render_markdown(&src, &render::RenderOptions::default());
        match pos.get(1) {
            Some(out) => {
                let _ = std::fs::write(out, html);
            }
            None => println!("{html}"),
        }
        return Some(0);
    }
    if has("--dump-hl-css") {
        // Maintainer tool: regenerate ui/hl.css.
        let Some(out) = args.iter().find(|a| !a.starts_with("--")) else { return Some(2) };
        return Some(std::fs::write(out, render::generate_highlight_css()).is_err() as i32);
    }
    if has("--dump-syntax-licenses") {
        // Maintainer tool: used by tools/installer/notices.mjs.
        let Some(out) = args.iter().find(|a| !a.starts_with("--")) else { return Some(2) };
        return Some(std::fs::write(out, two_face::acknowledgement::listing().to_md()).is_err() as i32);
    }
    if has("--bench") {
        // Timing breakdown: HasaraMd --bench <file.md>
        let pos: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
        let Some(input) = pos.first() else { return Some(2) };
        let src = std::fs::read(input).map(|b| doc::decode(&b).text).unwrap_or_default();
        let t = std::time::Instant::now();
        let _ = render::syntaxes();
        let load = t.elapsed();
        let t = std::time::Instant::now();
        let html = render::render_markdown(&src, &render::RenderOptions::default());
        let md = t.elapsed();
        let t = std::time::Instant::now();
        let again = render::render_markdown(&src, &render::RenderOptions::default());
        let md2 = t.elapsed();
        let t = std::time::Instant::now();
        let source = render::render_source(&src);
        let srch = t.elapsed();
        println!(
            "syntax load {load:?} | render {md:?} (again {md2:?}) | source highlight {srch:?} | html {} KB, source {} KB, same={}",
            html.len() / 1024,
            source.len() / 1024,
            html == again
        );
        return Some(0);
    }
    if has("--version") {
        println!("HasaraMd {VERSION}");
        return Some(0);
    }
    None
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = cli(&args) {
        std::process::exit(code);
    }
    let initial: Vec<PathBuf> = args.iter().filter(|a| !a.starts_with("--")).map(|a| absolute(Path::new(a))).collect();
    let new_window = args.iter().any(|a| a == "--new-window");
    if !new_window && single::forward(&initial) {
        return;
    }

    announce_running();
    let settings = Settings::load();
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    // Start reading and rendering right away, while the window and WebView2
    // are still being created.
    let boot = Arc::new(Mutex::new(Boot::default()));
    let jobs = {
        let p = Mutex::new(proxy.clone());
        let boot = boot.clone();
        worker::start(Arc::new(move |out: Output| {
            if let Output::Loaded(Loaded { key, reload: false, result: Ok(d), .. }) = &out {
                let mut b = boot.lock().unwrap();
                if !b.served && b.first.as_deref() == Some(key) {
                    b.first_doc = Some(d.message.clone());
                }
            }
            let _ = p.lock().unwrap().send_event(UserEvent::Worker(out));
        }))
    };
    let mut app = App {
        settings,
        open: Vec::new(),
        known: HashMap::new(),
        jobs,
        boot: boot.clone(),
        outbox: Vec::new(),
        ready: false,
        painted: false,
        dirty: false,
        quit: false,
        restoring: HashSet::new(),
        restore_failed: 0,
        keeps_session: !new_window,
        drafts: drafts::Drafts::new(settings::local_dir().join("drafts")),
        watcher: start_watcher(proxy.clone()),
        watched: HashMap::new(),
        fullscreen: false,
    };
    let restore = initial.is_empty() && !new_window && app.settings.restore_tabs && !app.settings.session.files.is_empty();
    {
        let mut b = boot.lock().unwrap();
        b.init = json!({
            "type": "init",
            "settings": app.settings,
            "version": VERSION,
            "registered": assoc::is_registered(),
            "sampleKey": SAMPLE_KEY,
            "restoring": restore,
            "drafts": app.drafts.orphans().iter().map(|(p, d)| json!({"id": p.display().to_string(), "name": d.name, "time": d.time})).collect::<Vec<_>>(),
        })
        .to_string();
        // A single file is the common "Open with" case; its content can go out
        // with the page itself.
        b.first = if restore { Some(app.settings.session.active.clone()) } else { initial.first().filter(|p| p.is_file()).map(|p| key_of(p)) };
    }
    if restore {
        app.restore_session();
    } else {
        app.open_paths(initial, None);
    }

    let token = {
        let p = proxy.clone();
        single::listen(move |paths| {
            let _ = p.send_event(UserEvent::OpenPaths(paths));
        })
    };

    let window = WindowBuilder::new()
        .with_title("HasaraMd")
        .with_inner_size(LogicalSize::new(app.settings.window_width, app.settings.window_height))
        .with_min_inner_size(LogicalSize::new(640.0, 420.0))
        .with_visible(false)
        .with_theme(match app.settings.mode.as_str() {
            "dark" => Some(Theme::Dark),
            "light" => Some(Theme::Light),
            _ => None,
        })
        .build(&event_loop)
        .expect("failed to create window");

    #[cfg(windows)]
    {
        use tao::platform::windows::{IconExtWindows, WindowExtWindows};
        // The exe's own icon, at the sizes used by the title bar and taskbar.
        let icon = |px: f64| {
            let px = (px * window.scale_factor()).round() as u32;
            Icon::from_resource(1, Some(tao::dpi::PhysicalSize::new(px, px))).ok()
        };
        window.set_window_icon(icon(16.0));
        window.set_taskbar_icon(icon(32.0));
    }
    cloak(&window, true);
    if app.settings.maximized {
        window.set_maximized(true);
    }
    window.set_visible(true);

    let data_dir = settings::local_dir().join("WebView2");
    let mut web_context = WebContext::new(Some(data_dir));

    let ipc_proxy = proxy.clone();
    let dd_proxy = proxy.clone();
    let dark = app.settings.mode == "dark" || (app.settings.mode == "system" && window.theme() == Theme::Dark);
    let bg = if dark { (28, 32, 38, 255) } else { (255, 255, 255, 255) };
    let builder = WebViewBuilder::new_with_web_context(&mut web_context);
    #[cfg(windows)]
    let builder = {
        use wry::WebViewBuilderExtWindows;
        // wry's defaults, plus: keep rendering while the window is cloaked.
        builder.with_additional_browser_args(
            "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion --disable-backgrounding-occluded-windows",
        )
    };
    let webview = builder
        .with_custom_protocol("hmd".into(), move |_id, req| protocol(req, &boot))
        .with_url("hmd://localhost/")
        .with_background_color(bg)
        .with_devtools(cfg!(debug_assertions))
        .with_ipc_handler(move |req: Request<String>| {
            let _ = ipc_proxy.send_event(UserEvent::Ipc(req.body().clone()));
        })
        .with_drag_drop_handler(move |ev| {
            let _ = match ev {
                DragDropEvent::Enter { paths, .. } => dd_proxy.send_event(UserEvent::DragEnter(paths)),
                DragDropEvent::Leave => dd_proxy.send_event(UserEvent::DragLeave),
                DragDropEvent::Drop { paths, .. } => dd_proxy.send_event(UserEvent::Drop(paths)),
                _ => Ok(()),
            };
            true
        })
        .with_navigation_handler(|url| {
            let lower = url.to_ascii_lowercase();
            if lower.starts_with("http://hmd.localhost") || lower.starts_with("https://hmd.localhost") || lower.starts_with("hmd://") || lower == "about:blank" {
                true
            } else {
                if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:") {
                    open_shell(&url);
                }
                false
            }
        })
        .with_new_window_req_handler(|url, _features| {
            let lower = url.to_ascii_lowercase();
            if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:") {
                if !lower.starts_with("http://hmd.localhost") {
                    open_shell(&url);
                }
            }
            wry::NewWindowResponse::Deny
        })
        .build(&window)
        .expect("failed to create WebView2 (is the WebView2 runtime installed?)");

    let started = Instant::now();
    let mut visible = false;
    event_loop.run(move |event, _, control_flow| {
        *control_flow = if visible { ControlFlow::Wait } else { ControlFlow::WaitUntil(started + SHOW_FALLBACK) };
        match event {
            Event::UserEvent(ev) => match ev {
                UserEvent::Ipc(body) => app.handle_ipc(&body, &webview, &window),
                UserEvent::OpenPaths(paths) => {
                    if window.is_minimized() {
                        window.set_minimized(false);
                    }
                    if visible {
                        window.set_focus();
                    }
                    app.open_paths(paths, None);
                }
                UserEvent::FileChanged(p) => app.file_changed(&p),
                UserEvent::DragEnter(paths) => {
                    let names: Vec<String> = paths.iter().take(6).map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).collect();
                    let usable = paths.iter().filter(|p| p.is_dir() || assoc::is_text_path(p)).count();
                    app.send(json!({"type": "drag", "state": "enter", "count": paths.len(), "usable": usable, "names": names}));
                }
                UserEvent::DragLeave => app.send(json!({"type": "drag", "state": "leave"})),
                UserEvent::Worker(Output::Loaded(l)) => app.loaded(l),
                UserEvent::Worker(Output::Ui(msg)) => app.outbox.push(msg),
                UserEvent::Drop(paths) => {
                    app.send(json!({"type": "drag", "state": "drop"}));
                    app.open_paths(paths, None);
                }
            },
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                if app.dirty {
                    app.send(json!({"type": "confirmClose"}));
                } else {
                    app.quit = true;
                }
            }
            _ => {}
        }
        app.flush(&webview);
        if !visible && (app.painted || started.elapsed() >= SHOW_FALLBACK) {
            visible = true;
            cloak(&window, false);
            window.set_focus();
            *control_flow = ControlFlow::Wait;
        }
        if app.quit {
            app.settings.maximized = window.is_maximized();
            if !app.settings.maximized && !app.fullscreen {
                let size = window.inner_size().to_logical::<f64>(window.scale_factor());
                app.settings.window_width = size.width;
                app.settings.window_height = size.height;
            }
            app.settings.save();
            app.drafts.close();
            if let Some(t) = &token {
                single::release(t);
            }
            *control_flow = ControlFlow::Exit;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_percent() {
        assert_eq!(percent_decode("my%20file.md"), "my file.md");
        assert_eq!(percent_decode("%E2%9C%93"), "\u{2713}");
        assert_eq!(percent_decode("100%"), "100%");
    }

    #[test]
    fn query_params() {
        assert_eq!(query_param("base=C%3A%5Cdocs&p=img%2Fa.png", "p").as_deref(), Some("img/a.png"));
        assert_eq!(query_param("base=C%3A%5Cdocs&p=x", "base").as_deref(), Some("C:\\docs"));
    }

    #[test]
    fn verbatim_prefix_removed() {
        let p = absolute(Path::new(r"\\?\C:\x\y.md"));
        assert_eq!(p.display().to_string(), r"C:\x\y.md");
    }

    #[test]
    fn protocol_serves_ui_and_blocks_non_media() {
        let req = Request::builder().uri("hmd://localhost/").body(Vec::new()).unwrap();
        assert_eq!(protocol(req, &Mutex::default()).status(), 200);
        let req = Request::builder().uri("hmd://localhost/app.js").body(Vec::new()).unwrap();
        assert_eq!(protocol(req, &Mutex::default()).status(), 200);
        let req = Request::builder().uri("hmd://localhost/file?p=C%3A%5CWindows%5Cwin.ini").body(Vec::new()).unwrap();
        assert_eq!(protocol(req, &Mutex::default()).status(), 403);
    }

    #[test]
    fn images_from_unknown_servers_are_refused() {
        assert_eq!(share_host(Path::new(r"\\Srv\share\a.png")).as_deref(), Some("srv"));
        assert_eq!(share_host(Path::new(r"\\?\UNC\Srv\share\a.png")).as_deref(), Some("srv"));
        assert_eq!(share_host(Path::new(r"C:\a.png")), None);
        for q in ["p=%5C%5Cevil.invalid%5Cs%5Ca.png", "base=%5C%5Cevil.invalid%5Cs&p=a.png", "base=C%3A%5Cx&p=%2F%2Fevil.invalid%2Fs%2Fa.png"] {
            let req = Request::builder().uri(format!("hmd://localhost/file?{q}")).body(Vec::new()).unwrap();
            assert_eq!(protocol(req, &Mutex::default()).status(), 403, "{q}");
        }
    }

    #[test]
    fn sample_renders() {
        let html = render::render_markdown(SAMPLE_MD, &render::RenderOptions::default());
        assert!(html.contains("<table>"));
        assert!(html.contains("code-block"));
        assert!(html.contains("<math"));
    }

    fn app() -> (App, mpsc::Receiver<Job>, PathBuf) {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("hmd-app-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Settings written by the code under test must not touch the real ones.
        unsafe { std::env::set_var("HASARAMD_DATA_DIR", std::env::temp_dir().join("hmd-app-data")) };
        let (jobs, rx) = mpsc::channel();
        let app = App {
            settings: Settings::default(),
            open: Vec::new(),
            known: HashMap::new(),
            jobs,
            boot: Arc::default(),
            outbox: Vec::new(),
            ready: false,
            painted: false,
            dirty: false,
            quit: false,
            restoring: HashSet::new(),
            restore_failed: 0,
            keeps_session: true,
            drafts: drafts::Drafts::new(dir.join("drafts")),
            watcher: None,
            watched: HashMap::new(),
            fullscreen: false,
        };
        (app, rx, dir)
    }

    fn sent(app: &App, kind: &str) -> bool {
        app.outbox.iter().any(|m| m.contains(&format!("\"type\":\"{kind}\"")))
    }

    #[test]
    fn saves_new_file_and_retargets_the_tab() {
        let (mut app, _rx, dir) = app();
        let f = dir.join("new.md");
        app.write_doc("untitled:1", &f, "# Hi\n", None);
        assert!(sent(&app, "saved"), "{:?}", app.outbox);
        assert_eq!(app.open, vec![key_of(&f)]);
        assert_eq!(doc::decode(&std::fs::read(&f).unwrap()).text.replace("\r\n", "\n"), "# Hi\n");
        // Save as from an existing file leaves the original alone.
        let g = dir.join("copy.md");
        app.write_doc(&key_of(&f), &g, "# Copy\n", None);
        assert_eq!(app.open, vec![key_of(&g)]);
        assert!(std::fs::read_to_string(&f).unwrap().starts_with("# Hi"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn conflicts_and_undecodable_files_are_not_overwritten() {
        let (mut app, _rx, dir) = app();
        let f = dir.join("a.md");
        std::fs::write(&f, "theirs\n").unwrap();
        let key = key_of(&f);
        app.write_doc(&key, &f, "mine\n", Some("stale"));
        assert!(sent(&app, "saveConflict"));
        assert_eq!(std::fs::read(&f).unwrap(), b"theirs\n");
        let base = format!("{:x}", doc::hash_text("theirs\n"));
        app.write_doc(&key, &f, "mine\n", Some(&base));
        assert_eq!(std::fs::read(&f).unwrap(), b"mine\n");
        std::fs::write(&f, b"caf\xE9").unwrap();
        app.write_doc(&key, &f, "x", None);
        assert_eq!(std::fs::read(&f).unwrap(), b"caf\xE9");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
