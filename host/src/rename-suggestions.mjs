import { raceCancellation } from 'vs/base/common/async.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { NewSymbolNameTag, NewSymbolNameTriggerKind } from 'vs/editor/common/languages.js';
import { prepareLocation } from './provider-commands.mjs';
import { wantsReview } from './refactor-preview.mjs';
import { documentSettings } from './settings.mjs';
import { say } from './words.mjs';

const maxNames = 100;
const hint = `Enter to Rename, ${process.platform === 'darwin' ? '⇧Enter' : 'Shift+Enter'} to Preview`;

// What an edit changes, in the words of VS Code.
function summary(edits) {
  const files = new Set(), others = new Set();
  let count = 0;
  for (const { textEdit, resource, oldResource, newResource } of edits) {
    if (!textEdit) others.add(String(URI.revive(oldResource ?? newResource ?? resource)));
    else files.add(String(URI.revive(resource))), count++;
  }
  const made = `Made ${count} text edit${count === 1 ? '' : 's'} in ${files.size === 1 ? 'one file' : files.size + ' files'}`;
  return others.size ? `${made}, also created or deleted ${others.size} files` : made;
}

// F2 owns one prompt and one prepared range. Suggestions have shorter lives:
// typing, asking again, or stopping generation must leave manual rename usable.
export function createRenameSuggestions({
  features, providers, prepareRename, renameEdits, applyEdits, request, send, configuration,
}) {
  const registry = new Map();
  let live, sequence = 0;

  function stop(state) {
    const pending = state.pending;
    state.pending = undefined;
    pending?.dispose(true);
  }

  function cancel() {
    const state = live;
    if (!state) return;
    live = undefined;
    stop(state);
    state.source.dispose(true);
  }

  async function collect(state, kind, value) {
    const pending = state.pending = new CancellationTokenSource();
    const { token } = pending;
    // Capability checks are also asynchronous and may never resolve. Accept
    // already completed providers in selector order when time runs out.
    const timer = setTimeout(() => pending.cancel(), 5000);
    const results = [];
    try {
      await raceCancellation(Promise.allSettled(state.handles.map(async (handle, index) => {
        if (!registry.has(handle)) return;
        if (kind === NewSymbolNameTriggerKind.Automatic &&
            !await features.$supportsAutomaticNewSymbolNamesTriggerKind(handle)) return;
        if (token.isCancellationRequested || !registry.has(handle)) return;
        const items = await features.$provideNewSymbolNames(handle, state.uri, state.range, kind, token);
        if (Array.isArray(items) && !token.isCancellationRequested) results[index] = items;
      })), token);
      if (pending !== state.pending || !state.current()) return;
      const names = new Map(state.names.map(item => [item.name, item]));
      const fresh = [];
      for (const [index, items] of results.entries()) {
        if (!items || !registry.has(state.handles[index])) continue;
        for (const item of items.slice(0, 500)) {
          const name = item?.newSymbolName;
          if (typeof name !== 'string' || name.length > 1024 || Buffer.byteLength(name) > 1024 ||
              !name.isWellFormed() || !name.trim() || /[\u0000-\u001f\u007f\u0085\u2028\u2029]/.test(name) ||
              name === state.original || name === value || names.has(name)) continue;
          const candidate = { name, ai: Array.isArray(item.tags) && item.tags.includes(NewSymbolNameTag.AIGenerated) };
          fresh.push(candidate);
          names.set(name, candidate);
          if (fresh.length === maxNames) break;
        }
        if (fresh.length === maxNames) break;
      }
      state.names = [...fresh, ...state.names].slice(0, maxNames);
      send({ type: 'renameSuggestions', session: state.session, revision: state.revision, names: state.names });
    } finally {
      clearTimeout(timer);
      if (pending === state.pending) state.pending = undefined;
      pending.dispose();
    }
  }

  async function run(handles, uri, pos, current, versions, doc) {
    cancel();
    const source = new CancellationTokenSource();
    const { token } = source;
    const state = live = {
      session: ++sequence, revision: 0, source, uri, names: [],
      current: () => live === state && current(),
    };
    try {
      const location = await prepareLocation(features, prepareRename, handles, uri, pos, doc, token);
      if (!state.current()) return;
      if (!handles.length || location.rejectReason) {
        return send({ type: 'message', level: 'info', text: location.rejectReason || 'Cannot rename this symbol.' });
      }
      state.original = location.text;
      state.range = location.range;
      state.handles = providers(registry, doc);
      const preview = documentSettings(configuration, doc).getValue('editor.rename.enablePreview') !== false;
      const options = {
        ...state.handles.length && { renameSession: state.session, busy: true },
        ...preview && { preview: true, prompt: hint },
      };
      const prompt = request({
        type: 'pick', title: say('Rename Symbol'), placeholder: 'New name', initialValue: location.text, options,
      }, token);
      if (state.handles.length) void collect(state, NewSymbolNameTriggerKind.Automatic, location.text);
      const reply = await prompt, { ok } = reply;
      const previewed = typeof reply.value?.preview === 'string';
      const value = previewed ? reply.value.preview : reply.value;
      stop(state);
      state.handles = undefined;
      if (!ok || typeof value !== 'string' || !value.trim() || value === location.text || !state.current()) return;
      const result = await renameEdits(handles.slice(location.index), uri, pos, value, token);
      if (!state.current()) return;
      const guard = { current: state.current, token };
      // Looking at a preview moves away from the name, which ends nothing.
      if (previewed || wantsReview(result.edits)) live = undefined;
      const applied = await applyEdits(result.edits, versions, guard, {
        preview: previewed, refactoring: true, title: say`Renaming ${location.text} to ${value}`,
      });
      if (applied === false) {
        throw new Error('Could not apply this rename. Check for changes or unsupported edits.');
      }
      if (applied) {
        const text = say`Successfully renamed '${location.text}' to '${value}'. Summary: ${summary(result.edits)}`;
        send({ type: 'announce', text });
      }
    } catch (error) {
      if (!token.isCancellationRequested) throw error;
    } finally {
      if (live === state) cancel();
    }
  }

  return {
    run, cancel,
    register(handle, selector) { registry.set(handle, selector); },
    unregister(handle) { registry.delete(handle); },
    invalidate() { if (live && !live.current()) cancel(); },
    async invoke({ session, revision, cancel, value }) {
      const state = live;
      if (!state?.handles?.length || session !== state.session || !Number.isSafeInteger(revision) ||
          revision <= state.revision || !state.current()) return;
      stop(state);
      state.revision = revision;
      if (!cancel) await collect(state, NewSymbolNameTriggerKind.Invoke, value);
    },
  };
}
