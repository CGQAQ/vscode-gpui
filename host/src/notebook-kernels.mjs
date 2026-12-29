// Controller handles and notebook execution handles belong to separate pools.
// Keep the durable selection on the book and resolve provider handles afresh
// after each asynchronous picker, as controllers can disappear during discovery.
import { randomUUID } from 'node:crypto';
import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { MarshalledId } from 'vs/base/common/marshallingIds.js';
import { URI } from 'vs/base/common/uri.js';
import { variablePageSize } from 'vs/workbench/contrib/notebook/common/notebookKernelService.js';
import { bookOf } from './notebook-editors.mjs';
import { say } from './words.mjs';

export function createNotebookKernels({ books, kernels, controllers, request, execute, send, report, active, menusChanged, refreshPreloads, memory, kernelChanged, variablesChanged, sourceMenu, misses }) {
  const tasks = new Map();
  const sources = new Map();
  const affinities = new Map();
  const executions = new Map();
  const requests = new Map();
  let rounds = 0;
  const key = uri => URI.revive(uri).toString();
  const find = uri => uri && [...books.values()].find(book => !book.closed && key(book.uri) === key(uri));
  const detecting = book => [...tasks.values()].includes(book.viewType);
  const busy = book => book.execution != null || book.cells.some(cell => cell.running);
  function snapshot(book) {
    const controller = kernels.get(book.kernel);
    const choices = controller ? [] : matching(book);
    const next = controller ?? kernels.get(suggested(book, choices));
    // As in VS Code, a kernel that is not the only one is not named before it is chosen.
    const label = controller || choices.length === 1 ? next?.label : undefined;
    return { label, selected: !!controller, detecting: detecting(book), busy: !!book.execution,
      started: !!book.execution?.started, interruptible: !!controller?.supportsInterrupt,
      variables: !!controller?.hasVariableProvider, counts: !!next?.supportsExecutionOrder,
      // Whether something can run a cell, for the conditions of menus.
      kernels: controller ? matching(book).length : choices.length, sources: sourceMenu().length, missing: misses(book),
      // A kernel that names none runs all of them.
      languages: next ? next.supportedLanguages?.length ? next.supportedLanguages : null : [] };
  }
  function update(book) {
    if (!book.attached || book.closed) return;
    kernelChanged(book);
    const kernel = snapshot(book);
    const text = JSON.stringify(kernel);
    if (book.lastKernel === text) return;
    book.lastKernel = text;
    send({ type: 'notebookKernel', id: book.id, kernel });
  }
  function publish(book) {
    update(book);
    menusChanged();
  }

  // One native quick pick at a time. Dismiss and rebuild an open picker when
  // providers change. Superseded responses cannot select a new item at the
  // same row, even if the original provider ignores its cancellation token.
  let session;
  function dismiss(book, refresh = false) {
    if (!session || (book && session.book !== book)) return;
    session.refresh = refresh;
    session.cancel.cancel();
  }
  async function interact(book, kind, show) {
    dismiss();
    const current = session = { book, kind };
    try {
      do {
        current.refresh = false;
        current.cancel = new CancellationTokenSource();
        const token = current.cancel.token;
        try {
          const result = await show(token);
          if (!token.isCancellationRequested) return result;
        } catch (error) {
          if (!token.isCancellationRequested) throw error;
        } finally { current.cancel.dispose(); }
      } while (session === current && current.refresh && !book.closed);
    } finally {
      if (session === current) session = undefined;
    }
  }
  async function pick(title, rows, token) {
    const items = rows.map(({ label, description, detail }, handle) => ({ handle, label, description, detail }));
    const result = await request({ type: 'pick', title, items }, token);
    if (!token.isCancellationRequested && result.ok && Number.isInteger(result.value)) return rows[result.value];
  }
  function changed(type, target) {
    for (const book of books.values()) {
      if (book.closed || book.viewType !== type || (target && book !== target)) continue;
      if (session?.kind === 'kernel') dismiss(book, true);
      update(book);
    }
    menusChanged();
  }

  /** The languages of the cells don't matter, because notebooks can have cells in several ones. */
  function matching(book) {
    const priorities = affinities.get(key(book.uri));
    return [...kernels.entries()].filter(([handle, k]) => k.notebookType === book.viewType && priorities?.get(handle) !== -1)
      .sort(([a], [b]) => (priorities?.get(b) ?? 1) - (priorities?.get(a) ?? 1));
  }
  /** The kernel for a run without a question: the one that the notebook had
   * before, the preferred one, the only one, or the only one that knows the languages of all cells that run. */
  function suggested(book, choices, languages = []) {
    const own = memory.of(book);
    const before = choices.filter(([, k]) => k.id === own);
    const preferred = choices.filter(([handle]) => affinities.get(key(book.uri))?.get(handle) === 2);
    const fitting = choices.filter(([, k]) => languages.length
      && (!k.supportedLanguages?.length || languages.every(language => k.supportedLanguages.includes(language))));
    return [before, preferred, choices, fitting].find(list => list.length === 1)?.[0][0];
  }

  /** The selected kernel comes first, then those that were used last. */
  function inOrder(book, choices) {
    const recent = memory.recent(book.viewType);
    const place = ([handle, { id }]) => {
      const at = recent.indexOf(id);
      return handle === book.kernel ? -1 : at < 0 ? recent.length : at;
    };
    return choices.sort((a, b) => place(a) - place(b));
  }

  /** Give a notebook the kernel that it had when it was open before. */
  function restore(book) {
    if (book.closed || kernels.has(book.kernel)) return;
    const own = memory.of(book);
    const handle = own && [...kernels].find(([, k]) => k.id === own && k.notebookType === book.viewType)?.[0];
    if (handle === undefined) return;
    book.kernel = handle;
    controllers.$acceptNotebookAssociation(handle, book.uri, true).catch(report);
    if (kernels.get(handle).preloads?.length) refreshPreloads(book);
    publish(book);
  }

  const idOf = book => kernels.get(book.kernel)?.id;
  /** The kernel that would run the next cell without a question. */
  function likely(book) {
    return kernels.get(book.kernel) ?? kernels.get(suggested(book, matching(book)));
  }

  async function select(book, options = {}, valid = () => true, automatic = false, languages) {
    if (!book || book.closed || !valid()) return;
    if (options.skipIfAlreadySelected && kernels.has(book.kernel)) return book.kernel;
    const choices = matching(book);
    let selected;
    if (options.id) {
      const extension = options.extension?.toLowerCase();
      selected = choices.find(([, k]) => (!extension || k.extensionId.value.toLowerCase() === extension)
        && (k.id === options.id || k.id.slice(k.id.indexOf('/') + 1) === options.id))?.[0];
      if (selected === undefined) return;
    } else if (automatic) {
      if (choices.some(([handle]) => handle === book.kernel)) return book.kernel;
      selected = suggested(book, choices, languages);
    }
    if (selected === undefined) {
      const row = await interact(book, 'kernel', async token => {
        const rows = inOrder(book, matching(book)).map(([handle, k]) => ({
          handle, label: k.label, detail: k.detail,
          description: (k.description || k.id) + (handle === book.kernel ? ' - Currently Selected' : ''),
        }));
        const providers = [...sources].filter(([, source]) => source.type === book.viewType);
        const actions = await Promise.all(providers.map(async ([handle]) => {
          try { return await controllers.$provideKernelSourceActions(handle, token); }
          catch (error) { if (!token.isCancellationRequested) report(error); return []; }
        }));
        if (token.isCancellationRequested || !valid()) return;
        rows.push(...actions.flat().filter(action => action?.command?.id),
          ...sourceMenu().map(({ id, title }) => ({ label: title, command: { id } })));
        if (!rows.length && !detecting(book)) {
          throw new Error('No compatible notebook kernel for ' + book.viewType);
        }
        return pick(detecting(book) ? 'Select Kernel · Detecting…' : say('Select Kernel'), rows, token);
      });
      if (!row || book.closed || !valid()) return;
      selected = row.handle;
      if (row.command) {
        // A source with no explicit arguments receives the notebook, just
        // like an extension's notebook toolbar command.
        const args = row.command.arguments?.length ? row.command.arguments
          : [{ $mid: MarshalledId.NotebookActionContext, uri: book.uri }];
        const result = await execute(row.command.id, args, () => !book.closed && valid());
        if (!valid() || book.closed) return;
        const available = matching(book);
        if (typeof result === 'string') {
          const matches = available.filter(([, k]) => k.id === result || k.id.slice(k.id.indexOf('/') + 1) === result);
          if (matches.length === 1) selected = matches[0][0];
        } else if (available.some(([handle]) => handle === book.kernel)) selected = book.kernel;
      }
    }
    if (selected === undefined || !matching(book).some(([handle]) => handle === selected)) return;
    if (selected === book.kernel) return selected;
    if (busy(book)) throw new Error('Stop notebook execution before switching kernels');
    dismiss(book);
    const previous = book.kernel;
    book.kernel = selected;
    memory.use(book, kernels.get(selected).id);
    if (previous != null) await controllers.$acceptNotebookAssociation(previous, book.uri, false);
    if (book.closed || book.kernel !== selected) return;
    await controllers.$acceptNotebookAssociation(selected, book.uri, true);
    if (book.closed || book.kernel !== selected) return;
    if (kernels.get(previous)?.preloads?.length || kernels.get(selected)?.preloads?.length) refreshPreloads(book);
    publish(book);
    return selected;
  }

  function complete(handle) {
    const book = executions.get(handle);
    if (!book) return;
    executions.delete(handle);
    book.execution = undefined;
    publish(book);
  }
  async function interrupt(book) {
    if (!book || book.closed || !kernels.has(book.kernel)) return;
    const execution = book.execution;
    const cells = book.cells.filter(cell => cell.running).map(cell => cell.handle);
    if (execution && !kernels.get(book.kernel).supportsInterrupt) return;
    if (execution || cells.length) await controllers.$cancelCells(book.kernel, book.uri, cells);
    // The extension host removes the active notebook execution when interrupt
    // returns, even if the controller didn't explicitly end that execution.
    if (execution) complete(execution.handle);
  }

  async function fetch(book, parent, kind, start, token) {
    if (!book || !kernels.get(book.kernel)?.hasVariableProvider || token.isCancellationRequested) return [];
    const handle = book.kernel;
    const id = randomUUID();
    const rows = [];
    requests.set(id, rows);
    if (!parent) rounds++;
    try {
      await controllers.$provideVariables(handle, id, book.uri, parent?.id, kind, start, token);
      return book.closed || book.kernel !== handle || token.isCancellationRequested ? [] : rows;
    } finally { requests.delete(id); }
  }

  async function variables(book) {
    if (!book || !kernels.get(book.kernel)?.hasVariableProvider) throw new Error('No notebook variable provider');
    return interact(book, 'variables', async token => {
      const stack = [{ start: 0 }];
      while (!token.isCancellationRequested && stack.length) {
        const { parent, start } = stack.at(-1);
        const rows = [];
        if (stack.length > 1) rows.push({ label: say('Back'), back: true });
        const append = values => {
          for (const variable of values) {
            rows.push({ label: variable.name, description: variable.type, detail: variable.value, variable });
          }
        };
        if (!parent || (parent.hasNamedChildren && !start)) append(await fetch(book, parent, 'named', 0, token));
        if (parent?.indexedChildrenCount) {
          // The host can yield an extra item to signal another page.
          const page = await fetch(book, parent, 'indexed', start, token);
          append(page.slice(0, variablePageSize));
          if (parent.indexedChildrenCount > start + variablePageSize) rows.push({ label: 'Next Page', next: true });
        }
        if (token.isCancellationRequested) return;
        const row = await pick(parent ? 'Variables · ' + parent.name : say('Notebook Variables'), rows, token);
        if (!row) return;
        if (row.back) stack.pop();
        else if (row.next) stack.push({ parent, start: start + variablePageSize });
        else if (row.variable.hasNamedChildren || row.variable.indexedChildrenCount) stack.push({ parent: row.variable, start: 0 });
        else return;
      }
    });
  }

  return {
    select, matching, likely, idOf, snapshot, variables, interrupt, dismiss, restore, fetch, busy,
    provides: book => !!kernels.get(book.kernel)?.hasVariableProvider,
    /** Each question for all variables makes the numbers of the last ones unknown. */
    round: () => rounds,
    close(book) {
      dismiss(book);
      if (!book.path) memory.forget(book);
      if (book.execution) executions.delete(book.execution.handle);
      affinities.delete(key(book.uri));
    },
    commands: new Map([
      ['_notebook.selectKernel', options => select(options?.notebookEditorId ? bookOf(books, options.notebookEditorId) : active(), options)],
      ['notebook.interruptExecution', () => interrupt(active())],
      ['notebook.clearNotebookKernelsMRUCache', () => memory.clear()],
      ['_executeNotebookVariableProvider', uri => {
        // The upstream host resets all parent ids on every root query.
        if (session?.kind === 'variables') dismiss();
        return fetch(find(uri), undefined, 'named', 0, CancellationToken.None);
      }],
    ]),
    service: {
      $addKernel(handle, data) {
        kernels.set(handle, data);
        for (const book of books.values()) if (memory.of(book) === data.id) restore(book);
        changed(data.notebookType);
      },
      $updateKernel(handle, data) {
        const kernel = kernels.get(handle);
        if (!kernel) return;
        Object.assign(kernel, data);
        if (!kernel.hasVariableProvider && session?.kind === 'variables' && session.book.kernel === handle) dismiss();
        changed(kernel.notebookType);
      },
      $removeKernel(handle) {
        const kernel = kernels.get(handle);
        if (!kernel) return;
        kernels.delete(handle);
        for (const map of affinities.values()) map.delete(handle);
        for (const book of books.values()) {
          if (book.closed || book.kernel !== handle) continue;
          dismiss(book);
          book.kernel = undefined;
          if (book.execution) complete(book.execution.handle);
          if (kernel.preloads?.length) refreshPreloads(book);
        }
        changed(kernel.notebookType);
      },
      $updateNotebookPriority(handle, uri, priority) {
        const kernel = kernels.get(handle);
        if (!kernel) return;
        const name = key(uri);
        const map = affinities.get(name) ?? new Map();
        if (priority === -1 || priority === 2) map.set(handle, priority);
        else map.delete(handle);
        if (map.size) affinities.set(name, map);
        else affinities.delete(name);
        changed(kernel.notebookType, find(uri));
      },
      $addKernelDetectionTask(handle, type) { tasks.set(handle, type); changed(type); },
      $removeKernelDetectionTask(handle) {
        const type = tasks.get(handle);
        if (tasks.delete(handle)) changed(type);
      },
      $addKernelSourceActionProvider(handle, eventHandle, type) {
        sources.set(handle, { type, eventHandle });
        changed(type);
      },
      $removeKernelSourceActionProvider(handle) {
        const source = sources.get(handle);
        if (sources.delete(handle)) changed(source.type);
      },
      $emitNotebookKernelSourceActionsChangeEvent(eventHandle) {
        for (const source of sources.values()) if (source.eventHandle === eventHandle) changed(source.type);
      },
      $createNotebookExecution(handle, id, uri) {
        const book = find(uri);
        if (!book || book.execution || kernels.get(book.kernel)?.id !== id || executions.has(handle)) return;
        executions.set(handle, book);
        book.execution = { handle, started: false };
        publish(book);
      },
      $beginNotebookExecution(handle) {
        const book = executions.get(handle);
        if (!book || book.execution.started) return;
        book.execution.started = true;
        publish(book);
      },
      $completeNotebookExecution: complete,
      $receiveVariable(id, variable) { requests.get(id)?.push(variable); },
      $variablesUpdated(uri) {
        const book = find(uri);
        if (book && session?.kind === 'variables') dismiss(book, true);
        if (book) variablesChanged(book);
      },
    },
  };
}
