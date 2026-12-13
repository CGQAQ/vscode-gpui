import { isDeepStrictEqual } from 'node:util';
import { parse } from 'vs/base/common/json.js';
import { applyEdits, setProperty } from 'vs/base/common/jsonEdit.js';
import { checkFiles, commitProfileFiles, profileFile, profileLimit } from './profile-files.mjs';

// Deliberately limit both directions to preferences with a known shape.
// No free-form strings, environment, paths, executable settings or workspaces.
const toggles = new Set([
  'editor.insertSpaces', 'editor.detectIndentation', 'editor.comments.insertSpace',
  'editor.comments.ignoreEmptyLines', 'editor.guides.indentation',
  'editor.occurrencesHighlightFromAllProviders', 'editor.formatOnSave', 'editor.formatOnPaste',
  'workbench.editor.centeredLayoutAutoResize', 'workbench.editor.centeredLayoutFixedWidth',
  'workbench.editor.closeEmptyGroups', 'workbench.editor.focusRecentEditorAfterClose',
  'zenMode.fullScreen', 'zenMode.centerLayout', 'zenMode.hideStatusBar', 'zenMode.hideActivityBar',
  'zenMode.hideLineNumbers', 'zenMode.restore', 'zenMode.silentNotifications',
  'debug.enableStatusBarColor', 'debug.console.closeOnEnd',
]);
const ranges = new Map([
  ['editor.fontSize', [6, 100]], ['editor.tabSize', [1, 64]], ['editor.lineHeight', [0, 150]],
  ['editor.occurrencesHighlightDelay', [0, 10000]], ['editor.wordWrapColumn', [1, 1000]],
]);
const variants = new Map([
  ['editor.lineNumbers', ['off', 'on', 'relative', 'interval']],
  ['editor.renderWhitespace', ['none', 'boundary', 'selection', 'trailing', 'all']],
  ['editor.wordWrap', ['off', 'on', 'wordWrapColumn', 'bounded']],
  ['editor.occurrencesHighlight', ['off', 'singleFile', 'multiFile']],
  ['workbench.editor.openSideBySideDirection', ['right', 'down']],
  ['workbench.editor.openPositioning', ['left', 'right', 'first', 'last']],
  ['zenMode.showTabs', ['multiple', 'single', 'none']],
  ['debug.inlineValues', ['off', 'on', 'auto']],
  ['debug.toolBarLocation', ['floating', 'docked', 'commandCenter', 'hidden']],
]);

function safeSetting(key, value) {
  if (toggles.has(key)) return typeof value === 'boolean';
  if (variants.has(key)) return variants.get(key).includes(value);
  const range = ranges.get(key);
  return !!range && Number.isInteger(value) && value >= range[0] && value <= range[1];
}

// setKeysForSync is permission to offer a choice, not permission to transfer
// arbitrary credentials, provider blobs or free-form text. Accept only small
// preference scalars, including common enum values.
const enums = new Set(['on', 'off', 'enabled', 'disabled', 'auto', 'default', 'system',
  'dark', 'light', 'compact', 'comfortable', 'small', 'medium', 'large', 'left', 'right',
  'top', 'bottom', 'always', 'never', 'none', 'all', 'list', 'tree', 'grid', 'single', 'multiple']);
function safeState(key, value) {
  return /^[A-Za-z][\w.-]{0,79}$/.test(key) &&
    !/auth|token|credential|pass|secret|cookie|session|private|key|account|identity|email|user|login|bearer|header|cert|connection|otp|pin|(?:^|[._-])(?:code|id|url|uri|env|path|constructor|prototype)(?:$|[._-])/i.test(key) &&
    (typeof value === 'boolean' || (Number.isInteger(value) && Math.abs(value) <= 10000) || enums.has(value));
}

function object(value) {
  if (!value || typeof value !== 'object' || Array.isArray(value)) throw new Error('Expected profile object');
  return value;
}

function json(text) {
  if (typeof text !== 'string' || Buffer.byteLength(text) > profileLimit) throw new Error('Invalid profile data');
  return object(JSON.parse(text.replace(/^\uFEFF/, '')));
}

