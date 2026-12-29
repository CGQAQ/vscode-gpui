// Applies a workspace edit one step after the other, with the order, the
// events and the errors of VS Code (bulkFileEdits.ts, workingCopyFileService.ts).
// Simple changes in the workspace happen at once instead, see resource-edits.mjs.
import { VSBuffer } from 'vs/base/common/buffer.js';
import { CancellationToken } from 'vs/base/common/cancellation.js';
import { extUriBiasedIgnorePathCase as paths } from 'vs/base/common/resources.js';
import { URI } from 'vs/base/common/uri.js';
import { FileOperation, FileSystemProviderCapabilities as Caps } from 'vs/platform/files/common/files.js';
import { apart, asOneStep, keepInExplorer, wholeEdit } from './whole-edits.mjs';
import { say } from './words.mjs';

const kindOf = edit => edit.cellEdit ? 'cells' : edit.textEdit ? 'edit' : !edit.newResource ? 'delete'
  : !edit.oldResource ? 'create' : edit.copy || edit.options?.copy ? 'copy' : 'move';
const operations = { create: FileOperation.CREATE, copy: FileOperation.COPY, move: FileOperation.MOVE, delete: FileOperation.DELETE };
const label = uri => uri.scheme === 'file' ? uri.fsPath : uri.toString(true);

// A folder goes after what is in it.
function inGroups(edits) {
  const groups = [];
  for (const edit of edits) {
    const kind = kindOf(edit), last = groups.at(-1);
    const above = kind === 'delete' && last?.kind === kind
      && last.edits.some(other => paths.isEqualOrParent(URI.revive(other.oldResource), URI.revive(edit.oldResource)));
    if (last?.kind === kind && !above) last.edits.push(edit);
    else groups.push({ kind, edits: [edit] });
  }
  return groups;
}

export function createFileEdits({ ext, disk, documents, applyText, participate, confirm, usesTrash, trusted, send }) {
  const { files } = disk;
  const trashes = (uri, options) => !options.skipTrashBin && files.hasCapability(uri, Caps.Trash)
    && (uri.scheme !== 'file' || usesTrash());
  const present = uri => files.exists(uri);
  const left = async (target, { overwrite, ignoreIfExists }) => overwrite === undefined && ignoreIfExists && await present(target);
  const check = result => { if (result instanceof Error) throw result; };

  // The window asks about files on the disk. Nothing else can bring back
  // what was in the file system of an extension.
  // `agreed` gets those whose unsaved text the questions name.
  async function losses(edits, agreed) {
    const found = [];
    for (const edit of edits) {
      const { metadata, options = {} } = edit, kind = kindOf(edit);
      const from = URI.revive(edit.oldResource), to = URI.revive(edit.newResource);
      const lost = kind === 'delete' ? from : options.overwrite && to;
      if (lost && lost.scheme !== 'file' && await present(lost) && !(kind === 'delete' && trashes(lost, options))
        && !(from && kind === 'move' && paths.isEqual(from, lost))) {
        const unsaved = documents.unsaved(lost);
        if (unsaved) agreed.push(lost);
        found.push((kind === 'delete' ? 'Permanently delete ' : 'Replace ') + label(lost) + (unsaved ? ' with unsaved changes' : ''));
      } else if (metadata?.needsConfirmation) {
        found.push(edit.resource ? say`Edit ${label(URI.revive(edit.resource))}` : kind === 'delete' ? say`Delete ${label(from)}`
          : kind === 'create' ? say`Create ${label(to)}` : (kind === 'copy' ? 'Copy ' : 'Move ') + label(from) + ' → ' + label(to));
      }
    }
    return found;
  }

  async function planned(kind, edits) {
    const list = [];
    for (const edit of edits) {
      const { options = {} } = edit;
      const source = URI.revive(edit.oldResource), target = URI.revive(edit.newResource);
      if (kind === 'delete') {
        if (!await present(source)) {
          if (options.ignoreIfNotExists) continue;
          throw new Error(source + ' does not exist and can not be deleted');
        }
        const useTrash = trashes(source, options);
        check(await files.canDelete(source, { recursive: options.recursive, useTrash }));
        list.push({ target: source, run: () => useTrash || source.scheme !== 'file'
          ? files.del(source, { recursive: options.recursive, useTrash }) : disk.deleteForGood(source, options) });
      } else if (kind === 'create') {
        // A later edit makes the text.
        if (target.scheme === 'untitled' || await left(target, options)) continue;
        const { overwrite, folder, contents } = options;
        if (!folder) check(await files.canCreateFile(target, { overwrite }));
        if (contents && contents.type !== 'base64') throw new Error('Unknown contents');
        const bytes = VSBuffer.wrap(Buffer.from(contents?.value ?? '', 'base64'));
        list.push({ target, run: async () => {
          if (folder) return files.createFolder(target);
          if (overwrite && target.scheme === 'file' && await present(target)) await files.del(target, { useTrash: true });
          return files.createFile(target, bytes, { overwrite });
        } });
      } else {
        if (await left(target, options)) continue;
        const overwrite = !!options.overwrite;
        check(await files[kind === 'copy' ? 'canCopy' : 'canMove'](source, target, overwrite));
        list.push({ source, target, run: () => kind === 'copy' ? files.copy(source, target, overwrite, CancellationToken.None)
          : files.move(source, target, overwrite, undefined, CancellationToken.None) });
      }
    }
    return list;
  }

  async function operate(kind, edits, { listeners, agreed }) {
    const steps = await planned(kind, edits);
    if (!steps.length) return true;
    const pairs = steps.map(({ source, target }) => source ? { source, target } : { target });
    if (listeners && await participate(operations[kind], pairs) === false) return false;
    for (const { target, run } of steps) {
      const keep = agreed.some(uri => paths.isEqual(uri, target)) && documents.discard(target);
      try {
        await run();
        await disk.settled();
        const isNew = target.scheme === 'file' && ['create', 'copy'].includes(kind);
        if (isNew) send({ type: 'madeFile', path: target.fsPath, copied: kind === 'copy', group: wholeEdit() });
      } finally {
        if (keep) keep();
      }
    }
    await apart(() => ext.ExtHostFileSystemEventService.$onDidRunFileOperation(operations[kind], pairs));
    return true;
  }

  /** `listeners` is false if extensions have already heard of the changes, and
   * `asked` is true if nobody has to ask again. */
  async function applyInOrder(edits, { listeners = true, asked = false } = {}) {
    const onDisk = edit => [edit.oldResource, edit.newResource].some(uri => uri?.scheme === 'file');
    if (edits.some(onDisk) && !await trusted()) return false;
    const agreed = [], questions = await losses(edits, agreed);
    if (!asked && questions.length && !await confirm(questions)) return false;
    return asOneStep(async () => {
      keepInExplorer();
      for (const { kind, edits: group } of inGroups(edits)) {
        const done = kind === 'edit' || kind === 'cells' ? await applyText(group.map(({ metadata, ...edit }) => edit)) : await operate(kind, group, { listeners, agreed });
        if (!done) return false;
      }
      return true;
    }, send);
  }

  return { applyInOrder,
    /** What to ask before an edit in which nobody asks later. */
    async questions(edits) {
      const labels = await losses(edits, []);
      for (const { oldResource, newResource, options, metadata } of edits) {
        const uri = URI.revive(oldResource);
        if (uri?.scheme === 'file' && !newResource && !metadata?.needsConfirmation && !trashes(uri, options ?? {}) && await present(uri)) {
          labels.push('Permanently delete ' + label(uri));
        }
      }
      return labels;
    } };
}
