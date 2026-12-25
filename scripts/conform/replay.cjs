// Run commands by their ids in VS Code's own editor and write down what they
// do. replay.cjs EDITOR INPUT OUT, with the inputs of cases.mjs, fuzz.mjs or
// smart.mjs.
require('./browser.cjs');
const { readFileSync, writeFileSync } = require('node:fs');
const vs = require(process.argv[2]);
const [, , , input, out] = process.argv;
process.on('unhandledRejection', () => {});
const actions = new Map(vs.EditorExtensionsRegistry.getEditorActions().map(a => [a.id, a]));
const parts = new Map(vs.EditorExtensionsRegistry.getEditorContributions().map(c => [c.id, c.ctor]));
const needed = ['editor.contrib.multiCursorController', 'editor.contrib.cursorUndoRedoController', 'editor.contrib.autoIndentOnPaste', 'snippetController2',
  'editor.contrib.bracketMatchingController', 'editor.contrib.smartSelectController'];
const revive = value => Array.isArray(value) ? value.map(revive) : value && typeof value === 'object'
  ? 'regex' in value ? new RegExp(value.regex, value.flags) : Object.fromEntries(Object.entries(value).map(([k, v]) => [k, revive(v)])) : value;
const unfold = settings => { // "editor.comments.insertSpace": the options of the editor
  const options = {};
  for (const [key, value] of Object.entries(settings)) {
    if (key === 'hasTextFocus') continue;
    const names = key.replace(/^editor\./, '').split('.');
    let at = options;
    for (const name of names.slice(0, -1)) at = at[name] ??= {};
    at[names.at(-1)] = value;
  }
  return options;
};
const selected = list => list.map(s => [s.selectionStartLineNumber - 1, s.selectionStartColumn - 1, s.positionLineNumber - 1, s.positionColumn - 1]);
// The shape in which the extension host sends them to the app.
const comments = data => {
  const line = data?.lineComment, block = data?.blockComment, result = {};
  const text = typeof line === 'string' ? line : line?.comment;
  if (text) { result.line = text; if (line.noIndent) result.noIndent = true; }
  if (block) result.block = block;
  return Object.keys(result).length ? result : undefined;
};
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const wait = () => new Promise(done => setImmediate(done));
(async () => {
  const { languageRules } = await import('../../host/src/language-rules.mjs');
  const cases = JSON.parse(readFileSync(input)), done = [], failed = {}, others = [];
  for (const c of cases) {
    const { hasTextFocus, ...set } = c.options;
    const storage = new vs.InMemoryStorageService();
    const services = new vs.ServiceCollection([vs.IStorageService, storage]);
    const run = vs.withAsyncTestCodeEditor(c.text, { ...unfold(c.options), serviceCollection: services }, async (editor, view, instantiation) => {
      const model = editor.getModel();
      if (c.tabs) model.updateOptions({ tabSize: c.tabs.size, indentSize: c.tabs.indent, insertSpaces: c.tabs.spaces, trimAutoWhitespace: c.options.trimAutoWhitespace ?? true });
      if (c.language && c.language !== 'plaintext') {
        instantiation.get(vs.ILanguageService).registerLanguage({ id: c.language });
        model.setLanguage(c.language);
      }
      const rules = revive(c.rules);
      if (rules && Object.keys(rules).length) editor.registerDisposable(instantiation.get(vs.ILanguageConfigurationService).register(c.language ?? 'plaintext', rules));
      editor.registerAndInstantiateContribution(vs.CommonFindController.ID, vs.CommonFindController);
      for (const id of needed) editor.registerAndInstantiateContribution(id, parts.get(id));
      const steps = [];
      let text = model.getValue(), at = [[0, 0, 0, 0]];
      for (const s of c.steps) {
        const from = s.from ?? selected(editor.getSelections());
        if (s.text !== undefined) model.setValue(text = s.text);
        if (!same(from, selected(editor.getSelections()))) editor.setSelections(from.map(([a, b, x, y]) => new vs.Selection(a + 1, b + 1, x + 1, y + 1)));
        const action = actions.get(s.run), command = vs.EditorExtensionsRegistry.getEditorCommand(s.run);
        // Without a field to go to, the keys do something else.
        const field = { jumpToNextSnippetPlaceholder: 'hasNextTabstop', jumpToPrevSnippetPlaceholder: 'hasPrevTabstop' }[s.run];
        if (field && !editor.invokeWithinContext(a => a.get(vs.IContextKeyService)).getContextKeyValue(field)) continue;
        const args = s.run === 'type' && Array.isArray(s.args) ? { text: s.args[0] } : s.run === 'paste' && Array.isArray(s.args) ? { text: s.args[0], pasteOnNewLine: s.args[1], multicursorText: s.args[2] } : s.args;
        if (s.run === 'undo' || s.run === 'redo') await model[s.run]();
        // The workbench has this command. It makes a field of a name that is no variable.
        else if (s.run === 'editor.action.insertSnippet') {
          const { codeSnippet } = new vs.Snippet(false, [], '', '', '', args.snippet, '', vs.SnippetSource.User, '');
          editor.getContribution('snippetController2').insert(codeSnippet);
        }
        else if (action) await editor.runAction(action, args ?? {});
        else if (command) await editor.runCommand(command, args ?? {});
        else editor.trigger('keyboard', s.run, args);
        const now = model.getValue();
        if (s.test && (s.test.text !== now || !same(s.test.selections, selected(editor.getSelections())))) others.push([c.name, s.run, text, JSON.stringify(from), 'test', JSON.stringify(s.test), 'command', JSON.stringify({ text: now, selections: selected(editor.getSelections()) })].join('\n   '));
        steps.push({ ...s.text !== undefined && { text: s.text }, ...!same(from, at) && { from }, run: s.run, ...args && { args }, ...now !== text && { to: now }, at: at = selected(editor.getSelections()),
          ...s.test && (s.test.text !== now || !same(s.test.selections, at)) && { or: { text: s.test.text, at: s.test.selections } } });
        text = now;
      }
      const own = rules && Object.keys(rules).length ? JSON.parse(JSON.stringify(rules, (_, v) => v instanceof RegExp ? { pattern: v.source, flags: v.flags } : v)) : undefined;
      done.push({ name: c.name, ...own && { language: c.language, rules: { ...languageRules(own), brackets: own.brackets }, comments: comments(own.comments) },
        ...!own && c.language !== 'plaintext' && { language: c.language },
        ...Object.keys(set).length && { options: set }, tabs: [c.tabs?.size ?? 4, c.tabs?.spaces ?? true], text: c.text, steps });
    });
    try { await run; } catch (error) { const why = String(error?.message ?? error).split('\n')[0]; (failed[why] ??= []).push(c.name + ' ' + c.steps.map(s => s.run).join()); }
  }
  writeFileSync(out, '[\n' + done.map(c => JSON.stringify(c)).join(',\n') + '\n]\n');
  console.log(done.length, 'cases,', done.reduce((n, c) => n + c.steps.length, 0), 'steps');
  console.log(others.length, 'steps do something else than in the test');
  for (const text of others.slice(0, +process.env.SHOW || 5)) console.log(text);
  for (const [why, names] of Object.entries(failed)) console.log('✖', names.length, why, names.slice(0, 3));
  process.exit();
})();
