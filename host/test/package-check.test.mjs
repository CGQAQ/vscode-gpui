import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync } from 'node:fs';
import { isBuiltin } from 'node:module';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { stageResources } from '../../scripts/package-resources.mjs';

// Installers run this at the end of their build, where nobody wants to find
// out that it expects something old.
test('the check of installers passes with the host of the project', () => {
  const { status, stdout, stderr } = spawnSync(process.execPath, [resolve('../scripts/smoke-package.mjs'), '--unpacked'],
    { encoding: 'utf8', windowsHide: true });
  assert.equal(status, 0, stderr);
  assert.match(stdout, /Bundled Node verified/);
  assert.match(stdout, /Bundled TextMate and Oniguruma verified/);
});

const filesIn = folder => readdirSync(folder, { recursive: true, withFileTypes: true })
  .filter(entry => entry.isFile()).map(entry => join(entry.parentPath, entry.name));

test('a package has what was built and what its files load', t => {
  const folder = mkdtempSync(join(tmpdir(), 'gpui-package-'));
  t.after(() => rmSync(folder, { recursive: true, force: true, maxRetries: 3 }));
  // Any file stands in for the license of Node.js and for the search program.
  const { dependencies } = stageResources(resolve('..'), folder, resolve('CODE-OSS-LICENSE.txt'), resolve('package.json'));
  const host = join(folder, 'host');

  const missing = filesIn(resolve('dist')).map(file => file.slice(resolve('dist').length + 1))
    .filter(file => !existsSync(join(host, 'dist', file)));
  // The notices have a place of their own, and the other one is for tests.
  assert.deepEqual(missing.sort(), ['Code-OSS-ThirdPartyNotices.txt', 'snippet-files.mjs']);

  const own = ['builtin', 'src'].flatMap(name => filesIn(join(host, name))).filter(file => /\.[mc]js$/.test(file));
  for (const file of [join(host, 'dist/host.mjs'), ...own]) {
    const text = readFileSync(file, 'utf8');
    for (const [, name] of text.matchAll(/^(?:import |export |\} )(?:[^'"`;=]* )?(?:from )?["']([^"']+)["'];?$/gm)) {
      const found = name.startsWith('.') ? existsSync(join(file, '..', name))
        : isBuiltin(name) || name.match(/^(@[^/]+\/)?[^/]+/)[0] in dependencies;
      assert(found, file.slice(host.length + 1) + ' loads ' + name);
    }
  }
});
