import assert from 'node:assert/strict';
import { mkdirSync, symlinkSync, truncateSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

async function fixture(t, p, exercise, proposals = []) {
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    publisher: 'local', name: 'search', version: '1.0.0', engines: { vscode: '^1.90.0' }, main: 'test.cjs',
    enabledApiProposals: proposals, contributes: { commands: [{ command: 'test.run', title: 'Search' }] },
  }));
  writeFileSync(join(p.dir, 'test.cjs'), `
    const v = require('vscode');
    exports.activate = () => v.commands.registerCommand('test.run', async () => {
      try {
        const run = ${exercise};
        v.window.showInformationMessage(JSON.stringify(await run(v, v.workspace)));
      } catch (err) {
        v.window.showInformationMessage(JSON.stringify({ error: err.message }));
      }
    });
  `);
  return launch(t, p, p.dir);
}

test('stable findFiles honors files.exclude, scoped globs, opt-outs and cancellation', async t => {
  const p = project(t);
  const files = ['hidden', 'node_modules', 'generated', 'out', '.git', '.vscode'];
  for (const dir of files) {
    mkdirSync(join(p.root, dir));
    writeFileSync(join(p.root, dir, dir + '.js'), '');
  }
  writeFileSync(join(p.root, 'generated', 'generated.ts'), '');
  writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify({
    'files.exclude': { '**/hidden': true, '**/*.js': { when: '$(basename).ts' }, '**/.git': false },
    'search.exclude': { '**/out': true },
  }));
  symlinkSync(p.dir, join(p.root, 'outside'), 'junction');
  symlinkSync(p.root, join(p.root, 'loop'), 'junction');
  const h = await fixture(t, p, async (v, w) => {
    const files = async (...args) => (await w.findFiles(...args)).map(u => w.asRelativePath(u)).sort();
    const cts = new v.CancellationTokenSource();
    cts.cancel();
    return {
      js: await files('**/*.js', '**/out'),
      all: (await files('**/*.js', null)).length,
      scope: await files(new v.RelativePattern(w.workspaceFolders[0], '*.js')),
      limited: await files('**/*', undefined, 0),
      canceled: await files('**/*', undefined, 8, cts.token),
    };
  });
  h.command('test.run');
  assert.deepEqual(await h.message(), {
    js: ['.git/.git.js', '.vscode/.vscode.js', 'node_modules/node_modules.js', 'test.js'],
    all: 7, scope: ['test.js'], limited: [], canceled: [],
  });
  await h.stop();
});

test('findFiles searches a folder outside of the workspace', async t => {
  const p = project(t);
  mkdirSync(join(p.dir, 'elsewhere', 'deep'), { recursive: true });
  for (const name of ['a.js', 'deep/b.js', 'c.txt']) writeFileSync(join(p.dir, 'elsewhere', name), '');
  const h = await fixture(t, p, async (v, w) => {
    const base = v.Uri.joinPath(w.workspaceFolders[0].uri, '..', 'elsewhere');
    const files = async (...args) => (await w.findFiles(...args)).map(u => u.path.slice(base.path.length)).sort();
    return [await files(new v.RelativePattern(base, '**/*.js')), await files(new v.RelativePattern(base, '**/*'), '**/deep/**')];
  });
  h.command('test.run');
  assert.deepEqual(await h.message(), [['/a.js', '/deep/b.js'], ['/a.js', '/c.txt']]);
  await h.stop();
});

test('findFiles2 applies ignore files, exclude globs and case options', async t => {
  const p = project(t);
  for (const name of ['ignored.js', 'other.JS', 'custom.js']) writeFileSync(join(p.root, name), '');
  writeFileSync(join(p.root, '.gitignore'), 'ignored.js\n');
  const h = await fixture(t, p, async (v, w) => {
    const options = { exclude: ['**/custom.js'], caseInsensitive: true, useIgnoreFiles: { local: true } };
    return (await w.findFiles2(['**/*.js'], options)).map(u => w.asRelativePath(u)).sort();
  }, ['findFiles2']);
  h.command('test.run');
  assert.deepEqual(await h.message(), ['other.JS', 'test.js']);
  await h.stop();
});

