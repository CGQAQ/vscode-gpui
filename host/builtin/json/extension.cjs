const v = require('vscode');
const { join } = require('node:path');
const registerLanguage = require('../language.cjs');
const contributedSchemas = require('./contributed.cjs');

const folderOf = uri => v.workspace.getWorkspaceFolder(uri)?.uri.fsPath;
const config = doc => v.workspace.getConfiguration('json', doc.uri);

// The files of the editor itself. The host makes their schemas when somebody
// opens one of them, because they name all settings and commands.
const own = [
  [/\/settings\.json$/, ['settings/user', 'settings/profile', 'settings/folder']],
  [/\/keybindings\.json$/, ['keybindings']],
  [/\/launch\.json$/, ['launch', 'tasks']],
  [/\/tasks\.json$/, ['tasks']],
  [/\.code-workspace$/, ['workspaceConfig', 'settings/workspace', 'launch', 'tasks']],
  [/\/(mcp|snippets\/[^/]+)\.json$/, []],
];
const needed = ['hover', 'complete', 'validate'];
let made;
async function prepare(doc, method) {
  const names = needed.includes(method) && own.find(([pattern]) => pattern.test(doc.uri.path))?.[1];
  if (!names) return;
  made ??= v.commands.executeCommand('_workbench.configurationSchemas');
  const { home, schemas } = await made;
  return { home, made: Object.fromEntries(names.map(name => [name, schemas[name]])) };
}

let contributed;
function snapshot(doc, method) {
  contributed ??= contributedSchemas(v.extensions.all);
  const root = folderOf(doc.uri);
  const folders = v.workspace.workspaceFolders?.map(folder => folder.uri.fsPath) ?? [];
  const schemas = config(doc).get('schemas');
  const opened = new Map();
  let remaining = 4 * 1024 * 1024;
  if (root && ['hover', 'complete', 'validate', 'colors'].includes(method)) {
    for (const other of v.workspace.textDocuments) {
      if (other.uri.scheme !== 'file' || !/\.jsonc?$/i.test(other.uri.fsPath) || folderOf(other.uri) !== root) continue;
      const value = other.getText();
      const length = value.length > 512 * 1024 ? Infinity : Buffer.byteLength(value);
      const fits = length <= Math.min(remaining, 512 * 1024);
      opened.set(other.uri.fsPath, fits ? value : null);
      if (fits) remaining -= length;
    }
  }
  return {
    root, folders, opened, contributed,
    schemas: Array.isArray(schemas) ? JSON.parse(JSON.stringify(schemas.slice(0, 128))) : [],
  };
}

exports.activate = context => {
  registerLanguage(v, context, {
    languages: ['json', 'jsonc', 'snippets'], triggers: ['"', ':'],
    workerPath: join(__dirname, 'service.mjs'), snapshot, prepare,
    watch: { glob: '**/*.{json,jsonc}', matches: path => /\.jsonc?$/i.test(path) },
    validate: doc => config(doc).get('validate.enable', true),
    format(doc) {
      const settings = config(doc);
      if (settings.get('format.enable', true)) return { keepLines: settings.get('format.keepLines', false) };
    },
  });
};
