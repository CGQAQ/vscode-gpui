const v = require('vscode');
const { join } = require('node:path');
const { createHash } = require('node:crypto');
const { open } = require('node:fs/promises');
const { constants } = require('node:fs');
const registerLanguage = require('../builtin/language.cjs');
const config = doc => v.workspace.getConfiguration('markdown', doc);
const markdown = doc => doc.uri.scheme === 'file' && doc.languageId === 'markdown';
const organize = v.CodeActionKind.Source.append('organizeLinkDefinitions');

// Stands for the whole workspace in questions that no document asks.
const everywhere = {
  uri: v.Uri.parse('untitled:workspace.md'), languageId: 'markdown', version: 0, isClosed: false, getText: () => '',
};

function snapshot(extensions, doc, method) {
  const cfg = config(doc);
  const level = (key, fallback) => {
    const value = cfg.get('validate.' + key);
    return ['ignore', 'hint', 'warning', 'error'].includes(value) ? value : fallback;
  };
  const fileLinks = level('fileLinks.enabled', 'warning');
  const ignored = cfg.get('validate.ignoredLinks');
  const open = [];
  let budget = 4 * 1024 * 1024, truncated = false;
  const local = ['symbols', 'selection', 'fold', 'highlights', 'linkTarget', 'copied', 'pasted', 'organize'].includes(method);
  for (const other of local ? [] : v.workspace.textDocuments) {
    if (!markdown(other) || other === doc || !v.workspace.getWorkspaceFolder(other.uri)) continue;
    if (!budget || open.length >= 256) { truncated = true; break; }
    const text = other.getText();
    if (text.length > budget) { truncated = true; break; }
    budget -= text.length;
    open.push({ uri: other.uri.toString(), version: other.version, text });
  }
  const roots = (v.workspace.workspaceFolders ?? []).filter(f => f.uri.scheme === 'file').map(({ uri }) => ({
    uri: uri.toString(), encoding: v.workspace.getConfiguration('files', { uri, languageId: 'markdown' }).get('encoding'),
  }));
  return {
    roots, open, truncated, extensions, everywhere: doc === everywhere, settings: {
      validates: cfg.get('validate.enabled', false),
      suggest: cfg.get('suggest.paths.enabled', true),
      extensionStyle: cfg.get('preferredMdPathExtensionStyle', 'auto'),
      headerSuggestions: cfg.get('suggest.paths.includeWorkspaceHeaderCompletions', 'onDoubleHash'),
      validation: {
        validateReferences: level('referenceLinks.enabled', 'warning'),
        validateFragmentLinks: level('fragmentLinks.enabled', 'warning'),
        validateFileLinks: fileLinks,
        validateMarkdownFileLinkFragments: level('fileLinks.markdownFragmentLinks', fileLinks),
        validateUnusedLinkDefinitions: level('unusedLinkDefinitions.enabled', 'hint'),
        validateDuplicateLinkDefinitions: level('duplicateLinkDefinitions.enabled', 'warning'),
        ignoreLinks: Array.isArray(ignored) ? ignored.filter(s => typeof s === 'string' && s.length <= 512).slice(0, 128) : [],
      },
    },
  };
}

async function matchesDisk(uri, change) {
  if (change.version !== -1 || !change.digest || !v.workspace.getWorkspaceFolder(uri)) return false;
  let handle;
  try {
    handle = await open(uri.fsPath, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0));
    const file = await handle.stat();
    if (!file.isFile() || file.size > 2 * 1024 * 1024) return false;
    const bytes = Buffer.alloc(file.size);
    const { bytesRead } = await handle.read(bytes);
    return bytesRead === file.size && createHash('sha256').update(bytes).digest('hex') === change.digest;
  } catch { return false; }
  finally { await handle?.close(); }
}

