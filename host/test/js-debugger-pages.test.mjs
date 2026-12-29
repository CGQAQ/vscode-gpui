// The debugger for pages by itself, with a real browser that shows no window.
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { existsSync, readFileSync, statSync } from 'node:fs';
import { createServer } from 'node:http';
import { extname, join } from 'node:path';
import test from 'node:test';
import { buildSync, transformSync } from 'esbuild';
import { findBrowser, kindOfBrowser, startBrowser } from '../extensions/javascript-debug/browser.mjs';
import { fits } from '../extensions/javascript-debug/pages.mjs';
import { Files, Web } from '../extensions/javascript-debug/web.mjs';
import { Webviews } from '../extensions/javascript-debug/webviews.mjs';
import { atEnd, Client, files } from './js-debug-client.mjs';

const type = ['msedge', 'chrome'].find(kind => { try { return findBrowser(kind); } catch { return false; } });
const skip = !type && 'This computer has neither Chrome nor Edge';
const HEADLESS = ['--headless=new'];

const TYPES = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript', '.ts': 'text/javascript', '.map': 'application/json', '.json': 'application/json' };

/** Shows a folder. `answers` has texts for addresses that are no files. */
async function serve(t, folder, answers = {}) {
  const asked = [];
  const server = createServer((request, response) => {
    const { pathname } = new URL(request.url, 'http://localhost');
    asked.push(pathname);
    let path = join(folder, decodeURIComponent(pathname));
    if (existsSync(path) && statSync(path).isDirectory()) path = join(path, 'index.html');
    if (!existsSync(path) && existsSync(path + '.html')) path += '.html';
    const own = answers[pathname], type = TYPES[extname(own === undefined ? path : pathname)] ?? 'text/html; charset=utf-8';
    if (own === undefined && !existsSync(path)) return response.writeHead(404).end();
    response.writeHead(200, { 'content-type': type }).end(typeof own === 'function' ? own() : own ?? readFileSync(path));
  }).listen(0);
  await once(server, 'listening');
  atEnd(t, () => { server.closeAllConnections(); server.close(); });
  const { port } = server.address();
  return { port, asked, url: `http://localhost:${port}/` };
}

const launch = (at, url, more) => ({ type, request: 'launch', url, webRoot: at('site'), userDataDir: at('profile'), runtimeArgs: HEADLESS, ...more });