test('findFiles leaves out ignored files only if a setting says so', async t => {
  const p = project(t);
  for (const name of ['ignored.js', 'other.js']) writeFileSync(join(p.root, name), '');
  writeFileSync(join(p.root, '.gitignore'), 'ignored.js\n');
  const h = await fixture(t, p, async (v, w) => {
    const files = async exclude => (await w.findFiles('**/*.js', exclude)).map(u => w.asRelativePath(u)).sort();
    const before = await files();
    const { promise, resolve } = Promise.withResolvers();
    w.onDidChangeConfiguration(resolve);
    await w.getConfiguration('search').update('experimental.useIgnoreFilesInFindFiles', true, v.ConfigurationTarget.Workspace);
    await promise;
    return [before, await files(), await files(null)];
  });
  h.command('test.run');
  const all = ['ignored.js', 'other.js', 'test.js'];
  assert.deepEqual(await h.message(), [all, ['other.js', 'test.js'], all]);
  await h.stop();
});

test('findTextInFiles uses dirty buffers, UTF-16 ranges, context and workspace-wide limits', async t => {
  const p = project(t);
  const second = join(p.dir, 'second');
  mkdirSync(second);
  p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify([
    { path: p.root, name: 'App' }, { path: second, name: 'Library' },
  ]) };
  writeFileSync(join(second, 'other.js'), 'hello\n');
  writeFileSync(join(p.root, 'binary.js'), 'hello\0');
  writeFileSync(join(p.root, 'exclude.js'), 'hello');
  const h = await fixture(t, p, async (v, w) => {
    const ranges = items => items.map(r => [r.start.line, r.start.character, r.end.line, r.end.character]);
    const search = async maxResults => {
      const results = [];
      const done = await w.findTextInFiles({ pattern: 'hello', isWordMatch: true }, {
        include: '**/*.js', exclude: '**/exclude.js', maxResults, afterContext: 1,
      }, r => results.push(r.ranges
        ? [w.asRelativePath(r.uri), ranges(r.ranges), r.preview.text, ranges(r.preview.matches)]
        : [r.lineNumber, r.text]));
      return [done.limitHit, results];
    };
    const canceled = [];
    const cts = new v.CancellationTokenSource();
    await w.findTextInFiles({ pattern: 'hello' }, { exclude: '**/exclude.js' },
      r => { canceled.push(w.asRelativePath(r.uri)); cts.cancel(); }, cts.token);
    return [await search(3), await search(1), canceled];
  }, ['findTextInFiles']);
  h.send({ type: 'document', path: p.path, text: 'before\r\n🌈 hello HELLO helloworld\r\nafter',
    languageId: 'javascript', version: 1, active: true, dirty: true });
  h.command('test.run');
  const first = ['App/test.js', [[1, 3, 1, 8]], '🌈 hello HELLO helloworld', [[0, 3, 0, 8]]];
  assert.deepEqual(await h.message(), [
    [false, [[0, 'before'], [first[0], [...first[1], [1, 9, 1, 14]], first[2], [...first[3], [0, 9, 0, 14]]],
      [2, 'after'], ['Library/other.js', [[0, 0, 0, 5]], 'hello', [[0, 0, 0, 5]]], [1, '']]],
    [true, [[0, 'before'], first, [2, 'after']]],
    ['App/test.js'],
  ]);
  await h.stop();
});

test('findTextInFiles2 streams scoped multiline matches and clipped previews once', async t => {
  const p = project(t);
  writeFileSync(p.path, '12345678 alpha\r\nbeta and more\r\nALPHA\nbeta');
  const h = await fixture(t, p, async (v, w) => {
    const search = w.findTextInFiles2({ pattern: 'alpha\\nbeta', isRegExp: true, isCaseSensitive: true, isMultiline: true }, {
      include: ['**/*.js', new v.RelativePattern(w.workspaceFolders[0], '*.js')],
      previewOptions: { numMatchLines: 2, charsPerLine: 7 },
    });
    const hits = [];
    for await (const r of search.results) {
      const { sourceRange: s, previewRange: p } = r.ranges[0];
      hits.push([s.start.line, s.start.character, s.end.line, s.end.character, p.start.character, p.end.character, r.previewText]);
    }
    return [(await search.complete).limitHit, hits];
  }, ['findTextInFiles2', 'textSearchProvider2']);
  h.command('test.run');
  assert.deepEqual(await h.message(), [false, [[0, 9, 1, 4, 1, 4, ' alpha\nbeta an']]]);
  await h.stop();
});