exports.registerFeatures = context => {
  const extensions = context.extension.packageJSON.contributes.languages[0].extensions.map(ext => ext.slice(1));
  const { selector, query, range, position, edit } = registerLanguage(v, context, {
    languages: ['markdown'], triggers: ['#', '(', '/', '['],
    snapshot: (doc, method) => snapshot(extensions, doc, method),
    // This file is part of the bundle in dist/markdown.
    workerPath: join(__dirname, '../../builtin/markdown/service.mjs'), colors: false,
    validate: doc => config(doc).get('validate.enabled', false),
    watch: { glob: '**/*', matches: () => true },
  });

  const span = ({ start, end }) => ({ start: position(start), end: position(end) });
  const location = item => new v.Location(v.Uri.parse(item.uri), range(item.range));
  async function locations(method, doc, pos, token, includeDeclaration) {
    const items = await query(doc, method, { position: position(pos), includeDeclaration }, token);
    return items?.map(location);
  }

  // Do not apply stale offsets to another buffer which changed in the
  // meantime. The workbench rechecks versions and disk bytes on commit.
  async function current(change) {
    const uri = v.Uri.parse(change.uri);
    const open = v.workspace.textDocuments.find(d => d.uri.toString() === uri.toString());
    return open ? open.version === change.version : await matchesDisk(uri, change);
  }

  async function workspaceEdit(changes) {
    if (!changes?.length) return;
    const result = new v.WorkspaceEdit();
    for (const change of changes) {
      if (!await current(change)) return;
      result.set(v.Uri.parse(change.uri), change.edits.map(edit));
    }
    return result;
  }

  context.subscriptions.push(
    v.languages.registerDocumentLinkProvider(selector, {
      async provideDocumentLinks(doc, token) {
        const items = await query(doc, 'links', {}, token);
        return items?.map(item => {
          const link = new v.DocumentLink(range(item.range), v.Uri.parse(item.target));
          link.tooltip = item.tooltip;
          return link;
        });
      },
    }),
    v.languages.registerDefinitionProvider(selector, {
      provideDefinition: (doc, pos, token) => locations('definition', doc, pos, token),
    }),
    v.languages.registerReferenceProvider(selector, {
      provideReferences: (doc, pos, ctx, token) => locations('references', doc, pos, token, ctx.includeDeclaration),
    }),
    v.languages.registerDocumentHighlightProvider(selector, {
      async provideDocumentHighlights(doc, pos, token) {
        if (!config(doc).get('occurrencesHighlight.enabled', false)) return;
        const items = await query(doc, 'highlights', { position: position(pos) }, token);
        return items?.map(item => new v.DocumentHighlight(range(item.range), (item.kind ?? 1) - 1));
      },
    }),
    v.languages.registerRenameProvider(selector, {
      async prepareRename(doc, pos, token) {
        const value = await query(doc, 'prepareRename', { position: position(pos) }, token);
        if (value) return range(value);
      },
      async provideRenameEdits(doc, pos, newName, token) {
        const found = await query(doc, 'rename', { position: position(pos), newName }, token);
        const edit = await workspaceEdit(found?.changes);
        for (const { oldUri, newUri } of edit ? found.moves : []) edit.renameFile(v.Uri.parse(oldUri), v.Uri.parse(newUri));
        return edit;
      },
    }),
    v.languages.registerWorkspaceSymbolProvider({
      async provideWorkspaceSymbols(search, token) {
        const items = await query(everywhere, 'workspaceSymbols', { query: search }, token);
        return items?.map(item => new v.SymbolInformation(item.name, item.kind - 1, '', location(item.location)));
      },
    }),
    v.languages.registerCodeActionsProvider(selector, {
      async provideCodeActions(doc, selection, ctx, token) {
        if (ctx.only && v.CodeActionKind.Source.contains(ctx.only)) {
          const action = new v.CodeAction(v.l10n.t('Organize link definitions'), organize);
          action.doc = doc;
          return [action];
        }
        const actions = await query(doc, 'actions', { range: span(selection), only: ctx.only?.value }, token);
        const result = [];
        for (const item of actions ?? []) {
          const kind = new v.CodeActionKind(item.kind);
          if (ctx.only && !ctx.only.contains(kind)) continue;
          const action = new v.CodeAction(item.title, kind);
          action.edit = await workspaceEdit(item.changes);
          if (item.disabled) action.disabled = { reason: item.disabled };
          if (item.renames) {
            const { line, character } = item.renames;
            action.command = { command: 'editor.action.rename', title: '', arguments: [[doc.uri, new v.Position(line, character)]] };
          }
          if (action.edit || action.disabled) result.push(action);
        }
        return result;
      },
      async resolveCodeAction(action, token) {
        const { doc } = action;
        const edits = doc && await query(doc, 'organize', {}, token);
        if (edits) {
          action.edit = new v.WorkspaceEdit();
          action.edit.set(doc.uri, edits.map(edit));
        }
        return action;
      },
    }, { providedCodeActionKinds: [organize, v.CodeActionKind.QuickFix, v.CodeActionKind.Refactor] }),
  );
  return { query, span, everywhere, current };
};
