// Git of the folder over there. The window says what to run, and an extension
// of ours runs it next to the folder, see `../git/there`. This process brings
// that extension to the other computer and passes the messages on.
import { createHash, randomUUID } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { inflateRawSync } from 'node:zlib';
import { VSBuffer } from 'vs/base/common/buffer.js';
import { URI } from 'vs/base/common/uri.js';

const SEND = '_codeGpui.git.send', NEXT = '_codeGpui.git.next';
const files = ['extension.cjs', 'helper.cjs', 'package.json'];

/** The extension as the workbench knows it. Its place comes later. */
export function describe(source) {
  const manifest = JSON.parse(readFileSync(join(source, 'package.json'))), value = `${manifest.publisher}.${manifest.name}`;
  return { ...manifest, identifier: { value, _lower: value.toLowerCase() }, isBuiltin: true, isUserBuiltin: false, isUnderDevelopment: false, targetPlatform: 'undefined' };
}

/** Commands that only the workbench may run. */
export const isOwnCommand = id => id === SEND || id === NEXT;

/** Bytes come packed over the line, and go on as base64. */
export function unpack(text) {
  return text[0] === '~' ? inflateRawSync(Buffer.from(text.slice(1), 'base64')).toString('base64') : text.slice(1);
}
function opened(message) {
  const next = { ...message };
  for (const name of ['out', 'err']) if (typeof next[name] === 'string') next[name] = unpack(next[name]);
  if (next.files) next.files = next.files.map(answer => typeof answer.value?.data === 'string'
    ? { value: { ...answer.value, data: unpack(answer.value.data) } } : answer);
  return next;
}

/** Copies the extension to the folder that the server has for data of extensions. The name of the copy tells its version. Returns its address. */
export async function bring({ files: there, environment }, source) {
  const all = files.map(name => [name, readFileSync(join(source, name))]);
  const hash = createHash('sha256');
  for (const [name, bytes] of all) hash.update(name).update(bytes);
  const at = (...parts) => URI.joinPath(URI.revive(environment.globalStorageHome), 'code-gpui.git-there', ...parts);
  const name = hash.digest('hex').slice(0, 16), to = at(name);
  const isThere = () => there.stat(URI.joinPath(to, 'package.json')).then(() => true, () => false);
  if (await isThere()) return to;
  const part = at('part-' + randomUUID());
  for (const folder of [at('..'), at(), part]) await there.mkdir(folder).catch(() => {});
  try {
    for (const [name, bytes] of all) {
      await there.writeFile(URI.joinPath(part, name), VSBuffer.wrap(bytes).buffer, { create: true, overwrite: true, unlock: false, atomic: false });
    }
    await there.rename(part, to, { overwrite: false });
  } catch (error) {
    await there.delete(part, { recursive: true, useTrash: false, atomic: false }).catch(() => {});
    // Another window was faster.
    if (!await isThere()) throw error;
  }
  return to;
}

/** `call` runs a command over there. */
export function createGitThere({ wanted, source, call, send, log }) {
  const extension = wanted ? describe(source) : undefined;
  let open = false;

  function leave(text) {
    if (open) send({ type: 'gitThere', gone: text });
    open = false;
  }
  async function listen() {
    open = true;
    try {
      while (open) {
        const messages = await call(NEXT);
        if (open) send({ type: 'gitThere', messages: messages.map(opened) });
      }
    } catch (error) {
      leave(error?.message ?? String(error));
    }
  }

  return {
    /** Our extension, if the window has a folder over there that the user trusts. */
    own: extension ? [extension] : [],
    /** The extension for the host over there. Without it, everything else still works. */
    async bring(connection) {
      if (!wanted) return;
      try {
        return { ...extension, extensionLocation: await bring(connection, source) };
      } catch (error) {
        const text = `Git can't start on the other computer. ${error?.message ?? error}`;
        log(text);
        send({ type: 'gitThere', gone: text });
      }
    },
    /** The server runs nothing for us. */
    refuse() { if (wanted) send({ type: 'gitThere', gone: '' }); },
    /** The commands of that extension are for nobody else. */
    takes(service, method, [id]) {
      if (service !== 'MainThreadCommands' || !isOwnCommand(id)) return false;
      if (method === '$registerCommand' && id === NEXT) queueMicrotask(listen);
      return true;
    },
    /** What the window wants. */
    pass({ messages }) {
      if (!open) return;
      call(SEND, messages).catch(error => leave(error?.message ?? String(error)));
    },
    left() { leave('The connection ended.'); },
  };
}
