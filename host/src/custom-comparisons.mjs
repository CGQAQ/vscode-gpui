// The pages of an extension in a comparison. The window has a tab for them, and
// says what they have to show. Each side has a page of its own, unless the
// extension can show both versions in one.
import { randomUUID } from 'node:crypto';
import { realpathSync } from 'node:fs';
import { posix } from 'node:path';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { resource } from './diff-documents.mjs';
import { isThere } from './remote/authorities.mjs';
import { documentSettings } from './settings.mjs';
import { keyOf } from './texts.mjs';

/** What a page can show of two versions. */
export const compares = capabilities => ({
  inline: !!capabilities?.supportsInlineDiff, sideBySide: !!capabilities?.supportsSideBySideDiff,
});

function sideOf(address, side) {
  let uri = resource(address, side ? 'new' : 'old');
  if (uri.scheme === 'file') uri = URI.file(realpathSync(uri.fsPath));
  return { uri, side, path: keyOf(uri), title: posix.basename(uri.path), isFile: uri.scheme === 'file' || isThere(uri) };
}

export function createCustomComparisons({ api, activate, configuration, docs, panels, providers, send, enter, start, leave }) {
  // The open comparisons that an extension can also show in the other way.
  const shown = new Map();

  /** How an extension shows both versions, if it does that. */
  function layoutOf({ inline, sideBySide }, path) {
    if (inline && sideBySide) {
      return documentSettings(configuration(), { path }).getValue('diffEditor.renderSideBySide') === false ? 'inline' : 'sideBySide';
    }
    return inline ? 'inline' : sideBySide ? 'sideBySide' : undefined;
  }

  /** The text or the document of a side, for as long as something shows it. */
  async function take({ uri, path, isFile }, id, viewType, provider, token) {
    let letGo;
    if (!provider.binary) letGo = await (isFile ? docs.quiet.hold(path) : docs.virtual.hold(uri));
    const entry = enter({ path, uri, viewType }, id);
    entry.compared.add(id);
    const close = () => {
      letGo?.();
      return leave(entry, id);
    };
    try {
      if (provider.binary) await (entry.ready ??= start(entry, provider, token, { fixed: !isFile && await docs.virtual.isFixed(uri) }));
    } catch (error) {
      await close();
      throw error;
    }
    return { entry, close };
  }

  /**
   * Make the pages for these sides, which the extension fills in one go. With
   * `behind`, the only page also shows that side.
   */
  async function open(tab, viewType, sides, fill, behind) {
    const provider = providers.get(viewType);
    if (!provider) throw new Error('No custom editor registered for ' + viewType);
    const source = new CancellationTokenSource();
    const opened = [];
    let below;
    try {
      for (const side of sides) {
        const id = randomUUID(), { path, title } = side;
        const { entry, close } = await take(side, id, viewType, provider, source.token);
        opened.push({ id, close });
        // The old version has no page, but its document knows that it is in use.
        if (behind) below = await take(behind, randomUUID(), viewType, provider, source.token);
        panels.create(id, {
          title, viewType, options: {},
          custom: { path, binary: provider.binary, dirty: !!entry.model?.dirty(), single: !!provider.single, auto: false,
            compared: { tab, side: side.side, whole: behind ? true : undefined } },
          find: provider.options?.enableFindWidget === true,
          dirty: () => entry.pages.size === 1 && entry.model?.dirty(),
          willDispose: () => source.dispose(true),
          dispose: () => Promise.all([close(), below?.close()]),
        }, provider.owner);
        opened.at(-1).page = { title, contentOptions: {}, options: provider.options, active: false };
      }
      await fill(opened, source.token);
      for (const { id } of opened) panels.publish(id);
    } catch (error) {
      for (const { id, close } of opened) {
        await panels.dispose(id);
        await close();
      }
      await below?.close();
      source.dispose(true);
      throw error;
    }
  }

  const alone = (tab, viewType, side) => open(tab, viewType, [side], ([{ id, page }], token) =>
    api.$resolveCustomEditor(side.uri, id, viewType, page, 0, token));

  const both = {
    inline: (tab, viewType, [original, modified]) => open(tab, viewType, [modified], ([{ id, page }], token) =>
      api.$resolveCustomEditorInlineDiff(original.uri, modified.uri, id, viewType, page, 0, token), original),
    sideBySide: (tab, viewType, [original, modified]) => open(tab, viewType, [original, modified], ([before, after], token) =>
      api.$resolveCustomEditorSideBySideDiff(original.uri, modified.uri, { original: before.id, modified: after.id }, viewType,
        { original: before.page, modified: after.page }, 0, token)),
  };

  /** A side without a file has no address. */
  async function compare({ id, viewType, original, modified }) {
    await activate('onCustomEditor:' + viewType);
    shown.delete(id);
    const failed = (side, error, whole) => send({ type: 'comparedPage', id, side, whole, error: String(error?.message ?? error) });
    const known = providers.get(viewType)?.compares;
    if (original && modified && (known?.inline || known?.sideBySide)) {
      let layout;
      try {
        const sides = [original, modified].map(sideOf);
        layout = layoutOf(known, sides[1].path);
        if (known.inline && known.sideBySide) shown.set(id, { known, layout, path: sides[1].path });
        await both[layout](id, viewType, sides);
      } catch (error) {
        if (layout === 'inline') failed(1, error, true);
        else [0, 1].forEach(side => failed(side, error));
      }
      return;
    }
    await Promise.all([original, modified].map(async (address, side) => {
      try {
        if (address) await alone(id, viewType, sideOf(address, side));
      } catch (error) {
        failed(side, error);
      }
    }));
  }

  /** The window has these tabs. */
  function sync(tabs) {
    if (!shown.size) return;
    const open = new Set(tabs.map(({ id }) => id));
    for (const id of shown.keys()) if (!open.has(id)) shown.delete(id);
  }

  /** The user wants one page, or two. The window closes what is there and asks again. */
  function settingsChanged() {
    for (const [id, record] of shown) {
      const layout = layoutOf(record.known, record.path);
      if (layout === record.layout) continue;
      record.layout = layout;
      send({ type: 'compareAgain', id });
    }
  }
  return { compare, sync, settingsChanged };
}
