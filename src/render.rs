//! Markdown -> HTML rendering.
//!
//! GitHub-flavoured Markdown (tables, task lists, strikethrough, autolinks,
//! footnotes, alerts) is parsed by comrak. The AST is then post-processed:
//! fenced code is highlighted with syntect (CSS classes, so every theme can
//! colour it), and `$...$`, `$$...$$`, `\(...\)`, `\[...\]` and ```` ```math ````
//! are turned into native MathML, the same way a chat answer renders math.

use comrak::nodes::NodeValue;
use comrak::{Arena, Options, format_html, parse_document};
use pulldown_latex::{Parser, RenderConfig, Storage, config::DisplayMode, push_mathml};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex, OnceLock};
use syntect::html::{ClassStyle, ClassedHTMLGenerator};
use syntect::parsing::{SyntaxReference, SyntaxSet};
use syntect::util::LinesWithEndings;

const CLASS_STYLE: ClassStyle = ClassStyle::SpacedPrefixed { prefix: "hl-" };

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderOptions {
    /// Render raw HTML embedded in the Markdown (sandboxed by the page CSP).
    /// When false, raw HTML is shown as text, exactly like a chat answer.
    pub raw_html: bool,
    /// Treat single newlines inside a paragraph as line breaks.
    pub soft_breaks: bool,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self { raw_html: true, soft_breaks: false }
    }
}

pub fn syntaxes() -> &'static SyntaxSet {
    static SET: OnceLock<SyntaxSet> = OnceLock::new();
    SET.get_or_init(two_face::syntax::extra_newlines)
}

/// Escape text for HTML content and attributes.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 16);
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

fn find_syntax(lang: &str) -> Option<&'static SyntaxReference> {
    let ss = syntaxes();
    let l = lang.trim().to_ascii_lowercase();
    if l.is_empty() {
        return None;
    }
    let alias = match l.as_str() {
        "shell" | "console" | "sh" | "zsh" | "bash" | "shellscript" | "terminal" => "bash",
        "ps" | "ps1" | "pwsh" | "powershell" => "ps1",
        "py" | "python3" | "py3" => "py",
        "js" | "javascript" | "node" | "mjs" | "cjs" => "js",
        "jsx" => "jsx",
        "ts" | "typescript" | "mts" | "cts" => "ts",
        "tsx" => "tsx",
        "rs" | "rust" => "rs",
        "c++" | "cpp" | "cxx" | "hpp" => "cpp",
        "c#" | "cs" | "csharp" => "cs",
        "golang" | "go" => "go",
        "yml" | "yaml" => "yaml",
        "jsonc" | "json5" | "json" => "json",
        "md" | "markdown" | "mdx" => "md",
        "html" | "htm" | "xhtml" | "svelte" | "vue" => "html",
        "kt" | "kotlin" => "kt",
        "dockerfile" | "docker" => "Dockerfile",
        "make" | "makefile" => "Makefile",
        "objc" | "objective-c" => "m",
        "bat" | "batch" | "cmd" => "bat",
        "tex" | "latex" => "tex",
        "diff" | "patch" => "diff",
        "ini" | "conf" | "cfg" => "ini",
        "toml" => "toml",
        other => other,
    };
    ss.find_syntax_by_token(alias)
        .or_else(|| ss.find_syntax_by_extension(alias))
        .or_else(|| ss.find_syntax_by_name(lang.trim()))
        .or_else(|| ss.find_syntax_by_token(&l))
}

/// Syntax-highlight `code` and return the inner HTML of a `<code>` element.
pub fn highlight(code: &str, lang: &str) -> String {
    let ss = syntaxes();
    let syntax = find_syntax(lang).unwrap_or_else(|| ss.find_syntax_plain_text());
    // Very large blocks: skip highlighting to stay snappy.
    if code.len() > 400_000 {
        return escape(code);
    }
    let mut generator = ClassedHTMLGenerator::new_with_class_style(syntax, ss, CLASS_STYLE);
    for line in LinesWithEndings::from(code) {
        if generator.parse_html_for_line_which_includes_newline(line).is_err() {
            return escape(code);
        }
    }
    generator.finalize()
}

