import { AsyncLocalStorage } from 'node:async_hooks';
import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { SaveReason } from 'vs/workbench/common/editor.js';
import { EditPositions } from './text-edits.mjs';
import { documentSettings } from './settings.mjs';
import { isFile, resourceOf } from './texts.mjs';

const reasons = new Map([
  ['manual', SaveReason.EXPLICIT], ['afterDelay', SaveReason.AUTO],
  ['focusChange', SaveReason.FOCUS_CHANGE], ['windowChange', SaveReason.WINDOW_CHANGE],
]);
// Upstream will-save listeners use the ordinary workspace-edit RPC. The
// session stays on its async call chain, so that unrelated editor edits are
// not treated as part of a pending save.
const scope = new AsyncLocalStorage();
const running = new Map();
const over = {
  token: CancellationToken.Cancelled, cancel() {},
  current() { throw new Error('Document changed during save'); },
};
/** Takes the session along to extensions in other processes, and back. */
export const saveChain = {
  token: () => scope.getStore()?.session,
  run: (session, action) => scope.run(running.get(session) ?? over, action),
};

const contains = (parent, kind) => kind === parent || kind?.startsWith(parent + '.');

/** The kinds of actions that a setting asks for, and those that it rules out. */
export function saveActions(setting, manual) {
  const ordered = Array.isArray(setting);
  const entries = ordered ? setting.map(kind => [kind, 'explicit']) : Object.entries(setting ?? {});
  const requested = new Set(), excluded = [];
  for (const [kind, mode] of entries) {
    if (typeof kind !== 'string' || !kind) continue;
    if (mode === 'never' || mode === false) excluded.push(kind);
    if (mode === 'always' || (manual && (mode === 'explicit' || mode === true))) requested.add(kind);
  }
  const kinds = [...requested].filter(k => ![...requested].some(other => other !== k && contains(other, k)));
  if (!ordered) kinds.sort((a, b) => +contains('source.fixAll', b) - +contains('source.fixAll', a));
  return { kinds, excluded };
}

