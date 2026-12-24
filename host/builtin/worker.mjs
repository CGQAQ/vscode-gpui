import { parentPort } from 'node:worker_threads';
import { TextDocument } from 'vscode-languageserver-textdocument';

// LSP and the VS Code API both index UTF-16 positions. Keep offsets on the
// exact unsaved text, including CRLFs, for the whole lifetime of a request.
export function serve(execute) {
  parentPort.on('message', async job => {
    const dependencies = new Set(), wanted = new Set();
    try {
      const document = TextDocument.create(job.uri, job.languageId, job.version, job.text);
      const result = await execute(document, job, dependencies, wanted);
      parentPort.postMessage({ result, dependencies, wanted });
    } catch {
      parentPort.postMessage({ dependencies, wanted });
    }
  });
}

const added = new Map();
/** Gives a service the names that settings and extensions add. */
export function addData(service, texts, provider) {
  const last = added.get(service) ?? [];
  if (!texts || texts.length === last.length && texts.every((text, i) => text === last[i])) return;
  added.set(service, texts);
  service.setDataProviders(true, texts.flatMap((text, i) => {
    try { return [provider(JSON.parse(text), i)]; } catch { return []; }
  }));
}

export function completions(list, doc, position, kinds) {
  // The services return all tags or properties even for a partial
  // name. Put prefix matches first for manual invocations, which retain the
  // provider's order. Automatic completions also use the host's fuzzy score.
  const preferred = [], others = [];
  const cursor = doc.offsetAt(position);
  const text = doc.getText();
  for (const item of list.items.slice(0, 2000)) {
    const start = item.textEdit?.range?.start;
    const prefix = start && text.slice(Math.max(cursor - 128, doc.offsetAt(start)), cursor).toLowerCase();
    const target = prefix && item.label.toLowerCase().startsWith(prefix) ? preferred : others;
    target.push({
      label: item.label, kind: kinds[item.kind], textEdit: item.textEdit, insertText: item.insertText,
      insertTextFormat: item.insertTextFormat, detail: item.detail, sortText: item.sortText,
      filterText: item.filterText, documentation: item.documentation,
      suggest: item.command?.command === 'editor.action.triggerSuggest',
    });
  }
  return preferred.concat(others);
}

export function hover(result) {
  if (result?.contents?.kind === 'markdown') {
    // The native hover can display the Baseline text but not its embedded SVG.
    result.contents.value = result.contents.value.replace(/!\[Baseline icon\]\(data:image\/svg\+xml;base64,[\w+/=]+\)\s*/g, '');
  }
  return result;
}
