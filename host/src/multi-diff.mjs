// Comparisons of several files in one tab. The window reads files from the
// disk itself, and asks here for the others when they come into sight.
import { URI } from 'vs/base/common/uri.js';

const key = uri => URI.revive(uri)?.toString();

function changed(original, modified) {
  const file = { original: key(original), modified: key(modified) };
  if (!file.original && !file.modified) throw new Error('A changed file requires a URI');
  return file;
}

export function createMultiDiff({ diff, send, request }) {
  async function open(message) {
    const { ok, value } = await request({ type: 'multiDiff', ...message });
    if (!ok) throw new Error(typeof value === 'string' && value ? value : 'Could not open the changes');
  }

  // The label of a file only names it, the sides have the texts.
  function changes(title, resources) {
    if (!Array.isArray(resources)) throw new Error('Expected a list of resources');
    return open({ title: String(title ?? ''), files: resources.map(([, left, right]) => changed(left, right)) });
  }

  function editor({ title, multiDiffSourceUri, resources, reveal } = {}) {
    const source = key(multiDiffSourceUri);
    if (!source && !resources) throw new Error('Expected a source or a list of resources');
    const files = (resources ?? []).map(file => changed(file.originalUri, file.modifiedUri));
    const wanted = key(reveal?.modifiedUri);
    const index = wanted ? files.findIndex(file => file.modified === wanted) : -1;
    const line = reveal?.range?.startLineNumber;
    return open({
      title: title ?? '', source, files,
      reveal: index < 0 ? undefined : [index, Number.isSafeInteger(line) && line > 0 ? line - 1 : null],
    });
  }

  async function side(uri) {
    return uri ? diff.read(URI.parse(uri, true)) : { text: '' };
  }

  async function read({ id, original, modified }) {
    try {
      const [before, after] = await Promise.all([original, modified].map(side));
      send({ type: 'multiDiffText', id, texts: [before.text, after.text], encoding: after.encoding ?? before.encoding });
    } catch (error) {
      send({ type: 'multiDiffText', id, binary: !!error?.binary, error: String(error?.message ?? error) });
    }
  }

  return {
    commands: new Map([
      ['vscode.changes', changes],
      ['_workbench.changes', changes],
      ['_workbench.openMultiDiffEditor', editor],
    ]),
    events: {
      multiDiffText: read,
      openMultiDiffPair: ({ original, modified, title }) => diff.show([original, modified].map(uri => URI.parse(uri, true)).concat(title)),
    },
  };
}