test('a page stops in its own scripts, in files and in workers', { skip }, async t => {
  const { at } = files(t, {
    'site/index.html': `<!doctype html>
<title>Shop</title>
<script>
  const inline = 7;
  console.log('inline', inline);
</script>
<script src="app.js"></script>
`,
    'site/app.js': `function add(a, b) {
  const sum = a + b;
  return sum;
}
console.log('sum', add(1, 2), { cart: [1, 2] });
fetch('missing.json');
setTimeout(() => { throw new Error('too late'); }, 50);
new Worker('worker.js').onmessage = ({ data }) => console.log('worker says', data);
`,
    'site/worker.js': `const word = 'hello';
postMessage(word);
`,
  });
  const { url } = await serve(t, at('site'));
  const c = new Client(t);
  await c.start(launch(at, url), { breakpoints: { [at('site/index.html')]: [5], [at('site/app.js')]: [3], [at('site/worker.js')]: [2] } });
  let stop = await c.stop();
  assert.equal(stop.place, '<anonymous> index.html:5');
  assert.equal(stop.reason, 'breakpoint');
  assert.equal(await c.value('inline', stop.frameId), '7');
  assert.equal(await c.value('location.href', stop.frameId), `'${url}'`);
  stop = await c.go('continue', stop);
  assert.equal(stop.place, 'add app.js:3');
  assert.deepEqual(stop.frames.map(({ name, line }) => name + line), ['add3', '<anonymous>5']);
  const { scopes } = await c.send('scopes', { frameId: stop.frameId });
  const { this: self, ...values } = await c.inside(scopes[0].variablesReference);
  assert.deepEqual(values, { 'Return value': '3', a: '1', b: '2', sum: '3' });
  assert.match(self, /^Window /);
  stop = await c.go('stepOut', stop);
  assert.equal(stop.place, '<anonymous> app.js:5');
  stop = await c.go('continue', stop);
  assert.equal(stop.place, '<anonymous> worker.js:2');
  assert.equal(await c.value('word', stop.frameId), "'hello'");
  await c.send('continue', { threadId: stop.threadId });
  await c.says('worker says hello');
  await c.says('too late');
  await c.says('missing.json');
  const { threads } = await c.send('threads');
  assert.deepEqual(threads.map(({ name }) => name), ['Shop', 'Worker worker.js']);
  assert.match(c.output, /sum 3 \{cart: Array\(2\)\}/);
  // The place of an error is that of the file.
  assert.match(c.output, new RegExp(`Uncaught Error: too late\\n    at .*${at('site/app.js').replace(/[\\.]/g, '\\$&')}:7:26`, 'i'));
  assert.match(c.output, /404 \(Not Found\) \(http:.*missing\.json\)/);
  assert.equal(await c.value('document.title', undefined, 'repl'), "'Shop'");

  // Loading it again keeps the breakpoints.
  for (let round = 0; round < 6; round++) {
    // The old page doesn't stop at its other breakpoints on the way out.
    await c.send('restart', {});
    stop = await c.stop();
    assert.equal(stop.place, '<anonymous> index.html:5');
    assert.equal(await c.value('inline', stop.frameId), '7');
  }
  await c.breakpoints(at('site/index.html'), []);
  await c.breakpoints(at('site/app.js'), []);
  await c.breakpoints(at('site/worker.js'), []);
  await c.send('continue', { threadId: stop.threadId });
  await c.says('too late');
  const { result } = await c.send('evaluate', { expression: 'window.close(), 1', context: 'repl' }).catch(() => ({ result: '1' }));
  assert.equal(result, '1');
  await c.send('terminate');
  await c.next('terminated');
});

test('a profile of a page, also from its start', { skip }, async t => {
  const { dir, at } = files(t, {
    'site/index.html': '<!doctype html><title>Busy</title><script src="busy.js"></script>\n',
    'site/busy.js': `function spin(ms) {
  const end = performance.now() + ms;
  while (performance.now() < end);
}
spin(120);
setInterval(() => spin(5), 9);
console.log('spinning');
`,
  });
  const { url } = await serve(t, at('site')), c = new Client(t);
  await c.start({ ...launch(at, url), __workspace: dir, profileStartup: true });
  await c.says('spinning');
  const has = ({ $vscode }, name, line) => $vscode.locations.some(({ callFrame, locations: [place] }) => callFrame.functionName === name && place?.source.name === 'busy.js' && place.lineNumber === line);
  const read = path => JSON.parse(readFileSync(path, 'utf8'));
  const { files: [first] } = await c.send('stopProfile', {});
  assert.ok(has(read(first), 'spin', 0));
  await c.send('startProfile', { kind: 'cpu', file: at('later.cpuprofile'), duration: 0.3 });
  await c.next('profileEnded');
  await c.next('profileEnded');
  // V8 can have made one function of both by now.
  assert.ok(has(read(at('later.cpuprofile')), '', 5));
  await c.send('terminate');
  await c.next('terminated');
});

