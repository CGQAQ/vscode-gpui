// Run bundled tests and write down what they do to a text: every command from
// outside with the text and the selections after it. record.cjs BUNDLE OUT
const { writeFileSync } = require('node:fs');
const run = require('./mocha.cjs');
const [, , bundle, out] = process.argv;
process.on('unhandledRejection', () => {});
const cases = [];
let test, depth = 0;
const byEditor = new WeakMap(), byModel = new WeakMap(), byView = new WeakMap();
const plain = value => {
  try { return value === undefined ? undefined : JSON.parse(JSON.stringify(value, (_, v) => v instanceof RegExp ? { regex: v.source, flags: v.flags } : typeof v === 'function' ? undefined : v)); } catch { return '?'; }
};
const selected = list => (list ?? []).map(s => [s.selectionStartLineNumber - 1, s.selectionStartColumn - 1, s.positionLineNumber - 1, s.positionColumn - 1]);
globalThis.recorder = vs => {
  const snapshot = own => ({ text: own.model.getValue(), selections: selected(own.view.getSelections()) });
  const step = (own, what, body) => {
    if (depth || !own) return body();
    own.known ??= own.rules();
    // What changed without a step, as by a tokenizer or a contribution.
    depth++;
    let result;
    const done = () => { depth--; try { own.steps.push({ ...what, to: snapshot(own) }); } catch { own.broken = true; } };
    try { result = body(); } catch (error) { depth--; own.steps.push({ ...what, error: String(error) }); throw error; }
    if (result && typeof result.then === 'function') return result.then(value => { done(); return value; }, error => { depth--; throw error; });
    done();
    return result;
  };
  const wrap = (owner, name, what, find) => {
    const before = owner[name];
    if (typeof before !== 'function' || before.wrapped) return;
    const f = function (...args) { return step(find(this, args), what(this, args), () => before.apply(this, args)); };
    f.wrapped = true; owner[name] = f;
  };
  const E = vs.TestCodeEditor.prototype, V = vs.ViewModel.prototype, M = vs.TextModel.prototype;
  const editor = self => byEditor.get(self), view = self => byView.get(self), model = self => byModel.get(self);
  const setModel = E.setModel;
  E.setModel = function (m) {
    setModel.call(this, m);
    if (!m) return;
    const languages = this._instantiationService.invokeFunction(a => a.get(vs.ILanguageConfigurationService));
    const own = { name: test?.name, file: test?.file, language: m.getLanguageId(), text: m.getValue(), model: m, view: this._modelData.viewModel, steps: [] };
    own.tabs = { size: m.getOptions().tabSize, indent: m.getOptions().indentSize, spaces: m.getOptions().insertSpaces, trim: m.getOptions().trimAutoWhitespace };
    try { own.options = plain(this._configuration._rawOptions ?? this._configuration.getRawOptions()); } catch { /* the defaults */ }
    own.rules = () => { try { return plain(languages.getLanguageConfiguration(m.getLanguageId()).underlyingConfig); } catch { return undefined; } };
    own.start = selected(own.view.getSelections());
    byEditor.set(this, own); byModel.set(m, own); byView.set(own.view, own);
    cases.push(own);
  };
  const select = args => ({ select: undefined });
  for (const name of ['setSelection', 'setSelections', 'setPosition']) wrap(E, name, select, editor);
  for (const name of ['setSelections', 'setCursorStates']) wrap(V, name, select, view);
  const idOf = c => c.id ?? (c === vs.CoreEditingCommands.Undo ? 'undo' : c === vs.CoreEditingCommands.Redo ? 'redo' : undefined);
  wrap(E, 'runCommand', (_, [c, args]) => ({ run: idOf(c), args: plain(args) }), editor);
  wrap(E, 'runAction', (_, [c, args]) => ({ run: c.id, args: plain(args) }), editor);
  wrap(E, 'trigger', (_, [, id, args]) => ({ run: id, args: plain(args) }), editor);
  wrap(E, 'updateOptions', (_, [o]) => ({ options: plain(o) }), editor);
  for (const name of ['executeCommand', 'executeCommands', 'executeEdits']) wrap(E, name, (_, args) => ({ edit: name, class: args[1]?.constructor?.name, own: plain(args[1]) }), editor);
  // A command can come with rules of its own.
  const ruled = (self, command) => {
    const own = view(self), rules = command?._languageConfigurationService?.getLanguageConfiguration?.(own?.language)?.underlyingConfig;
    if (own && rules) own.known = plain(rules);
    return command;
  };
  const bare = command => { const { _languageConfigurationService, ...own } = command ?? {}; return own; };
  for (const name of ['executeCommand', 'executeCommands', 'executeEdits']) wrap(V, name, (self, args) => ({ edit: name, class: ruled(self, args[0])?.constructor?.name, own: plain(bare(args[0])) }), view);
  for (const name of ['type', 'paste', 'cut', 'compositionType', 'startComposition', 'endComposition']) wrap(V, name, (_, args) => ({ run: name, args: plain(args) }), view);
  for (const name of ['undo', 'redo']) wrap(M, name, () => ({ run: name }), model);
  for (const name of ['setValue', 'applyEdits', 'pushEditOperations', 'setEOL', 'pushEOL', 'updateOptions']) wrap(M, name, (_, args) => ({ model: name, args: plain(args) }), model);
  for (const c of [...Object.values(vs.CoreNavigationCommands), ...Object.values(vs.CoreEditingCommands ?? {})]) if (c?.runCoreEditorCommand)
    wrap(c, 'runCoreEditorCommand', (self, [, args]) => ({ run: self.id, args: plain(args) }), (_, [v]) => view(v));
  globalThis.loaded = () => {
    const brackets = vs.EditorExtensionsRegistry.getEditorContributions().find(c => c.id === 'editor.contrib.bracketMatchingController')?.ctor.prototype;
    if (brackets) for (const [name, args] of [['jumpToBracket'], ['selectToBracket', ([selectBrackets]) => ({ selectBrackets })], ['removeBrackets']])
      wrap(brackets, name, (_, given) => ({ run: 'editor.action.' + name, args: args?.(given) }), self => editor(self._editor));
    for (const id of vs.CommandsRegistry.getCommands().keys()) {
      const command = vs.EditorExtensionsRegistry.getEditorCommand(id);
      for (let p = command; p && p !== Object.prototype; p = Object.getPrototypeOf(p)) for (const [name, find] of [['runCoreEditorCommand', (_, [v]) => view(v)], ['runEditorCommand', (_, [, e]) => editor(e)]])
        if (Object.hasOwn(p, name)) wrap(p, name, (self, args) => ({ run: self.id, args: plain(args.at(-1)?.constructor === Object ? args.at(-1) : undefined) }), find);
    }
    for (const action of vs.EditorExtensionsRegistry.getEditorActions()) for (let p = Object.getPrototypeOf(action); p && p !== Object.prototype; p = Object.getPrototypeOf(p))
      if (Object.hasOwn(p, 'run')) { wrap(p, 'run', (self, [, , args]) => ({ run: self.id, args: plain(args) }), (_, [, e]) => editor(e)); break; }
  };
};
run(bundle, (now, body) => { test = now; depth = 0; return body(); }).then(({ count, failed }) => {
  const list = cases.filter(own => own.steps.some(s => s.run || s.edit)).map(({ model, view, rules, ...own }) => {
    return { ...own, known: undefined, rules: own.known };
  });
  writeFileSync(out, JSON.stringify(list, null, 1));
  console.log(count, 'tests,', failed.length, 'failed,', list.length, 'cases,', list.reduce((n, c) => n + c.steps.length, 0), 'steps');
  for (const [file, name, error] of failed.slice(0, 8)) console.log('✖', file.split('/').at(-1), name, '\n  ', String(error?.stack ?? error).split('\n').slice(0, 4).join('\n   '));
  const ids = {};
  for (const c of list) for (const s of c.steps) { const id = s.run ?? (s.edit ? s.edit + ':' + s.class : s.model ? 'model:' + s.model : s.options ? 'options' : 'select'); ids[id] = (ids[id] ?? 0) + 1; }
  console.log(ids);
  process.exit();
}, error => { console.log('Could not start:', error.stack.split('\n').slice(0, 12).join('\n')); process.exit(1); });
