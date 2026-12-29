// Folders of the window that extensions provide, such as `memfs:/`. The app
// asks for their files here, with the same questions that it has for another
// computer. Nothing of them is on a disk.
import { URI } from 'vs/base/common/uri.js';
import {
  createFileSystemProviderError, FileSystemProviderCapabilities as Caps, FileSystemProviderErrorCode as Code,
} from 'vs/platform/files/common/files.js';
import { code, createAnswers } from './remote/files.mjs';
import { say } from './words.mjs';

const changes = new Set(['write', 'mkdir', 'rename', 'copy', 'delete']);
const at = address => URI.parse(address, true);

/** `files` is the service for all files, and `send` tells the app something. `reached` runs for every provider that is there. */
export function createMounts({ files, send, reached }) {
  const mounts = new Map();

  function mount(scheme) {
    const tell = (line, content) => send({
      type: 'provided', scheme, line: content ? { ...line, bytes: content.byteLength } : line,
      content: content?.byteLength ? Buffer.from(content.buffer, content.byteOffset, content.byteLength).toString('base64') : undefined,
    });
    let provider, answers;
    function connect() {
      const next = files.getProvider(scheme);
      if (next && next === provider) return;
      provider = next;
      answers = next && createAnswers(next, { at, nameOf: uri => uri.toString(), steady: false }, tell);
      // Nobody can change these files. The extension can say why.
      const readonly = !!next && !!(next.capabilities & Caps.Readonly);
      tell({ type: 'state', state: next ? 'connected' : 'missing', ...readonly && { readonly, why: next.readOnlyMessage?.value.slice(0, 1000) } });
      if (next) reached();
    }
    const opened = files.activateProvider(scheme).catch(() => {}).then(connect);
    return {
      connect: () => opened.then(connect),
      async answer({ id, type, ...question }, content) {
        try {
          await opened;
          if (!answers) throw new Error(say`ENOPRO: No file system provider found for resource '${question.path}'`);
          if (!Object.hasOwn(answers, type)) throw new Error('Unknown question ' + type);
          if (changes.has(type) && provider.capabilities & Caps.Readonly) {
            throw createFileSystemProviderError(say`Unable to modify read-only file '${question.path}'`, Code.NoPermissions);
          }
          const found = await answers[type]({ ...question, content });
          tell({ type: 'answer', id, value: found.value }, found.content);
        } catch (error) {
          tell({ type: 'answer', id, error: { code: code(error), text: error?.message || String(error) } });
        }
      },
    };
  }

  const get = scheme => {
    if (!mounts.has(scheme)) mounts.set(scheme, mount(scheme));
    return mounts.get(scheme);
  };
  // An extension can come late, or go away.
  files.onDidChangeFileSystemProviderRegistrations(({ scheme }) => void mounts.get(scheme)?.connect());
  return {
    /** Something that the app wants from the files with a scheme. */
    ask: ({ scheme, ask, content }) => get(scheme).answer(ask, content === undefined ? undefined : Buffer.from(content, 'base64')),
  };
}
