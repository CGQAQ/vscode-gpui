// The pages of an extension in a comparison, one for each side. The window has
// a tab for them, and says what they have to show.
import { randomUUID } from 'node:crypto';
import { realpathSync } from 'node:fs';
import { posix } from 'node:path';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { resource } from './diff-documents.mjs';
import { isThere } from './remote/authorities.mjs';
import { keyOf } from './texts.mjs';

export function createCustomComparisons({ api, activate, docs, panels, providers, send, enter, start, leave }) {
  async function open(tab, side, address, viewType) {
    let uri = resource(address, side ? 'new' : 'old');
    if (uri.scheme === 'file') uri = URI.file(realpathSync(uri.fsPath));
    const isFile = uri.scheme === 'file' || isThere(uri);
    const path = keyOf(uri), id = randomUUID(), title = posix.basename(uri.path);
    const provider = providers.get(viewType);
    if (!provider) throw new Error('No custom editor registered for ' + viewType);
    const source = new CancellationTokenSource();
    let entry;
    try {
      if (!provider.binary) await (isFile ? docs.quiet.open(path) : docs.virtual.hold(uri));
      entry = enter({ path, uri, viewType }, id);
      entry.compared.add(id);
      if (provider.binary) await (entry.ready ??= start(entry, provider, source.token, { fixed: !isFile && await docs.virtual.isFixed(uri) }));
      panels.create(id, {
        title, viewType, options: {},
        custom: { path, binary: provider.binary, dirty: !!entry.model?.dirty(), single: !!provider.single, auto: false, compared: { tab, side } },
        find: provider.options?.enableFindWidget === true,
        dirty: () => entry.pages.size === 1 && entry.model?.dirty(),
        willDispose: () => source.dispose(true),
        dispose: () => leave(entry, id),
      }, provider.owner);
      await api.$resolveCustomEditor(uri, id, viewType, {
        title, contentOptions: {}, options: provider.options, active: false,
      }, 0, source.token);
      panels.publish(id);
    } catch (error) {
      await panels.dispose(id);
      await leave(entry, id);
      source.dispose(true);
      throw error;
    }
  }

  /** A side without a file has no address. */
  return async function compare({ id, viewType, original, modified }) {
    await activate('onCustomEditor:' + viewType);
    await Promise.all([original, modified].map(async (address, side) => {
      try {
        if (address) await open(id, side, address, viewType);
      } catch (error) {
        send({ type: 'comparedPage', id, side, error: String(error?.message ?? error) });
      }
    }));
  };
}
