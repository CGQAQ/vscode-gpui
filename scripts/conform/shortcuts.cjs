// Shortcuts and their file: how it is read and changed, the names of keys, and what a search finds.
exports.modules = {
  json: 'base/common/json.ts', edit: 'base/common/jsonEdit.ts', parser: 'base/common/keybindingParser.ts',
  keys: 'platform/keybinding/common/usLayoutResolvedKeybinding.ts', shortcuts: 'workbench/services/preferences/browser/keybindingsEditorModel.ts',
};
const systems = { windows: 1, mac: 2, linux: 3 };

/** The value that Code - OSS makes of a text, if any, and whether it is sound. */
function read(code, text) {
  const errors = [], value = code.json.parse(text, errors);
  return [text, value === undefined ? [] : [value], errors.length === 0];
}

/** Without a value, the place goes away. */
function changed(code, text, path, value, tab = 4, eol = '\n') {
  const style = { tabSize: tab || 4, insertSpaces: tab > 0, eol };
  return [text, path, value === undefined ? [] : [value], [tab, eol], code.edit.applyEdits(text, code.edit.setProperty(text, path, value, style))];
}

const resolved = (code, text, os) => { const keys = code.parser.KeybindingParser.parseKeybinding(text); return keys ? code.keys.USLayoutResolvedKeybinding.resolveKeybinding(keys, os)[0] : undefined; };

/** Which shortcuts a search finds. */
function listed(code, system, text, rows) {
  const model = new code.shortcuts.KeybindingsEditorModel(systems[system], {}, {});
  model._keybindingItems = rows.map(([command, commandLabel, keys, when, source], row) => ({ row, command, commandLabel, when, source, keybinding: keys ? resolved(code, keys, systems[system]) : undefined, keybindingItem: {} }));
  return [system, text, model.fetch(text).map(entry => entry.keybindingItem.row)];
}

const shortcuts = [['workbench.action.files.saveAll', 'File: Save All', 'ctrl+k s', '', 'System'], ['openFile', 'File: Open File...', 'ctrl+o', 'isMac && editorTextFocus', 'System'], ['editor.action.format', 'Format Document', 'ctrl+shift+f', 'editorTextFocus && !editorReadonly', 'User'],
  ['git.pull', 'Git: Pull (Rebase)', 'alt+left', '', 'System'], ['cursorLeft', '', 'left', 'textInputFocus', 'System'], ['list.down', '', 'ctrl+k ctrl+down', '', 'System'], ['x.none', 'Go to Nothing', '', '', 'System'], ['x.meta', 'Meta', 'meta+shift+/', '', 'User'], ['x.fr', 'Ouvrir les préférences', 'e', '', 'User']];

/** Random searches in random shortcuts, to look for differences. */
exports.many = (code, count, next) => {
  const pick = list => list[next() * list.length | 0], few = (list, most) => Array.from({ length: 1 + next() * most | 0 }, () => pick(list));
  const held = ['ctrl+', 'shift+', 'alt+', 'meta+', 'ctrl+shift+', 'ctrl+alt+', ''], keys = ['a', 'f', 'k', 's', '1', '/', '-', 'left', 'right', 'delete', 'escape', 'enter', 'f1', 'f12', 'pageup', 'space', 'home'], one = () => pick(held) + pick(keys);
  const parts = ['editor', 'action', 'openFile', 'saveAll', 'git', 'pull', 'x', 'goToLine', 'HTTP'], titles = ['Git:', 'File:', 'Open', 'Save', 'All', 'Go', 'to', 'Line...', '(x)', 'Fold', 'é'], conditions = ['editorTextFocus', '!isMac', 'x == a', 'inView'];
  const words = ['ctrl', 'control', 'Shift', 'alt', 'option', 'meta', 'windows', 'cmd', 'command', 'super', ...keys, 'LeftArrow', 'arrow', 'page', 'del', 'esc', 'of', 'gtl', 'sa', 'fi', 'ope', 'file', 'git', 'text', 'gp', 'user', 'sys', 'http', 'é', 'e'];
  const rows = Array.from({ length: 300 }, () => [few(parts, 3).join('.'), next() < .8 ? few(titles, 4).join(' ') : '', next() < .8 ? next() < .3 ? `${one()} ${one()}` : one() : '', next() < .4 ? few(conditions, 2).join(' && ') : '', pick(['System', 'User'])]);
  return { shortcuts: rows, listed: Array.from({ length: count }, () => {
    let text = next() < .3 ? next() < .3 ? `${one()} ${one()}` : one() : few(words, 3).join(pick([' ', ' ', '+'])); if (next() < .2) text = `"${text}"`; if (next() < .05) text = `@keybinding:${text}`; if (next() < .05) text = `@source:user ${text}`;
    return listed(code, pick(Object.keys(systems)), text, rows);
  }) };
};

