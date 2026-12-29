// The view with the variables that the kernel of a notebook has. It shows the
// notebook in front, or the last one that was there.
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { variablePageSize } from 'vs/workbench/contrib/notebook/common/notebookKernelService.js';
import { say } from './words.mjs';

const delay = 100;
const maxRows = 10_000, maxIndexed = 1_000_000;
// How long one value can be, and all of them. The rest of them are cut to a line.
const maxValue = 100_000, maxValues = 8_000_000, short = 1000;
const expands = ({ hasNamedChildren, indexedChildrenCount }) => !!hasNamedChildren || indexedChildrenCount > 0;
const keyOf = (above, name, count) => [above, name + (count ? '\0' + count : '')].filter(Boolean).join('\u0001');

/** Rows that stand for parts of a long list. */
export function parts({ indexedChildrenCount: count, indexStart: first = 0 }) {
  const size = Math.floor(Math.max(count / variablePageSize, variablePageSize));
  const end = first + Math.min(count, maxIndexed);
  const found = [];
  for (let start = first; start < end; start += size) {
    const next = Math.min(start + size, end);
    found.push({ name: `[${start}..${next - 1}]`, value: '', indexStart: start, indexedChildrenCount: next - start });
  }
  if (count > maxIndexed) found.push({ name: say('Display limit reached'), value: '' });
  return found;
}

export function createNotebookVariables({ kernels, active, isVisible, isBusy, isWanted, send, report, menu, execute, setContext }) {
  const opened = new Set();
  let known = false, shown = false;
  let book, tree, round, source, timer;

  function publish() {
    if (!known) return;
    const rows = [];
    let room = maxValues;
    function add(nodes, depth) {
      for (const { key, variable, children } of nodes) {
        if (rows.length === maxRows) return;
        const open = opened.has(key) && !!children, { name, value, type } = variable;
        const entries = menu(keysOf(variable));
        const text = String(value ?? '').slice(0, room > 0 ? maxValue : short);
        room -= text.length;
        rows.push({ key, depth, name, value: text, kind: type || undefined, expands: expands(variable), open,
          ...entries.length && { menu: entries } });
        if (open) add(children, depth + 1);
      }
    }
    add(tree?.children ?? [], 0);
    send({ type: 'notebookVariables', repl: !!(book?.repl || book?.input), rows });
  }

  function keysOf({ name, value, type, interfaces, language, extensionId }) {
    return { variableName: name, variableValue: value, variableType: type, variableInterfaces: interfaces,
      variableLanguage: language, variableExtensionId: extensionId };
  }

  function cancel() {
    source?.dispose(true);
    source = undefined;
  }

  async function childrenOf(variable, token) {
    if (!variable) return kernels.fetch(book, undefined, 'named', 0, token);
    const named = variable.hasNamedChildren ? await kernels.fetch(book, variable, 'named', 0, token) : [];
    const { id, indexedChildrenCount: count, indexStart = 0 } = variable;
    if (count > variablePageSize) return [...named, ...parts(variable).map(part => ({ ...part, id }))];
    if (!(count > 0)) return named;
    // The provider can go on to the next part.
    const indexed = await kernels.fetch(book, variable, 'indexed', indexStart, token);
    return [...named, ...indexed.slice(0, variablePageSize)];
  }

  async function fill(node, token) {
    const names = new Map();
    const variables = await childrenOf(node.variable, token);
    if (token.isCancellationRequested) return;
    node.children = variables.map(variable => {
      const count = names.get(variable.name) ?? 0;
      names.set(variable.name, count + 1);
      return { key: keyOf(node.key, variable.name, count), variable };
    });
    for (const child of node.children) {
      if (opened.has(child.key) && expands(child.variable)) await fill(child, token);
    }
  }

  /** Ask for everything that can be seen. */
  async function load() {
    clearTimeout(timer);
    cancel();
    // The end of what runs brings it here again.
    if (!shown || !book || isBusy(book)) return;
    const { token } = source = new CancellationTokenSource();
    const next = { key: '' };
    const asked = kernels.round() + 1;
    await fill(next, token);
    if (token.isCancellationRequested) return;
    tree = next;
    round = asked;
    publish();
    // Another question in between made the numbers of these variables unknown.
    if (kernels.round() !== asked && opened.size) schedule();
  }
  function schedule() {
    clearTimeout(timer);
    timer = setTimeout(() => load().catch(report), delay);
    timer.unref();
  }

  function choose(next) {
    cancel();
    book = next;
    tree = undefined;
    opened.clear();
    publish();
    schedule();
  }

  function check(target) {
    if (known || !target || !kernels.provides(target) || !isWanted(target)) return;
    known = true;
    setContext('notebookVariableViewEnabled', true);
    choose(target);
  }

  function find(key, nodes = tree?.children ?? []) {
    for (const node of nodes) {
      if (node.key === key) return node;
      const found = key.startsWith(node.key + '\u0001') && find(key, node.children ?? []);
      if (found) return found;
    }
  }

  async function open(key, wanted) {
    const node = find(key);
    if (!node) return;
    if (!wanted) opened.delete(key);
    else opened.add(key);
    if (!wanted || node.children) return publish();
    // A kernel forgets what it has told when it is asked from the start.
    if (round !== kernels.round() || !source) return load();
    const { token } = source;
    await fill(node, token);
    if (!token.isCancellationRequested) publish();
  }

  /** Something happened in a notebook that no editor in front shows. */
  function changed(target, then) {
    check(target);
    if (!known) return;
    if (target === book) then();
    else if (!active() && isVisible(target)) choose(target);
  }

  return {
    isKnown: () => known,
    activated(target) {
      check(target);
      if (known && target && target !== book) choose(target);
    },
    settingsChanged() { check(active()); },
    kernelChanged: target => changed(target, schedule),
    started: target => changed(target, () => {
      clearTimeout(timer);
      cancel();
    }),
    ended: target => changed(target, schedule),
    closed(target) {
      if (target === book) choose(undefined);
    },
    async handle({ op, shown: visible, key, open: wanted, command }) {
      if (op === 'variableView') {
        if (shown === visible) return;
        shown = visible;
        return shown ? load() : cancel();
      }
      if (op === 'variableOpen') return open(key, wanted);
      const { variable } = find(key) ?? {};
      const has = items => items.some(({ id, enabled, children }) => id === command && enabled || has(children ?? []));
      if (!variable || !has(menu(keysOf(variable)))) return;
      const { name, value, type, expression, language, extensionId } = variable;
      return execute(command, [{ source: book.uri.toString(), name, value, type, expression, language, extensionId }]);
    },
    shutdown() {
      clearTimeout(timer);
      cancel();
    },
  };
}
