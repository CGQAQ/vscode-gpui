const v = require('vscode');
const { join } = require('node:path');
const registerLanguage = require('../language.cjs');

const config = doc => v.workspace.getConfiguration('html', doc);
function snapshot(doc) {
  const cfg = config(doc);
  const value = cfg.get('completion.attributeDefaultValue');
  const attributeDefaultValue = ['empty', 'singlequotes'].includes(value) ? value : 'doublequotes';
  return { settings: {
    root: v.workspace.getWorkspaceFolder(doc.uri)?.uri.toString(),
    completion: {
      attributeDefaultValue,
      hideAutoCompleteProposals: cfg.get('autoClosingTags', true),
      hideEndTagSuggestions: cfg.get('suggest.hideEndTagSuggestions', false),
      html5: cfg.get('suggest.html5', true),
    },
    hover: { documentation: cfg.get('hover.documentation', true), references: cfg.get('hover.references', true) },
  } };
}
function format(doc) {
  const cfg = config(doc);
  if (!cfg.get('format.enable', true)) return;
  const result = { templating: false };
  for (const key of ['unformatted', 'contentUnformatted', 'extraLiners']) {
    const tags = cfg.get('format.' + key);
    if (typeof tags === 'string' && tags.length <= 4096) result[key] = tags;
  }
  result.contentUnformatted = (result.contentUnformatted ?? 'pre,code,textarea') + ',script,style';
  const indent = cfg.get('format.wrapAttributesIndentSize');
  if (Number.isInteger(indent) && indent >= 0 && indent <= 32) result.wrapAttributesIndentSize = indent;
  for (const key of ['indentInnerHtml', 'indentEmptyLines', 'preserveNewLines', 'endWithNewline']) {
    const value = cfg.get('format.' + key);
    if (typeof value === 'boolean') result[key] = value;
  }
  const wrap = cfg.get('format.wrapAttributes');
  if (['auto', 'force', 'force-aligned', 'force-expand-multiline', 'aligned-multiple', 'preserve', 'preserve-aligned'].includes(wrap)) {
    result.wrapAttributes = wrap;
  }
  for (const key of ['wrapLineLength', 'maxPreserveNewLines']) {
    const value = cfg.get('format.' + key);
    if (Number.isInteger(value) && value >= 0 && value <= 10000) result[key] = value;
  }
  return result;
}

exports.activate = context => {
  const { selector, query, range, position, edit } = registerLanguage(v, context, {
    languages: ['html'], triggers: ['<', '=', ' ', '/', '"', "'", ':'],
    workerPath: join(__dirname, 'service.mjs'), snapshot, format, colors: false,
  });
  context.subscriptions.push(
    // A pure query. The workbench rechecks the version and caret before
    // applying the insertion, including across a slow initial activation.
    v.commands.registerCommand('_gpui.html.autoInsert', (path, version, position, character) => {
      const doc = v.window.activeTextEditor?.document;
      if (doc?.uri.scheme !== 'file' || doc.uri.fsPath !== path || doc.languageId !== 'html' || doc.version !== version) return;
      if (!config(doc).get(character === '=' ? 'autoCreateQuotes' : 'autoClosingTags', true)) return;
      return query(doc, 'autoInsert', { position, character });
    }),
    v.languages.registerLinkedEditingRangeProvider(selector, {
      async provideLinkedEditingRanges(doc, pos, token) {
        const items = await query(doc, 'linked', { position: position(pos) }, token);
        if (items?.length) return new v.LinkedEditingRanges(items.map(range));
      },
    }),
    v.languages.registerDocumentHighlightProvider(selector, {
      async provideDocumentHighlights(doc, pos, token) {
        const items = await query(doc, 'highlights', { position: position(pos) }, token);
        return items?.map(item => new v.DocumentHighlight(range(item.range), item.kind - 1));
      },
    }),
    v.languages.registerReferenceProvider(selector, {
      async provideReferences(doc, pos, { includeDeclaration }, token) {
        const items = await query(doc, 'highlights', { position: position(pos) }, token);
        return items?.slice(includeDeclaration ? 0 : 1).map(item => new v.Location(doc.uri, range(item.range)));
      },
    }),
    v.languages.registerDefinitionProvider(selector, {
      async provideDefinition(doc, pos, token) {
        const target = await query(doc, 'definition', { position: position(pos) }, token);
        if (target) return new v.Location(doc.uri, range(target));
      },
    }),
    v.languages.registerRenameProvider(selector, {
      async prepareRename(doc, pos, token) {
        const items = await query(doc, 'highlights', { position: position(pos) }, token);
        return items?.map(item => range(item.range)).find(r => r.contains(pos));
      },
      async provideRenameEdits(doc, pos, newName, token) {
        const edits = await query(doc, 'rename', { position: position(pos), newName }, token);
        if (!edits?.length) return;
        const result = new v.WorkspaceEdit();
        result.set(doc.uri, edits.map(edit));
        return result;
      },
    }),
    v.languages.registerDocumentLinkProvider(selector, {
      async provideDocumentLinks(doc, token) {
        const items = await query(doc, 'links', {}, token);
        return items?.map(item => new v.DocumentLink(range(item.range), v.Uri.parse(item.target)));
      },
    }),
  );
};
