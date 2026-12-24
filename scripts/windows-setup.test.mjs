// Inno Setup is only on the computers that build releases. So this reads the
// script, and installs and removes its registry entries in a map.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { kinds, registry } from './file-types.mjs';

const script = readFileSync(join(import.meta.dirname, 'windows-setup.iss'), 'utf8');
const types = registry();
const include = '#include "..\\dist\\file-types.iss"\n';

/** The lines of a section, with the values of its parameters. */
function section(name) {
  const [, text] = script.replace(include, () => types).split(`\n[${name}]\n`);
  assert(text, name);
  const lines = text.split('\n[')[0].split(/\r?\n/).filter(line => line && !line.startsWith(';'));
  return lines.map(line => {
    const all = {};
    const rest = line.replace(/(\w+): ("(?:[^"]|"")*"|[^";]*)(?:; |$)/g, (_, key, value) => {
      assert(!(key in all), line);
      all[key] = value.startsWith('"') ? value.slice(1, -1).replaceAll('""', '"') : value;
      return '';
    });
    assert.equal(rest, '', line);
    return all;
  });
}

const app = 'C:\\Users\\me\\AppData\\Local\\Programs\\Code GPUI';
const constants = { '{app}': app, '{#Name}': 'Code GPUI', '{#Start}': 'bin\\code-gpui-window.exe' };
const expand = text => text.replace(/\{app\}|\{#\w+\}/g, name => constants[name] ?? assert.fail(name));

/** Keys and their values, by names in lower case as Windows compares them. */
class Registry {
  keys = new Map();
  key(path) {
    const parts = path.split('\\');
    parts.forEach((_, ix) => {
      const key = parts.slice(0, ix + 1).join('\\').toLowerCase();
      if (!this.keys.has(key)) this.keys.set(key, new Map());
    });
    return this.keys.get(path.toLowerCase());
  }
  below(path) { return [...this.keys.keys()].filter(key => key.startsWith(path.toLowerCase() + '\\')); }
  value(path, name = '') { return this.keys.get(path.toLowerCase())?.get(name.toLowerCase()); }
  remove(path) { [path.toLowerCase(), ...this.below(path)].forEach(key => this.keys.delete(key)); }
}

const flags = new Set(['uninsdeletekey', 'uninsdeletekeyifempty', 'uninsdeletevalue', '']);

function install(target, tasks) {
  const done = section('Registry').filter(line => !line.Tasks || tasks.includes(line.Tasks));
  for (const line of done) {
    assert.equal(line.Root, 'HKCU');
    assert(flags.has(line.Flags ?? ''), line.Flags);
    const key = target.key(line.Subkey);
    if (line.ValueType === 'none') continue;
    if (line.Subkey === 'Environment') {
      // The functions for PATH are in the script itself.
      assert.equal(line.ValueData, '{code:AddToPath|{app}\\command}');
      assert.equal(line.Check, "NeedsAddToPath(ExpandConstant('{app}\\command'))");
      continue;
    }
    assert.equal(line.ValueType, 'string');
    key.set(line.ValueName.toLowerCase(), expand(line.ValueData));
  }
  return () => {
    for (const line of done.toReversed()) {
      const key = target.keys.get(line.Subkey.toLowerCase());
      if (!key) continue;
      if (line.Flags === 'uninsdeletevalue') key.delete(line.ValueName.toLowerCase());
      if (line.Flags === 'uninsdeletekey') target.remove(line.Subkey);
      if (line.Flags === 'uninsdeletekeyifempty' && !key.size && !target.below(line.Subkey).length) target.remove(line.Subkey);
    }
  };
}

const classes = 'Software\\Classes\\';
const program = `"${app}\\bin\\code-gpui-window.exe"`;

function computer(used = true) {
  const registry = new Registry();
  registry.key('Environment').set('path', 'C:\\tools');
  registry.key('Software\\Classes');
  if (!used) return registry;
  registry.key(classes + '.js\\OpenWithProgids').set('other.js', '');
  registry.key(classes + '.md').set('', 'Other.md');
  for (const key of ['*\\shell', 'Directory\\Background\\shell', 'Drive\\shell', 'Applications']) {
    registry.key(classes + key + '\\Other').set('', 'Another program');
  }
  return registry;
}

const show = registry => [...registry.keys].map(([key, values]) => [key, [...values]]).sort();

test('the setup program adds what the user takes, and removes all of it', () => {
  const tasks = section('Tasks').map(task => task.Name);
  assert.deepEqual(tasks, ['desktopicon', 'addcontextmenufiles', 'addcontextmenufolders', 'associatewithfiles', 'addtopath']);
  const found = computer();
  const remove = install(found, tasks);
  const command = key => found.value(classes + key + '\\command');
  assert.equal(command('code-gpui\\shell\\open'), program + ' --open-url -- "%1"');
  assert.equal(found.value(classes + 'code-gpui', 'URL Protocol'), '');
  assert.equal(command('*\\shell\\CodeGPUI'), program + ' "%1"');
  for (const key of ['Directory', 'Directory\\Background', 'Drive']) {
    assert.equal(command(key + '\\shell\\CodeGPUI'), program + ' "%V"');
  }
  assert.equal(command('CodeGPUI.js\\shell\\open'), program + ' "%1"');
  assert.equal(found.value(classes + 'CodeGPUI.js'), 'JavaScript Source File');
  assert.equal(found.value(classes + '.js\\OpenWithProgids', 'CodeGPUI.js'), '');
  // Nothing takes a file away from another program.
  assert.equal(found.value(classes + '.md'), 'Other.md');
  assert.equal(found.value(classes + '.rs'), undefined);
  assert(found.keys.has('software\\classes\\.rs\\openwithprogids'));
  remove();
  assert.deepEqual(show(found), show(computer()));

  const fresh = computer(false);
  install(fresh, tasks)();
  assert.deepEqual(show(fresh), show(computer(false)));
});

test('without a task only the link and the name of the program are there', () => {
  const found = computer();
  const remove = install(found, []);
  const added = [...found.keys.keys()].filter(key => !computer().keys.has(key));
  assert(added.length && added.every(key => /^software\\classes\\(code-gpui|applications\\code-gpui-window\.exe)(\\|$)/.test(key)));
  remove();
  assert.deepEqual(show(found), show(computer()));
});

test('the parts of the script fit together', () => {
  const code = script.split('\n[Code]\n')[1];
  for (const line of [...section('Tasks'), ...section('Registry'), ...section('Files'), ...section('Run')]) {
    const name = line.Check?.match(/^\w+/)[0];
    if (name) assert.match(code, new RegExp(`\\nfunction ${name}\\b.*: Boolean;`));
  }
  assert.match(code, /\nfunction AddToPath\(Folder: String\): String;/);
  // Functions come before those that call them.
  assert(code.indexOf('function IsRestart') < code.indexOf('or not IsRestart'));
  assert(section('Files').some(line => line.Source === 'windows-command\\*'));
  assert.match(script, /\nChangesEnvironment=yes\nChangesAssociations=yes\n/);
  // Names of keys can neither have a brace nor a percent sign here.
  assert(!/[{}%"]/.test(Object.entries(kinds).join()));
  const ends = Object.values(kinds).join(' ').split(' ');
  assert.equal(new Set(ends).size, ends.length);
});
