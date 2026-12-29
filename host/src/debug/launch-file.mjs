// Open launch.json. Without the file, write one with what a debugger suggests.
import { mkdir, writeFile } from 'node:fs/promises';
import { dirname } from 'node:path';
import { raceTimeout } from 'vs/base/common/async.js';
import { findNodeAtLocation, parseTree } from 'vs/base/common/json.js';
import { applyEdits, setProperty } from 'vs/base/common/jsonEdit.js';
import { Range } from 'vs/editor/common/core/range.js';
import { PositionOffsetTransformer } from 'vs/editor/common/core/text/positionToOffset.js';
import { CancellationToken } from 'vs/base/common/cancellation.js';
import { isLocal } from '../tasks/computer.mjs';
import { fileUri } from '../texts.mjs';
import { say } from '../words.mjs';
import { launchPath } from './choices.mjs';

const HINTS = [
  say('Use IntelliSense to learn about possible attributes.'),
  say('Hover to view descriptions of existing attributes.'),
  'For more information, visit: https://go.microsoft.com/fwlink/?linkid=830387',
];

/** The text of a new launch.json, as Code - OSS writes it. */
export function launchText(configurations, { indent = '    ', eol = '\n' } = {}) {
  const rows = JSON.stringify(configurations, null, '\t').split('\n').map(line => '\t' + line).join('\n').trim();
  return ['{', ...HINTS.map(hint => '\t// ' + hint), '\t"version": "0.2.0",', '\t"configurations": ' + rows, '}']
    .join('\n').replaceAll('\t', indent).replaceAll('\n', eol);
}

/** The place of a configuration in the file. Line 1 needs no selection. */
export function placeOf(text, name) {
  const at = name ? text.indexOf(JSON.stringify(name)) : -1;
  const line = at < 0 ? 1 : text.slice(0, at).split('\n').length;
  if (line > 1) return { startLineNumber: line, startColumn: 4, endLineNumber: line, endColumn: 4 };
}

/** Make room for a new configuration. Gives the text and the offset of the cursor in it. */
export function roomFor(text, { tabSize = 4, insertSpaces = true, eol = '\n' } = {}, isWorkspace = false) {
  const place = isWorkspace ? ['launch', 'configurations'] : ['configurations'];
  const find = () => findNodeAtLocation(parseTree(text), place);
  if (!find()) text = applyEdits(text, setProperty(text, place, [], { tabSize, insertSpaces, eol }));
  const list = find();
  if (list?.type !== 'array') return;
  const at = list.offset + 1;
  const line = text.slice(text.lastIndexOf('\n', at - 1) + 1, at);
  const [indent] = /^[ \t]*/.exec(line);
  const inner = indent + (insertSpaces ? ' '.repeat(tabSize) : '\t');
  const rest = /^[^\r\n]*/.exec(text.slice(at))[0];
  const after = rest.trimStart();
  const next = after && eol + (after.startsWith(']') ? indent : inner);
  return { text: text.slice(0, at) + eol + inner + next + text.slice(at + rest.length - after.length), cursor: at + eol.length + inner.length };
}

/** The one place where two texts differ. */
export function difference(before, after) {
  const most = Math.min(before.length, after.length);
  let start = 0, end = 0;
  while (start < most && before[start] === after[start]) start++;
  while (end < most - start && before.at(-1 - end) === after.at(-1 - end)) end++;
  return { start, end: before.length - end, text: after.slice(start, after.length - end) };
}

