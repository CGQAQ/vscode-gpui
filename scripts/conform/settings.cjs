// Settings: how several files are joined, and what a search finds.
exports.modules = { models: 'platform/configuration/common/configurationModels.ts', search: 'workbench/contrib/preferences/browser/preferencesSearch.ts' };
const log = { error() {}, trace() {}, warn() {} };

const names = ['editor.tabSize', 'editor.quickSuggestions', 'files.exclude'];
function joined(code, language, ...layers) {
  const all = layers.map(raw => { const parser = new code.models.ConfigurationModelParser('x', log); parser.parseRaw(raw); return parser.configurationModel; });
  const model = all[0].merge(...all.slice(1)), own = language ? model.override(language) : model;
  return [layers, language, names.map(name => { const value = own.getValue(name); return value === undefined ? [] : [value]; })];
}

/** Which settings a search finds, the best first. */
async function searched(code, text, items) {
  const range = { startLineNumber: 1, startColumn: 1, endLineNumber: 1, endColumn: 2 };
  const settings = items.map(([key, about, words, choices, value], order) => ({ key, order, value, description: about ? [about] : [], keywords: words, enum: choices.length ? choices : undefined, keyRange: range, valueRange: range, descriptionRanges: [range] }));
  const provider = new code.search.LocalSearchProvider(text, { getValue: key => settings.find(setting => setting.key === key).value ?? undefined });
  const model = { filterSettings: (_, group, match) => settings.map(setting => { const found = match(setting); return found && { setting, ...found }; }).filter(Boolean) };
  const { filterMatches: found } = await provider.searchModel(model);
  // The order of SearchResultModel. Only two kinds look at the number of words.
  const score = match => match.matchType & (1 << 4 | 1 << 5) ? match.keyMatchScore : 0;
  found.sort((a, b) => b.matchType - a.matchType || score(b) - score(a) || a.setting.order - b.setting.order);
  return [text, found.map(match => match.setting.key)];
}

exports.examples = async code => {
  const items = [['editor.fontSize', 'Controls the size in pixels.', [], [], 14], ['editor.fontFamily', 'Names of the letters.', ['typeface'], [], 'Consolas'], ['editor.formatOnPaste', 'Formats what is pasted in the editor.', [], [], false], ['editor.formatOnSave', 'Formats a file when it is saved.', [], [], false],
    ['files.autoSave', 'When files are saved.', [], ['off', 'afterDelay', 'onFocusChange'], 'off'], ['files.autoSaveDelay', 'The delay. See files.autoSave.', [], [], 1000], ['terminal.integrated.fontSize', 'The size in pixels in a terminal.', [], [], 14], ['window.zoomLevel', 'Makes everything larger.', [], [], 0], ['workbench.colorTheme', 'The colors.', [], [], 'Dark Modern'], ['http.proxyURL', '', [], [], ''], ['me.es6Mode', '', [], [], 'strict']];
  const searches = ['font size', 'editor.fontSize', 'editor.fontsize: 14', 'fontsi', 'size font', 'edit paste', 'formatOnP', 'edforonpas', 'efs', 'save', 'delay', 'file', 'focus', 'after', 'consolas', 'typeface', 'pixels', 'color theme', 'dark', 'proxy url', 'es 6', '6', 'letters', 'editor nothing', 'zoom window', 'zz', '"font size"', 'when saved'];
  const all = async list => { const rows = []; for (const row of list) rows.push(await row); return rows; };
  return {
    joined: [['', { 'editor.tabSize': 2 }], ['', { editor: { tabSize: 2 } }], ['', { 'editor.tabSize': 1, editor: { tabSize: 2 } }], ['', { editor: { tabSize: 2 }, 'editor.tabSize': 1 }], ['', { editor: { quickSuggestions: { other: 'on' } } }, { 'editor.quickSuggestions': { strings: 'on' } }], ['', { 'files.exclude': { a: true, b: { when: 'x' } } }, { 'files.exclude': { b: { when: 'y' }, c: false } }], ['', { 'editor.quickSuggestions': true }, { 'editor.quickSuggestions': { other: 'on' } }], ['', { 'files.exclude': { a: true } }, { 'files.exclude': null }],
      ['rust', { 'editor.tabSize': 2, '[rust]': { 'editor.tabSize': 3 } }, { 'editor.tabSize': 4 }], ['rust', { '[rust]': { editor: { tabSize: 3 } } }], ['rust', { '[go][rust]': { 'editor.tabSize': 3 }, '[rust]': { 'editor.tabSize': 5 } }], ['rust', { '[rust]': { 'editor.tabSize': 5 }, '[go][rust]': { 'editor.tabSize': 3 } }], ['rust', { 'editor.quickSuggestions': { a: 1 }, '[rust]': { 'editor.quickSuggestions': { b: 2 } } }, { 'editor.quickSuggestions': { a: 3 } }], ['go', { '[rust]': { 'editor.tabSize': 5 } }]].map(([language, ...layers]) => joined(code, language, ...layers)),
    settings: items,
    searched: await all(searches.map(text => searched(code, text, items))),
  };
};
