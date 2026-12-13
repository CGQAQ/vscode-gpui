const v = require('vscode');
const { join } = require('node:path');
const registerLanguage = require('../language.cjs');
const stylesheetSettings = require('./settings.cjs');

const config = doc => v.workspace.getConfiguration(doc.languageId, doc);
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
  registerLanguage(v, context, {
    languages: ['css', 'scss', 'less'], triggers: ['/', '-', ':'],
    workerPath: join(__dirname, 'worker.mjs'), format, localFeatures: true,
    snapshot: doc => ({ settings: stylesheetSettings(config(doc)) }),
    validate: doc => config(doc).get('validate', true),
  });
};