/// Render LaTeX to MathML. On failure the source is shown as code.
pub fn math(tex: &str, display: bool) -> String {
    let storage = Storage::new();
    let parser = Parser::new(tex, &storage);
    let config = RenderConfig {
        display_mode: if display { DisplayMode::Block } else { DisplayMode::Inline },
        ..Default::default()
    };
    let mut out = String::new();
    match push_mathml(&mut out, parser, config) {
        Ok(()) if display => format!(
            "<div class=\"math-block\" data-tex=\"{}\">{}</div>",
            escape(tex.trim()),
            out
        ),
        Ok(()) => format!("<span class=\"math-inline\" data-tex=\"{}\">{}</span>", escape(tex), out),
        Err(_) => format!("<code class=\"math-error\">{}</code>", escape(tex)),
    }
}

/// A code block sent uncoloured; `id` matches its `data-hl` attribute.
#[derive(Clone, Debug)]
pub struct Pending {
    pub id: String,
    pub lang: String,
    pub code: String,
}

#[derive(Default)]
struct Cache {
    html: HashMap<u64, Arc<str>>,
    bytes: usize,
    /// Languages whose grammar has already been compiled.
    warm: HashSet<String>,
}

fn cache() -> &'static Mutex<Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

fn block_id(code: &str, lang: &str) -> u64 {
    let mut h = DefaultHasher::new();
    (lang, code).hash(&mut h);
    h.finish()
}

/// `highlight` with memoization, so reloads and live previews only pay for
/// the blocks that changed.
pub fn highlight_cached(code: &str, lang: &str) -> Arc<str> {
    let id = block_id(code, lang);
    if let Some(hit) = cache().lock().unwrap().html.get(&id) {
        return hit.clone();
    }
    let html: Arc<str> = highlight(code, lang).into();
    let mut c = cache().lock().unwrap();
    if c.bytes > 48 * 1024 * 1024 {
        c.html.clear();
        c.bytes = 0;
    }
    c.bytes += html.len();
    c.html.insert(id, html.clone());
    c.warm.insert(lang.to_ascii_lowercase());
    html
}

thread_local! {
    /// Some(list) while rendering in "fast" mode: cold blocks are queued here.
    static DEFERRED: RefCell<Option<Vec<Pending>>> = const { RefCell::new(None) };
}

/// Inner HTML for a `<code>` element plus an attribute marking deferred blocks.
fn code_html(code: &str, lang: &str) -> (String, String) {
    if find_syntax(lang).is_none() {
        return (escape(code), String::new());
    }
    let deferred = DEFERRED.with_borrow_mut(|d| {
        let list = d.as_mut()?;
        let id = block_id(code, lang);
        let c = cache().lock().unwrap();
        // Small blocks of a compiled language colour in well under 1 ms.
        if c.html.contains_key(&id) || (c.warm.contains(&lang.to_ascii_lowercase()) && code.len() < 1500 && list.len() < 40) {
            return None;
        }
        let id = format!("{id:x}");
        list.push(Pending { id: id.clone(), lang: lang.to_string(), code: code.to_string() });
        Some(id)
    });
    match deferred {
        Some(id) => (escape(code), format!(" data-hl=\"{id}\"")),
        None => (highlight_cached(code, lang).to_string(), String::new()),
    }
}

/// Render without waiting for syntax highlighting of new code blocks; those
/// are returned so the caller can colour them afterwards.
pub fn render_fast(src: &str, opts: &RenderOptions) -> (String, Vec<Pending>) {
    DEFERRED.set(Some(Vec::new()));
    let html = render_markdown(src, opts);
    (html, DEFERRED.take().unwrap_or_default())
}

