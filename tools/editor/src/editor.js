// HasaraMd editor: CodeMirror 6 configured for Markdown writing.
// Loaded on demand, only when a document is opened for editing.
import { EditorState, EditorSelection, RangeSetBuilder } from '@codemirror/state';
import { EditorView, keymap, lineNumbers, drawSelection, highlightActiveLine, highlightActiveLineGutter, highlightSpecialChars, dropCursor, placeholder, Decoration, ViewPlugin } from '@codemirror/view';
import { history, historyKeymap, defaultKeymap, indentWithTab, undo, redo, undoDepth, redoDepth } from '@codemirror/commands';
import { search, searchKeymap, openSearchPanel, highlightSelectionMatches } from '@codemirror/search';
import { HighlightStyle, syntaxHighlighting, indentUnit } from '@codemirror/language';
import { markdown, markdownLanguage, markdownKeymap } from '@codemirror/lang-markdown';
import { tags as t } from '@lezer/highlight';

// Same classes as the read-only Source view, so both look alike in every theme.
const style = HighlightStyle.define([
  { tag: t.heading, class: 'md-h' },
  { tag: t.strong, class: 'md-strong' },
  { tag: t.emphasis, class: 'md-em' },
  { tag: t.strikethrough, class: 'md-del' },
  { tag: t.link, class: 'md-link' },
  { tag: t.url, class: 'md-url' },
  { tag: t.monospace, class: 'md-icode' },
  { tag: t.quote, class: 'md-quote-text' },
  { tag: [t.processingInstruction, t.contentSeparator], class: 'md-mark' },
  { tag: [t.tagName, t.angleBracket, t.attributeName], class: 'md-html' },
  { tag: t.labelName, class: 'md-lang' },
]);

/* ---------------------------------------------------------------- commands */
/** Toggle an inline marker (**, *, ~~, `) around every selection. */
const wrap = (mark, hint) => (view) => {
  const n = mark.length;
  view.dispatch(view.state.changeByRange((r) => {
    const doc = view.state.doc;
    let { from, to } = r;
    if (from === to) { const w = view.state.wordAt(from); if (w) { from = w.from; to = w.to; } }
    // Keep surrounding spaces outside the markers; "** a**" is not bold.
    while (from < to && /\s/.test(doc.sliceString(from, from + 1))) from++;
    while (to > from && /\s/.test(doc.sliceString(to - 1, to))) to--;
    const text = doc.sliceString(from, to);
    const solo = mark !== '*' || (doc.sliceString(from - 2, from) !== '**' || doc.sliceString(from - 3, from) === '***');
    const outside = solo && from >= n && doc.sliceString(from - n, from) === mark && doc.sliceString(to, to + n) === mark;
    if (outside) {
      return { changes: [{ from: from - n, to: from }, { from: to, to: to + n }], range: EditorSelection.range(from - n, to - n) };
    }
    const inner = text.length > 2 * n && text.startsWith(mark) && text.endsWith(mark) && !(mark === '*' && text.startsWith('**') && !text.startsWith('***'));
    if (inner) {
      return { changes: { from, to, insert: text.slice(n, -n) }, range: EditorSelection.range(from, to - 2 * n) };
    }
    const body = text || hint;
    return { changes: { from, to, insert: mark + body + mark }, range: EditorSelection.range(from + n, from + n + body.length) };
  }), { userEvent: 'input.format', scrollIntoView: true });
  return true;
};

const selectedLines = (state) => {
  const lines = new Map();
  for (const r of state.selection.ranges) {
    for (let p = r.from; ;) {
      const l = state.doc.lineAt(p);
      if (!(l.number > state.doc.lineAt(r.from).number && l.from === r.to)) lines.set(l.number, l);
      if (l.to >= r.to) break;
      p = l.to + 1;
    }
  }
  return [...lines.values()];
};

const PREFIX = /^(\s*)(?:(?:[-*+]\s\[[ xX]\]\s)|(?:[-*+]\s)|(?:\d+[.)]\s))?/;

/** Toggle a list type on the selected lines. */
const list = (kind) => (view) => {
  const { state } = view;
  const lines = selectedLines(state);
  const filled = lines.filter((l) => l.text.trim() || lines.length === 1);
  const test = { bullet: /^\s*[-*+]\s(?!\[[ xX]\]\s)/, number: /^\s*\d+[.)]\s/, task: /^\s*[-*+]\s\[[ xX]\]\s/ }[kind];
  const off = filled.every((l) => test.test(l.text));
  let n = 0;
  const changes = filled.map((l) => {
    const m = l.text.match(PREFIX);
    const mark = off ? '' : kind === 'bullet' ? '- ' : kind === 'task' ? '- [ ] ' : `${++n}. `;
    return { from: l.from + m[1].length, to: l.from + m[0].length, insert: mark };
  });
  const set = state.changes(changes);
  view.dispatch({ changes: set, selection: state.selection.map(set, 1), userEvent: 'input.format', scrollIntoView: true });
  return true;
};

