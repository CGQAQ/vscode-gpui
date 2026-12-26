const v = require('vscode');
const { join } = require('node:path');
const registerLanguage = require('../language.cjs');
const createAssociations = require('./associations.cjs');
const createDownloads = require('./downloads.cjs');
const createStatus = require('./status.cjs');
const trusted = require('./trusted.cjs');

// The files of the editor itself. The host makes their schemas when somebody
// opens one of them, because they name all settings and commands.
const own = [
  [/\/settings\.json$/, ['settings/user', 'settings/profile', 'settings/machine', 'settings/folder']],
  [/\/keybindings\.json$/, ['keybindings']],
  [/\/launch\.json$/, ['launch', 'tasks']],
  [/\/tasks\.json$/, ['tasks']],
  [/\.code-workspace$/, ['workspaceConfig', 'settings/workspace', 'launch', 'tasks']],
  [/\/(mcp|snippets\/[^/]+)\.json$/, []],
];
const needed = ['hover', 'complete', 'validate', 'colors', 'schemas'];
let made;
const makeSchemas = () => made ??= v.commands.executeCommand('_workbench.configurationSchemas');
async function ownSchemas(doc) {
  const names = own.find(([pattern]) => pattern.test(doc.uri.path))?.[1];
  if (!names) return;
  const { home, schemas } = await makeSchemas();
  // Every server of VS Code has its settings in such a folder.
  const machine = doc.uri.scheme === 'vscode-remote' ? 'data/Machine' : undefined;
  return { home, machine, made: Object.fromEntries(names.map(name => [name, schemas[name]])) };
}

const config = doc => v.workspace.getConfiguration('json', doc.uri);

// Schemas that are open count with what isn't saved yet.
function openSchemas() {
  const opened = new Map();
  let remaining = 4 * 1024 * 1024;
  for (const doc of v.workspace.textDocuments) {
    if (!doc.isDirty || doc.uri.scheme !== 'file' || !/\.jsonc?$/i.test(doc.uri.fsPath)) continue;
    const text = doc.getText();
    if (text.length > remaining) continue;
    opened.set(doc.uri.fsPath, text);
    remaining -= text.length;
  }
  return opened;
}

const limit = value => Math.trunc(Math.max(0, Number(value))) || 5000;
function limits(doc, method) {
  const languageId = doc.languageId === 'json' ? 'json' : 'jsonc';
  const editor = name => limit(v.workspace.getConfiguration('editor', { languageId }).get(name));
  switch (method) {
    case 'symbols': return limit(v.workspace.getConfiguration('json').get('maxItemsComputed'));
    case 'fold': return editor('foldingMaximumRegions');
    case 'colors': return editor('colorDecoratorsLimit');
  }
}

/** Other extensions can say that a language is written in JSON. */
function participants() {
  const names = v.extensions.all.flatMap(({ packageJSON }) => {
    const list = packageJSON?.contributes?.jsonLanguageParticipants;
    return Array.isArray(list) ? list.map(item => item?.languageId) : [];
  });
  return [...new Set(['json', 'jsonc', 'snippets', ...names.filter(name => typeof name === 'string')])];
}

function formatting(doc, { tabSize = 4, insertSpaces = true } = {}) {
  const files = v.workspace.getConfiguration('files', doc);
  return {
    tabSize: Number(tabSize) || 4, insertSpaces: Boolean(insertSpaces),
    trimTrailingWhitespace: files.get('trimTrailingWhitespace'),
    trimFinalNewlines: files.get('trimFinalNewlines'),
    insertFinalNewline: files.get('insertFinalNewline'),
  };
}

exports.activate = context => {
  const languages = participants();
  let json, status;
  const associations = createAssociations(context, () => json.refresh());
  const downloads = createDownloads(context, associations.names);
  const again = () => {
    downloads.reset();
    associations.forget();
    json.refresh();
  };
  // Before the listener that checks all files again.
  context.subscriptions.push(v.workspace.onDidChangeConfiguration(event => {
    if (event.affectsConfiguration('http')) again();
    else if (event.affectsConfiguration('json')) {
      downloads.reset();
      associations.forget();
    }
  }));
  json = registerLanguage(v, context, {
    languages, triggers: ['"', ':'], links: true, validationSettings: ['json', ...languages],
    workerPath: join(__dirname, 'service.mjs'),
    snapshot: (doc, method) => ({ limit: limits(doc, method), ...needed.includes(method) && { opened: openSchemas() } }),
    async prepare(doc, method) {
      if (needed.includes(method)) return { associations: await associations.all(), ...await ownSchemas(doc) };
    },
    loaded: downloads.loaded, load: downloads.load,
    watch: { glob: '**/*.{json,jsonc}', matches: path => /\.jsonc?$/i.test(path), changed: downloads.changed },
    validate: doc => config(doc).get('validate.enable', true),
    validated: (doc, problems) => status?.validated(doc, problems),
    outlined: (doc, items) => status?.outlined(doc, items, limits(doc, 'symbols')),
    format(doc) {
      const settings = config(doc);
      if (settings.get('format.enable', true)) return { ...formatting(doc), keepLines: settings.get('format.keepLines', false) };
    },
  });
  status = createStatus(context, { languages, associations, schemasOf: doc => json.query(doc, 'schemas') });

  const command = (id, run) => v.commands.registerCommand(id, run);
  context.subscriptions.push(
    command('_json.retryResolveSchema', again),
    command('_json.configureTrustedDomains', trusted.configure),
    command('json.clearCache', async () => {
      await downloads.clearCache();
      json.refresh();
      v.window.showInformationMessage('JSON schema cache cleared.');
    }),
    command('json.sort', async () => {
      const editor = v.window.activeTextEditor;
      if (!editor || !languages.includes(editor.document.languageId)) return;
      const edits = await json.query(editor.document, 'sort', { options: formatting(editor.document, editor.options) });
      const done = edits && await editor.edit(change => {
        for (const { range, newText } of edits) change.replace(json.range(range), newText);
      });
      if (!done) v.window.showErrorMessage('Failed to sort the JSONC document, please consider opening an issue.');
    }),
  );
};