exports.examples = code => {
  const tab = '\t', open = '{\n    "a": 1, // one\n    /* two */\n    "b": {"c": [1, 2]}\n}\n';
  const words = ['save', 'save all', 'File: S', 'fs', 'of', 'openf', 'files.save', 'ile', 'l ile', 'pull rebase', 'gp', 'editor', 'isMac', 'user', 'ctrl', 'control k', 'ctrl shift f', 'shift ctrl f', 'ctrl+shift+f', 'f', 'k', 's', 'left', 'arrow', 'LeftArrow', 'alt left', 'option left', 'meta', 'windows', 'cmd', '"ctrl+k"', '"ctrl k"', '"ctrl"', '"left"', '"ctrl+k s"', '"ctrl+k ctrl+down"', 'ctrl+k ctrl+down', 'down', '@keybinding:ctrl+k', '@keybinding:ctrl+k save', '@source:user f', '/', 'pref', 'préf', 'é', 'e'];
  const keys = ['ctrl+a', 'shift+alt+ctrl+meta+z', 'CTRL+K Ctrl+S', 'ctrl-k', 'meta+,', 'win+left', 'cmd+k cmd+left', ...['right', 'up', 'down', 'escape', 'enter', 'backspace', 'tab', 'space', 'delete', 'insert', 'home', 'end', 'pageup', 'pagedown', 'f1', 'f19', 'capslock', 'numlock', 'scrolllock', 'contextmenu', 'browserback', 'browserforward', '-', '=', '[', ']', '\\', ';', '\'', '`', '.', '/', '0', 'oem_1', 'oem_7', 'oem_minus', 'oem_plus'].map(key => `alt+${key}`)];
  return {
    read: ['{}', '', '// a', '{"a": 1,}', '[1, 2,]', '{,}', '{"a": 1,, "b": 2}', '{"a" 1, "b": 2}', '{"a": , "b": 2}', '{"a": 1', '{"a": [1, {"b": 2}', '{"a": 1} x', '{a: 1, "b": 2}', '{"a": 01}', '{"a": "x\n"}', '{"a": /* c */ 1 // d\n}', '{"a": 1 /* c', '{"a": 1, "a": 2}', '[1 2]', '{"a": tru, "b": 3}', '{\u00a0"a": 1}', '{"a": "\\u00e9\\n"}', '{"a": .5, "b": -1e2}', '{"a": {"b": 1}, }', '}{'].map(text => read(code, text)),
    changed: [[open, ['a'], 2], [open, ['b', 'c', 0], 7], [open, ['b', 'd'], { x: [1, {}] }], [open, ['n'], 'x'], [open, ['a']], [open, ['b']], [open, ['b', 'c', 1]], [open, ['b', 'c', -1], 3], ['{}', ['a'], 1], ['', ['a'], { b: 1 }], ['{}', ['a', 'b'], 1], ['{ }', ['a'], [1, 2], 2], [`{\n${tab}"a": 1\n}`, ['b'], { c: 1 }, 0], ['{"a": 1}', ['b'], 2, 2], ['{"a": 1,}', ['b'], 2], ['{\r\n    "a": 1\r\n}\r\n', ['b'], [], 4, '\r\n'],
      ['// top\n[\n]', [-1], { key: 'f1', command: 'x' }], ['[\n    {\n        "key": "f1",\n        "command": "x"\n    }\n]', [-1], { key: 'f2', command: '-y', when: 'z' }], ['[{"key": "f1"}, {"key": "f2"}]', [0]], ['[{"key": "f1"}, {"key": "f2"}]', [1]], ['[{"key": "f1"}]', [0]], ['[{"key": "f1", "when": "x"}]', [0, 'when']], ['{"a": {"b": 1}}', ['a', 'b']]].map(row => changed(code, ...row)),
    keys: Object.entries(systems).flatMap(([system, os]) => keys.map(text => { const found = resolved(code, text, os); return [system, text, found.getLabel(), found.getUserSettingsLabel()]; })),
    shortcuts,
    listed: words.flatMap(text => Object.keys(systems).map(system => listed(code, system, text, shortcuts))).filter(([system, text]) => system === 'windows' || /meta|cmd|windows|option|control|arrow/i.test(text)),
  };
};
