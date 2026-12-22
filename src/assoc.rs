//! Windows "Open with" integration (per-user, no admin rights needed).
//!
//! Registers a ProgID, adds it to each Markdown extension's OpenWithProgids,
//! registers the exe under Applications\ and exposes Capabilities so the app
//! shows up in Settings > Apps > Default apps.

pub const PROG_ID: &str = "HasaraMd.Markdown";
pub const EXTENSIONS: &[&str] = &[".md", ".markdown", ".mdown", ".mkd", ".mkdn", ".mdwn", ".mdtxt", ".mdx"];
const CAPS: &str = r"Software\HasaraSoft\HasaraMd\Capabilities";

#[cfg(windows)]
mod imp {
    use super::*;
    use std::io;
    use winreg::RegKey;
    use winreg::enums::*;

    fn exe() -> io::Result<(String, String)> {
        let p = std::env::current_exe()?;
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "HasaraMd.exe".into());
        Ok((p.display().to_string(), name))
    }

    fn notify_shell() {
        use windows_sys::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as _, SHCNF_IDLIST, std::ptr::null(), std::ptr::null()) };
    }

    pub fn register() -> io::Result<()> {
        let (exe, exe_name) = exe()?;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let open_cmd = format!("\"{exe}\" \"%1\"");
        let icon = format!("\"{exe}\",0");

        let (prog, _) = hkcu.create_subkey(format!(r"Software\Classes\{PROG_ID}"))?;
        prog.set_value("", &"Markdown Document")?;
        prog.set_value("FriendlyTypeName", &"Markdown Document")?;
        let (di, _) = prog.create_subkey("DefaultIcon")?;
        di.set_value("", &icon)?;
        let (cmd, _) = prog.create_subkey(r"shell\open\command")?;
        cmd.set_value("", &open_cmd)?;
        let (open, _) = prog.create_subkey(r"shell\open")?;
        open.set_value("FriendlyAppName", &"HasaraMd")?;

        let (app, _) = hkcu.create_subkey(format!(r"Software\Classes\Applications\{exe_name}"))?;
        app.set_value("FriendlyAppName", &"HasaraMd")?;
        let (acmd, _) = app.create_subkey(r"shell\open\command")?;
        acmd.set_value("", &open_cmd)?;
        let (adi, _) = app.create_subkey("DefaultIcon")?;
        adi.set_value("", &icon)?;
        let (types, _) = app.create_subkey("SupportedTypes")?;

        let (caps, _) = hkcu.create_subkey(CAPS)?;
        caps.set_value("ApplicationName", &"HasaraMd")?;
        caps.set_value("ApplicationDescription", &"Fast Markdown viewer and editor")?;
        caps.set_value("ApplicationIcon", &icon)?;
        let (fa, _) = caps.create_subkey("FileAssociations")?;

        for ext in EXTENSIONS {
            let (owp, _) = hkcu.create_subkey(format!(r"Software\Classes\{ext}\OpenWithProgids"))?;
            owp.set_value(PROG_ID, &"")?;
            types.set_value(*ext, &"")?;
            fa.set_value(*ext, &PROG_ID)?;
        }
        let (ra, _) = hkcu.create_subkey(r"Software\RegisteredApplications")?;
        ra.set_value("HasaraMd", &CAPS)?;
        notify_shell();
        Ok(())
    }

    pub fn unregister() -> io::Result<()> {
        let (_, exe_name) = exe()?;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let _ = hkcu.delete_subkey_all(format!(r"Software\Classes\{PROG_ID}"));
        let _ = hkcu.delete_subkey_all(format!(r"Software\Classes\Applications\{exe_name}"));
        let _ = hkcu.delete_subkey_all(r"Software\HasaraSoft\HasaraMd");
        for ext in EXTENSIONS {
            if let Ok(k) = hkcu.open_subkey_with_flags(format!(r"Software\Classes\{ext}\OpenWithProgids"), KEY_ALL_ACCESS) {
                let _ = k.delete_value(PROG_ID);
            }
        }
        if let Ok(k) = hkcu.open_subkey_with_flags(r"Software\RegisteredApplications", KEY_ALL_ACCESS) {
            let _ = k.delete_value("HasaraMd");
        }
        notify_shell();
        Ok(())
    }

    pub fn is_registered() -> bool {
        let Ok((exe, _)) = exe() else { return false };
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        hkcu.open_subkey(format!(r"Software\Classes\{PROG_ID}\shell\open\command"))
            .and_then(|k| k.get_value::<String, _>(""))
            .map(|v| v.to_ascii_lowercase().contains(&exe.to_ascii_lowercase()))
            .unwrap_or(false)
    }
}

#[cfg(not(windows))]
mod imp {
    use std::io;
    pub fn register() -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "only supported on Windows"))
    }
    pub fn unregister() -> io::Result<()> {
        register()
    }
    pub fn is_registered() -> bool {
        false
    }
}

pub use imp::{is_registered, register, unregister};

pub fn is_markdown_path(p: &std::path::Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| {
            let e = format!(".{}", e.to_ascii_lowercase());
            EXTENSIONS.contains(&e.as_str())
        })
        .unwrap_or(false)
}

/// Text files that are fine to open as Markdown too.
pub fn is_text_path(p: &std::path::Path) -> bool {
    is_markdown_path(p)
        || p.extension()
            .and_then(|e| e.to_str())
            .map(|e| matches!(e.to_ascii_lowercase().as_str(), "txt" | "text" | "rst" | "log" | "readme"))
            .unwrap_or(false)
        || p.file_name()
            .and_then(|n| n.to_str())
            .map(|n| matches!(n.to_ascii_uppercase().as_str(), "README" | "LICENSE" | "CHANGELOG" | "CONTRIBUTING" | "AUTHORS"))
            .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn markdown_detection() {
        assert!(is_markdown_path(Path::new("a/README.MD")));
        assert!(is_markdown_path(Path::new("x.markdown")));
        assert!(!is_markdown_path(Path::new("x.exe")));
        assert!(is_text_path(Path::new("notes.txt")));
        assert!(is_text_path(Path::new("LICENSE")));
        assert!(!is_text_path(Path::new("image.png")));
    }
}
