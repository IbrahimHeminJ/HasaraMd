---
title: Welcome to HasaraMd
author: HasaraSoft
tags: [markdown, viewer, rust]
---

# Welcome to HasaraMd

HasaraMd renders Markdown the way a modern chat assistant does: clean typography, **bold** and *italic* text, `inline code`, ~~strikethrough~~, [links](https://github.com), and much more. Press <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>L</kbd> to switch between **light** and **dark**.

> [!TIP]
> Drag any `.md` file onto this window, or right-click one in Explorer and choose **Open with › HasaraMd**.

## Text formatting

You can combine styles: ***bold italic***, **bold with `code`**, and *italic with a [link](#tables)*. Autolinks work too: https://www.rust-lang.org. Footnotes are supported as well[^1].

Line one of a paragraph
continues on the same line (soft break), unless you enable *Line breaks as new lines* in Settings.

---

## Lists

1. Install HasaraMd
2. Open a Markdown file
   - from the **Open** button
   - by dragging it onto the window
   - with **Open with** in Explorer
3. Enjoy reading

- Unordered item
  - Nested item
    - Deeper item

### Task list

- [x] GitHub-flavoured Markdown
- [x] Syntax highlighting
- [x] LaTeX math
- [ ] Write more docs

## Tables

| Mode   | What it is for                    | Shortcut     | Editable |
|:-------|:----------------------------------|:------------:|---------:|
| Reader | Distraction-free reading          |    Ctrl+1    |       No |
| Split  | Source next to the rendered page  |    Ctrl+2    |       No |
| Source | Highlighted Markdown source       |    Ctrl+3    |       No |
| Editor | Writing, with a live preview      | Ctrl+Shift+E |  **Yes** |

> [!NOTE]
> This feature tour is read-only. To try the editor, open one of your files and press **Edit**, or create a new one with <kbd>Ctrl</kbd> + <kbd>N</kbd>.

## Code blocks

```rust
use std::collections::HashMap;

/// Count words in a document.
fn word_count(text: &str) -> HashMap<&str, usize> {
    let mut counts = HashMap::new();
    for word in text.split_whitespace() {
        *counts.entry(word).or_insert(0) += 1;
    }
    counts
}
```

```python
def fibonacci(n: int) -> list[int]:
    """Return the first n Fibonacci numbers."""
    a, b = 0, 1
    out = []
    for _ in range(n):
        out.append(a)
        a, b = b, a + b
    return out
```

```typescript
interface Doc { path: string; words: number }
const longest = (docs: Doc[]) => docs.reduce((a, b) => (a.words > b.words ? a : b));
```

```json
{ "mode": "dark", "fontSize": 16, "zoom": 1.1 }
```

```bash
HasaraMd.exe --register   # add to "Open with"
HasaraMd.exe README.md
```

## Diagrams

Mermaid diagrams are drawn right in the page. Point at one to enlarge it or see its code.

```mermaid
flowchart LR
    A[Open a file] --> B{Just reading?}
    B -- Yes --> C[Reader]
    B -- No --> D[Press Edit]
    D --> E[Live preview]
    E --> F[(Save)]
```

## Math

Inline math such as $E = mc^2$ or \(a^2 + b^2 = c^2\) sits in the text, and display math gets its own line:

$$
\int_{-\infty}^{\infty} e^{-x^2}\,dx = \sqrt{\pi}
$$

\[
\sum_{n=1}^{\infty} \frac{1}{n^2} = \frac{\pi^2}{6}
\]

```math
\mathbf{A} = \begin{pmatrix} 1 & 2 \\ 3 & 4 \end{pmatrix}, \quad \det(\mathbf{A}) = -2
```

## Quotes and alerts

> Simplicity is prerequisite for reliability.
>
> — Edsger W. Dijkstra

> [!NOTE]
> Notes highlight information users should know.

> [!IMPORTANT]
> Crucial information necessary for users to succeed.

> [!WARNING]
> Critical content demanding immediate attention.

> [!CAUTION]
> Negative potential consequences of an action.

## Details

<details>
<summary>Click to expand</summary>

Hidden content, rendered as Markdown with **formatting**.

</details>

[^1]: Footnotes appear at the bottom of the document, with a link back.
