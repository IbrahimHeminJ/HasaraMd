# Changelog

## 2.1.0

**New**

- Mermaid diagrams, drawn right in the page. You can enlarge them, see their code, and export or print them. The diagram library is loaded only when a document needs it, so launching stays fast.
- Crash recovery. If the app or your PC goes down while you're editing, HasaraMd offers your unsaved changes the next time it starts. Your files are never changed without asking.
- Your tabs come back. Starting HasaraMd without choosing a file reopens the tabs from last time, at the same position. You can turn this off in Settings.
- Right-to-left text. Arabic, Hebrew and similar text is laid out right to left in the viewer and the editor.
- A setting that blocks images from the internet until you load them, so nobody can tell that you opened a file.

**Fixed**

- Find now matches text that crosses bold, links, line breaks and other formatting.
- Column alignment in tables (`:---:` and `---:`) is respected.
- Inline SVG images in documents keep their real size.

**Security**

- Images on network shares load only from servers you opened a document from.

## 2.0.0

First public release.
