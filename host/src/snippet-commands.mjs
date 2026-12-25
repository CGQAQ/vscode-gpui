// Commands that let the user choose a snippet: insert it, put it around the
// selection or start a file with it.
import { Range } from 'vs/editor/common/core/range.js';
import { SnippetSource } from 'vs/workbench/contrib/snippets/browser/snippetsFile.js';
import { SnippetParser, Variable } from 'vs/editor/contrib/snippet/browser/snippetParser.js';
import { languageName } from './modes.mjs';
import { withFields } from './snippet-fields.mjs';

export const INSERT = 'editor.action.insertSnippet';
export const SURROUND = 'editor.action.surroundWithSnippet';
export const FILL = 'workbench.action.populateFileFromSnippet';

const selected = new Set(['TM_SELECTED_TEXT', 'SELECTION']);

/** Whether a snippet keeps the selected text. */
export function surrounds({ body }) {
  if (![...selected].some(name => body.includes(name))) return false;
  let found = false;
  new SnippetParser().parse(body).walk(marker => {
    found ||= marker instanceof Variable && selected.has(marker.name);
    return !found;
  });
  return found;
}

/** The range of a whole text. */
export function whole(text) {
  const lines = text.split(/\r\n|\r|\n/);
  return new Range(1, 1, lines.length, lines.at(-1).length + 1);
}

function groupOf({ kind, source }) {
  if (kind === SnippetSource.User) return 'User Snippets';
  return kind === SnippetSource.Workspace ? 'Workspace Snippets' : source;
}

// A file with a snippet gets the text as it is written, as in Code OSS.
const fieldsOf = snippet => snippet && (snippet.code ?? snippet.body);
const empty = s => s.positionLineNumber === s.selectionStartLineNumber && s.positionColumn === s.selectionStartColumn;

export function createSnippetCommands({
  docs, languages, focused, selections, sameSelections, snippetFiles, request, send, editEditor, setLanguage,
}) {
  // The editor in front, and whether it is still as it was. Never apply an
  // old choice to a newer selection, even if the text is the same.
  function target() {
    const { path, editor } = focused();
    const doc = docs.get(path);
    if (!doc) return;
    const { version, text, languageId } = doc, before = selections(doc);
    const current = () => {
      const now = focused(), next = docs.get(now.path);
      return now.editor === editor && now.path === path && next?.version === version && next.text === text
        && next.languageId === languageId && sameSelections(before, selections(next));
    };
    return { path, editor, version, text, languageId, readonly: doc.readonly, before, current };
  }

  async function choose(title, snippets, group = groupOf) {
    const items = snippets.map((snippet, handle) => ({
      handle, label: snippet.prefix || snippet.name, description: snippet.prefix ? snippet.name : undefined,
      detail: (snippet.description || snippet.body).replace(/\s+/g, ' '), group: group(snippet) || undefined,
    }));
    const { ok, value } = await request({
      type: 'pick', title, placeholder: 'Select a snippet', items, options: { matchDetail: true },
    });
    return ok && Number.isInteger(value) ? snippets[value] : undefined;
  }

  function replace({ editor, version, before }, template) {
    // Range normalizes reversed selections.
    return editEditor(editor, version, before.map(s => ({
      reversed: s.positionLineNumber < s.selectionStartLineNumber ||
        (s.positionLineNumber === s.selectionStartLineNumber && s.positionColumn < s.selectionStartColumn),
      range: new Range(s.selectionStartLineNumber, s.selectionStartColumn, s.positionLineNumber, s.positionColumn), template,
    })));
  }

  async function insert(options) {
    const at = target();
    if (!at) return;
    let template = options?.snippet;
    if (typeof template === 'string') {
      template = withFields(template);
    } else {
      const language = typeof options?.langId === 'string' ? options.langId : at.languageId;
      const snippets = await snippetFiles(language, at.path);
      if (!at.current()) return;
      if (typeof options?.name === 'string') {
        template = fieldsOf(snippets.find(item => item.name === options.name));
      } else {
        if (!snippets.length) return send({ type: 'message', level: 'info', text: 'No snippets available for ' + language + '.' });
        template = fieldsOf(await choose('Insert Snippet', snippets));
      }
    }
    if (typeof template === 'string' && at.current()) return replace(at, template);
  }

  async function surround() {
    const at = target();
    if (!at || at.readonly || at.before.every(empty)) return;
    const snippets = (await snippetFiles(at.languageId, at.path)).filter(surrounds);
    if (!snippets.length || !at.current()) return;
    const snippet = await choose('Surround with Snippet', snippets);
    if (snippet && at.current()) return replace(at, fieldsOf(snippet));
  }

  async function fill() {
    const at = target();
    if (!at || at.readonly) return;
    const templates = await snippetFiles.templates(at.path);
    if (!templates.length || !at.current()) return;
    const snippet = await choose('Fill File with Snippet', templates, ({ language }) => language && languageName(language));
    if (!snippet || !at.current()) return;
    // First, because a snippet can use the comments of its language. One for
    // all languages leaves the file as it is.
    if (languages.has(snippet.language)) await setLanguage(at.path, snippet.language);
    const { version, text } = docs.get(at.path) ?? {};
    if (version !== at.version || text !== at.text) return;
    return editEditor(at.editor, version, [{ range: whole(text), template: snippet.body }]);
  }

  return new Map([[INSERT, insert], ['editor.action.showSnippets', insert], [SURROUND, surround], [FILL, fill]]);
}