test('pathological regex is interrupted and the extension host remains responsive', async t => {
  const p = project(t);
  writeFileSync(p.path, 'a'.repeat(128) + 'x');
  const h = await fixture(t, p, async (v, w) => {
    let error;
    try { await w.findTextInFiles({ pattern: '^(a+)+$', isRegExp: true }, {}, () => {}); }
    catch (e) { error = e.message; }
    return [error, (await w.findFiles('**/*.js')).length];
  }, ['findTextInFiles']);
  h.command('test.run');
  assert.deepEqual(await h.message(), ['Workspace search regexp exceeded its time budget', 1]);
  await h.stop();
});

test('explicit virtual roots use registered providers until disposed', async t => {
  const p = project(t);
  const h = await fixture(t, p, async (v, w) => {
    const root = v.Uri.parse('memory:/folder');
    const glob = new v.RelativePattern(root, '**/*.js');
    const files = w.registerFileSearchProvider('memory', {
      provideFileSearchResults(query, options) {
        return ['a.js', 'b.js'].map(name => v.Uri.joinPath(options.folder, name));
      },
    });
    const text = w.registerTextSearchProvider('memory', {
      provideTextSearchResults(query, options, progress) {
        const range = new v.Range(0, 0, 0, query.pattern.length);
        progress.report({ uri: v.Uri.joinPath(options.folder, 'a.js'), ranges: range,
          preview: { text: query.pattern, matches: range } });
        return { limitHit: true };
      },
    });
    const search = async () => {
      const matches = [];
      const uris = (await w.findFiles(glob, undefined, 1)).map(uri => uri.toString());
      const done = await w.findTextInFiles({ pattern: 'hello' }, { include: glob },
        r => matches.push([r.uri.toString(), r.preview.text]));
      return [uris, matches, done.limitHit];
    };
    const result = await search();
    files.dispose();
    text.dispose();
    return [result, await search()];
  }, ['findTextInFiles', 'fileSearchProvider', 'textSearchProvider']);
  h.command('test.run');
  assert.deepEqual(await h.message(), [
    [['memory:/folder/a.js'], [['memory:/folder/a.js', 'hello']], true],
    [[], [], false],
  ]);
  await h.stop();
});

test('nested roots use their own file exclusions, including when the parent also contains them', async t => {
  const p = project(t);
  const nested = join(p.root, 'child');
  mkdirSync(join(nested, '.vscode'), { recursive: true });
  p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify([
    { path: p.root, name: 'App' }, { path: nested, name: 'Child' },
  ]) };
  writeFileSync(join(nested, '.vscode', 'settings.json'), JSON.stringify({ 'files.exclude': { '**/hidden.js': true } }));
  writeFileSync(join(nested, 'hidden.js'), '');
  writeFileSync(join(nested, 'visible.js'), '');
  const h = await fixture(t, p, async (v, w) => (await w.findFiles('**/*.js')).map(u => w.asRelativePath(u)).sort());
  h.command('test.run');
  assert.deepEqual(await h.message(), ['App/test.js', 'Child/visible.js']);
  await h.stop();
});

test('text search decodes BOMs, escapes literals, reads long files and skips out-of-root resources', async t => {
  const p = project(t);
  writeFileSync(p.path, Buffer.from('\ufeff🌕 .+ 😊', 'utf16le'));
  writeFileSync(join(p.root, 'broken.js'), Buffer.from('caf\u00e9 .+', 'latin1'));
  writeFileSync(join(p.root, 'long.js'), 'words\n'.repeat(1024 * 1024) + '.+');
  writeFileSync(join(p.root, 'program.js'), '\0.+');
  writeFileSync(join(p.dir, 'outside.js'), '.+');
  symlinkSync(p.dir, join(p.root, 'outside'), 'junction');
  const h = await fixture(t, p, async (v, w) => {
    const hits = [];
    const done = await w.findTextInFiles({ pattern: '.+' }, {
      include: '**/*.js', previewOptions: { charsPerLine: 2, matchLines: 1 },
    }, r => hits.push([w.asRelativePath(r.uri), r.ranges[0].start.character, r.preview.text]));
    return [done.limitHit, hits];
  }, ['findTextInFiles']);
  h.command('test.run');
  assert.deepEqual(await h.message(), [false, [['broken.js', 5, '.+'], ['long.js', 0, '.+'], ['test.js', 3, '.+']]]);
  await h.stop();
});