test('bundles and files that a server compiles show their sources', { skip }, async t => {
  const { at, dir } = files(t, {
    'src/main.ts': `import { price } from './price';
type Item = { name: string };

const item: Item = { name: 'tea' };
document.title = item.name;
console.log(price(item.name));
`,
    'src/price.ts': `export function price(name: string): string {
  const cents: number = name.length * 100;
  return name + ' ' + cents;
}
`,
    'site/index.html': '<!doctype html><script src="/out/main.js"></script><script type="module" src="/live.ts"></script>\n',
    'site/live.ts': `interface Row { id: number }

export function rows(count: number): Row[] {
  const all: Row[] = [];
  for (let id = 0; id < count; id++) all.push({ id });
  return all;
}
document.body.dataset.rows = String(rows(2).length);
`,
  });
  buildSync({ entryPoints: [at('src/main.ts')], bundle: true, sourcemap: true, minifyWhitespace: true, outfile: at('site/out/main.js') });
  const live = () => transformSync(readFileSync(at('site/live.ts'), 'utf8'), { loader: 'ts', sourcemap: 'inline', sourcefile: 'live.ts' }).code;
  const { url } = await serve(t, at('site'), { '/live.ts': live });
  const c = new Client(t);
  await c.start(launch(at, url, { __workspace: dir }), { breakpoints: { [at('src/price.ts')]: [3], [at('site/live.ts')]: [6] } });
  let stop = await c.stop();
  assert.equal(stop.place, 'price price.ts:3');
  assert.equal(stop.frames[1].source.path.toLowerCase(), at('src/main.ts').toLowerCase());
  assert.equal(stop.frames[1].line, 6);
  stop = await c.go('continue', stop);
  assert.equal(stop.place, 'rows live.ts:6');
  assert.equal(await c.value('all.length', stop.frameId), '2');
  // Both kinds of files stop again after the page was loaded again.
  await c.send('restart', {});
  assert.equal((await c.stop()).place, 'price price.ts:3');
});

test('code that is only on the server, and code of others', { skip }, async t => {
  const { at } = files(t, {
    'site/index.html': '<!doctype html><script src="/lib/tool.js"></script><script src="app.js"></script>\n',
    'site/app.js': `const twice = tool(() => 21);
console.log('twice', twice);
debugger;
`,
  });
  const { url } = await serve(t, at('site'), { '/lib/tool.js': `function tool(run) {
  const value = run();
  return value * 2;
}
` });
  const c = new Client(t);
  await c.start(launch(at, url), { breakpoints: { [at('site/app.js')]: [1] } });
  let stop = await c.stop();
  stop = await c.go('stepIn', stop);
  assert.equal(stop.place, 'tool tool.js:2');
  const { source } = stop.top;
  assert.equal(source.path, url + 'lib/tool.js');
  assert.match((await c.send('source', { source, sourceReference: source.sourceReference })).content, /return value \* 2;/);
  const { breakpoints: [point] } = await c.send('setBreakpoints', { source, breakpoints: [{ line: 3 }] });
  assert.equal(point.verified, true);
  assert.equal((await c.go('continue', stop)).place, 'tool tool.js:3');
  // It stays where it is when the page comes again.
  await c.send('restart', {});
  stop = await c.stop();
  assert.equal(stop.place, '<anonymous> app.js:1');
  stop = await c.go('continue', stop);
  assert.equal(stop.place, 'tool tool.js:3');
  await c.send('toggleSkipFileStatus', { resource: source.path, sourceReference: source.sourceReference });
  await c.stop();
  await c.send('setBreakpoints', { source, breakpoints: [] });
  stop = await c.go('continue', stop);
  assert.equal(stop.description, 'Paused on debugger statement');
  assert.equal(stop.place, '<anonymous> app.js:3');
});

