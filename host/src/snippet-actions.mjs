// Snippets among the code actions: those that can surround the selection, and
// those that an empty file can start with. They come from a provider like all
// others, so every place that asks for code actions knows them.
import { Range } from 'vs/editor/common/core/range.js';
import { Selection } from 'vs/editor/common/core/selection.js';
import { CodeActionKind } from 'vs/editor/contrib/codeAction/common/types.js';
import { URI } from 'vs/base/common/uri.js';
import { documentSettings } from './settings.mjs';
import { FILL, SURROUND, surrounds, whole } from './snippet-commands.mjs';
import { keyOf } from './texts.mjs';
import { say } from './words.mjs';

const SETTING = 'editor.snippets.codeActions.enabled';
const MOST = 4;
const kind = CodeActionKind.SurroundWith.value;

/** What to register: extensions count their providers from zero. */
export const provider = { handle: -1, selector: [{ language: '*' }], kinds: [kind] };

function list(snippets, title, edit, more) {
  const actions = snippets.slice(0, MOST).map(snippet => ({ title: title(snippet), kind, edit: { edits: [edit(snippet.body)] } }));
  if (snippets.length > MOST) actions.push({ kind, ...more });
  return actions;
}

/** Adds the provider to those of the extensions. */
export function withSnippetActions(features, { docs, snippetFiles, configuration }) {
  async function provide(resource, range) {
    const uri = URI.revive(resource);
    const doc = docs.get(keyOf(uri));
    if (!doc || documentSettings(configuration, doc).getValue(SETTING) === false) return [];
    const edit = where => text => ({
      versionId: doc.version, resource: uri, textEdit: { range: where, text, insertAsSnippet: true },
    });
    if (!Range.isEmpty(range)) {
      const snippets = (await snippetFiles(doc.languageId, doc.path)).filter(surrounds);
      return list(snippets, ({ name }) => name, edit(Range.lift(range)),
        { title: say('More...'), command: { id: SURROUND, title: say('Surround with Snippet...') } });
    }
    if (doc.text) return [];
    const snippets = (await snippetFiles(doc.languageId, doc.path)).filter(({ isFileTemplate }) => isFileTemplate);
    return list(snippets, ({ name }) => say`Start with: ${name}`, edit(whole(doc.text)),
      { title: say('Start with Snippet'), command: { id: FILL, title: '' } });
  }
  const own = {
    async $provideCodeActions(handle, uri, range, ...rest) {
      if (handle !== provider.handle) return features.$provideCodeActions(handle, uri, range, ...rest);
      const actions = await provide(uri, Selection.isISelection(range) ? Selection.liftSelection(range) : range);
      return actions.length ? { cacheId: 0, actions } : undefined;
    },
    async $releaseCodeActions(handle, id) {
      if (handle !== provider.handle) return features.$releaseCodeActions(handle, id);
    },
  };
  return new Proxy(features, { get: (target, name) => own[name] ?? target[name] });
}
