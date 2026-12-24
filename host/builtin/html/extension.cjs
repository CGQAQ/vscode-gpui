const v = require('vscode');
const { join } = require('node:path');
const createCustomData = require('../custom-data.cjs');
const registerLanguage = require('../language.cjs');
const stylesheetSettings = require('../css/settings.cjs');
const legend = require('./legend.cjs');

const config = doc => v.workspace.getConfiguration('html', doc);
function snapshot(doc) {
  const cfg = config(doc);
  const value = cfg.get('completion.attributeDefaultValue');
  const attributeDefaultValue = ['empty', 'singlequotes'].includes(value) ? value : 'doublequotes';
  const builtins = v.workspace.getConfiguration('codeGPUI', doc);
  const scripts = builtins.get('typescript.enabled', true) !== false;
  const css = builtins.get('css.enabled', true) !== false && stylesheetSettings(v.workspace.getConfiguration('css', doc));
  if (css) css.validate = css.validate && cfg.get('validate.styles', true);
  return { settings: {
    css, scripts, validateScripts: scripts && cfg.get('validate.scripts', true),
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
// How scripts are formatted, or nothing to leave them alone.
function scriptFormat(doc) {
  const unformatted = config(doc).get('format.unformatted');
  const enabled = v.workspace.getConfiguration('codeGPUI', doc).get('typescript.enabled', true) !== false;
  if (!enabled || /\bscript\b/.test(unformatted)) return;
  return { ...v.workspace.getConfiguration('javascript', doc).get('format') };
}
function format(doc) {
  const cfg = config(doc);
  if (!cfg.get('format.enable', true)) return;
  const insertFinalNewline = v.workspace.getConfiguration('files', doc).get('insertFinalNewline') === true;
  const result = { templating: false, insertFinalNewline, scripts: scriptFormat(doc) };
  for (const key of ['unformatted', 'contentUnformatted', 'extraLiners']) {
    const tags = cfg.get('format.' + key);
    if (typeof tags === 'string' && tags.length <= 4096) result[key] = tags;
  }
  // The beautifier knows no scripts of today. TypeScript formats them.
  result.contentUnformatted = (result.contentUnformatted ?? 'pre,code,textarea') + ',script';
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
  const customData = createCustomData(v, context, 'html');
  const { selector, query, range, position } = registerLanguage(v, context, {
    languages: ['html'], triggers: ['<', '=', ' ', '/', '"', "'", ':', '.', '-'],
    workerPath: join(__dirname, 'service.mjs'), snapshot, format,
    localFeatures: true, links: true, validate: () => true, validationSettings: ['html', 'css', 'codeGPUI'],
    prepare: async () => ({ customData: await customData.all() }), onDidChange: customData.onDidChange,
  });
  context.subscriptions.push(
    // A pure query. The workbench rechecks the version and caret before
    // applying the insertion, including across a slow initial activation.
    v.commands.registerCommand('_gpui.html.autoInsert', (path, version, position, character) => {
      const doc = v.window.activeTextEditor?.document;
      const { uri } = doc ?? {};
      if (!uri || (uri.scheme === 'file' ? uri.fsPath : uri.toString()) !== path || doc.languageId !== 'html' || doc.version !== version) return;
      if (!config(doc).get(character === '=' ? 'autoCreateQuotes' : 'autoClosingTags', true)) return;
      return query(doc, 'autoInsert', { position, character });
    }),
    v.languages.registerLinkedEditingRangeProvider(selector, {
      async provideLinkedEditingRanges(doc, pos, token) {
        const items = await query(doc, 'linked', { position: position(pos) }, token);
        if (items?.length) return new v.LinkedEditingRanges(items.map(range));
      },
    }),
    v.languages.registerSignatureHelpProvider(selector, {
      async provideSignatureHelp(doc, pos, token) {
        const data = await query(doc, 'signature', { position: position(pos) }, token);
        if (!data) return;
        const result = new v.SignatureHelp();
        result.activeSignature = data.activeSignature;
        result.activeParameter = data.activeParameter;
        result.signatures = data.signatures.map(item => {
          const sig = new v.SignatureInformation(item.label, item.documentation);
          sig.parameters = item.parameters.map(p => new v.ParameterInformation(p.label, p.documentation));
          return sig;
        });
        return result;
      },
    }, '(', ','),
    v.languages.registerDocumentSemanticTokensProvider(selector, {
      async provideDocumentSemanticTokens(doc, token) {
        const data = await query(doc, 'tokens', {}, token);
        return data && new v.SemanticTokens(new Uint32Array(data));
      },
    }, new v.SemanticTokensLegend(legend.types, legend.modifiers)),
  );
};
