import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project, suggestions } from './helpers.mjs';

// Nothing here needs PHP. Its check of a file is answered by Node.
const php = join(process.cwd(), 'php.exe');
const program = answer => 'data:text/javascript,' + encodeURIComponent(`
  import child from 'node:child_process';
  import { syncBuiltinESMExports } from 'node:module';
  const { spawn } = child;
  child.spawn = (file, args, options) => /php.exe$/.test(file)
    ? spawn(process.execPath, ['-e', ${JSON.stringify(answer)}, JSON.stringify([file, ...args])], { ...options, env: {} })
    : spawn(file, args, options);
  syncBuiltinESMExports();`);

async function start(t, settings, answer = '') {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify(settings));
  p.env = { CODE_GPUI_BUILTIN_EXTENSIONS: 'php-language-features' };
  p.preload = program(answer);
  const h = await launch(t, p), path = join(p.root, 'sum.php');
  let version = 0;
  return {
    h, p, path, ...suggestions(h),
    edit(marked, dirty = true) {
      const at = marked.indexOf('|'), text = marked.replace('|', '');
      const before = text.slice(0, Math.max(at, 0)).split('\n');
      const position = { line: before.length - 1, character: before.at(-1).length };
      const doc = { type: 'document', path, version: ++version, languageId: 'php', text, dirty, active: true,
        anchor: position, activePosition: position };
      if (!dirty) writeFileSync(path, text);
      h.send(doc);
      return doc;
    },
    async problems() {
      for (;;) {
        const items = (await h.next('diagnostics')).items.filter(item => item.path === path);
        if (items.length) return items.map(item => [item.line, item.message]);
      }
    },
  };
}

test('PHP has suggestions, descriptions and parameters of its functions', async t => {
  const { h, edit, suggest } = await start(t, { 'php.validate.enable': false, 'php.validate.executablePath': php });
  const items = await suggest(edit('<?php\n$total = 1;\narray_key_ex|\n'));
  assert.ok(items.some(item => item.label === 'array_key_exists'));
  assert.ok((await suggest(edit('<?php\n$total = 1;\n$tot|\n'))).some(item => item.label === '$total'));

  const doc = edit('<?php\necho strl|en($name);\n');
  h.send({ type: 'language', feature: 'hover', path: doc.path, version: doc.version, position: doc.activePosition, session: 1 });
  assert.match((await h.next('lookup')).markdown, /Get string length.*strlen\( string \$string \): int/s);

  const call = edit('<?php\nstr_replace("a", |\n');
  h.send({ type: 'signature', path: call.path, version: call.version, position: call.activePosition, session: 2, automatic: false });
  const help = await h.next('signatures');
  assert.match(help.signatures[0].label, /^str_replace\(/);
  assert.equal(help.activeParameter, 1);
  await h.stop();
});

test('PHP checks a file when it is opened or saved, or the text while somebody writes', async t => {
  const report = `const [file, ...args] = JSON.parse(process.argv[1]);
    let text = '';
    const say = () => console.log('Parse error: ' + (args.includes('-f') ? args.at(-1).split(/[\\\\/]/).at(-1) : 'typed ' + text.length) + ' in a.php on line 2');
    if (args.includes('-f')) say();
    else process.stdin.on('data', data => { text += data; }).on('end', say);`;
  const saved = await start(t, { 'php.validate.executablePath': php }, report);
  saved.edit('<?php\necho 1\n', false);
  assert.deepEqual(await saved.problems(), [[1, 'sum.php']]);
  await saved.h.stop();

  const typed = await start(t, { 'php.validate.executablePath': php, 'php.validate.run': 'onType' }, report);
  typed.edit('<?php\n', false);
  await typed.problems();
  typed.edit('<?php\necho 1\n');
  while ((await typed.problems())[0][1] !== 'typed 13') { /* The first check */ }
  await typed.h.stop();
});

test('a wrong path for PHP is reported once, with a way to the setting', async t => {
  const { h, edit } = await start(t, { 'php.validate.executablePath': 'missing/php' });
  edit('<?php\n', false);
  const message = await h.next('pick');
  assert.match(message.title, /missing.php is not a valid php executable/);
  h.result(message, 0);
  const open = await h.next('nativeCommand');
  assert.deepEqual([open.id, open.arg], ['workbench.action.openSettings', 'php.validate.executablePath']);
  await h.stop();
});
