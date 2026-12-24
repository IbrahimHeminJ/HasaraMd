//! Persistent user settings (JSON in the user's config folder).

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

pub const MAX_RECENT: usize = 20;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct RecentItem {
    pub path: String,
    pub opened: u64,
}

/// The open tabs, in order.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Session {
    pub files: Vec<SessionFile>,
    pub active: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct SessionFile {
    pub path: String,
    pub scroll: f64,
}

pub const MAX_SESSION: usize = 30;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// "light", "dark" or "system".
    pub mode: String,
    pub font_size: f64,
    pub zoom: f64,
    /// "normal", "wide" or "full".
    pub content_width: String,
    /// "reader", "split" or "source".
    pub view_mode: String,
    pub raw_html: bool,
    pub soft_breaks: bool,
    pub animations: bool,
    /// Show the live preview next to the editor.
    pub editor_preview: bool,
    pub sidebar_open: bool,
    pub sidebar_tab: String,
    pub live_reload: bool,
    /// Keep images from the internet and network shares from loading.
    pub block_remote: bool,
    /// Reopen `session` when the app starts without a file.
    pub restore_tabs: bool,
    pub session: Session,
    pub recent: Vec<RecentItem>,
    pub window_width: f64,
    pub window_height: f64,
    pub maximized: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: "light".into(),
            font_size: 16.0,
            zoom: 1.0,
            content_width: "normal".into(),
            view_mode: "reader".into(),
            raw_html: true,
            soft_breaks: false,
            animations: true,
            editor_preview: true,
            sidebar_open: true,
            sidebar_tab: "outline".into(),
            live_reload: true,
            block_remote: false,
            restore_tabs: true,
            session: Session::default(),
            recent: Vec::new(),
            window_width: 1280.0,
            window_height: 820.0,
            maximized: false,
        }
    }
}

/// `HASARAMD_DATA_DIR` redirects all app data (used for testing and portable setups).
fn data_override() -> Option<PathBuf> {
    std::env::var_os("HASARAMD_DATA_DIR").filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// Local (non-roaming) data: the WebView2 profile.
pub fn local_dir() -> PathBuf {
    data_override().unwrap_or_else(|| dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join("HasaraMd"))
}

pub fn app_dir() -> PathBuf {
    if let Some(d) = data_override() {
        return d;
    }
    dirs::config_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("HasaraMd")
}

fn file() -> PathBuf {
    app_dir().join("settings.json")
}

impl Settings {
    pub fn load() -> Self {
        fs::read_to_string(file())
            .ok()
            .and_then(|s| serde_json::from_str::<Settings>(&s).ok())
            .unwrap_or_default()
            .sanitized()
    }

    pub fn save(&self) {
        let _ = fs::create_dir_all(app_dir());
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let tmp = file().with_extension("json.tmp");
            if fs::write(&tmp, s).is_ok() {
                let _ = fs::rename(&tmp, file());
            }
        }
    }

    pub fn sanitized(mut self) -> Self {
        if !matches!(self.mode.as_str(), "light" | "dark" | "system") {
            self.mode = "light".into();
        }
        if !matches!(self.content_width.as_str(), "normal" | "wide" | "full") {
            self.content_width = "normal".into();
        }
        if !matches!(self.view_mode.as_str(), "reader" | "split" | "source") {
            self.view_mode = "reader".into();
        }
        self.font_size = self.font_size.clamp(11.0, 28.0);
        self.zoom = self.zoom.clamp(0.5, 3.0);
        self.window_width = self.window_width.clamp(640.0, 10000.0);
        self.window_height = self.window_height.clamp(420.0, 10000.0);
        self.recent.truncate(MAX_RECENT);
        self.session.files.truncate(MAX_SESSION);
        self
    }

    pub fn push_recent(&mut self, path: &str, now: u64) {
        self.recent.retain(|r| !r.path.eq_ignore_ascii_case(path));
        self.recent.insert(0, RecentItem { path: path.to_string(), opened: now });
        self.recent.truncate(MAX_RECENT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_dedupes_case_insensitively_and_caps() {
        let mut s = Settings::default();
        for i in 0..30 {
            s.push_recent(&format!("C:\\f{i}.md"), i);
        }
        s.push_recent("c:\\F29.md", 99);
        assert_eq!(s.recent.len(), MAX_RECENT);
        assert_eq!(s.recent[0].opened, 99);
        assert_eq!(s.recent.iter().filter(|r| r.path.eq_ignore_ascii_case("c:\\f29.md")).count(), 1);
    }

    #[test]
    fn sanitizes_bad_values() {
        let s: Settings = serde_json::from_str(r#"{"theme":"aero","mode":"nope","zoom":99,"fontSize":2}"#).unwrap();
        let s = s.sanitized();
        assert_eq!(s.mode, "light");
        assert_eq!(s.zoom, 3.0);
        assert_eq!(s.font_size, 11.0);
        assert!(s.animations);
    }
}