/** `files` reads and writes, also on another computer. */
export function launchFiles({ workspace, computer, files, contributions, isOn, providers, activate, api, request, docs, send, setting, menus, execute, written }) {
  async function choose(title, items) {
    const { ok, value } = await request({ type: 'pick', title, items: items.map((label, handle) => ({ label, handle })) });
    return ok ? value : undefined;
  }

  async function folderFor(uri) {
    const { folders } = workspace;
    const known = uri && folders.find(folder => folder.uri.toString() === uri.toString());
    if (known || folders.length < 2) return known ?? folders[0];
    return folders[await choose('Select a workspace folder to create a launch.json file in', folders.map(f => f.name))];
  }

  function indentation() {
    return { insertSpaces: setting('editor.insertSpaces') !== false, tabSize: setting('editor.tabSize') || 4 };
  }

  /** Show the file. Without it, write one first. */
  async function show(folder, name, { type, preserveFocus } = {}) {
    const path = launchPath(folder);
    const known = await files.read(path), exists = known !== undefined;
    const text = known ?? await create(path, folder, type);
    if (text === undefined) return {};
    const id = await docs.showTextDocument(fileUri(path), { selection: placeOf(text, name), pinned: exists ? undefined : true, preserveFocus });
    return { id, exists };
  }

  /** Start a new configuration in the editor. The suggestions have one for each kind of program. */
  async function insert(id, isWorkspace) {
    const doc = id && docs.editorDocument(id);
    if (!doc) return;
    const before = doc.text;
    const eol = doc.crlf ?? doc.text.includes('\r\n') ? '\r\n' : '\n';
    const room = roomFor(doc.text, { ...indentation(), ...doc.indentation, eol }, isWorkspace);
    if (!room) return;
    const { start, end, text } = difference(doc.text, room.text);
    const [from, to] = [new PositionOffsetTransformer(doc.text), new PositionOffsetTransformer(room.text)];
    const at = to.getPosition(room.cursor);
    const cursor = { line: at.lineNumber - 1, character: at.column - 1 };
    const { anchor = { line: 0, character: 0 }, activePosition = anchor } = doc;
    const range = Range.fromPositions(from.getPosition(start), from.getPosition(end));
    const isDone = await docs.services.MainThreadTextEditors.$tryApplyEdits(id, doc.version, [{ range, text }],
      { selection: { before: [anchor, activePosition], after: [cursor, cursor] } });
    if (!isDone) return;
    // The extension for this language may have to start before it has suggestions.
    await raceTimeout(activate('onLanguage:' + doc.languageId), 5000).catch(() => {});
    // The window may tell about the edit a little later. Nothing helps after the user typed something else.
    if ([before, room.text].includes(docs.editorDocument(id)?.text)) send({ type: 'triggerSuggest', automatic: false });
  }

  /** One debugger for the language of the editor, or the one that the user picks. */
  async function chooseDebugger() {
    await activate('onDebug');
    await activate('onDebugInitialConfigurations');
    const language = docs.activeDocument()?.languageId;
    const known = contributions.filter(item => typeof item?.type === 'string' && isOn(item));
    const fitting = known.filter(item => language && item.languages?.includes(language));
    if (fitting.length === 1) return fitting[0];
    const helpful = known.filter(item => Array.isArray(item.initialConfigurations) ||
      [...providers.values()].some(provider => provider.initial && provider.type === item.type));
    // Some are only for files that already name them, or for one language.
    const isHidden = ({ hiddenWhen }) => typeof hiddenWhen === 'string' && !!hiddenWhen && menus.taskEnabled(hiddenWhen);
    const items = (fitting.length ? fitting : helpful).filter(item => !isHidden(item))
      .map(item => ({ item, label: item.label || item.type })).sort((a, b) => a.label.localeCompare(b.label));
    const more = menus.choices('debug/createConfiguration');
    if (!items.length && !more.length) {
      send({ type: 'message', level: 'info', text: 'Install an extension that can debug this project first.' });
      return;
    }
    if (items.length === 1 && !more.length) return items[0].item;
    const chosen = await choose(say('Select debugger'), [...items.map(({ label }) => label), ...more.map(({ title }) => title)]);
    const command = more[chosen - items.length];
    if (command) await execute(command.id);
    return items[chosen]?.item;
  }

  async function create(path, folder, type) {
    const chosen = type ? contributions.find(item => item.type === type && isOn(item)) : await chooseDebugger();
    if (!chosen) return;
    const configurations = Array.isArray(chosen.initialConfigurations) ? [...chosen.initialConfigurations] : [];
    for (const [handle, provider] of providers) {
      if (!provider.initial || provider.type !== chosen.type) continue;
      configurations.push(...await api.$provideDebugConfigurations(handle, folder.uri, CancellationToken.None) ?? []);
    }
    const { insertSpaces, tabSize } = indentation();
    const spaces = insertSpaces ? ' '.repeat(tabSize) : '\t';
    const text = launchText(configurations, { indent: spaces, eol: computer.platform === 'win32' ? '\r\n' : '\n' });
    if (!isLocal(path)) await files.write(path, text);
    else {
      await mkdir(dirname(path), { recursive: true });
      await writeFile(path, text, { flag: 'wx' });
    }
    written();
    return text;
  }

  async function open(folderUri, name) {
    if (!workspace.folders.length) {
      return send({ type: 'message', level: 'info', text: 'Please first open a folder in order to do advanced debug configuration.' });
    }
    const folder = await folderFor(folderUri);
    return folder && show(folder, name);
  }

  return {
    open,
    /** Show it beside the work of the user, because its configuration needs a change. A new one has what the debugger `type` suggests. */
    async correct(folder, name, type) { await show(folder, name, { type, preserveFocus: true }); },
    /** A new file has the configurations that a debugger suggests. */
    async add(folderUri) {
      const { id, exists } = await open(folderUri) ?? {};
      if (exists) await insert(id, false);
    },
    async addToWorkspace() {
      await insert(await docs.showTextDocument(workspace.configuration), true);
    },
  };
}