const quote = (view) => {
  const { state } = view;
  const lines = selectedLines(state);
  const off = lines.every((l) => /^\s*>/.test(l.text));
  const set = state.changes(lines.map((l) => (off ? { from: l.from, to: l.from + l.text.match(/^\s*>\s?/)[0].length } : { from: l.from, insert: '> ' })));
  view.dispatch({ changes: set, selection: state.selection.map(set, 1), userEvent: 'input.format', scrollIntoView: true });
  return true;
};

const heading = (level) => (view) => {
  const { state } = view;
  const lines = selectedLines(state);
  const mark = '#'.repeat(level) + ' ';
  const off = lines.every((l) => l.text.startsWith(mark));
  const set = state.changes(lines.map((l) => ({ from: l.from, to: l.from + l.text.match(/^(?:#{1,6}\s+)?/)[0].length, insert: off ? '' : mark })));
  view.dispatch({ changes: set, selection: state.selection.map(set, 1), userEvent: 'input.format', scrollIntoView: true });
  return true;
};

const link = (image) => (view) => {
  view.dispatch(view.state.changeByRange((r) => {
    const text = view.state.sliceDoc(r.from, r.to);
    const isUrl = /^(https?:\/\/|mailto:)\S+$/.test(text);
    const label = isUrl || !text ? (image ? 'description' : 'text') : text;
    const url = isUrl ? text : image ? 'image.png' : 'https://';
    const head = `${image ? '!' : ''}[${label}](`;
    const at = r.from + (isUrl || !text ? (image ? 2 : 1) : head.length);
    return { changes: { from: r.from, to: r.to, insert: `${head}${url})` }, range: EditorSelection.range(at, at + (isUrl || !text ? label.length : url.length)) };
  }), { userEvent: 'input.format', scrollIntoView: true });
  return true;
};

/** Insert a block on its own lines; `select` is the part to select afterwards. */
const block = (make) => (view) => {
  const { state } = view;
  const r = state.selection.main;
  const { text, select } = make(state.sliceDoc(r.from, r.to));
  const before = state.sliceDoc(Math.max(0, r.from - 2), r.from);
  const after = state.sliceDoc(r.to, r.to + 2);
  const pre = r.from === 0 || before.endsWith('\n\n') ? '' : before.endsWith('\n') ? '\n' : '\n\n';
  const post = after === '\n\n' ? '' : after.startsWith('\n') ? '\n' : r.to === state.doc.length ? '\n' : '\n\n';
  const at = r.from + pre.length + (select ? Math.max(0, text.indexOf(select)) : text.length + post.length);
  view.dispatch({ changes: { from: r.from, to: r.to, insert: pre + text + post }, selection: { anchor: at, head: at + select.length }, userEvent: 'input.format', scrollIntoView: true });
  return true;
};

const code = (view) => {
  const r = view.state.selection.main;
  const multi = view.state.doc.lineAt(r.from).number !== view.state.doc.lineAt(r.to).number;
  return multi ? codeBlock(view) : wrap('`', 'code')(view);
};
const codeBlock = block((s) => {
  const body = s.replace(/\n$/, '') || 'code';
  const fence = '`'.repeat(Math.max(3, ...(body.match(/`+/g) || []).map((x) => x.length + 1)));
  return { text: `${fence}text\n${body}\n${fence}`, select: s ? 'text' : 'code' };
});
const table = block(() => ({ text: '| Column 1 | Column 2 | Column 3 |\n|----------|----------|----------|\n| Cell     | Cell     | Cell     |\n| Cell     | Cell     | Cell     |', select: 'Column 1' }));
const rule = block(() => ({ text: '---', select: '' }));
const math = block((s) => ({ text: `$$\n${s || 'E = mc^2'}\n$$`, select: s || 'E = mc^2' }));

const commands = {
  undo, redo, find: openSearchPanel,
  bold: wrap('**', 'bold text'), italic: wrap('*', 'italic text'), strike: wrap('~~', 'text'), code,
  h1: heading(1), h2: heading(2), h3: heading(3),
  bullet: list('bullet'), number: list('number'), task: list('task'), quote,
  link: link(false), image: link(true), codeBlock, table, rule, math,
};

/* Lines that start with a right-to-left letter are laid out right to left. */
const rtlLine = Decoration.line({ attributes: { dir: 'rtl' } });
const directions = (view) => {
  const b = new RangeSetBuilder();
  for (const { from, to } of view.visibleRanges) {
    for (let p = from; p <= to;) {
      const l = view.state.doc.lineAt(p), m = l.text.match(/\p{L}/u);
      if (m && /[\u0590-\u08ff\ufb1d-\ufdff\ufe70-\ufefc]/.test(m[0])) b.add(l.from, l.from, rtlLine);
      p = l.to + 1;
    }
  }
  return b.finish();
};
const bidi = ViewPlugin.fromClass(class {
  constructor(view) { this.decorations = directions(view); }
  update(u) { if (u.docChanged || u.viewportChanged) this.decorations = directions(u.view); }
}, { decorations: (p) => p.decorations });

/* ---------------------------------------------------------------- editor */
function create(parent, hooks) {
  const extensions = [
    lineNumbers(), highlightActiveLineGutter(), highlightSpecialChars(), history(), drawSelection(), dropCursor(),
    EditorState.allowMultipleSelections.of(true), indentUnit.of('  '), EditorState.tabSize.of(4),
    highlightActiveLine(), highlightSelectionMatches(), EditorView.lineWrapping, EditorView.perLineTextDirection.of(true), bidi, placeholder('Start writing Markdown…'),
    markdown({ base: markdownLanguage, addKeymap: false }), syntaxHighlighting(style), search({ top: true }),
    keymap.of([
      { key: 'Mod-b', run: commands.bold }, { key: 'Mod-i', run: commands.italic }, { key: 'Mod-k', run: commands.link },
      { key: 'Mod-Shift-x', run: commands.strike }, { key: 'Mod-Shift-c', run: commands.code },
      { key: 'Mod-Alt-1', run: commands.h1 }, { key: 'Mod-Alt-2', run: commands.h2 }, { key: 'Mod-Alt-3', run: commands.h3 },
      { key: 'Mod-h', run: openSearchPanel },
      ...markdownKeymap, ...searchKeymap, ...historyKeymap,
      ...defaultKeymap.filter((k) => !['Mod-i', 'Mod-/'].includes(k.key)), indentWithTab,
    ]),
    EditorView.contentAttributes.of({ 'aria-label': 'Markdown editor', spellcheck: 'false' }),
    EditorView.updateListener.of((u) => {
      if (u.docChanged) hooks.onChange();
      if (u.docChanged || u.selectionSet) hooks.onSelect();
      if (u.geometryChanged) hooks.onGeometry?.();
    }),
  ];
  const newState = (text) => EditorState.create({ doc: text, extensions });
  const view = new EditorView({ state: newState(''), parent });
  view.scrollDOM.addEventListener('scroll', () => hooks.onScroll(), { passive: true });
  return {
    view, newState,
    run(name) { commands[name]?.(view); if (name !== 'find') view.focus(); },
    text: () => view.state.doc.toString(),
    replace(text) { view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: text } }); },
    status() {
      const h = view.state.selection.main, l = view.state.doc.lineAt(h.head);
      let selected = 0; for (const r of view.state.selection.ranges) selected += r.to - r.from;
      return { line: l.number, col: h.head - l.from + 1, selected, canUndo: undoDepth(view.state) > 0, canRedo: redoDepth(view.state) > 0 };
    },
    /** Fractional line number at the top of the viewport, and the reverse. */
    topLine() {
      const y = view.scrollDOM.scrollTop, b = view.lineBlockAtHeight(y);
      return view.state.doc.lineAt(b.from).number + (b.height ? Math.min(1, Math.max(0, (y - b.top) / b.height)) : 0);
    },
    scrollToLine(line, frac = 0) {
      const state = view.state;
      const n = Math.min(state.doc.lines, Math.max(1, line));
      const token = (this.target = {});
      const apply = () => { const b = view.lineBlockAt(state.doc.line(n).from); view.scrollDOM.scrollTop = b.top + b.height * frac; };
      apply();
      // Heights of lines that were never drawn are estimates; correct the
      // position once the target area has been measured.
      let passes = 3;
      const settle = () => requestAnimationFrame(() => {
        if (this.target !== token || view.state !== state || !passes--) return;
        const before = view.scrollDOM.scrollTop; apply();
        if (Math.abs(view.scrollDOM.scrollTop - before) > 1) settle();
      });
      settle();
    },
    goto(line) {
      const l = view.state.doc.line(Math.min(view.state.doc.lines, Math.max(1, line)));
      view.dispatch({ selection: { anchor: l.from }, effects: EditorView.scrollIntoView(l.from, { y: 'start', yMargin: 12 }) });
      view.focus();
    },
  };
}
window.MdEditor = { create };
