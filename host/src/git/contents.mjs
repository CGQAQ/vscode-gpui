// The files of a commit or of the index, by the addresses that `toGitUri` makes.
import { join } from 'node:path';
import { Disposable, EventEmitter, FileChangeType, FileSystemError, FileType, workspace } from 'vscode';
import { fromGitUri } from 'vs-git/uri.ts';
import { isDescendant, pathEquals } from 'vs-git/util.ts';
import bridge from './bridge.cjs';

// A comparison with the start of a history names the empty tree.
const empty = ['4b825dc642cb6eb9a060e54bf8d69288fbee4904', '6ef19b41225c5369f1c104d45d8d85efa9b057b53b14b4b9b939dd74decc5321'];
const never = () => { throw FileSystemError.NoPermissions('Git keeps this file.'); };

export class Contents {
  #changed = new EventEmitter();
  #time = Date.now();
  onDidChangeFile = this.#changed.event;
  createDirectory = never;
  readDirectory = never;
  writeFile = never;
  delete = never;
  rename = never;

  constructor(model) {
    this.model = model;
    this.parts = Disposable.from(this.#changed,
      model.onDidOpenRepository(({ rootUri, state }) => state.onDidChange(() => this.#tell(rootUri.fsPath))),
      workspace.registerFileSystemProvider('git', this, { isReadonly: true, isCaseSensitive: true }));
  }

  #tell(root) {
    this.#time = Date.now();
    const shown = workspace.textDocuments.map(({ uri }) => uri).filter(uri => uri.scheme === 'git' && isDescendant(root, uri.fsPath));
    if (shown.length) this.#changed.fire(shown.map(uri => ({ type: FileChangeType.Changed, uri })));
  }

  async #find(uri) {
    const { model } = this;
    if (!model.ready) await bridge.host.refresh();
    const { path, ref } = fromGitUri(uri);
    const parent = model.all().find(({ root, values }) => values.submodules.some(module => pathEquals(join(root, module.path), path)));
    const repository = parent ?? model.around(uri);
    if (!repository) throw FileSystemError.FileNotFound(uri);
    const isStaged = () => repository.values.indexChanges.some(change => pathEquals(change.uri.fsPath, path));
    const name = ref === '~' ? isStaged() ? '' : 'HEAD' : ref.replace(/^~(\d)$/, ':$1');
    return { path, ref: name, repository, isModule: Boolean(parent) };
  }

  watch() { return new Disposable(() => {}); }

  async stat(uri) {
    const { path, ref, repository } = await this.#find(uri);
    const of = size => ({ type: FileType.File, size, mtime: this.#time, ctime: 0 });
    try {
      return of((await repository.read(git => git.getObjectDetails(ref, path))).size);
    } catch {
      if (empty.includes(ref)) return of(0);
      throw FileSystemError.FileNotFound(uri);
    }
  }

  async readFile(uri) {
    const { path, ref, repository, isModule } = await this.#find(uri);
    // A submodule has no text of its own, so this is its commit, as `git diff` shows it.
    const module = async () => {
      const { mode, object } = await repository.read(git => git.getObjectDetails(ref, path)).catch(() => ({}));
      return mode === '160000' ? new TextEncoder().encode(`Subproject commit ${object}\n`) : undefined;
    };
    // Git would show that commit if the repository has it too.
    const commit = isModule && await module();
    if (commit) return commit;
    try {
      return await repository.read(git => git.buffer(ref, path));
    } catch {
      const found = !isModule && await module();
      if (found) return found;
      if (empty.includes(ref)) return new Uint8Array();
      throw FileSystemError.FileNotFound(uri);
    }
  }

  dispose() { this.parts.dispose(); }
}
