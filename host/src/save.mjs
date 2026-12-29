import { AsyncLocalStorage } from 'node:async_hooks';
import { raceTimeout } from 'vs/base/common/async.js';
import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { isCancellationError } from 'vs/base/common/errors.js';
import { SaveReason } from 'vs/workbench/common/editor.js';
import { EditPositions } from './text-edits.mjs';
import { documentSettings } from './settings.mjs';
import { isAnyFile, resourceOf } from './texts.mjs';
import { say } from './words.mjs';

export const reasons = new Map([
  ['manual', SaveReason.EXPLICIT], ['afterDelay', SaveReason.AUTO],
  ['focusChange', SaveReason.FOCUS_CHANGE], ['windowChange', SaveReason.WINDOW_CHANGE],
]);
// Upstream will-save listeners use the ordinary workspace-edit RPC. The
// session stays on its async call chain, so that unrelated editor edits are
// not treated as part of a pending save.
const scope = new AsyncLocalStorage();
const running = new Map();
/** Nothing else can be done for this save. */
export class Changed extends Error {}
/** The file must not be written. */
export class Cancelled extends Error {}
const changed = () => new Changed('Document changed during save');
const over = {
  token: CancellationToken.Cancelled, cancel() {},
  current() { throw changed(); },
};
/** Takes the session along to extensions in other processes, and back. */
export const saveChain = {
  token: () => scope.getStore()?.session,
  run: (session, action) => scope.run(running.get(session) ?? over, action),
};

// Listeners of onWillSave get so long, in milliseconds.
const listening = 1750;
// The texts for a save appear only if it takes longer than this.
const quiet = 2500;
const configure = key => `[configure](command:workbench.action.openSettings?${encodeURIComponent(JSON.stringify([key]))})`;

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
    const { selectors, kinds: supported, resolve, owners, labels } = actionProviders;
    const apply = state.apply ?? applyEdits;
    const asked = state.asked ??= new Set();
    let found = false;
    for (const only of kinds) {
      for (const handle of providers(selectors, state.current())) {
        if (extension && owners.get(handle) !== extension) continue;
        const accepts = supported.get(handle);
        if (accepts && !accepts.some(kind => contains(kind, only) || contains(only, kind))) continue;
        const doc = state.current();
        const range = new EditPositions(doc.text).textLength.toRange();
        const label = labels.get(handle);
        if (label && !asked.has(label)) {
          asked.add(label);
          const names = [...asked].map(name => "'" + name + "'").join(', ');
          state.tell?.(`Getting code actions from ${names} (${configure('editor.codeActionsOnSave')}).`);
        }
        const list = await features.$provideCodeActions(handle, resourceOf(doc.path), range, { only, trigger: 1 }, state.token);
        if (!list) continue;
        try {
          // All ranges in this list were computed against the same snapshot.
          const edits = [], commands = [];
          for (const action of list.actions) {
            if (action.disabled || !contains(only, action.kind) || excluded.some(k => contains(k, action.kind))) continue;
            state.current();
            state.tell?.(say`Applying code action '${action.title}'.`);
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
    // What fails must not keep the others from running, or the file from
    // being written.
    async function step(action) {
      if (state.token.isCancellationRequested) return;
      try {
        await action(state.current());
      } catch (error) {
        if (state.token.isCancellationRequested) return;
        if (error instanceof Changed) throw error;
        state.current();
        // It wants that the file is not written.
        if (isCancellationError(error)) return state.cancel();
        console.error(error);
      }
    }
    return scope.run(state, async () => {
      // Like Code OSS, skip actions and formatting on timer-driven saves.
      if (reason !== SaveReason.AUTO) {
        const { kinds, excluded } = saveActions(settings.getValue('editor.codeActionsOnSave'), reason === SaveReason.EXPLICIT);
        if (kinds.length) state.tell(say('Quick Fixes'));
        for (const kind of kinds) await step(() => runActions(state, { kinds: [kind], excluded }));
        if (settings.getValue('editor.formatOnSave') === true) {
          await step(doc => formatting.onSave(doc, settings, state.token,
            name => state.tell(`Running '${name}' Formatter (${configure('editor.formatOnSave')}).`)));
        }
      }
      // The editor knows its cursors and can do this without an extension
      // host. It removed trailing whitespace before asking for this save.
      if (isAnyFile(path) && ['files.insertFinalNewline', 'files.trimFinalNewlines'].some(key => settings.getValue(key) === true)) {
        await step(async () => {
          const { ok, value } = await request({ type: 'tidySave', session: state.session, path }, state.token);
          state.tidied(ok && value);
        });
      }
      await step(() => raceTimeout(ext.ExtHostDocumentSaveParticipant.$participateInSave(resourceOf(path), reason), listening,
        () => console.warn('Aborted onWillSaveTextDocument-event after 1750ms')));
      if (!state.token.isCancellationRequested) state.current();
    });
  }

  /** Lets extensions change a text before it is saved. Returns its version then. */
  async function join({ path, version, session, reason }) {
    pending.get(path)?.cancel();
    const source = new CancellationTokenSource();
    const { promise, resolve, reject } = Promise.withResolvers();
    let expected = texts.get(path);
    const same = doc => doc && doc.version === version && doc.text === expected?.text && doc.languageId === expected.languageId;
    let text, late = false;
    const tell = () => { if (late && text) send({ type: 'saveProgress', path, session, text }); };
    const state = {
      session, token: source.token,
      /** What an extension does right now. */
      tell(next) {
        text = next;
        tell();
      },
      current() {
        const doc = texts.get(path);
        if (pending.get(path) !== state || source.token.isCancellationRequested || !same(doc)) throw changed();
        return doc;
      },
      edited(text, crlf) {
        const doc = texts.get(path);
        if (!doc || doc.text !== text || (crlf !== undefined && doc.crlf !== crlf)
          || doc.version <= version || doc.languageId !== expected.languageId) {
          throw changed();
        }
        expected = doc;
        version = doc.version;
      },
      tidied(next) {
        const doc = texts.get(path);
        if (!Number.isInteger(next) || next < version || doc?.version !== next || doc.languageId !== expected.languageId) {
          throw changed();
        }
        expected = doc;
        version = next;
      },
      cancel() {
        source.cancel();
        reject(new Cancelled('Save cancelled'));
      },
      /** The file is written as it is now. */
      skip() {
        source.cancel();
        resolve();
      },
    };
    pending.set(path, state);
    running.set(session, state);
    const timer = setTimeout(() => {
      late = true;
      tell();
    }, quiet);
    try {
      if (!reasons.has(reason)) throw new Error('Unknown save reason');
      await Promise.race([participate(state, reasons.get(reason)), promise]);
      if (!same(texts.get(path))) throw changed();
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
      if (error instanceof Cancelled) reply.cancelled = true;
      reply.error = error?.message || 'Could not prepare save';
    }
    send(reply);
  }

  // A delayed save skips code actions, because the user may still be typing.
  // They can run once the user has left the editor instead.
  async function focusLost(path) {
    const doc = texts.get(path);
    if (!doc || !isAnyFile(path) || pending.has(path)) return;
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
    cancel({ path, session, skip }) {
      const state = pending.get(path);
      if (state && (session === undefined || state.session === session)) state[skip ? 'skip' : 'cancel']();
    },
    shutdown() {
      for (const state of pending.values()) state.cancel();
    },
  };
}