const COPY_BUTTON: &str = "<button class=\"code-copy\" type=\"button\" title=\"Copy code\"><svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><rect x=\"9\" y=\"9\" width=\"12\" height=\"12\" rx=\"2\"/><path d=\"M5 15V5a2 2 0 0 1 2-2h10\"/></svg><span>Copy</span></button>";

fn code_block(code: &str, info: &str) -> String {
    let lang = info.split_whitespace().next().unwrap_or("");
    let label = if lang.is_empty() { "text" } else { lang };
    if lang.eq_ignore_ascii_case("mermaid") {
        // Drawn by the page (ui/mermaid.js); the source stays available.
        return format!(
            "<div class=\"code-block diagram\"><div class=\"code-head\"><span class=\"code-lang\">mermaid</span><span class=\"dg-tools\">\
<button class=\"dg-zoom\" type=\"button\">Enlarge</button><button class=\"dg-toggle\" type=\"button\">Code</button>{COPY_BUTTON}</span></div>\
<div class=\"dg-view\"></div><pre class=\"hl-code\"><code>{}</code></pre></div>\n",
            escape(code)
        );
    }
    let (body, attr) = code_html(code, lang);
    format!(
        "<div class=\"code-block\" data-lang=\"{l}\"><div class=\"code-head\"><span class=\"code-lang\">{l}</span>\
{COPY_BUTTON}</div>\
<pre class=\"hl-code\"><code{attr}>{body}</code></pre></div>\n",
        l = escape(label)
    )
}

fn front_matter(raw: &str) -> String {
    let body: Vec<&str> = raw
        .lines()
        .filter(|l| {
            let t = l.trim();
            t != "---" && t != "+++"
        })
        .collect();
    let (body, attr) = code_html(&body.join("\n"), "yaml");
    format!(
        "<details class=\"front-matter\"><summary>Front matter</summary><pre class=\"hl-code\"><code{attr}>{body}</code></pre></details>\n"
    )
}

fn options(opts: &RenderOptions) -> Options<'static> {
    let mut o = Options::default();
    let e = &mut o.extension;
    e.strikethrough = true;
    e.table = true;
    e.autolink = true;
    e.tasklist = true;
    e.footnotes = true;
    e.alerts = true;
    e.math_dollars = true;
    e.math_latex = true;
    e.math_code = true;
    e.front_matter_delimiter = Some("---".to_string());
    e.header_id_prefix = Some(String::new());
    o.parse.smart = false;
    o.parse.relaxed_tasklist_matching = true;
    o.render.r#unsafe = opts.raw_html;
    o.render.escape = !opts.raw_html;
    o.render.hardbreaks = opts.soft_breaks;
    o.render.tasklist_classes = true;
    o
}

/// Render a Markdown document to an HTML fragment.
pub fn render_markdown(src: &str, opts: &RenderOptions) -> String {
    let arena = Arena::new();
    let options = options(opts);
    let root = parse_document(&arena, src, &options);

    for node in root.descendants() {
        let replacement = {
            let data = node.data();
            match &data.value {
                NodeValue::Math(m) => Some(math(&m.literal, m.display_math)),
                NodeValue::MathBlock(b) => Some(math(&b.literal, true)),
                NodeValue::CodeBlock(cb) => {
                    let lang = cb.info.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
                    if cb.fenced && lang == "math" {
                        Some(math(&cb.literal, true))
                    } else {
                        Some(code_block(&cb.literal, &cb.info))
                    }
                }
                NodeValue::FrontMatter(fm) => Some(front_matter(fm)),
                _ => None,
            }
        };
        if let Some(html) = replacement {
            node.data_mut().value = NodeValue::Raw(html);
        }
    }

    let mut html = String::new();
    if format_html(root, &options, &mut html).is_err() {
        return format!("<pre>{}</pre>", escape(src));
    }
    html
}