function settingsObject(text) {
  if (typeof text !== 'string') throw new Error('Invalid settings data');
  const errors = [];
  const result = parse(text.trim() || '{}', errors, { allowTrailingComma: true });
  if (errors.length) throw new Error('Invalid settings data');
  return object(result);
}

// Code OSS serializes each resource independently inside the .code-profile
// template. Global storage values are the JSON strings used by Memento.
function decode(content) {
  const template = json(content);
  if (typeof template.name !== 'string' || !template.name.trim()) throw new Error('Invalid profile name');
  const settings = template.settings === undefined ? null : json(template.settings).settings;
  const storage = template.globalState === undefined ? {} : object(json(template.globalState).storage);
  return { settings: settings === null ? {} : settingsObject(settings), storage };
}

function encode(selected) {
  const profile = { name: 'Default' };
  const settings = {}, storage = new Map();
  for (const { id, key, value } of selected) {
    if (!id) settings[key] = value;
    else {
      if (!storage.has(id)) storage.set(id, {});
      storage.get(id)[key] = value;
    }
  }
  if (Object.keys(settings).length) profile.settings = JSON.stringify({ settings: JSON.stringify(settings) });
  if (storage.size) profile.globalState = JSON.stringify({
    storage: Object.fromEntries([...storage].map(([id, values]) => [id, JSON.stringify(values)])),
  });
  return JSON.stringify(profile);
}

function edit(file, values, settings) {
  const bom = file.text?.startsWith('\uFEFF') ? '\uFEFF' : '';
  let text = file.text?.slice(bom.length) || '{}';
  const format = { tabSize: 2, insertSpaces: true, eol: text.includes('\r\n') ? '\r\n' : '\n' };
  const read = settings ? settingsObject : json;
  const expected = read(text);
  for (const [key, value] of values) {
    expected[key] = value;
    text = applyEdits(text, setProperty(text, [key], value, format));
  }
  if (!isDeepStrictEqual(read(text), expected)) throw new Error('Profile update would change other values');
  return bom + text;
}

export function profilePlan({ settings, profileStorage }, content) {
  const incoming = content === undefined ? undefined : decode(content);
  const choices = [];
  function collect(file, source, selection) {
    const { id, keys } = selection ?? {};
    const local = file.text === undefined ? {} : (id ? json : settingsObject)(file.text);
    const safe = id ? safeState : safeSetting;
    for (const [key, value] of Object.entries(source ?? local)) {
      if ((keys && !keys.has(key)) || !safe(key, value)) continue;
      const before = Object.hasOwn(local, key) ? local[key] : undefined;
      if (incoming && (before === value || (before !== undefined && !safe(key, before)))) continue;
      const preview = incoming ? (JSON.stringify(before) ?? '(unset)') + ' → ' : '';
      choices.push({ id, key, value, file, selection, label: (id ? id + ' / ' : '') + key,
        description: preview + JSON.stringify(value) });
      if (choices.length > 1024) throw new Error('Too many profile entries');
    }
  }
  if (!incoming || Object.keys(incoming.settings).length) collect(profileFile(settings.userFile), incoming?.settings);
  for (const selection of profileStorage.selections()) {
    if (incoming && !Object.hasOwn(incoming.storage, selection.id)) continue;
    collect(profileFile(selection.path), incoming ? json(incoming.storage[selection.id]) : undefined, selection);
  }

  function registrations(rows) {
    const checks = new Set();
    for (const { selection } of rows) {
      if (!selection) continue;
      if (!selection.valid()) throw new Error('Profile selection changed');
      checks.add(selection.registration);
    }
    return checks;
  }

  return {
    choices,
    export(rows) {
      checkFiles(new Set(rows.map(row => row.file)));
      checkFiles(registrations(rows));
      return encode(rows);
    },
    import(rows) {
      const changes = new Map();
      for (const { id, file, key, value } of rows) {
        if (!changes.has(file)) changes.set(file, { file, id, values: new Map() });
        changes.get(file).values.set(key, value);
      }
      const updates = [...changes.values()].map(({ file, id, values }) =>
        ({ file, id, text: edit(file, values, !id) }));
      commitProfileFiles(updates, registrations(rows));
      return updates;
    },
  };
}