export function createSavePipeline({
  ext, texts, providers, activate, configuration, actionProviders, applyEdits, execute, formatting, request, send, report,
}) {
  const features = ext.ExtHostLanguageFeatures;
  const pending = new Map();

  /** Returns whether there was an action. `once` stops after the first one. */
  async function runActions(state, { kinds, excluded }, { extension, once } = {}) {
    const { selectors, kinds: supported, resolve, owners } = actionProviders;
    const apply = state.apply ?? applyEdits;
    let found = false;
    for (const only of kinds) {
      for (const handle of providers(selectors, state.current())) {
        if (extension && owners.get(handle) !== extension) continue;
        const accepts = supported.get(handle);
        if (accepts && !accepts.some(kind => contains(kind, only) || contains(only, kind))) continue;
        const doc = state.current();
        const range = new EditPositions(doc.text).textLength.toRange();
        const list = await features.$provideCodeActions(handle, resourceOf(doc.path), range, { only, trigger: 1 }, state.token);
        if (!list) continue;
        try {
          // All ranges in this list were computed against the same snapshot.
          const edits = [], commands = [];
          for (const action of list.actions) {
            if (action.disabled || !contains(only, action.kind) || excluded.some(k => contains(k, action.kind))) continue;
            state.current();
            const resolved = !action.edit && action.cacheId && resolve.has(handle)
              ? await features.$resolveCodeAction(handle, action.cacheId, state.token) : {};
            const edit = resolved.edit ?? action.edit;
            if (edit) for (const change of edit.edits) edits.push(change);
            const command = resolved.command ?? action.command;
            if (command) commands.push(command);
            found = true;
            if (once) break;
          }
          if (!selectors.has(handle)) continue;
          if (state.current().version !== doc.version || (edits.length && !await apply(edits))) {
            throw new Error('Cannot apply ' + only + ' to the document');
          }
          for (const command of commands) {
            state.current();
            await execute(command.id, command.arguments);
          }
          if (once && found) return true;
        } finally {
          await features.$releaseCodeActions(handle, list.cacheId);
        }
      }
    }
    return found;
  }

  async function participate(state, reason) {
    const { languageId, path } = state.current();
    await Promise.all([activate('onLanguage:' + languageId), activate('onLanguage')]);
    const settings = documentSettings(configuration, state.current());
    return scope.run(state, async () => {
      // Like Code OSS, skip actions and formatting on timer-driven saves.
      if (reason !== SaveReason.AUTO) {
        await runActions(state, saveActions(settings.getValue('editor.codeActionsOnSave'), reason === SaveReason.EXPLICIT));
        if (settings.getValue('editor.formatOnSave') === true) {
          await formatting.onSave(state.current(), settings, state.token);
        }
      }
      // The editor knows its cursors and can do this without an extension
      // host. It removed trailing whitespace before asking for this save.
      if (isFile(path) && ['files.insertFinalNewline', 'files.trimFinalNewlines'].some(key => settings.getValue(key) === true)) {
        state.current();
        const { ok, value } = await request({ type: 'tidySave', session: state.session, path }, state.token);
        state.tidied(ok && value);
      }
      state.current();
      await ext.ExtHostDocumentSaveParticipant.$participateInSave(resourceOf(path), reason);
      state.current();
    });
  }

  /** Lets extensions change a text before it is saved. Returns its version then. */
  async function join({ path, version, session, reason }) {
    pending.get(path)?.cancel();
    const source = new CancellationTokenSource();
    const { promise, reject } = Promise.withResolvers();
    let expected = texts.get(path);
    const state = {
      session, token: source.token,
      current() {
        const doc = texts.get(path);
        if (pending.get(path) !== state || source.token.isCancellationRequested || !doc || doc.version !== version ||
            doc.text !== expected?.text || doc.languageId !== expected.languageId) {
          throw new Error('Document changed during save');
        }
        return doc;
      },
      edited(text, crlf) {
        const doc = texts.get(path);
        if (!doc || doc.text !== text || (crlf !== undefined && doc.crlf !== crlf)
          || doc.version <= version || doc.languageId !== expected.languageId) {
          throw new Error('Document changed during save');
        }
        expected = doc;
        version = doc.version;
      },
      tidied(next) {
        const doc = texts.get(path);
        if (!Number.isInteger(next) || next < version || doc?.version !== next || doc.languageId !== expected.languageId) {
          throw new Error('Document changed during save');
        }
        expected = doc;
        version = next;
      },
      cancel(message = 'Save cancelled') {
        source.cancel();
        reject(new Error(message));
      },
    };
    pending.set(path, state);
    running.set(session, state);
    const timer = setTimeout(() => state.cancel('Save participants timed out'), 8000);
    try {
      if (!reasons.has(reason)) throw new Error('Unknown save reason');
      await Promise.race([participate(state, reasons.get(reason)), promise]);
      state.current();
      return version;
    } finally {
      clearTimeout(timer);
      if (pending.get(path) === state) pending.delete(path);
      if (running.get(session) === state) running.delete(session);
      source.dispose(true);
    }
  }

  async function prepare(event) {
    const { path, session, version } = event;
    const reply = { type: 'preparedSave', session, path, version };
    try {
      reply.version = await join(event);
    } catch (error) {
      reply.error = error?.message || 'Could not prepare save';
    }
    send(reply);
  }

  // A delayed save skips code actions, because the user may still be typing.
  // They can run once the user has left the editor instead.
  async function focusLost(path) {
    const doc = texts.get(path);
    if (!doc || !isFile(path) || pending.has(path)) return;
    const settings = documentSettings(configuration, doc);
    const setting = settings.getValue('editor.codeActionsOnSave');
    if (settings.getValue('editor.codeActions.triggerOnFocusChange') !== true
      || settings.getValue('files.autoSave') !== 'afterDelay' || Array.isArray(setting)) return;
    const source = new CancellationTokenSource();
    const gone = new Error('The document was closed or is being saved');
    const current = () => {
      const open = texts.get(path);
      if (!open || pending.has(path)) throw gone;
      return open;
    };
    try {
      await Promise.all([activate('onLanguage:' + doc.languageId), activate('onLanguage')]);
      await runActions({ token: source.token, current }, saveActions(setting, false));
    } catch (error) {
      if (error !== gone) report(error);
    } finally { source.dispose(true); }
  }

  return {
    runActions, prepare, join, focusLost: path => { focusLost(path); }, participant: () => scope.getStore(),
    cancel({ path, session }) {
      const state = pending.get(path);
      if (state && (session === undefined || state.session === session)) state.cancel();
    },
    shutdown() {
      for (const state of pending.values()) state.cancel();
    },
  };
}
