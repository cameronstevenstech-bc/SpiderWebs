// SpiderWebs visual (WYSIWYG) editor, built on Milkdown (ProseMirror + remark).
//
// Bundled by `npm run build` into app/ui/vendor/editor.js, which exposes
// `window.SWEditor`. The app keeps working in plain Markdown mode without it.
//
// What the editor allows is limited to what SpiderWebs publishes:
// CommonMark plus GFM tables, strikethrough and task lists, and [[wiki links]].

import { Editor, rootCtx, defaultValueCtx, editorViewCtx, serializerCtx, parserCtx, remarkStringifyOptionsCtx } from "@milkdown/kit/core";
import {
  commonmark, toggleStrongCommand, toggleEmphasisCommand, wrapInHeadingCommand,
  wrapInBulletListCommand, wrapInOrderedListCommand, wrapInBlockquoteCommand,
  toggleInlineCodeCommand, insertHrCommand, turnIntoTextCommand, createCodeBlockCommand,
} from "@milkdown/kit/preset/commonmark";
import { gfm, toggleStrikethroughCommand, insertTableCommand } from "@milkdown/kit/preset/gfm";
import { history, undoCommand, redoCommand } from "@milkdown/kit/plugin/history";
import { clipboard } from "@milkdown/kit/plugin/clipboard";
import { $nodeSchema, $remark, $prose, $inputRule, callCommand } from "@milkdown/kit/utils";
import { Plugin, PluginKey, TextSelection } from "@milkdown/kit/prose/state";
import { InputRule } from "@milkdown/kit/prose/inputrules";

// ---------- [[wiki links]] ----------

const WIKI = /\[\[([^\[\]\n]+?)\]\]/g;

// Set by create(): tells whether a link's page is written yet, so unwritten ones can look different.
let isWritten = () => true;

function splitWiki(inner) {
  const bar = inner.indexOf("|");
  const target = (bar >= 0 ? inner.slice(0, bar) : inner).trim();
  const label = bar >= 0 ? inner.slice(bar + 1).trim() : "";
  return { target, label };
}

// Turn "[[...]]" inside Markdown text into `wikiLink` nodes when a page is opened.
const remarkWiki = $remark("remarkWiki", () => () => (tree) => {
  const walk = (node) => {
    if (!node.children) return;
    // Code stays code: links inside it are not links (same rule as links.rs).
    if (node.type === "code" || node.type === "inlineCode") return;
    const out = [];
    for (const child of node.children) {
      if (child.type !== "text" || !child.value.includes("[[")) {
        walk(child);
        out.push(child);
        continue;
      }
      let last = 0;
      WIKI.lastIndex = 0;
      for (let m = WIKI.exec(child.value); m; m = WIKI.exec(child.value)) {
        const { target, label } = splitWiki(m[1]);
        if (!target) continue;
        if (m.index > last) out.push({ type: "text", value: child.value.slice(last, m.index) });
        out.push({ type: "wikiLink", target, label });
        last = m.index + m[0].length;
      }
      if (last < child.value.length) out.push({ type: "text", value: child.value.slice(last) });
    }
    node.children = out;
  };
  walk(tree);
});

const wikiSchema = $nodeSchema("wiki_link", () => ({
  group: "inline",
  inline: true,
  atom: true,
  selectable: true,
  attrs: { target: { default: "" }, label: { default: "" } },
  toDOM: (node) => [
    "span",
    { class: isWritten(node.attrs.target) ? "sw-wiki" : "sw-wiki sw-unwritten", "data-type": "wiki", "data-target": node.attrs.target, "data-label": node.attrs.label, title: `Link to page: ${node.attrs.target} (click for options, Ctrl+click to follow)` },
    node.attrs.label || node.attrs.target,
  ],
  parseDOM: [{
    tag: 'span[data-type="wiki"]',
    getAttrs: (dom) => ({ target: dom.dataset.target || "", label: dom.dataset.label || "" }),
  }],
  parseMarkdown: {
    match: (node) => node.type === "wikiLink",
    runner: (state, node, type) => state.addNode(type, { target: node.target, label: node.label }),
  },
  toMarkdown: {
    match: (node) => node.type.name === "wiki_link",
    // Written out as raw text so the Markdown writer doesn't escape the brackets.
    runner: (state, node) => {
      const { target, label } = node.attrs;
      state.addNode("html", undefined, label && label !== target ? `[[${target}|${label}]]` : `[[${target}]]`);
    },
  },
}));

// Typing "[[Page name]]" by hand turns it into a link as soon as the "]]" goes in.
const wikiInputRule = $inputRule((ctx) => new InputRule(/\[\[([^\[\]\n]+?)\]\]$/, (state, match, start, end) => {
  const { target, label } = splitWiki(match[1]);
  if (!target) return null;
  return state.tr.replaceWith(start, end, wikiSchema.type(ctx).create({ target, label }));
}));

// ---------- headings: SpiderWebs publishes h1 to h4 ----------

const headingCap = $prose(() => new Plugin({
  key: new PluginKey("sw-heading-cap"),
  appendTransaction(_trs, _old, state) {
    let tr = null;
    state.doc.descendants((node, pos) => {
      if (node.type.name === "heading" && node.attrs.level > 4) {
        tr = (tr || state.tr).setNodeMarkup(pos, undefined, { ...node.attrs, level: 4 });
      }
    });
    return tr;
  },
}));

