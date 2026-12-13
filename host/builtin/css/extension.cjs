const v = require('vscode');
const { join } = require('node:path');
const registerLanguage = require('../language.cjs');

const config = doc => v.workspace.getConfiguration(doc.languageId, doc);
function snapshot(doc) {
  const cfg = config(doc);
  const rules = cfg.get('lint', {});
  const lint = Object.fromEntries(Object.entries(rules ?? {})
    .filter(([, value]) => ['ignore', 'warning', 'error'].includes(value)));
  if (Array.isArray(rules?.validProperties)) {
    lint.validProperties = rules.validProperties.filter(name => typeof name === 'string');
  }
  return { settings: {
    validate: cfg.get('validate', true), lint,
    completion: {
      triggerPropertyValueCompletion: cfg.get('completion.triggerPropertyValueCompletion', true),
      completePropertyWithSemicolon: cfg.get('completion.completePropertyWithSemicolon', true),
    },
    hover: {
      documentation: cfg.get('hover.documentation', true),
      references: cfg.get('hover.references', true),
    },
  } };
}
function format(doc) {
  const cfg = config(doc);
  if (!cfg.get('format.enable', true)) return;
  const result = {};
  for (const key of ['newlineBetweenSelectors', 'newlineBetweenRules', 'spaceAroundSelectorSeparator', 'preserveNewLines']) {
    const value = cfg.get('format.' + key);
    if (typeof value === 'boolean') result[key] = value;
  }
  const style = cfg.get('format.braceStyle');
  if (style === 'collapse' || style === 'expand') result.braceStyle = style;
  const count = cfg.get('format.maxPreserveNewLines');
  if (Number.isInteger(count) && count >= 0 && count <= 100) result.maxPreserveNewLines = count;
  return result;
}

exports.activate = context => {
  const { selector, query, range, position, span, edit } = registerLanguage(v, context, {
    languages: ['css', 'scss', 'less'], triggers: ['/', '-', ':'],
    workerPath: join(__dirname, 'service.mjs'), snapshot, format,
    validate: doc => config(doc).get('validate', true),
  });
  function changes(doc, edits) {
    if (!edits?.length) return;
    const result = new v.WorkspaceEdit();
    result.set(doc.uri, edits.map(edit));
    return result;
  }
  context.subscriptions.push(
    v.languages.registerDefinitionProvider(selector, {
      async provideDefinition(doc, pos, token) {
        const result = await query(doc, 'definition', { position: position(pos) }, token);
        if (result) return new v.Location(doc.uri, range(result));
      },
    }),
    v.languages.registerReferenceProvider(selector, {
      async provideReferences(doc, pos, { includeDeclaration }, token) {
        const items = await query(doc, 'references', { position: position(pos), includeDeclaration }, token);
        return items?.map(item => new v.Location(doc.uri, range(item.range)));
      },
    }),
    v.languages.registerDocumentHighlightProvider(selector, {
      async provideDocumentHighlights(doc, pos, token) {
        const items = await query(doc, 'highlights', { position: position(pos) }, token);
        return items?.map(item => new v.DocumentHighlight(range(item.range), item.kind - 1));
      },
    }),
    v.languages.registerRenameProvider(selector, {
      async prepareRename(doc, pos, token) {
        const result = await query(doc, 'prepareRename', { position: position(pos) }, token);
        if (result) return range(result);
      },
      async provideRenameEdits(doc, pos, newName, token) {
        return changes(doc, await query(doc, 'rename', { position: position(pos), newName }, token));
      },
    }),
    v.languages.registerCodeActionsProvider(selector, {
      async provideCodeActions(doc, selection, context, token) {
        if (context.only && !context.only.contains(v.CodeActionKind.QuickFix)) return;
        const actions = await query(doc, 'actions', { range: span(selection) }, token);
        return actions?.map(({ title, edits }) => {
          const action = new v.CodeAction(title, v.CodeActionKind.QuickFix);
          action.edit = changes(doc, edits);
          return action;
        });
      },
    }, { providedCodeActionKinds: [v.CodeActionKind.QuickFix] }),
  );
};