/// Highlighted Markdown source for the Source / Split view.
///
/// A purpose-built, linear-time highlighter: syntect's Markdown grammar is
/// far too slow for large files (seconds for ~100 KB), this takes milliseconds.
pub fn render_source(src: &str) -> String {
    let mut out = String::with_capacity(src.len() * 2);
    let mut fence: Option<(char, usize)> = None;
    let mut front_matter = false;
    for (n, raw) in src.split('\n').enumerate() {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if n > 0 {
            out.push('\n');
        }
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        // Front matter at the very top.
        if n == 0 && line.trim_end() == "---" {
            front_matter = true;
            span(&mut out, "md-meta", line);
            continue;
        }
        if front_matter {
            if line.trim_end() == "---" || line.trim_end() == "..." {
                front_matter = false;
            }
            span(&mut out, "md-meta", line);
            continue;
        }
        // Fenced code.
        let fence_open = |t: &str| -> Option<(char, usize)> {
            let c = t.chars().next()?;
            if c != '`' && c != '~' {
                return None;
            }
            let count = t.chars().take_while(|x| *x == c).count();
            (count >= 3).then_some((c, count))
        };
        if let Some((c, count)) = fence {
            if indent < 4 && fence_open(trimmed).is_some_and(|(c2, n2)| c2 == c && n2 >= count) && trimmed.trim_start_matches(c).trim().is_empty() {
                fence = None;
                span(&mut out, "md-fence", line);
            } else {
                span(&mut out, "md-code", line);
            }
            continue;
        }
        if indent < 4 {
            if let Some(f) = fence_open(trimmed) {
                fence = Some(f);
                let marker_len = indent + f.1;
                span(&mut out, "md-fence", &line[..marker_len]);
                span(&mut out, "md-lang", &line[marker_len..]);
                continue;
            }
        }
        // Headings.
        let hashes = trimmed.chars().take_while(|c| *c == '#').count();
        if indent < 4 && (1..=6).contains(&hashes) && (trimmed.len() == hashes || trimmed[hashes..].starts_with([' ', '\t'])) {
            out.push_str("<span class=\"md-h\">");
            out.push_str(&escape(&line[..indent + hashes]));
            inline_md(&mut out, &line[indent + hashes..]);
            out.push_str("</span>");
            continue;
        }
        // Thematic break.
        let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
        if indent < 4 && compact.len() >= 3 && (compact.chars().all(|c| c == '-') || compact.chars().all(|c| c == '*') || compact.chars().all(|c| c == '_')) {
            span(&mut out, "md-hr", line);
            continue;
        }
        // Indented code.
        if indent >= 4 && !trimmed.is_empty() && !trimmed.starts_with(['-', '*', '+', '>', '|']) && !trimmed.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            span(&mut out, "md-code", line);
            continue;
        }
        // Block prefixes: blockquotes, list markers, task boxes.
        let mut rest = line;
        let mut prefix_end = 0;
        loop {
            let t = rest.trim_start();
            let ws = rest.len() - t.len();
            if t.starts_with('>') {
                out.push_str(&escape(&rest[..ws]));
                span(&mut out, "md-quote", ">");
                rest = &t[1..];
                prefix_end += ws + 1;
                continue;
            }
            break;
        }
        let _ = prefix_end;
        let t = rest.trim_start();
        let ws = rest.len() - t.len();
        let bullet = t.starts_with(['-', '*', '+']) && t[1..].starts_with([' ', '\t']);
        let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
        let ordered = digits > 0 && digits <= 9 && t[digits..].starts_with(['.', ')']) && t[digits + 1..].starts_with([' ', '\t']);
        if bullet || ordered {
            let mlen = if bullet { 1 } else { digits + 1 };
            out.push_str(&escape(&rest[..ws]));
            span(&mut out, "md-list", &t[..mlen]);
            let mut after = &t[mlen..];
            let a = after.trim_start();
            if a.starts_with("[ ]") || a.starts_with("[x]") || a.starts_with("[X]") {
                out.push_str(&escape(&after[..after.len() - a.len()]));
                span(&mut out, "md-task", &a[..3]);
                after = &a[3..];
            }
            inline_md(&mut out, after);
            continue;
        }
        // Tables: colour the pipes.
        if t.starts_with('|') {
            out.push_str(&escape(&rest[..ws]));
            let is_delim = t.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\t'));
            if is_delim {
                span(&mut out, "md-table", t);
            } else {
                for (i, cell) in t.split('|').enumerate() {
                    if i > 0 {
                        span(&mut out, "md-table", "|");
                    }
                    inline_md(&mut out, cell);
                }
            }
            continue;
        }
        inline_md(&mut out, rest);
    }
    out
}

