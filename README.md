<div align="center">

<img src="assets/HasaraMd.svg" width="128" height="128" alt="HasaraMd icon">

# HasaraMd

**A fast, good-looking Markdown viewer for Windows, with a full editor when you need one.**

[![Licence: MIT](https://img.shields.io/badge/licence-MIT-2f7bf5)](LICENSE)
![Windows 10 and 11](https://img.shields.io/badge/Windows-10%20%7C%2011-2f7bf5)
![Written in Rust](https://img.shields.io/badge/written%20in-Rust-2f7bf5)

[**Download**](../../releases/latest) · [Features](#features) · [Shortcuts](#keyboard-shortcuts) · [Roadmap](#roadmap) · [Build from source](#build-from-source)

</div>

![A Markdown file open in HasaraMd, with its outline on the left](docs/screenshots/viewer-light.png)

Double-click a `.md` file and read it, properly rendered. Files open read-only, so you can't change one by accident. When you do want to write, press **Edit** and you get a real editor with a live preview.

## Features

**Reading**

- GitHub-flavoured Markdown: tables, task lists, footnotes, alerts and front matter
- Syntax highlighting for more than 190 languages, with copy buttons
- LaTeX math and [Mermaid](https://mermaid.js.org) diagrams
- Right-to-left text, such as Arabic and Hebrew
- Tabs, a clickable outline, a file list for the current folder, find and zoom
- Reader, Split and Source views, in light or dark
- Live reload when a file changes on disk
- Your tabs reopen where you left off
- Optional blocking of images from the internet
- Export to a single HTML file, print, or save as PDF

**Editing**

- Formatting toolbar and a live preview that scrolls with your text
- Undo and redo, find and replace, and lists that continue as you type
- Saving keeps the file's encoding and line endings
- Asks before you lose unsaved work, or overwrite a file another program changed
- Recovers unsaved changes after a crash or power cut

**Windows integration**

- Drag and drop files or whole folders
- "Open with" in Explorer; more files open as tabs in the same window
- Works offline, and installs without admin rights

![The HasaraMd editor in dark mode, with Markdown on the left and the live preview on the right](docs/screenshots/editor-dark.png)

## Install

1. Download `HasaraMd-<version>-setup.exe` from the [latest release](../../releases/latest).
2. Run it. It installs for your user only.

You need 64-bit Windows 10 (version 1809 or later) or Windows 11, and the Microsoft Edge WebView2 Runtime. Windows 11 includes the runtime; on Windows 10, setup tells you if it's missing.

> [!NOTE]
> The installer isn't code-signed yet, so Windows SmartScreen may show a warning. To continue, choose **More info › Run anyway**.

To open `.md` files with a double-click, right-click one and choose **Open with › Choose another app › HasaraMd › Always**.

To uninstall, go to **Settings › Apps › Installed apps**. You're asked whether to delete your settings too.

## Keyboard shortcuts

| Action | Keys |
|---|---|
| Open a file / a folder | <kbd>Ctrl</kbd>+<kbd>O</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>O</kbd> |
| New file | <kbd>Ctrl</kbd>+<kbd>N</kbd> |
| Start or finish editing | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>E</kbd> |
| Save / Save as | <kbd>Ctrl</kbd>+<kbd>S</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>S</kbd> |
| Find (and replace, in the editor) | <kbd>Ctrl</kbd>+<kbd>F</kbd> |
| Reader / Split / Source | <kbd>Ctrl</kbd>+<kbd>1</kbd> / <kbd>2</kbd> / <kbd>3</kbd> |
| Light or dark | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>L</kbd> |
| Next tab / close tab | <kbd>Ctrl</kbd>+<kbd>Tab</kbd> / <kbd>Ctrl</kbd>+<kbd>W</kbd> |

<details>
<summary>More shortcuts</summary>

| Action | Keys |
|---|---|
| Bold / italic / link (editor) | <kbd>Ctrl</kbd>+<kbd>B</kbd> / <kbd>Ctrl</kbd>+<kbd>I</kbd> / <kbd>Ctrl</kbd>+<kbd>K</kbd> |
| Heading 1 / 2 / 3 (editor) | <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>1</kbd> / <kbd>2</kbd> / <kbd>3</kbd> |
| Show or hide the live preview (editor) | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> |
| Show or hide the sidebar (viewer) | <kbd>Ctrl</kbd>+<kbd>B</kbd> |
| Zoom in / out / reset | <kbd>Ctrl</kbd>+<kbd>+</kbd> / <kbd>−</kbd> / <kbd>0</kbd>, or <kbd>Ctrl</kbd>+mouse wheel |
| Export as HTML / print | <kbd>Ctrl</kbd>+<kbd>E</kbd> / <kbd>Ctrl</kbd>+<kbd>P</kbd> |
| Reload / full screen | <kbd>F5</kbd> / <kbd>F11</kbd> |

</details>

<details>
<summary>Command line</summary>

```text
HasaraMd.exe [files or folders]     open them
  --new-window                      use a separate window
  --render in.md [out.html]         convert to HTML without opening a window
  --register, --unregister          add to or remove from "Open with"
```

Set the `HASARAMD_DATA_DIR` environment variable to keep all app data in a folder of your choice. To install silently, run setup with `/VERYSILENT /SUPPRESSMSGBOXES`.

</details>

## Build from source

You need [Rust](https://rustup.rs). The installer and the end-to-end tests also need [Node.js](https://nodejs.org) 22 or later. Visual Studio isn't required.

```powershell
./build.ps1               # dist\HasaraMd.exe
./build.ps1 -Installer    # also dist\HasaraMd-<version>-setup.exe
./build.ps1 -Test         # unit tests

# End-to-end tests on the real app; build first
node tests/e2e/viewer.mjs
node tests/e2e/editor.mjs
node tests/e2e/session.mjs
```

<details>
<summary>How the project is laid out</summary>

| Path | What's there |
|---|---|
| `src/main.rs` | Window, opening and saving, command line |
| `src/worker.rs` | Background loading and rendering |
| `src/render.rs` | Markdown to HTML, code highlighting, math |
| `src/doc.rs` | Encodings, line endings, safe saving |
| `src/drafts.rs` | Crash recovery |
| `ui/` | The interface and the built-in feature tour |
| `tools/editor/` | Source of the editor bundle, `ui/editor.js` |
| `tools/mermaid/` | Source of the diagram bundle, `ui/mermaid.js` |
| `tools/installer/` | The setup program |
| `tools/dlltool-shim/` | Lets the project build without Visual Studio |

- **Editor and diagram bundles:** after changing `tools/editor/src` or `tools/mermaid/src`, run `npm install && npm run build` in that folder.
- **Icon:** after changing the SVGs in `assets/`, run `node tools/make-icon.mjs`, then build again.
- **Version number:** set it in `Cargo.toml` and `build.rs`.

</details>

## Roadmap

**2.0.1**

- [x] Right-to-left text
- [x] Find text across bold, links and other formatting
- [x] Setting to block images from the internet

**2.1**

- [x] Mermaid diagrams
- [x] Crash recovery for unsaved changes
- [x] Reopen the tabs from last time

**Later**

- [ ] Notice when a new version is available
- [ ] Search across all files in a folder
- [ ] Paste images into the editor
- [ ] Spell check
- [ ] Tick task checkboxes in the preview
- [ ] Emoji codes, wiki links, definition lists, superscript and subscript
- [ ] Reorder tabs by dragging
- [ ] Interface in more languages
- [ ] Better keyboard and screen reader support
- [ ] Code signing and automated builds

See the [changelog](CHANGELOG.md) for what each version brought. Have a wish? [Open an issue](../../issues).

## Good to know

- Files that aren't UTF-8 or UTF-16 can be viewed but not edited, because saving could damage them.
- Embedded videos and other web pages are blocked for safety.
- Dropping a folder opens the Markdown files at its top level, up to 40.
- While you edit, unsaved text is also kept in `%LOCALAPPDATA%\HasaraMd\drafts`, and deleted once you save or discard it.

## Contributing

Bug reports, ideas and pull requests are welcome. For a rendering problem, please include a small piece of Markdown that shows it. Before you open a pull request, run the tests above.

## Credits

Created by **HasaraSoft**, and designed and built together with [**Claude**](https://claude.com/claude-code), Anthropic's AI assistant, which wrote most of the code.

HasaraMd stands on excellent open-source work:
[comrak](https://github.com/kivikakk/comrak) (Markdown),
[syntect](https://github.com/trishume/syntect) and [two-face](https://github.com/CosmicHorrorDev/two-face) (highlighting),
[pulldown-latex](https://github.com/carloskiki/pulldown-latex) (math),
[wry](https://github.com/tauri-apps/wry) and [tao](https://github.com/tauri-apps/tao) (window and WebView),
[CodeMirror](https://codemirror.net) (editor),
[Mermaid](https://mermaid.js.org) (diagrams) and
[Inno Setup](https://jrsoftware.org/isinfo.php) (installer).

## Licence

[MIT](LICENSE) © 2026 HasaraSoft. The installed app includes the licences of all bundled libraries in `THIRD-PARTY-NOTICES.txt`.