test('files to skip, other folders, and exceptions', { skip }, async t => {
  const { at } = files(t, {
    'site/index.html': '<!doctype html><script src="/static/vendor/lib.js"></script><script src="/static/app.js"></script>\n',
    'static/vendor/lib.js': 'function each(list, run) {\n  for (const item of list) run(item);\n}\n',
    'static/app.js': `each([1], item => {
  console.log('item', item);
});
Promise.reject(new TypeError('nobody waits'));
null.name;
`,
  });
  const { port } = await serve(t, at('.'), { '/shop': '<!doctype html><script src="/static/vendor/lib.js"></script><script src="/static/app.js"></script>' });
  const c = new Client(t);
  await c.start(launch(at, `localhost:${port}/shop`, { pathMapping: { '/static': at('static') }, skipFiles: ['**/vendor/**'] }),
    { breakpoints: { [at('static/app.js')]: [1] }, filters: ['uncaught'] });
  let stop = await c.stop();
  assert.equal(stop.place, '<anonymous> app.js:1');
  stop = await c.go('stepIn', stop);
  assert.equal(stop.place, '<anonymous> app.js:2');
  assert.equal(stop.frames[1].source.presentationHint, 'deemphasize');
  for (const [text, kind] of [['TypeError: nobody waits', 'promise rejection'], ["TypeError: Cannot read properties of null (reading 'name')", 'exception']]) {
    stop = await c.go('continue', stop);
    assert.equal(stop.reason, 'exception');
    assert.equal(stop.description, 'Paused on ' + kind);
    assert.equal(stop.text.split('\n')[0], text);
  }
});

test('frames of other sites, new tabs and service workers', { skip }, async t => {
  const { at } = files(t, {
    'site/index.html': `<!doctype html><title>Outer</title><iframe></iframe>
<script>
  document.querySelector('iframe').src = location.href.replace('localhost', '127.0.0.1') + 'frame.html';
  navigator.serviceWorker.register('service.js');
</script>
`,
    'site/frame.html': '<!doctype html><title>Inner</title><script src="frame.js"></script>\n',
    'site/frame.js': 'const where = location.hostname;\nconsole.log(where);\n',
    'site/service.js': "self.addEventListener('install', event => {\n  const kind = event.type;\n  console.log(kind);\n});\n",
    'site/second.html': '<!doctype html><title>Second</title><script src="second.js"></script>\n',
    'site/second.js': 'const opened = Boolean(opener);\nconsole.log(opened);\n',
  });
  const { url, port } = await serve(t, at('site'));
  const c = new Client(t);
  // The files of other sites only count if somebody says where they are.
  const pathMapping = { [`http://127.0.0.1:${port}`]: at('site') };
  await c.start(launch(at, url, { pathMapping, runtimeArgs: [...HEADLESS, '--site-per-process', '--disable-popup-blocking'] }),
    { breakpoints: { [at('site/frame.js')]: [2], [at('site/service.js')]: [3], [at('site/second.js')]: [2] } });
  const stops = [await c.stop(), await c.stop()].sort((a, b) => a.place < b.place ? -1 : 1);
  assert.deepEqual(stops.map(({ place }) => place), ['<anonymous> frame.js:2', '<anonymous> service.js:3']);
  assert.equal(await c.value('where', stops[0].frameId), "'127.0.0.1'");
  assert.equal(await c.value('kind', stops[1].frameId), "'install'");
  assert.deepEqual((await c.send('threads')).threads.map(({ name }) => name).sort(), ['Inner', 'Outer', 'Service Worker service.js']);
  for (const { threadId } of stops) await c.send('continue', { threadId });
  await c.send('evaluate', { expression: "open('second.html'), 1", context: 'repl' });
  const stop = await c.stop();
  assert.equal(stop.place, '<anonymous> second.js:2');
  assert.equal(await c.value('opened', stop.frameId), 'true');
  await c.send('continue', { threadId: stop.threadId });
  // The session goes on until the last page is closed.
  const { threads } = await c.send('threads');
  assert.ok(threads.some(({ name }) => name === 'Second'));
});