fn span(out: &mut String, class: &str, text: &str) {
    if text.is_empty() {
        return;
    }
    out.push_str("<span class=\"");
    out.push_str(class);
    out.push_str("\">");
    out.push_str(&escape(text));
    out.push_str("</span>");
}

/// Inline Markdown: code spans, emphasis, links, autolinks, HTML tags, math.
fn inline_md(out: &mut String, s: &str) {
    let b = s.as_bytes();
    let mut i = 0;
    let mut plain = 0;
    let flush = |out: &mut String, from: usize, to: usize| {
        if to > from {
            out.push_str(&escape(&s[from..to]));
        }
    };
    let find = |from: usize, pat: &str| s[from..].find(pat).map(|p| p + from);
    while i < b.len() {
        let c = b[i];
        let mut matched: Option<(usize, &str)> = None;
        match c {
            b'\\' if i + 1 < b.len() => {
                let next = s[i + 1..].chars().next().map(char::len_utf8).unwrap_or(1);
                matched = Some((i + 1 + next, "md-esc"));
            }
            b'`' => {
                let ticks = b[i..].iter().take_while(|x| **x == b'`').count();
                let fence = &s[i..i + ticks];
                if let Some(end) = find(i + ticks, fence) {
                    matched = Some((end + ticks, "md-icode"));
                }
            }
            b'*' | b'_' => {
                let run = b[i..].iter().take_while(|x| **x == c).count().min(3);
                let delim = &s[i..i + run];
                let opens = b.get(i + run).is_some_and(|n| !n.is_ascii_whitespace());
                let word_char_before = i > 0 && b[i - 1].is_ascii_alphanumeric();
                if opens && !(c == b'_' && word_char_before) {
                    if let Some(end) = find(i + run, delim).filter(|e| *e > i + run && !b[e - 1].is_ascii_whitespace()) {
                        matched = Some((end + run, if run >= 2 { "md-strong" } else { "md-em" }));
                    }
                }
            }
            b'~' if b.get(i + 1) == Some(&b'~') => {
                if let Some(end) = find(i + 2, "~~") {
                    matched = Some((end + 2, "md-del"));
                }
            }
            b'$' => {
                let dbl = b.get(i + 1) == Some(&b'$');
                let d = if dbl { "$$" } else { "$" };
                if b.get(i + d.len()).is_some_and(|n| !n.is_ascii_whitespace()) {
                    if let Some(end) = find(i + d.len(), d) {
                        matched = Some((end + d.len(), "md-math"));
                    }
                }
            }
            b'!' | b'[' => {
                let start = if c == b'!' { i + 1 } else { i };
                if b.get(start) == Some(&b'[') {
                    if let Some(close) = find(start + 1, "]") {
                        if b.get(close + 1) == Some(&b'(') {
                            if let Some(paren) = find(close + 2, ")") {
                                flush(out, plain, i);
                                span(out, "md-link", &s[i..=close]);
                                span(out, "md-url", &s[close + 1..=paren]);
                                i = paren + 1;
                                plain = i;
                                continue;
                            }
                        } else if b.get(close + 1) == Some(&b':') && i == 0 {
                            flush(out, plain, i);
                            span(out, "md-link", &s[i..=close]);
                            span(out, "md-url", &s[close + 1..]);
                            return;
                        } else if close > start + 1 {
                            matched = Some((close + 1, "md-link"));
                        }
                    }
                }
            }
            b'<' => {
                if let Some(end) = find(i + 1, ">") {
                    let inner = &s[i + 1..end];
                    let first = inner.chars().next().unwrap_or(' ');
                    if !inner.is_empty() && !inner.contains('<') && (first.is_ascii_alphabetic() || first == '/' || first == '!') {
                        matched = Some((end + 1, if inner.contains("://") || inner.contains('@') { "md-url" } else { "md-html" }));
                    }
                }
            }
            b'h' if s[i..].starts_with("http://") || s[i..].starts_with("https://") => {
                let end = s[i..].find(|ch: char| ch.is_whitespace() || ch == ')' || ch == '>').map(|p| p + i).unwrap_or(s.len());
                matched = Some((end, "md-url"));
            }
            _ => {}
        }
        if let Some((end, class)) = matched {
            flush(out, plain, i);
            span(out, class, &s[i..end]);
            i = end;
            plain = i;
        } else {
            i += s[i..].chars().next().map(char::len_utf8).unwrap_or(1);
        }
    }
    flush(out, plain, b.len());
}

