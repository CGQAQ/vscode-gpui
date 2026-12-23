// References are all places of a word in the files of the folder. The caller
// of a name is the first word of a line that has the name further on.
const {
  CallHierarchyItem, CallHierarchyIncomingCall, CallHierarchyOutgoingCall, CodeLens, languages, Location, Range,
  SymbolKind, TypeHierarchyItem, workspace,
} = require('vscode');

const word = /\w+/g;
async function files() {
  const uris = await workspace.findFiles('*.txt');
  uris.sort((a, b) => a.path < b.path ? -1 : 1);
  return Promise.all(uris.map(uri => workspace.openTextDocument(uri)));
}
function words(doc, line) {
  return [...doc.lineAt(line).text.matchAll(word)].map(({ 0: name, index }) =>
    ({ name, range: new Range(line, index, line, index + name.length) }));
}
async function places(name, test = () => true) {
  const found = [];
  for (const doc of await files()) {
    for (let line = 0; line < doc.lineCount; line++) {
      const row = words(doc, line);
      row.forEach((entry, index) => entry.name === name && test(index) && found.push({ doc, row, ...entry }));
    }
  }
  return found;
}

exports.activate = () => {
  const at = (doc, position) => {
    const range = doc.getWordRangeAtPosition(position, /\w+/);
    return range && { name: doc.getText(range), range };
  };
  const call = (doc, { name, range }) => new CallHierarchyItem(SymbolKind.Function, name, 'text', doc.uri, range, range);
  const type = (doc, { name, range }) => new TypeHierarchyItem(SymbolKind.Class, name, 'text', doc.uri, range, range);
  const locations = async (doc, position) =>
    (await places(at(doc, position)?.name)).map(({ doc, range }) => new Location(doc.uri, range));
  languages.registerReferenceProvider('plaintext', { provideReferences: locations });
  languages.registerImplementationProvider('plaintext', { provideImplementation: locations });
  languages.registerCallHierarchyProvider('plaintext', {
    prepareCallHierarchy: (doc, position) => call(doc, at(doc, position)),
    provideCallHierarchyIncomingCalls: async item => (await places(item.name, index => index > 0))
      .map(({ doc, row, range }) => new CallHierarchyIncomingCall(call(doc, row[0]), [range])),
    provideCallHierarchyOutgoingCalls: async item => (await places(item.name, index => !index))
      .flatMap(({ doc, row }) => row.slice(1).map(entry => new CallHierarchyOutgoingCall(call(doc, entry), [entry.range]))),
  });
  languages.registerTypeHierarchyProvider('plaintext', {
    prepareTypeHierarchy: (doc, position) => type(doc, at(doc, position)),
    provideTypeHierarchySupertypes: async item => (await places(item.name, index => index > 0))
      .map(({ doc, row }) => type(doc, row[0])),
    provideTypeHierarchySubtypes: async item => (await places(item.name, index => !index))
      .flatMap(({ doc, row }) => row.slice(1).map(entry => type(doc, entry))),
  });
  languages.registerCodeLensProvider('plaintext', {
    async provideCodeLenses(doc) {
      const [first] = words(doc, 0);
      const found = await locations(doc, first.range.start);
      return [new CodeLens(first.range, {
        title: found.length + ' references', command: 'editor.action.showReferences',
        arguments: [doc.uri, first.range.start, found],
      })];
    },
  });
};