test('connecting to a browser that runs already', { skip }, async t => {
  const { at } = files(t, {
    'site/one.html': '<!doctype html><title>One</title><button onclick="press()">Press</button><script src="one.js"></script>\n',
    'site/one.js': "function press() {\n  document.title = 'pressed';\n}\n",
    'site/two.html': '<!doctype html><title>Two</title>\n',
  });
  const { url, port } = await serve(t, at('site'));
  const free = createServer().listen(0);
  await once(free, 'listening');
  const debugPort = free.address().port;
  free.close();
  const { shared, ended } = startBrowser(findBrowser(type), { args: HEADLESS, profile: at('profile'), port: debugPort, env: process.env, cwd: at('.') });
  atEnd(t, async () => { await shared.close(); await ended; });
  await shared.root.call('Target.createTarget', { url: url + 'one' });
  await shared.root.call('Target.createTarget', { url: url + 'two.html' });
  const c = new Client(t);
  await c.start({ type, request: 'attach', port: debugPort, webRoot: at('site'), urlFilter: `localhost:${port}/one*` }, { breakpoints: { [at('site/one.js')]: [2] } });
  await c.until(() => c.events.find(({ event }) => event === 'loadedSource'));
  assert.deepEqual((await c.send('threads')).threads.map(({ name }) => name), ['One']);
  void c.send('evaluate', { expression: "document.querySelector('button').click()", context: 'repl' });
  const stop = await c.stop();
  assert.equal(stop.place, 'press one.js:2');
  await c.send('disconnect', { terminateDebuggee: false });
  await c.next('terminated');
  // The browser stays, and its page goes on.
  for (let i = 0; ; i++) {
    const { targetInfos } = await shared.root.call('Target.getTargets');
    if (targetInfos.some(({ title }) => title === 'pressed')) break;
    assert.ok(i < 100);
    await new Promise(done => setTimeout(done, 50));
  }
  const other = new Client(t);
  await assert.rejects(other.start({ type, request: 'attach', port: debugPort, urlFilter: 'nowhere/*', timeout: 500 }), /fits nowhere/);
});

test('a page in a browser tab of the app', { skip }, async t => {
  const { at } = files(t, {
    'site/index.html': '<!doctype html><title>Tab</title><button onclick="press()">Press</button><script src="tab.js"></script>\n',
    'site/tab.js': "function press() {\n  document.title = 'pressed';\n}\nnew Worker('worker.js');\n",
    'site/worker.js': "console.log('worker is there');\n",
  });
  const { url } = await serve(t, at('site')), free = createServer().listen(0);
  await once(free, 'listening');
  const { port } = free.address();
  free.close();
  const { shared, ended } = startBrowser(findBrowser(type), { args: HEADLESS, profile: at('profile'), port, env: process.env, cwd: at('.') });
  atEnd(t, async () => { await shared.close(); await ended; });
  await shared.root.call('Target.getTargets');
  // This does what the window and the extension host do: a session with only one page.
  const opened = [], ends = new Map(), filters = [], tabs = {
    async open(url) {
      opened.push(url);
      return { id: (await shared.root.call('Target.createTarget', { url })).targetId, url };
    },
    async attach({ id }, { tell, over }) {
      const { webSocketDebuggerUrl } = await (await fetch(`http://127.0.0.1:${port}/json/version`)).json();
      const socket = new WebSocket(webSocketDebuggerUrl);
      await once(socket, 'open');
      socket.addEventListener('message', ({ data }) => {
        const message = JSON.parse(data);
        if (message.result?.targetInfos) message.result.targetInfos = message.result.targetInfos.filter(info => info.targetId === id);
        tell(message);
      });
      ends.set(id, over);
      return { send: message => socket.send(JSON.stringify(message)), stop: () => socket.close() };
    },
  };
  let chosen;
  const host = { tabs: () => tabs, tab: async filter => { filters.push(filter); return chosen; } };
  const c = new Client(t, host), config = { type: 'editor-browser', webRoot: at('site') };
  await c.start({ ...config, request: 'launch', url }, { breakpoints: { [at('site/tab.js')]: [2, 4] } });
  assert.deepEqual(opened, ['about:blank']);
  let stop = await c.stop();
  assert.equal(stop.place, '<anonymous> tab.js:4');
  await c.send('continue', { threadId: stop.threadId });
  await c.says('worker is there');
  await c.send('restart', {});
  stop = await c.stop();
  assert.equal(stop.place, '<anonymous> tab.js:4');
  await c.send('terminate');
  await c.next('terminated');
  // The tab stays, and somebody can connect to it again.
  const { targetInfos } = await shared.root.call('Target.getTargets');
  chosen = { id: targetInfos.find(info => info.url === url).targetId, url };
  const other = new Client(t, host);
  await other.start({ ...config, request: 'attach', urlFilter: 'localhost:*' }, { breakpoints: { [at('site/tab.js')]: [2] } });
  assert.deepEqual(filters, ['localhost:*']);
  await other.until(() => other.events.find(({ event }) => event === 'loadedSource'));
  void other.send('evaluate', { expression: "document.querySelector('button').click()", context: 'repl' }).catch(() => {});
  assert.equal((await other.stop()).place, 'press tab.js:2');
  // Somebody closes the tab.
  ends.get(chosen.id)();
  await other.next('terminated');
  chosen = undefined;
  const none = new Client(t, host);
  await none.start({ ...config, request: 'attach' });
  await none.next('terminated');
});