/// Stylesheet for highlighted code (light + dark palettes). Generated ahead of
/// time by `--dump-hl-css` so startup does not have to parse colour themes.
pub const HIGHLIGHT_CSS: &str = include_str!("../ui/hl.css");

pub fn generate_highlight_css() -> String {
    let ts = syntect::highlighting::ThemeSet::load_defaults();
    let css = |name: &str| syntect::html::css_for_theme_with_class_style(&ts.themes[name], CLASS_STYLE).unwrap_or_default();
    // CSS nesting keeps each palette scoped without rewriting selectors.
    format!(
        "/* generated by syntect */\n:root:not([data-dark]) {{\n{}\n}}\n:root[data-dark] {{\n{}\n}}\n",
        css("InspiredGitHub"),
        css("base16-ocean.dark")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(s: &str) -> String {
        render_markdown(s, &RenderOptions::default())
    }

    #[test]
    fn headings_get_ids() {
        let h = r("# Hello World\n\n## Second *part*\n");
        assert!(h.contains("hello-world"), "{h}");
        assert!(h.contains("second-part"), "{h}");
    }

    #[test]
    fn gfm_table_tasks_strike() {
        let h = r("| a | b |\n|:--|--:|\n| 1 | 2 |\n\n- [x] done\n- [ ] todo\n\n~~gone~~ https://example.com\n");
        assert!(h.contains("<table>"), "{h}");
        assert!(h.contains("align=\"right\"") || h.contains("text-align: right"), "{h}");
        assert!(h.contains("type=\"checkbox\""), "{h}");
        assert!(h.contains("<del>gone</del>"), "{h}");
        assert!(h.contains("<a href=\"https://example.com\""), "{h}");
    }

    #[test]
    fn code_is_highlighted_with_header() {
        let h = r("```rust\nfn main() { let x = 1; }\n```\n");
        assert!(h.contains("class=\"code-block\""), "{h}");
        assert!(h.contains("code-lang\">rust<"), "{h}");
        assert!(h.contains("hl-"), "{h}");
        assert!(h.contains("fn"), "{h}");
    }

    #[test]
    fn mermaid_becomes_a_diagram_with_escaped_source() {
        let h = r("```mermaid\ngraph TD; A-->B[<b>x</b>]\n```\n");
        assert!(h.contains("class=\"code-block diagram\"") && h.contains("A--&gt;B[&lt;b&gt;x"), "{h}");
        assert!(!h.contains("data-hl"));
    }

    #[test]
    fn unknown_language_still_renders() {
        let h = r("```nosuchlang\n<tag> & stuff\n```\n");
        assert!(h.contains("&lt;tag&gt; &amp; stuff"), "{h}");
    }

    #[test]
    fn math_inline_and_display() {
        let h = r("Euler: $e^{i\\pi} + 1 = 0$\n\n$$\\int_0^1 x^2\\,dx = \\frac{1}{3}$$\n\n\\(a+b\\) and \\[c^2\\]\n\n```math\nx = \\sqrt{2}\n```\n");
        assert!(h.contains("math-inline"), "{h}");
        assert!(h.contains("math-block"), "{h}");
        assert!(h.matches("<math").count() >= 5, "{h}");
        assert!(h.contains("<msqrt") || h.contains("msqrt"), "{h}");
    }

    #[test]
    fn alerts_and_footnotes() {
        let h = r("> [!NOTE]\n> Useful info.\n\nText[^1].\n\n[^1]: The note.\n");
        assert!(h.contains("markdown-alert"), "{h}");
        assert!(h.contains("footnote"), "{h}");
    }

    #[test]
    fn front_matter_is_folded() {
        let h = r("---\ntitle: Hi\n---\n# Body\n");
        assert!(h.contains("front-matter"), "{h}");
        assert!(!h.contains("<hr"), "{h}");
    }

    #[test]
    fn raw_html_modes() {
        let on = render_markdown("<b>bold</b>\n", &RenderOptions { raw_html: true, soft_breaks: false });
        assert!(on.contains("<b>bold</b>"), "{on}");
        let off = render_markdown("<b>bold</b>\n", &RenderOptions { raw_html: false, soft_breaks: false });
        assert!(off.contains("&lt;b&gt;"), "{off}");
    }

    #[test]
    fn soft_breaks_option() {
        let h = render_markdown("a\nb\n", &RenderOptions { raw_html: true, soft_breaks: true });
        assert!(h.contains("<br"), "{h}");
    }

    #[test]
    fn fast_render_defers_then_uses_cache() {
        let md = "```lua\nlocal zz_unique = 1\n```\n";
        let (html, pending) = render_fast(md, &RenderOptions::default());
        assert_eq!(pending.len(), 1);
        assert!(html.contains(&format!("data-hl=\"{}\"", pending[0].id)) && html.contains("local zz_unique = 1"), "{html}");
        let colored = highlight_cached(&pending[0].code, &pending[0].lang);
        assert!(colored.contains("hl-"));
        let (html, pending) = render_fast(md, &RenderOptions::default());
        assert!(pending.is_empty() && html.contains(colored.as_ref()) && !html.contains("data-hl"));
        assert_eq!(html, render_markdown(md, &RenderOptions::default()));
    }

    #[test]
    fn bundled_highlight_css_is_current() {
        // Order of rules is stable per theme; compare as sets of lines.
        let lines = |s: &str| s.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect::<HashSet<_>>();
        assert_eq!(lines(HIGHLIGHT_CSS), lines(&generate_highlight_css()), "run --dump-hl-css ui/hl.css");
    }

    #[test]
    fn source_highlighter_marks_structure() {
        let src = "---\ntitle: x\n---\n# Title **b**\n- [x] task with `code`\n> quote [link](http://a.b)\n```rust\nlet a = 1;\n```\n| a | b |\n|---|---|\n<b>hi</b> $x^2$ ~~d~~ \\* not em\n";
        let h = render_source(src);
        for class in ["md-meta", "md-h", "md-strong", "md-list", "md-task", "md-icode", "md-quote", "md-link", "md-url", "md-fence", "md-lang", "md-code", "md-table", "md-html", "md-math", "md-del", "md-esc"] {
            assert!(h.contains(class), "missing {class} in {h}");
        }
        // Line count must be preserved for the gutter.
        assert_eq!(h.matches('\n').count(), src.matches('\n').count());
        // Never panics on odd input or multi-byte text.
        let _ = render_source("é*[<$\\\n**ü** [x](y\n```\nunclosed");
    }

    #[test]
    fn css_has_both_palettes() {
        let css = HIGHLIGHT_CSS;
        assert!(css.contains(":root[data-dark]"));
        assert!(css.contains(".hl-"));
    }
}