for (const leave of [undefined, 'huge.js']) test(`a search ${leave ? 'passes over programs' : 'says that it leaves out a text'} with too many bytes`, async t => {
  const p = project(t);
  writeFileSync(p.path, 'needle');
  // A program or a film is no text, whatever its size.
  for (const [name, start] of [['huge.js', 'text '], ['film.js', '\0film']]) {
    if (name === leave) continue;
    writeFileSync(join(p.root, name), start.repeat(2048));
    truncateSync(join(p.root, name), 65 * 1024 * 1024);
  }
  const h = await fixture(t, p, async (v, w) => {
    const hits = [];
    const done = await w.findTextInFiles({ pattern: 'needle' }, {}, r => hits.push(w.asRelativePath(r.uri)));
    return [done.limitHit, hits];
  }, ['findTextInFiles']);
  h.command('test.run');
  assert.deepEqual(await h.message(), [!leave, ['test.js']]);
  await h.stop();
});

test('regex searches preserve line boundaries unless the query enables multiline matching', async t => {
  const p = project(t);
  writeFileSync(p.path, '🐈 foo\r\nfoo\r\nalpha\r\nbeta');
  const h = await fixture(t, p, async (v, w) => {
    const search = async (pattern, isMultiline) => {
      const hits = [];
      await w.findTextInFiles({ pattern, isRegExp: true, isMultiline }, {}, result => {
        for (const { start, end } of result.ranges) {
          hits.push([start.line, start.character, end.line, end.character]);
        }
      });
      return hits;
    };
    return [
      await search('foo\\s*'), await search('foo(?=\\s+foo)'), await search('alpha\\W+beta'),
      await search('alpha\\s+beta', true), await search('^|(?= )', false),
    ];
  }, ['findTextInFiles']);
  h.command('test.run');
  assert.deepEqual(await h.message(), [
    [[0, 3, 0, 6], [1, 0, 1, 3]], [], [[2, 0, 3, 4]], [[2, 0, 3, 4]],
    [[0, 0, 0, 0], [0, 2, 0, 2], [1, 0, 1, 0], [2, 0, 2, 0], [3, 0, 3, 0]],
  ]);
  await h.stop();
});

test('file and text API searches only fold glob case when requested', async t => {
  const p = project(t);
  writeFileSync(join(p.root, 'caps.JS'), 'source');
  const h = await fixture(t, p, async (v, w) => {
    const search = async options => {
      const files = await w.findFiles2(['**/*.js'], options);
      const text = w.findTextInFiles2({ pattern: 'source' }, { ...options, include: ['**/*.js'] });
      const hits = [];
      for await (const hit of text.results) hits.push(w.asRelativePath(hit.uri));
      await text.complete;
      return [files.map(u => w.asRelativePath(u)).sort(), hits.sort()];
    };
    return [await search({}), await search({ caseInsensitive: false }), await search({ caseInsensitive: true })];
  }, ['findFiles2', 'findTextInFiles2', 'textSearchProvider2']);
  h.command('test.run');
  const one = ['test.js'], both = ['caps.JS', 'test.js'];
  assert.deepEqual(await h.message(), [[one, one], [one, one], [both, both]]);
  await h.stop();
});

test('a UTF-16 preview boundary before a match never cuts off its last character', async t => {
  const p = project(t);
  writeFileSync(p.path, '🌕code');
  const h = await fixture(t, p, async (v, w) => {
    const hits = [];
    await w.findTextInFiles({ pattern: 'code' }, { previewOptions: { charsPerLine: 5, matchLines: 1 } }, r => {
      const range = r.preview.matches[0];
      hits.push([r.preview.text, range.start.character, range.end.character]);
    });
    return hits;
  }, ['findTextInFiles']);
  h.command('test.run');
  assert.deepEqual(await h.message(), [['code', 0, 4]]);
  await h.stop();
});