test('a page of a file, without the debugger, and mistakes', { skip }, async t => {
  const { at } = files(t, { 'site/index.html': '<!doctype html><title>File</title>\n<script>\n  console.log(location.protocol);\n</script>\n' });
  const c = new Client(t);
  await c.start(launch(at, undefined, { file: at('site/index.html') }), { breakpoints: { [at('site/index.html')]: [3] } });
  assert.equal((await c.stop()).place, '<anonymous> index.html:3');
  await c.send('terminate');
  await c.next('terminated');
  const { url } = await serve(t, at('site'));
  const plain = new Client(t);
  await plain.start(launch(at, url, { noDebug: true }), { breakpoints: { [at('site/index.html')]: [3] } });
  await plain.send('terminate');
  await plain.next('terminated');
  assert.equal(plain.events.some(({ event }) => event === 'stopped'), false);
  const wrong = new Client(t);
  await assert.rejects(wrong.start(launch(at, url, { runtimeExecutable: at('nothing.exe') })), /Unable to find/);
  const closed = new Client(t);
  await closed.start(launch(at, 'http://localhost:1/'));
  await closed.says('ERR_');
  assert.match(closed.output, /couldn't open http:\/\/localhost:1\/ \(net::ERR_/);
});

test('a window says what the pages of its extensions do', async t => {
  const written = [], joined = [], said = [];
  const debug = { output: ({ output }) => said.push(output), async join(channel, about, Kind) {
    const page = new Kind(debug, channel, about);
    joined.push(page);
    return page;
  } };
  const webviews = new Webviews(debug, line => written.push(JSON.parse(line)));
  const line = message => `Webview debugger ${JSON.stringify(message)}\n`;
  assert.deepEqual(written.shift(), { pages: true });
  // Lines come in any pieces, and the rest is what the window writes itself.
  assert.equal(webviews.take('one\n' + line({ page: 1, open: true }) + 'tw'), 'one\ntw');
  assert.deepEqual(written.shift(), { page: 1, message: { id: 1, method: 'Target.getTargetInfo', params: {} } });
  const answer = line({ page: 1, message: { id: 1, result: { targetInfo: { targetId: 'P', type: 'page', url: 'about:blank', title: '' } } } });
  assert.equal(webviews.take('Webview debugger no\n' + answer.slice(0, 7)), 'Webview debugger no\n');
  assert.equal(webviews.take(answer.slice(7, 60)), '');
  assert.equal(webviews.take(answer.slice(60) + 'W'), '');
  assert.equal(webviews.take('hat\n'), 'What\n');
  await new Promise(setImmediate);
  const [page] = joined;
  assert.deepEqual([page.name, page.isPage, page.info.targetId], ['Webview', true, 'P']);
  const renamed = page.rename();
  assert.equal(written.shift().message.method, 'Runtime.evaluate');
  webviews.take(line({ page: 1, message: { id: 2, result: { result: { value: ['Birds', 'https://vscode-resource.local/x'] } } } }));
  await renamed;
  assert.equal(page.name, 'Webview Birds');
  // A worker has a connection of its own by the same way.
  webviews.attached({ sessionId: 'W', targetInfo: { targetId: 'w', type: 'worker', url: 'blob:x', title: '' } }, page);
  const [, worker] = joined, events = [];
  worker.channel.on('Debugger.paused', event => events.push(event));
  worker.channel.on('end', () => events.push('end'));
  void worker.channel.tell('Debugger.resume');
  assert.deepEqual(written.shift(), { page: 1, message: { id: 1, method: 'Debugger.resume', params: {}, sessionId: 'W' } });
  webviews.take(line({ page: 1, message: { method: 'Debugger.paused', params: { reason: 'other' }, sessionId: 'W' } }));
  webviews.take(line({ page: 1 }));
  assert.deepEqual(events, [{ reason: 'other' }, 'end']);
  assert.equal(page.channel.ended, true);
  webviews.dispose();
  assert.deepEqual(written, [{ pages: false }]);
  assert.deepEqual(said, []);
});

test('files of extensions have an address in their pages', t => {
  const { at } = files(t, { 'my media (1)/main.js': '' }), path = at('my media (1)/main.js'), web = new Files();
  const root = 'https://vscode-resource.local/', way = path.replaceAll('\\', '/').replace(/^\//, '');
  const typed = root + encodeURI(way), coded = root + way.split('/').map(encodeURIComponent).join('/').replace(/[()]/g, c => '%' + c.charCodeAt().toString(16));
  for (const address of [typed, coded, typed + '?v=1']) assert.equal(web.pathOf(address), path);
  for (const address of [root + '.gpui-webview/1', 'https://other.test/' + way]) assert.equal(web.pathOf(address), undefined);
  const [text] = web.addresses(path, c => c.replace(/\./g, '\\.'));
  for (const address of [typed, coded]) assert.match(address, new RegExp(`^${text}$`));
  assert.doesNotMatch(typed + 'x', new RegExp(`^${text}$`));
});

test('addresses and files belong together', t => {
  const { at } = files(t, { 'www/index.html': '', 'www/about.html': '', 'www/js/a b.js': '', 'www/js/index.html': '', 'media/x.js': '' });
  const web = new Web({ webRoot: at('www'), pathMapping: { '/media': at('media'), 'https://cdn.test/lib': at('www/js') }, url: 'http://localhost:3000/shop?x=1' });
  const path = address => web.pathOf(address)?.toLowerCase();
  const expected = name => at(name).toLowerCase();
  assert.equal(path('http://localhost:3000/'), expected('www/index.html'));
  assert.equal(path('http://localhost:3000/about'), expected('www/about.html'));
  assert.equal(path('http://localhost:3000/js/'), expected('www/js/index.html'));
  assert.equal(path('http://localhost:3000/js/a%20b.js?v=2#x'), expected('www/js/a b.js'));
  assert.equal(path('http://localhost:3000/media/x.js'), expected('media/x.js'));
  assert.equal(path('https://cdn.test/lib/a%20b.js'), expected('www/js/a b.js'));
  assert.equal(path('http://other.test/js/a%20b.js'), undefined);
  assert.equal(path('http://localhost:3000/../../secret.js'), undefined);
  assert.equal(path('http://localhost:3000/@fs/' + at('media/x.js').replaceAll('\\', '/').replace(/^\//, '')), expected('media/x.js'));
  assert.ok(fits('localhost:*/shop/*', 'http://localhost:3000/shop/cart?x=1'));
  assert.ok(fits('http://localhost:3000/', 'http://localhost:3000'));
  assert.ok(!fits('localhost:3000/shop', 'http://localhost:3000/shops'));
  assert.ok(fits(undefined, 'about:blank'));
  assert.deepEqual(['chrome', 'pwa-msedge', 'node'].map(kindOfBrowser), ['chrome', 'msedge', undefined]);
});
