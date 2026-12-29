import { raceCancellation } from 'vs/base/common/async.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { Range } from 'vs/editor/common/core/range.js';
import { score } from 'vs/editor/common/languageSelector.js';
import { resourceOf } from './texts.mjs';
import { say } from './words.mjs';

export const shareCommand = 'workbench.action.share';
/** Its key, in the form that an extension writes it. */
export const shareShortcut = { contributes: { keybindings: [
  { command: shareCommand, key: 'ctrl+alt+s', mac: 'cmd+alt+s', when: 'config.workbench.experimental.share.enabled' },
] }, isBuiltin: true };
export const canShare = extensions => extensions.some(extension => extension.enabledApiProposals?.includes('shareProvider'));

function position({ line, character }) {
  return { lineNumber: line + 1, column: character + 1 };
}

export function createShare({ ext, menus, request, send, ui, docs, notebooks, diff, custom, workspace, configuration }) {
  const providers = new Map();
  let job;
  function snapshot() {
    const book = notebooks.activeContext();
    const editor = custom.focused();
    const comparison = diff.active();
    const doc = book || editor ? undefined : docs.activeDocument();
    const resourceUri = book?.uri ?? editor?.uri
      ?? (comparison ? URI.parse(comparison.modified, true) : undefined)
      ?? doc?.uri ?? (doc?.path ? resourceOf(doc.path) : workspace.folders[0]?.uri);
    if (!resourceUri) return;
    const selection = !book && doc?.anchor
      ? Range.fromPositions(position(doc.anchor), position(doc.activePosition ?? doc.anchor)) : undefined;
    const language = book ? '' : doc?.languageId ?? '';
    const key = JSON.stringify([resourceUri.toString(), language, book?.cellRevision ?? doc?.version, doc?.model, selection]);
    return { key, language, item: { resourceUri, selection } };
  }

  function cancel() {
    job?.source.cancel();
    job = undefined;
  }

  function changed() {
    cancel();
    menus.setShareProviderCount(providers.size);
  }

  function observe() {
    if (job && job.key !== snapshot()?.key) cancel();
  }

  async function share(userGesture) {
    cancel();
    const { defaults, userLocal, workspace } = configuration;
    if (defaults.merge(userLocal, workspace).getValue('workbench.experimental.share.enabled') === false) return;
    const state = snapshot();
    if (!state) return;
    const { item, language, key } = state;
    const matches = [...providers.values()]
      .filter(p => score(p.selector, item.resourceUri, language, true, undefined, undefined) > 0)
      .sort((a, b) => a.priority - b.priority);
    if (!matches.length) {
      send({ type: 'message', level: 'info', text: 'No share provider is available for this resource.' });
      return;
    }
    const source = new CancellationTokenSource();
    const token = source.token;
    const current = job = { key, source };
    const fresh = () => job === current && !token.isCancellationRequested && key === snapshot()?.key;
    try {
      let provider = matches[0];
      // Extensions can execute workbench commands too. Require an explicit
      // choice before handing a resource to a provider in that case.
      if (!userGesture || matches.length > 1) {
        const reply = await request({ type: 'pick', title: say('Share'),
          placeholder: say`Choose how to share ${item.resourceUri.toString(true)}`,
          items: matches.map(({ label, id, handle }) => ({ label, description: id, handle })),
        }, token);
        if (!reply.ok || !fresh()) return;
        provider = matches.find(p => p.handle === reply.value);
      }
      if (!provider || providers.get(provider.handle) !== provider) return;
      const result = await raceCancellation(ext.ExtHostShare.$provideShare(provider.handle, item, token), token);
      if (!fresh() || !result) return;
      const uri = typeof result === 'string' ? undefined : URI.revive(result);
      const text = uri ? uri.toString() : result;
      if (typeof text !== 'string' || !text || !text.isWellFormed()) return;
      // Provider strings are always inert. A returned URI can offer a separate
      // browser action, subject to the same HTTPS approval as env.openExternal.
      const open = await ui.copyShare(text, uri?.scheme === 'https', token);
      if (open && fresh() && uri) await ui.openExternal(uri);
    } finally {
      if (current === job) job = undefined;
      source.dispose();
    }
  }

  return {
    share, observe, shutdown: cancel,
    service: {
      $registerShareProvider(handle, selector, id, label, priority) {
        if (!Number.isSafeInteger(handle) || typeof id !== 'string' || typeof label !== 'string') return;
        providers.set(handle, { handle, selector, id, label, priority: Number.isFinite(priority) ? priority : 0 });
        changed();
      },
      $unregisterShareProvider(handle) {
        if (providers.delete(handle)) changed();
      },
    },
  };
}
