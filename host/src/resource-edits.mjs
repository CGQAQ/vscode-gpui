import { createHash } from 'node:crypto';
import { lstat, readFile, realpath } from 'node:fs/promises';
import { fileParticipants } from './watchers.mjs';
import { basename, dirname, sep } from 'node:path';
import { containingFolder } from './workspace.mjs';
import { decodeText } from './text-encoding.mjs';

const limit = 16 * 1024 * 1024;
const normalize = path => path.replace(/^[A-Z]:/, drive => drive.toLowerCase());

// A new file can go into new folders. The ones above them must not be links.
async function linked(path) {
  for (let folder = dirname(path); ; folder = dirname(folder)) {
    try {
      return normalize(await realpath(folder)) !== folder;
    } catch (error) {
      if (error.code !== 'ENOENT' || folder === dirname(folder)) throw error;
    }
  }
}

// Simulate file identities in WorkspaceEdit order. Keep the original version
// and bytes attached to the file, even across multiple renames. Only the
// workbench commits the plan, after checking every snapshot again.
async function planResources(edits, { docs, versions, active, folders, filePath, editTransaction, encodingAt, reviewed }) {
  const files = new Map();
  const directories = new Set();
  const snapshots = [], operations = [], confirmations = new Set();
  let total = 0;
  function account(size) {
    total += size;
    if (size > limit || total > 64 * 1024 * 1024) throw new Error('Resource edit is too large');
  }
  async function load(key, text = false) {
    if (files.has(key)) return files.get(key);
    // A directory move is one exclusive rename. Resolve later text edits
    // to the checked original file without enumerating the tree.
    let path = key;
    for (let parent = dirname(key); parent !== dirname(parent); parent = dirname(parent)) {
      if (!directories.has(parent)) continue;
      const folder = files.get(parent);
      if (!text || !folder?.directory) throw new Error('Overlapping folder edits');
      path = folder.origin + key.slice(parent.length);
      break;
    }
    const folder = containingFolder(folders, path);
    if (!folder || folder.uri.fsPath === path || await linked(path)) {
      throw new Error('Expected a workspace file outside of linked folders');
    }
    const version = versions.get(path), doc = docs.get(path);
    if (version !== doc?.version) throw new Error('Document changed');
    const meta = await lstat(path, { bigint: true }).catch(error => {
      if (error.code !== 'ENOENT') throw error;
    });
    let file;
    if (meta?.isDirectory()) {
      if (doc || normalize(await realpath(path)) !== path) throw new Error('Invalid folder');
      const directory = String(meta.mtimeNs) + ':' + (process.platform === 'win32' ? 0 : meta.ino);
      directories.add(key);
      file = { directory, origin: path };
    } else if (meta) {
      if (!meta.isFile()) throw new Error('Expected a regular file');
      account(Number(meta.size));
      const bytes = await readFile(path);
      file = { bytes, version, doc, origin: path, dirty: doc?.dirty };
    } else if (doc) throw new Error('Open document has no backing file');
    files.set(key, file);
    snapshots.push({ path, version, directory: file?.directory,
      digest: file?.bytes && createHash('sha256').update(file.bytes).digest('hex') });
    return file;
  }
  function discard(path, file, reason) {
    if (file.directory) throw new Error('Cannot delete or replace a folder');
    if (file.dirty || file.change) throw new Error('Cannot discard edited text');
    const name = file.origin && file.origin !== path ? file.origin + ' (moved to ' + path + ')' : path;
    // A preview already listed it.
    if (!reviewed || reason !== 'Delete') confirmations.add(reason + ' ' + name);
    operations.push({ operation: 'delete', path, replaced: reason === 'Replace' });
    files.set(path, undefined);
  }

  const pending = new Map();
  function flush() {
    for (const [path, group] of pending) {
      const file = files.get(path);
      // Renames keep the original file's decoder even when the destination
      // has a different extension or a different folder setting.
      const disk = file.doc ? undefined : file.disk ??= decodeText(file.bytes, encodingAt(file.origin ?? path));
      const source = file.change?.text ?? file.doc?.text ?? disk.text;
      const previousCrlf = file.change?.crlf;
      const { text, tabstops, crlf, spans } = editTransaction(source, group, undefined, path, previousCrlf ?? file.doc?.crlf,
        { minimal: file.origin === active });
      file.change = { version: file.version, original: disk?.original, encoding: disk?.encoding,
        text, crlf: crlf ?? previousCrlf, spans: file.doc && !file.change ? spans : undefined,
        tabstops: file.origin === active ? tabstops : undefined };
    }
    pending.clear();
  }
  for (const edit of edits) {
    const { oldResource, newResource, options = {}, metadata } = edit;
    if (edit.textEdit) {
      const path = filePath(edit.resource);
      const file = await load(path, true);
      if (!file || file.directory || (edit.versionId != null && edit.versionId !== file.version)) return false;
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
    if (source?.directory && (!to || edit.copy)) return false;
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
      if (source?.directory || target.directory) return false;
      discard(to, target, 'Replace');
    }
    if (metadata?.needsConfirmation) confirmations.add(from ? 'Move ' + from + ' → ' + to : 'Create ' + to);
    if (from && !edit.copy) {
      if (source.directory) {
        directories.add(to);
        for (const [child, state] of [...files]) {
          if (!child.startsWith(from + sep)) continue;
          files.delete(child);
          files.set(to + child.slice(from.length), state);
        }
      }
      operations.push({ operation: 'rename', path: from, newPath: to });
      files.set(from, undefined);
      files.set(to, source);
    } else {
      const { contents } = options;
      if (contents && contents.type !== 'base64') return false;
      // workspace.fs.copy creates a separate file from the checked disk
      // snapshot. Unsaved source text stays in its original editor.
      const bytes = from ? source.bytes : Buffer.from(contents?.value ?? '', 'base64');
      account(bytes.length);
      files.set(to, { bytes });
      operations.push({ operation: 'create', path: to, contents: bytes.toString('base64') });
    }
  }
  flush();
  const changes = [];
  for (const [path, file] of files) if (file?.change) changes.push({ path, ...file.change });
  return { changes, operations, snapshots, confirmations };
}

