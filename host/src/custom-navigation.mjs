import { raceCancellation } from 'vs/base/common/async.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { isCancellationError } from 'vs/base/common/errors.js';
import { URI } from 'vs/base/common/uri.js';
import { EditPositions } from './text-edits.mjs';

function valid(positions, pair, ordered = false) {
  if (!Array.isArray(pair) || pair.length !== 2 ||
      !pair.every(p => Number.isSafeInteger(p?.line) && Number.isSafeInteger(p.character))) return false;
  try {
    const [a, b] = pair.map(pos => positions.offset(pos.line + 1, pos.character + 1));
    return !ordered || a <= b;
  } catch { return false; }
}

function selectionPair(positions, value) {
  if (!value || ![value.selectionStartLineNumber, value.selectionStartColumn,
    value.positionLineNumber, value.positionColumn].every(Number.isSafeInteger)) return;
  const pair = [
    { line: value.selectionStartLineNumber - 1, character: value.selectionStartColumn - 1 },
    { line: value.positionLineNumber - 1, character: value.positionColumn - 1 },
  ];
  if (valid(positions, pair)) return pair;
}

function report(error) {
  if (!isCancellationError(error)) console.warn(error);
}

export function createCustomNavigation({ api, docs, panels, send }) {
  const controllers = new Map();

  function release(controller, state) {
    const capture = controller.states.get(state);
    if (!capture) return;
    controller.states.delete(state);
    capture.restoring?.cancel();
    api.$releaseCustomTextEditorViewState(controller.id, capture.handle).catch(report);
  }

  function releaseAll(controller) {
    for (const state of controller.states.keys()) release(controller, state);
  }

  function dispose(id, notify = false) {
    const controller = controllers.get(id);
    if (!controller) return;
    controllers.delete(id);
    clearImmediate(controller.scheduled);
    controller.lifetime.dispose(true);
    controller.states.clear();
    api.$disposeCustomTextEditorNavigation(id).catch(report);
    if (notify && controller.sent) send({ type: 'customNavigation', id, enabled: false });
    docs.documentSymbols.invalidate();
  }

  function schedule(controller) {
    if (!controller.ready || controller.scheduled) return;
    // panels.create queues its first frame before resolution begins, even
    // for an empty webview. Coalesce selection bursts behind that publication.
    controller.scheduled = setImmediate(() => {
      controller.scheduled = undefined;
      const { id, version, selection } = controller;
      if (controllers.get(id) !== controller || docs.editorDocument(controller.path)?.version !== version) return;
      const key = JSON.stringify([version, selection]);
      if (key === controller.sent) return;
      controller.sent = key;
      send({ type: 'customNavigation', id, enabled: true, version, selection });
    });
  }

  function refresh(controller) {
    const doc = docs.editorDocument(controller.path);
    if (!doc) {
      dispose(controller.id, true);
      return false;
    }
    if (doc.version !== controller.version || doc.text !== controller.positions.text) {
      controller.operation?.cancel();
      releaseAll(controller);
      controller.version = doc.version;
      controller.positions = new EditPositions(doc.text);
      controller.selection = undefined;
      schedule(controller);
    }
    return true;
  }

  async function resolve({ id, path, viewType }, token) {
    const doc = docs.editorDocument(path);
    if (!doc || token.isCancellationRequested) return;
    const lifetime = new CancellationTokenSource(token);
    const controller = {
      id, path, viewType, lifetime, version: doc.version, positions: new EditPositions(doc.text),
      states: new Map(), next: 0,
    };
    controllers.set(id, controller);
    try {
      const result = await raceCancellation(api.$resolveCustomTextEditorNavigation(
        id, viewType, URI.file(path), lifetime.token), lifetime.token);
      if (!result || lifetime.token.isCancellationRequested || !refresh(controller)) return;
      // A synchronous event during subscription wins over the initial value,
      // including an explicit selection clear.
      if (!controller.changed && controller.version === doc.version) {
        controller.selection = selectionPair(controller.positions, result.selection);
      }
      controller.ready = true;
      schedule(controller);
    } catch (error) {
      if (!lifetime.token.isCancellationRequested) report(error);
    } finally {
      if (!controller.ready && controllers.get(id) === controller) dispose(id);
    }
  }

  // Only integer handles cross the workbench bridge. Code OSS retains opaque
  // values, including non-serializable state, on the originating controller.
  function capture(controller, state) {
    if (controller.states.size >= 64 || controller.states.has(state)) return;
    const snapshot = { handle: controller.next++ };
    controller.states.set(state, snapshot);
    snapshot.done = api.$captureCustomTextEditorViewState(controller.id, snapshot.handle).catch(error => {
      if (controller.states.get(state) === snapshot) {
        release(controller, state);
        report(error);
      }
    });
  }

  async function navigate(event) {
    const { id, op, state, range, selection, preserveFocus = false, version } = event;
    const controller = controllers.get(id);
    if (!controller?.ready || !refresh(controller) || (version !== undefined && version !== controller.version)) return;
    if (op === 'cancel') return controller.operation?.cancel();
    let snapshot;
    if (op === 'reveal') {
      if (typeof preserveFocus !== 'boolean' || !valid(controller.positions, range, true) ||
          (selection !== undefined && !valid(controller.positions, selection))) return;
      if (selection) releaseAll(controller);
    } else {
      if (!Number.isSafeInteger(state) || state < 0) return;
      if (op === 'capture') return capture(controller, state);
      if (op === 'release') return release(controller, state);
      snapshot = controller.states.get(state);
      if (op !== 'restore' || !snapshot || snapshot.restoring) return;
    }

    controller.operation?.cancel();
    const source = new CancellationTokenSource(controller.lifetime.token);
    controller.operation = source;
    try {
      if (snapshot) {
        snapshot.restoring = source;
        await raceCancellation(snapshot.done, source.token);
        if (source.token.isCancellationRequested || controller.states.get(state) !== snapshot) return;
        controller.states.delete(state);
        await raceCancellation(api.$restoreCustomTextEditorViewState(id, snapshot.handle, source.token), source.token);
      } else {
        const [start, end] = range;
        await raceCancellation(api.$revealCustomTextEditorRange(id, {
          startLineNumber: start.line + 1, startColumn: start.character + 1,
          endLineNumber: end.line + 1, endColumn: end.character + 1,
        }, selection && {
          selectionStartLineNumber: selection[0].line + 1, selectionStartColumn: selection[0].character + 1,
          positionLineNumber: selection[1].line + 1, positionColumn: selection[1].character + 1,
        }, preserveFocus, source.token), source.token);
      }
    } catch (error) {
      if (!source.token.isCancellationRequested) report(error);
    } finally {
      if (snapshot && controller.states.get(state) === snapshot) release(controller, state);
      if (controller.operation === source) controller.operation = undefined;
      source.dispose();
    }
  }

  return {
    resolve, navigate, dispose,
    selection(id, value) {
      const controller = controllers.get(id);
      if (!controller || !refresh(controller)) return;
      controller.changed = true;
      controller.selection = selectionPair(controller.positions, value);
      schedule(controller);
    },
    symbolTarget({ id, path, version }) {
      if (id === undefined) return;
      const target = controllers.get(id);
      return () => target?.ready && controllers.get(id) === target && target.path === path &&
        target.version === version && panels.focused() === id;
    },
    invalidate() {
      for (const controller of controllers.values()) refresh(controller);
      docs.documentSymbols.invalidate();
    },
    unregister(viewType) {
      for (const controller of controllers.values()) if (controller.viewType === viewType) dispose(controller.id, true);
    },
    shutdown() {
      for (const id of controllers.keys()) dispose(id);
    },
  };
}
