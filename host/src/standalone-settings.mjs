// launch.json, tasks.json and mcp.json are settings with a file of their own:
// `getConfiguration('launch').get('configurations')` reads launch.json.
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { parse } from 'vs/base/common/json.js';

const kinds = ['tasks', 'launch', 'mcp'];
const object = value => !!value && typeof value === 'object' && !Array.isArray(value);

export const userTasks = dataDir => process.env.CODE_GPUI_USER_TASKS || join(dataDir, 'tasks.json');

/** The files of a folder, by the name of their setting. */
export const folderFiles = folder => new Map(kinds.map(kind => [kind, join(folder.uri.fsPath, '.vscode', kind + '.json')]));

/** `['launch', 'configurations']` for `launch.configurations`. */
export function standalone(key) {
  const kind = kinds.find(kind => key === kind || key.startsWith(kind + '.'));
  return kind && [kind, ...key === kind ? [] : [key.slice(kind.length + 1)]];
}

/** The text of a file that is not there yet. */
export const newFile = kind => kind === 'tasks' ? '{\n\t"version": "2.0.0",\n\t"tasks": []\n}' : '{}';

/** Values with the names that settings have. What can't be read is left out. */
export function named(kind, raw) {
  if (!object(raw)) return {};
  return Object.fromEntries(Object.entries(raw).filter(([key]) => key !== '__proto__').map(([key, value]) => [kind + '.' + key, value]));
}

/** What such a file says as settings. */
export const standaloneSettings = (kind, text) => named(kind, parse(text.replace(/^\uFEFF/, ''), [], { allowTrailingComma: true }));

export function readStandalone(files) {
  const values = {};
  for (const [kind, path] of files) {
    if (!existsSync(path)) continue;
    let text;
    try { text = readFileSync(path, 'utf8'); } catch { continue; }
    Object.assign(values, standaloneSettings(kind, text));
  }
  return values;
}