// Show one review for the extra changes contributed through waitUntil. The
// caller keeps ownership of the original operation and can cancel it entirely.
async function participate(operations, context, original = []) {
  const data = await fileParticipants(context.ext, operations, context.participantTimeout());
  if (!data) return;
  let plan, reason;
  const files = new Set();
  try {
    for (const change of data.edits) {
      if (!change.textEdit) throw new Error('A listener requested a nested file operation');
      const path = context.filePath(change.resource);
      if (operations.some(op => op.operation === 'delete' && !op.replaced &&
        (op.path === path || path.startsWith(op.path + sep)))) throw new Error('A listener edited a deleted file');
      files.add(path);
    }
    // A participant may open a closed import while computing its changes.
    // Only accept the exact model version attached by Code - OSS.
    const versions = new Map(context.versions);
    for (const edit of data.edits) {
      const path = context.filePath(edit.resource);
      if (!versions.has(path) && edit.versionId != null && edit.versionId === context.docs.get(path)?.version) {
        versions.set(path, edit.versionId);
      }
    }
    plan = await planResources([...data.edits, ...original], { ...context, versions });
    if (!plan) throw new Error('Files changed or edits conflict');
  } catch (error) {
    reason = error.message;
  }
  // An extension can insist on a question for some of its changes.
  const always = plan && !data.edits.some(edit => edit.metadata?.needsConfirmation);
  if (always && context.fileChoice.keeps()) return plan;
  const items = [];
  if (plan) {
    items.push({ handle: 1, label: 'Apply Additional Edits', description: data.names });
    items.push({ handle: 3, label: 'Inspect Proposed Edits…', description: String(data.edits.length) });
    if (always) items.push({ handle: 4, label: 'Always Apply Additional Edits', description: 'Do not ask me again' });
  }
  items.push({ handle: 0, label: 'Continue Without Edits', description: reason });
  items.push({ handle: 2, label: 'Cancel File Operation' });
  const summary = [...files].map(path => basename(path)).join(', ');
  if (context.session != null) context.send({ type: 'fileOperationReview', session: context.session });
  for (;;) {
    const reply = await context.request({
      type: 'pick', title: 'Review File Changes', items,
      placeholder: plan ? 'Proposed edits · ' + summary : 'Cannot apply edits from ' + data.names,
    });
    if (!reply.ok) return false;
    if (reply.value === 0) return;
    if (reply.value === 4 && always) context.fileChoice.keep(true);
    if (reply.value === 1 || reply.value === 4) return plan || false;
    if (reply.value !== 3 || !plan) return false;
    const rows = data.edits.map(({ resource, textEdit: { range, text } }, index) => {
      const path = context.filePath(resource);
      const line = range.startLineNumber, column = range.startColumn;
      const insert = line === range.endLineNumber && column === range.endColumn;
      const action = insert ? 'Insert' : text ? 'Replace with' : 'Delete';
      return { handle: index, label: basename(path) + ':' + line + ':' + column + ' · ' + action,
        description: text ? JSON.stringify(text.slice(0, 300)) : 'through ' + range.endLineNumber + ':' + range.endColumn };
    });
    await context.request({ type: 'pick', title: 'Proposed Edits', placeholder: 'Return to review', items: rows });
  }
}

export async function prepareExplorer(event, context) {
  const { session } = event;
  try {
    const plan = await participate(event.operations ?? [event], { ...context, session });
    context.send({ type: 'fileOperationReady', session, changes: plan === false ? undefined : plan?.changes ?? [] });
  } catch (error) {
    context.send({ type: 'fileOperationReady', session, error: error.message });
  }
}

export async function applyResources(edits, context) {
  const { request } = context;
  let plan = await planResources(edits, context);
  if (!plan) return false;
  if (!plan.changes.length && !plan.operations.length) return true;
  for (const label of plan.confirmations) {
    const { ok, value } = await request({
      type: 'pick', title: 'Confirm Workspace Edit', placeholder: label,
      items: [{ handle: 0, label: 'Cancel' }, { handle: 1, label }],
    });
    if (!ok || value !== 1) return false;
  }
  if (plan.operations.length) {
    const merged = await participate(plan.operations, context, edits);
    if (merged === false) return false;
    if (merged) {
      // No listener or external writer can change the resources approved above.
      const after = new Map(merged.snapshots.map(s => [s.path, s]));
      if (plan.snapshots.some(s => !after.has(s.path) || after.get(s.path).digest !== s.digest
        || after.get(s.path).directory !== s.directory
        || after.get(s.path).version !== s.version)) return false;
      plan = merged;
    }
  }
  const { operations, snapshots, changes } = plan;
  return (await request({ type: 'resourceEdit', title: context.title, operations, snapshots, changes })).ok;
}
