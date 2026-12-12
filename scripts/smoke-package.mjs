// Exercise the bundled runtime with an empty PATH and isolated state.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';

const repo = resolve(import.meta.dirname, '..');
const contents = join(repo, 'dist', 'Code GPUI.app', 'Contents');
const dir = mkdtempSync(join(tmpdir(), 'gpui-bundle-'));
const path = join(dir, 'file.txt');
const text = 'Hello from GPUI';
writeFileSync(path, text);
const child = spawn(join(contents, 'MacOS/node'), [
  join(contents, 'Resources/host/dist/host.mjs'), dir, join(repo, 'examples/workbench-extension'),
  join(repo, 'examples/javascript-snippets'),
], {
  cwd: dir, env: { HOME: dir, PATH: '', CODE_GPUI_DATA_DIR: join(dir, 'state') },
  stdio: ['pipe', 'pipe', 'inherit'], timeout: 15000,
});
const exited = once(child, 'close');
const send = event => child.stdin.write(JSON.stringify(event) + '\n');
const document = {
  type: 'document', path, text, active: true, dirty: false, languageId: 'plaintext', version: 1,
  anchor: { line: 0, character: 0 }, activePosition: { line: 0, character: 5 },
};
let edited = false, expanded = false;
try {
  for await (const line of createInterface({ input: child.stdout })) {
    const msg = JSON.parse(line);
    if (msg.type === 'ready') {
      assert.equal(msg.extensions[0].id, 'code-gpui.workbench-extension');
      assert.equal(msg.extensions[1].id, 'code-gpui.javascript-snippets');
      send(document);
      send({ type: 'command', id: 'gpui.uppercaseSelection', args: [] });
    }
    if (msg.type === 'message' && msg.level === 'error') throw new Error(msg.text);
    if (msg.type === 'edit' && !edited) {
      assert.equal(msg.text, 'HELLO from GPUI');
      send({ ...document, text: msg.text, version: 2, dirty: true });
      send({ type: 'result', requestId: msg.requestId, ok: true });
      edited = true;
      send({ type: 'command', id: 'editor.action.insertSnippet',
        args: [{ name: 'Log a named value', langId: 'javascript' }] });
    } else if (msg.type === 'edit') {
      assert.equal(msg.text, 'console.log("value", value); from GPUI');
      assert.deepEqual(msg.tabstops.map(stop => stop.index), [1, 1, 0]);
      send({ type: 'result', requestId: msg.requestId, ok: true });
      expanded = true;
      child.stdin.end();
    }
  }
  const [code] = await exited;
  assert.equal(code, 0);
  assert.ok(edited);
  assert.ok(expanded);
  console.log('Bundled Node and Code - OSS returned a sample command edit and a linked snippet.');
} finally {
  if (child.exitCode === null) child.kill();
  rmSync(dir, { force: true, recursive: true });
}
