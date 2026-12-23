// Open launch.json. Without the file, write one with what a debugger suggests.
import { existsSync } from 'node:fs';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import { URI } from 'vs/base/common/uri.js';
import { CancellationToken } from 'vs/base/common/cancellation.js';

const HINTS = [
  'Use IntelliSense to learn about possible attributes.',
  'Hover to view descriptions of existing attributes.',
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

export function launchFiles({ workspace, contributions, providers, activate, api, request, docs, send, setting }) {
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

  /** One debugger for the language of the editor, or the one that the user picks. */
  async function chooseDebugger() {
    await activate('onDebug');
    await activate('onDebugInitialConfigurations');
    const language = docs.activeDocument()?.languageId;
    const known = contributions.filter(item => typeof item?.type === 'string');
    const fitting = known.filter(item => language && item.languages?.includes(language));
    if (fitting.length === 1) return fitting[0];
    const helpful = known.filter(item => Array.isArray(item.initialConfigurations) ||
      [...providers.values()].some(provider => provider.initial && provider.type === item.type));
    const items = (fitting.length ? fitting : helpful)
      .map(item => ({ item, label: item.label || item.type })).sort((a, b) => a.label.localeCompare(b.label));
    if (!items.length) {
      send({ type: 'message', level: 'info', text: 'Install an extension that can debug this project first.' });
      return;
    }
    if (items.length === 1) return items[0].item;
    return items[await choose('Select debugger', items.map(({ label }) => label))]?.item;
  }

  async function create(path, folder) {
    const chosen = await chooseDebugger();
    if (!chosen) return;
    const configurations = Array.isArray(chosen.initialConfigurations) ? [...chosen.initialConfigurations] : [];
    for (const [handle, provider] of providers) {
      if (!provider.initial || provider.type !== chosen.type) continue;
      configurations.push(...await api.$provideDebugConfigurations(handle, folder.uri, CancellationToken.None) ?? []);
    }
    const spaces = setting('editor.insertSpaces') === false ? '\t' : ' '.repeat(setting('editor.tabSize') || 4);
    const text = launchText(configurations, { indent: spaces, eol: process.platform === 'win32' ? '\r\n' : '\n' });
    await mkdir(dirname(path), { recursive: true });
    await writeFile(path, text, { flag: 'wx' });
    return text;
  }

  return {
    async open(folderUri, name) {
      if (!workspace.folders.length) {
        return send({ type: 'message', level: 'info', text: 'Please first open a folder in order to do advanced debug configuration.' });
      }
      const folder = await folderFor(folderUri);
      if (!folder) return;
      const path = join(folder.uri.fsPath, '.vscode', 'launch.json');
      const exists = existsSync(path);
      const text = exists ? await readFile(path, 'utf8') : await create(path, folder);
      if (text === undefined) return;
      await docs.showTextDocument(URI.file(path), { selection: placeOf(text, name), pinned: exists ? undefined : true });
    },
  };
}