// ---------- the "[[" suggestion box and key handling ----------

function textBeforeCursor(state) {
  const { $from, empty } = state.selection;
  if (!empty || !$from.parent.isTextblock) return null;
  // Atom nodes (wiki chips) count as one placeholder character.
  return { text: $from.parent.textBetween(0, $from.parentOffset, null, "￼"), pos: $from.pos };
}

function makeKeys(opts, findQuery, state) {
  return $prose(() => new Plugin({
    key: new PluginKey("sw-keys"),
    props: {
      handleKeyDown(view, event) {
        if (opts.onKey && opts.onKey(event)) return true;
        return false;
      },
    },
    view: () => ({
      update(view, prev) {
        if (opts.onChange && state.ready && state.suppress === 0 && !view.state.doc.eq(prev.doc)) {
          opts.onChange(state.serialize(view.state.doc));
        }
        if (opts.onWikiQuery) opts.onWikiQuery(findQuery(view.state));
      },
    }),
  }));
}

// ---------- public API ----------

const COMMANDS = {
  bold: [toggleStrongCommand], italic: [toggleEmphasisCommand], strike: [toggleStrikethroughCommand],
  code: [toggleInlineCodeCommand], h1: [wrapInHeadingCommand, 1], h2: [wrapInHeadingCommand, 2],
  h3: [wrapInHeadingCommand, 3], h4: [wrapInHeadingCommand, 4], text: [turnIntoTextCommand],
  list: [wrapInBulletListCommand], numbered: [wrapInOrderedListCommand], quote: [wrapInBlockquoteCommand],
  rule: [insertHrCommand], codeblock: [createCodeBlockCommand], table: [insertTableCommand, { row: 3, col: 3 }],
  undo: [undoCommand], redo: [redoCommand],
};

async function create(root, opts = {}) {
  if (opts.isWritten) isWritten = opts.isWritten;
  // suppress > 0 while setMarkdown replaces the document, so loading a page isn't an edit.
  const state = { suppress: 0, ready: false, serialize: null };

  const findQuery = (state) => {
    const t = textBeforeCursor(state);
    if (!t) return null;
    const m = /\[\[([^\[\]\n|￼]*)$/.exec(t.text);
    if (!m) return null;
    return { query: m[1], from: t.pos - m[0].length, to: t.pos };
  };

  const editor = await Editor.make()
    .config((ctx) => {
      ctx.set(rootCtx, root);
      ctx.set(defaultValueCtx, opts.markdown || "");
      // Write Markdown the way people usually type it: "-" bullets and "---" rules.
      ctx.update(remarkStringifyOptionsCtx, (o) => ({ ...o, bullet: "-", rule: "-" }));
    })
    .use(commonmark)
    .use(gfm)
    .use(history)
    .use(clipboard)
    .use([remarkWiki, wikiSchema, wikiInputRule, headingCap, makeKeys(opts, findQuery, state)].flat())
    .create();

  const view = () => editor.ctx.get(editorViewCtx);
  state.serialize = (doc) => editor.ctx.get(serializerCtx)(doc);
  state.ready = true;

  const api = {
    getMarkdown() {
      return editor.ctx.get(serializerCtx)(view().state.doc);
    },
    setMarkdown(markdown) {
      // Replace the whole document without adding to undo history or firing onChange.
      state.suppress++;
      try {
        const doc = editor.ctx.get(parserCtx)(markdown || "");
        const v = view();
        const tr = v.state.tr.replaceWith(0, v.state.doc.content.size, doc.content).setMeta("addToHistory", false);
        v.dispatch(tr.setSelection(TextSelection.atStart(tr.doc)));
      } finally {
        state.suppress--;
      }
    },
    // Markdown in, Markdown out, without touching the open page. Used for tests and the
    // "this page would be rewritten" check.
    roundTrip(markdown) {
      const doc = editor.ctx.get(parserCtx)(markdown || "");
      return editor.ctx.get(serializerCtx)(doc);
    },
    command(name) {
      const c = COMMANDS[name];
      if (!c) return false;
      const ok = editor.action(callCommand(c[0].key, c[1]));
      view().focus();
      return ok;
    },
    // Replace the "[[query" being typed with a link chip.
    insertWiki(target, range) {
      const v = view();
      const q = range || findQuery(v.state);
      const node = wikiSchema.type(editor.ctx).create({ target, label: "" });
      const { from, to } = q || { from: v.state.selection.from, to: v.state.selection.to };
      // Also swallow a "]]" right after the cursor, if the user typed one.
      const after = v.state.doc.textBetween(to, Math.min(to + 2, v.state.doc.content.size), "", "");
      const end = after === "]]" ? to + 2 : to;
      v.dispatch(v.state.tr.replaceWith(from, end, node).insertText(" "));
      v.focus();
    },
    // Type "[[" at the cursor to start a link.
    startWiki() {
      const v = view();
      v.dispatch(v.state.tr.insertText("[["));
      v.focus();
    },
    focus() { view().focus(); },
    hasFocus() { return view().hasFocus(); },
    destroy() { return editor.destroy(); },
  };
  return api;
}

window.SWEditor = { create, version: "1" };
