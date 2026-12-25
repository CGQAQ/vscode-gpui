// A notebook can be in several editors. Each has a selection, a place and a
// look of its own. The first one has the id of the notebook, the others have
// that id with a number.
import { SerializableObjectWithBuffers as Envelope } from 'vs/workbench/services/extensions/common/proxyIdentifier.js';
import { REPL } from './repl.mjs';

const own = ['selections', 'viewport', 'looks', 'column'];

/** The notebook of an editor. */
export const bookOf = (books, id) => books.get(String(id).split(':', 1)[0]);

function add(book, id, selections) {
  const editor = { id, selections, looks: new Map() };
  book.editors.set(id, editor);
  return editor;
}

/** Give a notebook its first editor. What belongs to an editor is also in the
 * notebook, which has it from the editor that had the keyboard last. */
export function firstEditor(book, selections) {
  book.editors = new Map();
  book.front = add(book, book.id, selections);
  for (const name of own) {
    Object.defineProperty(book, name, { get: () => book.front[name], set(value) { book.front[name] = value; } });
  }
}

/** What extensions learn about the editors of a notebook. */
export function describeEditors({ uri, viewType, repl, cells, editors }, wanted = [...editors.values()]) {
  return wanted.map(({ id, selections, viewport, column }) => ({ id, documentUri: uri, viewType: repl ? REPL : viewType, selections,
    visibleRanges: [viewport ?? { start: 0, end: cells.length }], viewColumn: column }));
}

export function createNotebookEditors({ api, books, selection, statusChanged, activated }) {
  let active;
  let current;
  let visible = new Set();
  const gone = new Set();
  const find = id => bookOf(books, id)?.editors.get(id);
  const shown = book => [...book.editors.values()].filter(({ id }) => visible.has(id));

  /** The active editor is the front one of its notebook. */
  async function focus(book, editors = new Set(book ? [book.front.id] : [])) {
    const change = {};
    if (active !== book) {
      const left = active;
      active = book;
      activated(book, left);
    }
    if (current !== book?.front.id) {
      current = book?.front.id;
      change.newActiveEditor = current ?? null;
    }
    if (visible.size !== editors.size || [...editors].some(id => !visible.has(id))) {
      visible = editors;
      change.visibleEditors = [...editors];
    }
    if (gone.size) change.removedEditors = [...gone];
    gone.clear();
    if (Object.keys(change).length) await api.$acceptDocumentAndEditorsDelta(new Envelope(change));
    if (change.visibleEditors) statusChanged();
  }

  return {
    find, focus, shown,
    active: () => active,
    /** An editor that a message names, or the one in front. */
    named: (book, id) => book.editors.get(id) ?? book.front,
    /** Keep the notebook without its editors on the screen for a moment. */
    async hide(book) {
      const was = [active, visible];
      await focus(active === book ? undefined : active, new Set([...visible].filter(id => !book.editors.has(id))));
      return () => focus(...was);
    },
    /** The workbench opened one more. */
    async opened(book, { view, selections }) {
      if (typeof view !== 'string' || bookOf(books, view) !== book || book.editors.has(view)) return;
      const ranges = selection(book, selections);
      const editor = add(book, view, ranges.length ? ranges : [{ start: 0, end: Math.min(1, book.cells.length) }]);
      await api.$acceptDocumentAndEditorsDelta(new Envelope({ addedEditors: describeEditors(book, [editor]) }));
    },
    /** One closed while others stay. Extensions learn it with the new tabs. */
    left(book, id) {
      if (book.editors.size < 2 || !book.editors.delete(id)) return;
      gone.add(id);
      for (const { pages } of book.renderers.values()) pages.delete(id);
      if (book.front.id === id) book.front = shown(book)[0] ?? book.editors.values().next().value;
    },
    /** Every selected tab of a group can show a notebook. The one in the
     * focused group alone is active. Hidden ones have a column too. */
    async sync({ tabs, groups, active: selected }, accept) {
      const editor = index => {
        const { notebookId, view = notebookId } = tabs[index] ?? {};
        const book = books.get(notebookId);
        return book && (book.editors.get(view) ?? book.front);
      };
      const columns = Object.create(null);
      const next = new Set();
      const layout = groups ?? [{ active: selected, indices: tabs.map((_, i) => i) }];
      for (const [column, group] of layout.entries()) {
        const shown = editor(group.active);
        if (shown) next.add(shown.id);
        for (const index of group.indices) {
          const found = editor(index);
          if (found && column !== found.column) columns[found.id] = found.column = column;
        }
      }
      if (Object.keys(columns).length) await accept(columns);
      const front = editor(selected), book = front && bookOf(books, front.id);
      if (book) book.front = front;
      await focus(book, next);
    },
  };
}
