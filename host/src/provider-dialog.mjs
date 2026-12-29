// The dialogs of the system only know files. In the file systems of
// extensions, VS Code asks with a list of its own: the path is typed, and the
// rows below complete it.
import { FileType, FileSystemProviderErrorCode as Code } from 'vs/platform/files/common/files.js';
import { basename, dirname, isEqual, joinPath } from 'vs/base/common/resources.js';
import { say } from './words.mjs';

const noPath = say('Please enter a path that exists.');
const isFolder = type => !!(type & FileType.Directory);
/** Folders end with a slash, so that typing goes on inside of them. */
const inside = folder => folder.path.endsWith('/') ? folder.path : folder.path + '/';

/**
 * `files` reads the file systems, `open` shows a list, and `confirm` asks
 * whether a file may be replaced. Returns the chosen resources, or nothing.
 */
export async function providerDialog({ files, open, confirm, tell }, { start, save, wantFiles, wantFolders, many, title, label, types }) {
  let stat;
  try { stat = await files.$stat(start); }
  catch (error) {
    if (error.name === Code.Unavailable || !start.path.startsWith('/')) {
      tell(say`File system provider for ${start.toString()} is not available.`);
      return;
    }
  }
  const boxes = many && !save && !wantFolders;
  let folder = stat && isFolder(stat.type) ? start : dirname(start);
  let rows = [];
  // The text that the list wrote itself, and whether it reads a folder.
  let shown = '';
  let busy = false;

  const wanted = file => !types.length || types.some(type => file.toLowerCase().endsWith('.' + type));
  const items = () => rows.map((row, handle) => ({ handle, label: row.name, resourceUri: row.uri, description: '',
    iconPathDto: { id: row.folder ? 'folder' : 'file' } }));

  async function list(next) {
    const entries = await files.$readdir(next);
    const found = entries.map(([name, type]) => ({ name, folder: isFolder(type), uri: joinPath(next, name) }))
      .filter(row => row.folder || (wantFiles || save) && wanted(row.name))
      .sort((a, b) => b.folder - a.folder || a.name.localeCompare(b.name, undefined, { numeric: true, sensitivity: 'base' }));
    const above = dirname(next);
    if (!isEqual(above, next)) found.unshift({ name: '..', folder: true, uri: above });
    [folder, rows] = [next, found];
  }

  return new Promise(resolve => {
    const finish = answer => { if (input.close()) resolve(answer); };
    const refuse = message => input.set({ validationMessage: message, severity: 3, busy: false });

    /** Reads another folder. Without a name, the text stays as somebody types it. */
    async function go(next, name) {
      busy = true;
      input.set({ busy: true, validationMessage: undefined });
      let missing;
      try { await list(next); }
      catch { missing = true; }
      busy = false;
      if (missing) return refuse(noPath);
      const news = { busy: false, items: items(), activeItems: [] };
      if (name === undefined) {
        shown = undefined;
        input.set(news);
        return change(input.state.value);
      }
      shown = inside(next) + name;
      const end = name.lastIndexOf('.') > 0 ? shown.length - name.length + name.lastIndexOf('.') : shown.length;
      // The active rows come last, for a new text makes the first one active.
      input.set({ ...news, value: shown, valueSelection: [shown.length - name.length, name ? end : shown.length] });
    }

    function change(text) {
      if (text === shown || busy) return;
      shown = text;
      const at = text.lastIndexOf('/') + 1;
      const rest = text.slice(at).toLowerCase();
      const next = folder.with({ path: text.slice(0, at) || '/' });
      if (inside(next) !== inside(folder)) return go(next.path === '/' ? next : next.with({ path: next.path.slice(0, -1) }));
      const row = rows.findIndex(row => rest && row.name !== '..' && (row.folder || !save) && row.name.toLowerCase().startsWith(rest));
      input.set({ activeItems: row < 0 ? [] : [row], validationMessage: undefined });
    }

    async function write(uri) {
      const found = await files.$stat(uri).catch(() => {});
      if (found && isFolder(found.type)) return refuse(say('The folder already exists. Please use a new file name.'));
      const place = await files.$stat(dirname(uri)).catch(() => {});
      if (!place || !isFolder(place.type)) return refuse(noPath);
      if (!found || await confirm(say`${basename(uri)} already exists. Are you sure you want to overwrite it?`)) finish([uri]);
    }

    async function accept() {
      if (busy) return;
      const { activeItems: [active], selectedItems, value } = input.state;
      if (selectedItems.length && boxes) {
        const chosen = selectedItems.map(handle => rows[handle]);
        if (chosen.length === 1 && chosen[0].folder) return go(chosen[0].uri, '');
        return finish(chosen.filter(row => !row.folder).map(row => row.uri));
      }
      const row = rows[active];
      // The name of a new file moves along.
      if (row?.folder) return go(row.uri, save ? name : '');
      if (row) return save ? write(row.uri) : finish([row.uri]);
      const path = value.replace(/(?<=.)\/+$/, '');
      const uri = folder.with({ path: path || '/' });
      if (save) {
        if (value.endsWith('/')) return refuse(say('Please enter a valid file name.'));
        return write(types.length && !/[^/]\.[^./]+$/.test(path) ? uri.with({ path: path + '.' + types[0] }) : uri);
      }
      const found = await files.$stat(uri).catch(() => {});
      if (!found) return refuse(noPath);
      if (isFolder(found.type) ? wantFolders : wantFiles) return finish([uri]);
      refuse(wantFiles ? say('Please select a file.') : say('Please select a folder.'));
    }

    const input = open({
      type: 'quickPick', title: title || label, placeholder: boxes ? say('Folder path (use Space to select items)') : say('Folder path'),
      ignoreFocusOut: true, canSelectMany: boxes, sortByLabel: false, matchOnLabel: false, busy: true, items: [],
      // Nothing waits here: the host goes on with the answers of the window.
    }, { $onDidHide: () => finish(), $onDidAccept: () => void accept(), $onDidChangeValue: (_, text) => void change(text) });
    const name = isEqual(folder, start) ? '' : basename(start);
    go(folder, name);
  });
}
