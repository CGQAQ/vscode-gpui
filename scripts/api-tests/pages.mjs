// The app has HTML and CSS language features of its own. This gives them the
// form that VS Code's server has, whose tests ask for it.
import { join } from 'node:path';
import { Worker } from 'node:worker_threads';
import { ClientCapabilities } from 'vscode-html-languageservice';
import { TextDocument } from 'vscode-languageserver-textdocument';
import { CompletionItemKind } from 'vscode-languageserver-types';
import legend from '../../host/builtin/html/legend.cjs';
import { regions } from '../../host/builtin/html/regions.mjs';
import { files, nearby } from '../../host/builtin/paths.mjs';

export * from 'vscode-languageserver-types';
export { ClientCapabilities, TextDocument };

let worker, last = Promise.resolve();
/** What the extension asks its worker, one after the other. */
function ask(doc, method, params, folders = []) {
  const one = () => new Promise(done => {
    if (!worker) {
      // The bundle is somewhere else.
      worker = new Worker(join(process.env.CODE_GPUI_HOST, 'builtin/html/service.mjs'));
      worker.unref();
    }
    worker.once('message', ({ result }) => done(result));
    const { uri, version, languageId } = doc;
    const root = folders.map(folder => folder.uri).find(root => uri.startsWith(root + '/'));
    worker.postMessage({
      uri, version, languageId, text: doc.getText(), method, params,
      settings: {
        css: { validate: true }, scripts: true, validateScripts: true, root,
        completion: { attributeDefaultValue: 'doublequotes', hideAutoCompleteProposals: true }, hover: { documentation: true, references: true },
      },
    });
  });
  return last = last.then(one);
}

export function getLanguageModes(_languages, { folders, settings }) {
  const mode = id => ({
    getId: () => id,
    async doComplete(doc, position) {
      const items = await ask(doc, 'complete', { position }, folders) ?? [];
      return { items: items.map(({ suggest, ...item }) => ({
        ...item, kind: CompletionItemKind[item.kind],
        ...suggest && { command: { title: 'Suggest', command: 'editor.action.triggerSuggest' } },
      })) };
    },
    async doHover(doc, position) {
      const found = await ask(doc, 'hover', { position }, folders);
      const text = part => part.language ? '```' + part.language + '\n' + part.value + '\n```' : part;
      return found && { ...found, contents: Array.isArray(found.contents) ? found.contents.map(text) : found.contents };
    },
    async doValidation(doc) {
      return (await ask(doc, 'validate', {}, folders)).filter(item => (item.embeddedLanguage ?? 'html') === id);
    },
    async doRename(doc, position, newName) {
      const edits = await ask(doc, 'rename', { position, newName }, folders);
      return edits ? { changes: { [doc.uri]: edits } } : null;
    },
  });
  return { settings, folders, getMode: mode, getModeAtPosition: () => mode(''), dispose() { } };
}

/** With the options that the extension makes from its settings. */
export async function format(modes, doc, range, { insertFinalNewline, tabSize, insertSpaces }) {
  const { contentUnformatted = 'pre,code,textarea' } = modes.settings?.html?.format ?? {};
  return ask(doc, 'format', { range, options: {
    tabSize, insertSpaces, insertFinalNewline, templating: false, scripts: {}, contentUnformatted: contentUnformatted + ',script',
    // The defaults of the settings.
    wrapLineLength: 120, unformatted: 'wbr', extraLiners: 'head, body, /html', wrapAttributes: 'auto', preserveNewLines: true,
  } }, modes.folders);
}

export async function getFoldingRanges(modes, doc, limit) {
  const found = await ask(doc, 'fold', {}, modes.folders);
  return limit === undefined ? found : found.slice(0, limit);
}

export const getSelectionRanges = (modes, doc, positions) => ask(doc, 'selection', { positions }, modes.folders);

export const newSemanticTokenProvider = modes => ({
  legend, getSemanticTokens: async doc => await ask(doc, 'tokens', {}, modes.folders) ?? [],
});

export const getDocumentRegions = (service, doc) => ({
  getLanguageAtPosition(position) {
    const at = doc.offsetAt(position);
    const part = regions(service, doc).find(part => part.start <= at && at <= part.end);
    return part ? part.mode : 'html';
  },
});

export const getNodeFileFS = () => files, getNodeFSRequestService = getNodeFileFS;
export const getDocumentContext = (uri, folders) =>
  nearby({ uri }, folders.map(folder => folder.uri).find(root => uri.startsWith(root)));
