import { constants, lstatSync, realpathSync, unlinkSync } from 'node:fs';
import { lstat, open, realpath } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { basename, dirname, isAbsolute, join, normalize } from 'node:path';
import { Readable } from 'node:stream';
import { pipeline } from 'node:stream/promises';
import { URI } from 'vs/base/common/uri.js';
import { localProgressId } from './ui-native.mjs';
import { say } from './words.mjs';

const limit = 16 * 1024 * 1024;
const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;
const unsafe = /[\x00-\x1f\x7f\u202a-\u202e\u2066-\u2069]/;
const bigint = { bigint: true };
class DownloadError extends Error {}

function resource(raw) {
  if (!raw || typeof raw.scheme !== 'string' ||
      [raw.authority, raw.path, raw.query, raw.fragment].some(part => part != null &&
        (typeof part !== 'string' || part.length > 16384 || !part.isWellFormed() || unsafe.test(part)))) {
    throw new DownloadError('Invalid download URI.');
  }
  // Ignore any serialized fsPath or external URL cache.
  return URI.from(raw, true);
}

function local(uri) {
  // URI.fsPath lowercases a Windows drive letter.
  const path = process.platform === 'win32' ? uri.path.replace(/^\/[A-Z]:/, drive => drive.toLowerCase()) : uri.path;
  if (uri.scheme !== 'file' || uri.authority || uri.query || uri.fragment ||
      !isAbsolute(uri.fsPath) || /^[/\\]{2}/.test(uri.fsPath) || normalize(uri.fsPath) !== uri.fsPath ||
      URI.file(uri.fsPath).path !== path) throw new DownloadError('Expected a local file.');
  return uri.fsPath;
}

