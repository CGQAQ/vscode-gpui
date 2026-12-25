// A window with a folder of "another computer", for the tests of Git there.
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { buildServer } from '../build-server.mjs';
import { launch, project } from './helpers.mjs';

const server = await buildServer();
const { commit, version } = JSON.parse(readFileSync(join(server, 'product.json')));
const remote = resolve(import.meta.dirname, 'remote-fixture');
/** A path as the window names it. */
export const named = path => pathToFileURL(path).pathname.split('/').map(decodeURIComponent).join('/');
export const env = { GIT_CONFIG_NOSYSTEM: '1', GIT_CONFIG_GLOBAL: '/dev/null', LC_ALL: 'C', GIT_AUTHOR_NAME: 'A', GIT_AUTHOR_EMAIL: 'a@example.invalid',
  GIT_COMMITTER_NAME: 'A', GIT_COMMITTER_EMAIL: 'a@example.invalid' };

/** `there` are files by their path over there, `extensions` run over there, and `handle` hears all messages first. */
export async function start(t, { authority = 'test+box', granted = true, own = {}, files: given = {}, extensions = [], handle } = {}) {
  const p = project(t);
  const there = realpathSync.native(mkdtempSync(join(tmpdir(), 'code-gpui-test-')));
  const files = join(there, 'files');
  for (const [name, text] of Object.entries(given)) {
    mkdirSync(dirname(join(there, name)), { recursive: true });
    writeFileSync(join(there, name), text);
  }
  // The window writes the letter of a drive like this.
  const address = path => `vscode-remote://${encodeURIComponent(authority)}` + pathToFileURL(path).pathname.replace(/^\/[A-Z]:/, drive => drive.toLowerCase());
  const mode = { support: {}, inside: [], remote: authority, granted, folder: { uri: address(files), name: 'files' },
    far: { first: 1, extensions: extensions.map(({ path, builtin = false }) => ({ location: address(path), builtin })) } };
  p.env = { CODE_GPUI_RESTRICTED: JSON.stringify(mode), CODE_GPUI_WORKSPACE_FOLDERS: '[]', CODE_GPUI_TEST_SERVER: server, CODE_GPUI_TEST_THERE: there, ...own };
  const hosts = p.hosts = [];
  t.after(async () => {
    for (const stop of hosts) await stop();
    rmSync(there, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 });
  });
  const h = await launch(t, { ...p, handle }, remote, ...extensions.map(({ path }) => path));
  h.send({ type: 'resolveAuthority', authority, attempt: 1 });
  await h.next('authority');
  h.send({ type: 'there', version, commit });
  const said = [];
  let count = 0;
  /** The next message that fits. */
  async function hear(fits) {
    for (;;) {
      const at = said.findIndex(fits);
      if (at >= 0) return said.splice(at, 1)[0];
      const { messages, gone } = await h.next('gitThere');
      assert.equal(gone, undefined);
      said.push(...messages);
    }
  }
  const post = (...messages) => h.send({ type: 'gitThere', messages });
  const folder = named(files);
  /** Everything that a run says, up to its end. */
  async function end(id) {
    const all = { out: '', err: '', parts: 0 };
    for (;;) {
      const { out = '', err = '', ...rest } = await hear(message => message.id === id);
      all.out += Buffer.from(out, 'base64'), all.err += Buffer.from(err, 'base64'), all.parts++;
      if (rest.end || rest.failed || rest.skipped) return { ...all, ...rest };
    }
  }
  const run = (args, more) => {
    const id = ++count;
    post({ op: 'run', id, cwd: folder, args, env, ...more });
    return end(id);
  };
  const ask = async (...files) => {
    const id = ++count;
    post({ op: 'files', id, files });
    return (await hear(message => message.id === id)).files;
  };
  return { h, there, files, folder, address, hear, post, run, end, ask, next: () => ++count };
}
