// The indentation of all cells. As in VS Code, a choice is kept in the setting
// for the editors in notebooks and does not belong to one file.
import { ConfigurationTarget } from 'vs/platform/configuration/common/configuration.js';
import { plain } from './notebook-texts.mjs';
import { resourceOf } from './texts.mjs';
import { say } from './words.mjs';

const key = 'notebook.editorOptionsCustomizations';
const rows = [
  ['indentUsingTabs', say('Indent Using Tabs'), say('change view')],
  ['indentUsingSpaces', say('Indent Using Spaces')],
  ['changeTabDisplaySize', say('Change Tab Display Size')],
  ['convertIndentationToTabs', say('Convert Indentation to Tabs'), say('convert file')],
  ['convertIndentationToSpaces', say('Convert Indentation to Spaces')],
];

/** Edits that write the space before each line of a cell in the other way. */
export function converted(source, tabSize, toSpaces) {
  const spaces = ' '.repeat(tabSize);
  return plain(source).split('\n').flatMap((line, index) => {
    const before = line.match(/^\s*/)[0];
    const text = toSpaces ? before.replaceAll('\t', spaces) : before.replaceAll(spaces, '\t');
    return text === before ? []
      : [{ range: { startLineNumber: index + 1, startColumn: 1, endLineNumber: index + 1, endColumn: before.length + 1 }, text }];
  });
}

export function createNotebookIndentation({ configuration, request, saveSetting, texts, about }) {
  const current = () => {
    const { workspace, userLocal } = configuration;
    const [target, value] = [[ConfigurationTarget.WORKSPACE, workspace], [ConfigurationTarget.USER, userLocal]]
      .map(([target, model]) => [target, model.getValue(key)]).find(([, value]) => value !== undefined) ?? [ConfigurationTarget.USER, {}];
    return { target, value: value !== null && typeof value === 'object' ? value : {} };
  };
  const keep = change => {
    const { target, value } = current();
    return saveSetting(target, key, { ...value, ...change });
  };

  async function choose() {
    const items = rows.map(([, label, group], handle) => ({ handle, label, group }));
    const { ok, value } = await request({ type: 'pick', placeholder: say('Select Action'), items });
    return ok ? rows[value]?.[0] : undefined;
  }

  return async function run(book, command) {
    command ??= await choose();
    if (!command || book.closed) return;
    if (command.startsWith('convert')) {
      const toSpaces = command.endsWith('Spaces');
      const edits = book.cells.map(cell => about(book, cell)).flatMap(({ path, text, version, indentation }) =>
        converted(text, indentation.tabSize, toSpaces).map(textEdit => ({ resource: resourceOf(path), versionId: version, textEdit })));
      if (!await texts.apply(edits)) throw new Error('The notebook changed meanwhile. Its indentation stays as it was.');
      return keep({ 'editor.insertSpaces': toSpaces });
    }
    const sizes = Array.from({ length: 8 }, (_, handle) => ({ handle, label: String(handle + 1) }));
    const { ok, value } = await request({ type: 'pick', placeholder: say('Select Tab Size for Current File'), items: sizes });
    if (!ok || !sizes[value]) return;
    const size = value + 1;
    await keep({ 'editor.tabSize': size, 'editor.indentSize': size,
      ...(command !== 'changeTabDisplaySize' && { 'editor.insertSpaces': command === 'indentUsingSpaces' }) });
  };
}