function remote(uri) {
  const url = uri.scheme === 'https' && uri.authority && !/[@\\/?#\s]/.test(uri.authority) && URL.parse(uri.toString(true));
  if (!url || url.protocol !== 'https:' || url.username || url.password) {
    throw new DownloadError('Downloads require an HTTPS URL without credentials or a trusted local file.');
  }
  url.hash = '';
  return url;
}

function same(a, b) {
  return a.dev === b.dev && a.ino === b.ino && a.birthtimeNs === b.birthtimeNs;
}

function unchanged(a, b) {
  return same(a, b) && a.size === b.size && a.mtimeNs === b.mtimeNs && a.ctimeNs === b.ctimeNs;
}

async function responseStream(url, signal) {
  // Use the Node extension host's patched fetch. Approval covers one origin
  // and does not authorize following redirects or forwarding credentials.
  const response = await fetch(url, {
    credentials: 'omit', redirect: 'error', referrerPolicy: 'no-referrer', cache: 'no-store', signal,
  });
  const size = response.headers.get('content-length');
  if (response.status !== 200 || response.redirected || !response.body || response.headers.has('content-range') ||
      (size !== null && (!/^\d+$/.test(size) || Number(size) > limit))) {
    await response.body?.cancel().catch(() => {});
    throw new DownloadError('The download did not return a complete resource within the 16 MiB limit.');
  }
  // fetch decodes compressed content. Its transfer length then differs
  // from the bytes delivered to the file, which are always capped below.
  return {
    stream: Readable.fromWeb(response.body, { signal }),
    size: size !== null && !response.headers.has('content-encoding') ? Number(size) : undefined,
  };
}

export function createDownloads({ ui, trusted }) {
  // _workbench.downloadResource allocates a UUID directly under tmpdir().
  // Pin the directory before any extension can change the environment.
  const directory = URI.file(tmpdir()).fsPath;
  let root, rootInfo;
  try {
    // Unlike the native variant, realpathSync keeps a Windows drive's case and
    // would never match the asynchronous checks below.
    root = realpathSync.native(directory);
    rootInfo = lstatSync(root, bigint);
  } catch { /* Missing temporary storage only disables downloads. */ }

  const files = new Map(), active = new Map();
  const progress = ui.services.MainThreadProgress;
  let closed = false;
  function remove(path) {
    const item = files.get(path);
    if (!item) return;
    try {
      const info = lstatSync(path, bigint);
      if (info.isFile() && (item.finished ? unchanged : same)(info, item.info)) unlinkSync(path);
    } catch { /* The caller may have moved or removed its file. */ }
    files.delete(path);
  }
  process.once('exit', () => {
    for (const path of files.keys()) remove(path);
  });

  function hasRoom() {
    if (closed || active.size >= 4) return false;
    if (files.size + active.size < 16) return true;
    // In-progress outputs already have a slot in active. Reclaim completed
    // slots if the extension moved or deleted the file after receiving it.
    let used = active.size;
    for (const [path, item] of files) {
      if (!item.finished) continue;
      const info = lstatSync(path, { bigint: true, throwIfNoEntry: false });
      if (info && same(item.info, info)) used++;
      else files.delete(path);
    }
    return used < 16;
  }

  async function download(source, destination) {
    if (!hasRoom()) {
      throw new DownloadError('Temporary download capacity reached for this window.');
    }
    const path = local(resource(destination));
    const name = basename(path);
    if (!rootInfo?.isDirectory() || dirname(path) !== directory || !uuid.test(name)) {
      throw new DownloadError('Invalid temporary download destination.');
    }
    const outputPath = join(root, name);
    const uri = resource(source);
    const inputPath = uri.scheme === 'file' ? local(uri) : undefined;
    const url = inputPath ? undefined : remote(uri);
    const id = localProgressId();
    const controller = new AbortController();
    const { signal } = controller;
    active.set(id, controller);
    let input, output, item, started, timer;
    try {
      let original;
      if (inputPath) {
        if (!await trusted(uri)) throw new DownloadError('The source file is not trusted.');
        original = await lstat(inputPath, bigint);
        if (!original.isFile() || original.size > limit) throw new DownloadError('Expected a regular file of at most 16 MiB.');
      }
      const allowed = await ui.modalMessage('warn', 'Allow this extension download?',
        (url ? 'Get a resource from ' + url.origin : 'Copy ' + inputPath) +
        '\n\nThe extension will receive a private temporary file of up to 16 MiB. The workbench will not open or run it.',
        [{ handle: 0, title: say('Cancel'), isCloseAffordance: true }, { handle: 1, title: say('Allow Once') }]);
      if (allowed !== 1 || closed) throw new DownloadError('Download cancelled.');
      started = true;
      progress.$startProgress(id, { title: 'Downloading extension resource', cancellable: true });
      timer = setTimeout(() => controller.abort(), 30_000);

      if (inputPath) {
        if (!await trusted(uri)) throw new DownloadError('The source file is no longer trusted.');
        input = await open(inputPath, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
        if (!unchanged(original, await input.stat(bigint))) throw new DownloadError('The source changed during approval.');
      }
      if (await realpath(directory) !== root || !same(rootInfo, await lstat(root, bigint)) || files.has(outputPath)) {
        throw new DownloadError('Temporary storage changed during approval.');
      }
      signal.throwIfAborted();
      output = await open(outputPath, 'wx', 0o600);
      item = { info: await output.stat(bigint) };
      files.set(outputPath, item);
      const { stream, size } = input
        ? { stream: input.createReadStream(), size: Number(original.size) }
        : await responseStream(url, signal);
      let bytes = 0;
      await pipeline(stream, async function* (chunks) {
        for await (const chunk of chunks) {
          bytes += chunk.length;
          if (bytes > limit) throw new DownloadError('Download exceeds 16 MiB.');
          yield chunk;
        }
      }, output.createWriteStream(), { signal });
      const completed = await lstat(outputPath, bigint);
      if (size !== undefined && size !== bytes) throw new DownloadError('Download size mismatch.');
      if (!same(item.info, completed) || completed.size !== BigInt(bytes) || await realpath(directory) !== root ||
          (input && !unchanged(original, await lstat(inputPath, bigint)))) {
        throw new DownloadError('A download file changed during transfer.');
      }
      signal.throwIfAborted();
      item.info = completed;
      item.finished = true;
    } finally {
      clearTimeout(timer);
      await input?.close().catch(() => {});
      await output?.close().catch(() => {});
      if (item && !item.finished && files.get(outputPath) === item) remove(outputPath);
      active.delete(id);
      if (started) progress.$progressEnd(id);
    }
  }

  return {
    service: {
      async $download(source, destination) {
        try { await download(source, destination); }
        catch (error) {
          // Network and filesystem errors can contain URLs, local paths and
          // server text. Only return our own messages over the command API.
          if (error instanceof DownloadError) throw error;
          throw new Error(error?.name === 'AbortError' ? 'Download cancelled.' : 'Unable to download the resource.');
        }
      },
    },
    cancel(id) {
      const controller = active.get(id);
      controller?.abort();
      return !!controller;
    },
    shutdown() {
      closed = true;
      for (const controller of active.values()) controller.abort();
    },
  };
}
