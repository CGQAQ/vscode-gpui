// Shows the profiles that the debugger, Node.js and browsers write.
import { existsSync } from 'node:fs';
import { basename, isAbsolute, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Worker } from 'node:worker_threads';
import vscode from 'vscode';
import { bytes, isFile, percent, time } from './rows.mjs';

const VIEW = 'jsProfileVisualizer.';
const CLEAR = 'extension.jsProfileVisualizer.table.clearCodeLenses', CONTEXT = 'jsProfileVisualizer.hasCodeLenses';

/** Reads a file and answers what a page wants to know about it. */
class Reader {
  #worker; #waiting = new Map(); #last = 0;

  constructor(path, kind) {
    this.#worker = new Worker(join(import.meta.dirname, 'reader.cjs'), { workerData: { path, kind } });
    this.model = new Promise((resolve, reject) => {
      this.#worker.on('message', ({ request, model, error, ...rows }) => {
        if (request !== undefined) this.#waiting.get(request)?.(rows);
        else if (error) reject(new Error(error));
        else resolve(model);
      });
      this.#worker.on('error', reject);
      this.#worker.on('exit', () => reject(new Error('The file was closed.')));
    });
    this.model.catch(() => {});
    // A profile is read once, and only a snapshot has more to tell.
    if (kind !== 'snapshot') void this.model.finally(() => this.dispose()).catch(() => {});
  }

  ask({ what, of, from }) {
    return new Promise(done => {
      this.#waiting.set(++this.#last, done);
      this.#worker.postMessage({ request: this.#last, what, of, from });
    });
  }

  dispose() { void this.#worker.terminate(); }
}

/** The file of a place. A profile can come from another folder or another computer. */
function fileOf(place, root) {
  let { path, url } = place;
  if (!isFile(place)) return;
  if (!path) {
    try { path = url.startsWith('file:') ? fileURLToPath(url) : url; } catch { return; }
  }
  if (existsSync(path)) return path;
  const way = root && isAbsolute(path) ? relative(root, path) : path;
  if (isAbsolute(way) || way.startsWith('..')) return;
  return vscode.workspace.workspaceFolders?.map(({ uri }) => join(uri.fsPath, way)).find(existsSync);
}

async function openPlace(place, root, beside) {
  const path = fileOf(place, root);
  if (!path) return void vscode.window.showWarningMessage(`The file ${basename(place.path ?? place.url)} was not found.`);
  const at = new vscode.Position(place.line, place.column);
  await vscode.window.showTextDocument(vscode.Uri.file(path), { selection: new vscode.Range(at, at), viewColumn: beside ? vscode.ViewColumn.Beside : vscode.ViewColumn.Active });
}

/** What the functions of the last profile took, above them in their files. */
class Lenses {
  #files = new Map(); #changed = new vscode.EventEmitter();
  onDidChangeCodeLenses = this.#changed.event;

  #key(path) { return process.platform === 'linux' ? path : path.toLowerCase(); }

  show(model) {
    this.#files.clear();
    const { unit, functions, root, all } = model ?? { functions: [] }, say = unit === 'time' ? time : bytes, what = unit === 'time' ? 'Time' : 'Size';
    for (const { place, self, total } of functions) {
      const path = total && place && fileOf(place, root);
      if (!path) continue;
      const key = this.#key(path), list = this.#files.get(key) ?? [];
      list.push({ line: place.line, title: `${say(self)} Self ${what}, ${say(total)} Total ${what} (${percent(total, all)})` });
      this.#files.set(key, list);
    }
    void vscode.commands.executeCommand('setContext', CONTEXT, this.#files.size > 0);
    this.#changed.fire();
  }

  provideCodeLenses(document) {
    const rows = this.#files.get(this.#key(document.uri.fsPath)) ?? [];
    return rows.filter(({ line }) => line < document.lineCount).map(({ line, title }) => new vscode.CodeLens(new vscode.Range(line, 0, line, 0), { title, command: '' }));
  }
}

function pageOf(webview, folder) {
  const file = name => webview.asWebviewUri(vscode.Uri.joinPath(folder, name));
  return `<!DOCTYPE html><html lang="en"><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src ${webview.cspSource}; style-src ${webview.cspSource} 'unsafe-inline'">
<link rel="stylesheet" href="${file('view.css')}"><script defer src="${file('view.js')}"></script></head>
<body><main><p class="none">Reading the file…</p></main></body></html>`;
}

function editor(folder, kind, lenses) {
  return {
    openCustomDocument: uri => {
      const reader = new Reader(uri.fsPath, kind);
      return { uri, reader, dispose: () => reader.dispose() };
    },
    resolveCustomEditor({ reader }, { webview }) {
      webview.options = { enableScripts: true, localResourceRoots: [folder] };
      const send = async () => {
        try {
          const model = await reader.model;
          await webview.postMessage({ type: kind === 'snapshot' ? 'snapshot' : 'profile', model });
          if (kind !== 'snapshot') lenses.show(model);
        } catch (error) { await webview.postMessage({ type: 'error', message: error.message }); }
      };
      webview.onDidReceiveMessage(async message => {
        if (message.type === 'ready') await send();
        else if (message.type === 'rows') await webview.postMessage({ type: 'rows', request: message.request, ...await reader.ask(message) });
        else if (message.type === 'open') {
          const { functions, root } = await reader.model, place = functions[message.fn]?.place;
          if (place) await openPlace(place, root, message.beside);
        }
      });
      webview.html = pageOf(webview, folder);
    },
  };
}

export function activate(context) {
  const lenses = new Lenses(), { window, commands, languages } = vscode;
  context.subscriptions.push(
    ...['cpuprofile', 'heapprofile', 'heapsnapshot'].map(name => window.registerCustomEditorProvider(`${VIEW}${name}.table`,
      editor(context.extensionUri, name === 'heapsnapshot' ? 'snapshot' : 'profile', lenses), { webviewOptions: { retainContextWhenHidden: true } })),
    languages.registerCodeLensProvider([{ scheme: 'file' }], lenses),
    commands.registerCommand(CLEAR, () => lenses.show()),
  );
}
