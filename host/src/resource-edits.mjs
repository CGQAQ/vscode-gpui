import { createHash } from 'node:crypto';
import { lstat, readFile, realpath } from 'node:fs/promises';
import { dirname } from 'node:path';
import { containingFolder } from './workspace.mjs';
import { decodeText } from './text-encoding.mjs';

const limit = 16 * 1024 * 1024;
const normalize = path => path.replace(/^[A-Z]:/, drive => drive.toLowerCase());

// Simulate file identities in WorkspaceEdit order. Keep the original version
// and bytes attached to the file, even across multiple renames. Only the
// workbench commits the plan, after checking every snapshot again.
export async function applyResources(edits, { docs, versions, active, folders, request, filePath, editTransaction }) {
  const files = new Map();
  const snapshots = [], operations = [], confirmations = new Set();
  let total = 0;
  function account(size) {
    total += size;
    if (size > limit || total > 64 * 1024 * 1024) throw new Error('Resource edit is too large');
  }
  async function load(path) {
    if (files.has(path)) return files.get(path);
    const folder = containingFolder(folders, path);
    if (!folder || folder.uri.fsPath === path || normalize(await realpath(dirname(path))) !== dirname(path)) {
      throw new Error('Expected a workspace file in an existing folder');
    }
    const version = versions.get(path), doc = docs.get(path);
    if (version !== doc?.version) throw new Error('Document changed');
    const meta = await lstat(path).catch(error => {
      if (error.code !== 'ENOENT') throw error;
    });
    let file;
    if (meta) {
      if (!meta.isFile()) throw new Error('Expected a regular file');
      account(meta.size);
      const bytes = await readFile(path);
      file = { bytes, version, doc, origin: path, dirty: doc?.dirty };
    } else if (doc) throw new Error('Open document has no backing file');
    files.set(path, file);
    snapshots.push({ path, version, digest: file && createHash('sha256').update(file.bytes).digest('hex') });
    return file;
  }
  function discard(path, file, reason) {
    if (file.dirty || file.change) throw new Error('Cannot discard edited text');
    const name = file.origin && file.origin !== path ? file.origin + ' (moved to ' + path + ')' : path;
    confirmations.add(reason + ' ' + name);
    operations.push({ operation: 'delete', path, replaced: reason === 'Replace' });
    files.set(path, undefined);
  }

  const pending = new Map();
  function flush() {
    for (const [path, group] of pending) {
      const file = files.get(path);
      const disk = file.doc ? undefined : decodeText(file.bytes);
      const source = file.change?.text ?? file.doc?.text ?? disk.text;
      const { text, tabstops } = editTransaction(source, group, undefined, path);
      file.change = { version: file.version, original: disk?.original, encoding: disk?.encoding,
        text, tabstops: file.origin === active ? tabstops : undefined };
    }
    pending.clear();
  }
  for (const edit of edits) {
    const { oldResource, newResource, options = {}, metadata } = edit;
    if (edit.textEdit) {
      const path = filePath(edit.resource);
      const file = await load(path);
      if (!file || (edit.versionId != null && edit.versionId !== file.version)) return false;
      if (metadata?.needsConfirmation) confirmations.add('Edit ' + path);
      if (!pending.has(path)) pending.set(path, []);
      pending.get(path).push(edit.textEdit);
      continue;
    }
    flush();
    if (!oldResource && !newResource) return false;
    const from = oldResource && filePath(oldResource), to = newResource && filePath(newResource);
    const source = from && await load(from);
    if (from && !source) {
      if (!to && options.ignoreIfNotExists) continue;
      return false;
    }
    if (from === to) continue;
    if (!to) {
      discard(from, source, 'Delete');
      continue;
    }
    const target = await load(to);
    if (target) {
      if (options.overwrite !== true) {
        if (options.overwrite === undefined && options.ignoreIfExists) continue;
        return false;
      }
      discard(to, target, 'Replace');
    }
    if (metadata?.needsConfirmation) confirmations.add(from ? 'Move ' + from + ' → ' + to : 'Create ' + to);
    if (from) {
      operations.push({ operation: 'rename', path: from, newPath: to });
      files.set(from, undefined);
      files.set(to, source);
    } else {
      const { contents } = options;
      if (contents && contents.type !== 'base64') return false;
      const bytes = Buffer.from(contents?.value ?? '', 'base64');
      account(bytes.length);
      files.set(to, { bytes });
      operations.push({ operation: 'create', path: to, contents: bytes.toString('base64') });
    }
  }
  flush();
  const changes = [];
  for (const [path, file] of files) if (file?.change) changes.push({ path, ...file.change });
  if (!changes.length && !operations.length) return true;
  for (const label of confirmations) {
    const { ok, value } = await request({
      type: 'pick', title: 'Confirm Workspace Edit', placeholder: label,
      items: [{ handle: 0, label: 'Cancel' }, { handle: 1, label }],
    });
    if (!ok || value !== 1) return false;
  }
  return (await request({ type: 'resourceEdit', operations, snapshots, changes })).ok;
}
