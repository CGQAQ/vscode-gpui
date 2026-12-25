// Changes to the file of a task: the answer to the question about its output,
// and an entry for a task of an extension. Comments stay as they are.
import { existsSync } from 'node:fs';
import { mkdir, readFile, rename, rm, stat, writeFile } from 'node:fs/promises';
import { randomUUID } from 'node:crypto';
import { dirname, join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { findNodeAtLocation, parse, parseTree } from 'vs/base/common/json.js';
import { applyEdits, setProperty } from 'vs/base/common/jsonEdit.js';
import { URI } from 'vs/base/common/uri.js';
import { PositionOffsetTransformer } from 'vs/editor/common/core/text/positionToOffset.js';

/** Where a task is: `path`, the `list` in the file and the `index` there, or none for a file that is one task.
 * With its `label`, or a `guess` before its extension says it, and whether the name alone puts it into its group
 * and the file says how to read its output. */
export const place = Symbol('Place in its file');

const HINT = ['\t// See https://go.microsoft.com/fwlink/?LinkId=733558 ', '\t// for the documentation about the tasks.json format'];
const isDirtyText = 'Unable to write into tasks configuration file because the file has unsaved changes. Please save it first and then try again.';
const brokenText = 'The current task configuration has errors. Please fix the errors first before customizing a task.';

/** What tasks.json says about a task of an extension. */
export function entryOf(task, label, properties) {
  const { problemMatchers: matchers, group, detail } = task;
  return {
    ...task.definition, ...matchers?.length ? { problemMatcher: matchers } : {},
    ...group ? { group: group.isDefault ? { kind: group._id, isDefault: group.isDefault } : group._id } : {},
    ...matchers?.length ? {} : { problemMatcher: [] }, label, ...detail === undefined ? {} : { detail }, ...properties,
  };
}

/** A new file with one task. */
export function newText(entry, { insertSpaces, tabSize }) {
  const text = ['{', ...HINT].join('\n') + JSON.stringify({ version: '2.0.0', tasks: [entry] }, null, '\t').slice(1);
  return insertSpaces ? text.replace(/^\t+/gm, tabs => ' '.repeat(tabs.length * tabSize)) : text;
}

const pathOf = ({ list, index }) => index === undefined ? list : [...list, index];

/** The text with other `properties` for the task at a place, or with one more `entry`, and where that task is then. */
export function changed(text, { list, index }, { properties = {}, entry }, format) {
  const options = { ...format, eol: text.includes('\r\n') ? '\r\n' : '\n' };
  const set = (path, value) => { text = applyEdits(text, setProperty(text, path, value, options)); };
  if (entry) {
    const old = findNodeAtLocation(parseTree(text), list);
    if (old?.type === 'array') set([...list, -1], entry);
    else set(list, [entry]);
    index = old?.children?.length ?? 0;
  } else for (const [key, value] of Object.entries(properties)) set([...pathOf({ list, index }), key], value);
  return { text, index };
}

/** Where the task is in the text, to select it. */
export function rangeOf(text, at) {
  const node = findNodeAtLocation(parseTree(text), pathOf(at));
  if (!node) return;
  const lines = new PositionOffsetTransformer(text);
  const from = lines.getPosition(node.offset), to = lines.getPosition(node.offset + node.length);
  return { startLineNumber: from.lineNumber, startColumn: from.column, endLineNumber: to.lineNumber, endColumn: to.column };
}

export function createCustomizer({ folderOf, setting, isDirty, textOf, show }) {
  const format = () => ({ insertSpaces: setting('editor.insertSpaces') !== false, tabSize: setting('editor.tabSize') || 4 });

  async function replace(path, text) {
    const temp = path + '.' + randomUUID();
    await mkdir(dirname(path), { recursive: true });
    const mode = existsSync(path) ? (await stat(path)).mode : undefined;
    try {
      await writeFile(temp, text, { flag: 'wx', mode });
      await rename(temp, path);
    } finally {
      await rm(temp, { force: true });
    }
  }

  /** Changes the file. Gives what shows the task in it. */
  async function write(task, label, properties) {
    const at = task[place] ?? { path: join(folderOf(task).uri.fsPath, '.vscode', 'tasks.json'), list: ['tasks'] };
    const entry = task[place] ? undefined : entryOf(task, label, properties);
    if (isDirty(at.path)) throw new Error(isDirtyText);
    let text, index = 0;
    if (existsSync(at.path)) {
      const before = await readFile(at.path, 'utf8'), errors = [], bom = before.startsWith('\uFEFF') ? '\uFEFF' : '';
      parse(before.slice(bom.length), errors, { allowTrailingComma: true });
      if (errors.length) throw new Error(brokenText);
      ({ text, index } = changed(before.slice(bom.length), at, { properties, entry }, format()));
      text = bom + text;
    } else text = newText(entry, format());
    await replace(at.path, text);
    return () => open({ ...at, index }, text);
  }

  async function open(at, written) {
    // An editor that has the file reads it again in a moment.
    for (let i = 0; written && i < 40 && ![undefined, written].includes(textOf(at.path)); i++) await pause(50);
    const text = (written ?? await readFile(at.path, 'utf8')).replace(/^\uFEFF/, '');
    await show(URI.file(at.path), { selection: rangeOf(text, at), pinned: false });
  }

  return { write, open: task => open(task[place]) };
}
