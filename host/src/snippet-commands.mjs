// Commands that let the user choose a snippet: insert it, put it around the
// selection or start a file with it.
import { Range } from 'vs/editor/common/core/range.js';
import { SnippetSource } from 'vs/workbench/contrib/snippets/browser/snippetsFile.js';
import { SnippetParser, Variable } from 'vs/editor/contrib/snippet/browser/snippetParser.js';
import { languageName } from './modes.mjs';
import { withFields } from './snippet-fields.mjs';
import { say } from './words.mjs';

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
  if (kind === SnippetSource.User) return say('User Snippets');
  return kind === SnippetSource.Workspace ? say('Workspace Snippets') : source;
}

// A file with a snippet gets the text as it is written, as in Code OSS.
const fieldsOf = snippet => snippet && (snippet.code ?? snippet.body);
const kindOf = ({ kind = SnippetSource.Extension }) => kind;
const empty = s => s.positionLineNumber === s.selectionStartLineNumber && s.positionColumn === s.selectionStartColumn;

export function createSnippetCommands({
  docs, languages, focused, selections, sameSelections, snippetFiles, open, send, editEditor, setLanguage, hidden,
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

  // The rows, below the names of their groups. Those of extensions can have
  // a button that decides about suggestions.
  function rowsOf(snippets, group, buttons) {
    let last;
    return snippets.flatMap((snippet, handle) => {
      const { name, prefix, description, body, hidden } = snippet, label = group(snippet) || undefined;
      const isFirst = label !== last;
      last = label;
      return [...isFirst ? [{ type: 'separator', label }] : [], {
        handle, label: prefix || name,
        description: [prefix && name, hidden && say('(hidden from IntelliSense)')].filter(Boolean).join(' ') || undefined,
        detail: (description || body).replace(/\s+/g, ' '),
        buttons: buttons && kindOf(snippet) === SnippetSource.Extension
          ? [hidden ? { handle: 0, tooltip: say('Show in IntelliSense'), iconPathDto: { id: 'eye' } }
            : { handle: 0, tooltip: say('Hide from IntelliSense'), iconPathDto: { id: 'eye-closed' } }] : undefined,
      }];
    });
  }

  function choose(title, snippets, { group = groupOf, path } = {}) {
    const items = () => rowsOf(snippets, group, !!path);
    return new Promise(resolve => {
      const finish = snippet => { if (list.close()) resolve(snippet); };
      const list = open({
        type: 'quickPick', title, placeholder: say('Select a snippet'), items: items(),
        matchOnDescription: true, matchOnDetail: true, keepScrollPosition: true,
      }, {
        $onDidHide: () => finish(),
        $onDidAccept() {
          const { activeItems: [active], selectedItems: [chosen = active] } = list.state;
          if (chosen !== undefined) finish(snippets[chosen]);
        },
        // Each prefix of a snippet has a row.
        $onDidTriggerItemButton(_, item) {
          const { id, hidden: was } = snippets[item];
          for (const snippet of snippets) if (snippet.id === id) snippet.hidden = !was;
          snippetFiles.hide(id, !was);
          list.set({ items: items() });
          hidden(path);
        },
      });
    });
  }

  /** In the order of their sources, with those that were used last first. */
  const chooseAny = (title, snippets, path) => choose(title, snippets.sort((a, b) => kindOf(a) - kindOf(b)), { path });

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
    let template = options?.snippet, chosen;
    if (typeof template === 'string') {
      template = withFields(template);
    } else {
      const language = typeof options?.langId === 'string' ? options.langId : at.languageId;
      const byName = typeof options?.name === 'string';
      const snippets = await snippetFiles(language, at.path, { all: !byName });
      if (!at.current()) return;
      if (byName) {
        chosen = snippets.find(item => item.name === options.name);
      } else {
        if (!snippets.length) return send({ type: 'message', level: 'info', text: 'No snippets available for ' + language + '.' });
        chosen = await chooseAny(say('Insert Snippet'), snippets, at.path);
      }
      template = fieldsOf(chosen);
    }
    if (typeof template !== 'string' || !at.current()) return;
    if (await replace(at, template) && chosen) snippetFiles.use(chosen.id);
  }

  async function surround() {
    const at = target();
    if (!at || at.readonly || at.before.every(empty)) return;
    const snippets = (await snippetFiles(at.languageId, at.path, { all: true })).filter(surrounds);
    if (!snippets.length || !at.current()) return;
    const snippet = await chooseAny('Surround with Snippet', snippets, at.path);
    if (!snippet || !at.current()) return;
    if (await replace(at, fieldsOf(snippet))) snippetFiles.use(snippet.id);
  }

  async function fill() {
    const at = target();
    if (!at || at.readonly) return;
    const templates = await snippetFiles.templates(at.path);
    if (!templates.length || !at.current()) return;
    const snippet = await choose(say('Fill File with Snippet'), templates,
      { group: ({ language }) => language && languageName(language) });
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
