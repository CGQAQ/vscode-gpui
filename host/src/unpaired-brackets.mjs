// The window has parsers for some languages, and finds strings and comments of
// these itself. The grammars of the others tell where brackets don't count.
import { editorQueries } from './editor-queries.mjs';
import { documentSettings } from './settings.mjs';

export function createUnpairedBrackets({ docs, send, configuration, grammars }) {
  const queries = editorQueries(docs, send);
  send({ type: 'refreshUnpairedBrackets' });
  return {
    dismiss: queries.dismiss, invalidate: queries.invalidate, cancel: queries.cancel, unregister() {},
    request({ session, path, version, view }) {
      const reply = { type: 'unpairedBrackets', session, path, version };
      return queries.request(reply, async (doc, token) => {
        const longest = documentSettings(configuration, doc).getValue('editor.maxTokenizationLineLength');
        const items = await grammars.unpaired(doc.languageId, doc.text, token, longest);
        return items && { items };
      }, view);
    },
  };
}
