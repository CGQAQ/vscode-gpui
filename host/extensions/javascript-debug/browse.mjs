// What the editor gets for pages: configurations, a command that opens an
// address with the debugger, and links in terminals that do the same.
import { execFile } from 'node:child_process';
import { basename, isAbsolute, resolve } from 'node:path';
import { promisify } from 'node:util';
import vscode from 'vscode';
import { findBrowser, kindOfBrowser, nameOfBrowser } from './browser.mjs';
import { slashes } from './glob.mjs';
import { fits } from './pages.mjs';
import bridge from './tabs.cjs';

export const PAGE_TYPES = ['chrome', 'pwa-chrome', 'msedge', 'pwa-msedge', 'editor-browser', 'pwa-editor-browser'];

const run = promisify(execFile);
const settings = scope => vscode.workspace.getConfiguration('debug.javascript', scope);
const isThere = kind => { try { return Boolean(findBrowser(kind)); } catch { return false; } };

/** The browser of the user, if the debugger knows it. */
async function favorite() {
  const [chrome, edge] = ['chrome', 'msedge'].map(isThere);
  if (chrome !== edge) return edge ? 'msedge' : 'chrome';
  if (process.platform !== 'win32') return 'chrome';
  const key = 'HKCU\\Software\\Microsoft\\Windows\\Shell\\Associations\\UrlAssociations\\https\\UserChoice';
  const { stdout } = await run('reg.exe', ['query', key, '/v', 'ProgId'], { windowsHide: true }).catch(() => ({ stdout: '' }));
  return /MSEdge/i.test(stdout) ? 'msedge' : 'chrome';
}

const isLocal = address => /^https?:\/\/(localhost|[\w.-]+\.localhost|127(\.\d+){3}|\[::1?\]|0\.0\.0\.0)(:\d+)?(\/|$)/i.test(address);

const whole = text => /^[\w-]+:\/\//.test(text) ? text : 'http://' + text;

export async function openLink(address) {
  const typed = address ?? await vscode.window.showInputBox({ value: 'http://localhost:', prompt: 'Address of the page to debug',
    validateInput: text => URL.canParse(whole(text)) ? undefined : 'This is not an address.' });
  if (!typed) return;
  const url = whole(typed);
  const options = settings().get('debugByLinkOptions'), folder = vscode.workspace.workspaceFolders?.[0];
  const type = typeof options === 'object' && kindOfBrowser(options?.type) || await favorite();
  const name = URL.parse(url)?.host || url;
  await vscode.debug.startDebugging(folder, { name, request: 'launch', url, ...folder && { webRoot: folder.uri.fsPath }, ...typeof options === 'object' && options, type });
}

/** Addresses of this computer in a terminal. `isOurs` tells the debug terminals. */
export const linkProvider = isOurs => ({
  provideTerminalLinks({ line, terminal }) {
    const options = settings().get('debugByLinkOptions', 'on');
    if (options === 'off' || (options !== 'always' && !isOurs(terminal))) return [];
    return [...line.matchAll(/https?:\/\/[^\s"'<>`]+/gi)].map(({ 0: found, index }) => ({ found: found.replace(/[).,;:]+$/, ''), index }))
      .filter(({ found }) => isLocal(found))
      .map(({ found, index }) => ({ startIndex: index, length: found.length, tooltip: 'Debug URL', address: found.replace('//0.0.0.0', '//localhost').replace('//[::]', '//localhost') }));
  },
  handleTerminalLink: ({ address }) => openLink(address),
});

const withRoot = (value, root) => typeof value === 'string' ? value.replaceAll('${webRoot}', slashes(root ?? '')) : value;
const mapped = (rows, change) => rows && Object.fromEntries(Object.entries(rows).map(([key, value]) => [key, change(value)]));

export const pageProvider = type => ({
  /** Without a configuration, the page of the open file is meant, or an address. */
  async resolveDebugConfiguration(folder, config) {
    if (config.request || config.name) return config;
    const editor = vscode.window.activeTextEditor?.document;
    if (editor?.languageId === 'html' && editor.uri.scheme === 'file') {
      return { ...config, type, request: 'launch', name: `Open ${basename(editor.uri.fsPath)}`, file: editor.uri.fsPath };
    }
    const url = await vscode.window.showInputBox({ value: 'http://localhost:8080', prompt: 'Address of the page to debug' });
    return url ? { ...config, type, request: 'launch', name: `Launch ${nameOfBrowser(kindOfBrowser(type))}`, url } : undefined;
  },
  resolveDebugConfigurationWithSubstitutedVariables(folder, config) {
    const root = folder?.uri.fsPath ?? vscode.workspace.workspaceFolders?.[0]?.uri.fsPath;
    const whole = (path, base = root ?? process.cwd()) => typeof path === 'string' && !isAbsolute(path) ? resolve(base, path) : path;
    if (config.request === 'launch' && !config.url && !config.file) {
      void vscode.window.showErrorMessage(`Attribute "url" or "file" is missing in the configuration "${config.name ?? config.type}".`);
      return;
    }
    const webRoot = whole(config.webRoot ?? root), change = value => withRoot(value, webRoot);
    return { ...config, __workspace: root, webRoot, file: config.file && whole(config.file), cwd: config.cwd && whole(config.cwd),
      userDataDir: whole(config.userDataDir), pathMapping: mapped(config.pathMapping, value => whole(change(value), webRoot)),
      sourceMapPathOverrides: mapped(config.sourceMapPathOverrides, change), skipFiles: config.skipFiles?.map(change),
      breakOnConditionalError: settings(folder).get('breakOnConditionalError') };
  },
});

/** What a new `launch.json` has. */
export const firstPages = type => ({
  provideDebugConfigurations() {
    return [{ type, request: 'launch', name: `Launch ${nameOfBrowser(kindOfBrowser(type))} against localhost`, url: 'http://localhost:8080', webRoot: '${workspaceFolder}' }];
  },
});

function tabs() {
  if (bridge.tabs) return bridge.tabs;
  throw new Error('This window has no browser tabs that can be debugged.');
}

/** The browser tab that fits a filter. The user chooses if it isn't the only one. */
async function chooseTab(filter) {
  const all = tabs().tabs().filter(({ url }) => fits(filter, url));
  if (filter && all.length === 1) return all[0];
  const { Separator } = vscode.QuickPickItemKind, icon = name => ({ iconPath: new vscode.ThemeIcon(name) });
  const row = tab => ({ label: tab.title || tab.url, detail: tab.url, ...icon('globe'), tab });
  const [active, others] = [all.filter(tab => tab.isActive), all.filter(tab => !tab.isActive)];
  const chosen = await vscode.window.showQuickPick([
    ...active.length ? [{ label: 'Active', kind: Separator }, ...active.map(row)] : [],
    ...others.length ? [{ label: 'Other', kind: Separator }, ...others.map(row)] : [],
    { label: '', kind: Separator }, { label: 'Open new…', ...icon('add') },
  ], { placeHolder: 'Select a browser tab to debug', matchOnDetail: true });
  if (!chosen || chosen.tab) return chosen?.tab;
  const url = await vscode.window.showInputBox({ prompt: 'Enter a URL to open', placeHolder: 'https://example.com',
    validateInput: text => URL.canParse(whole(text)) ? undefined : 'Please enter a valid URL' });
  return url && tabs().open(whole(url));
}

let last = 0;

/** What a session with a browser can't do itself. */
export const pageHost = storage => ({
  storage, tabs, tab: chooseTab,
  async pick(pages) {
    return (await vscode.window.showQuickPick(pages, { placeHolder: 'Select a page to debug', matchOnDescription: true }))?.id;
  },
  /** Starts the server of a page as a session of its own. */
  async server(options) {
    const mark = ++last, found = Promise.withResolvers();
    const watch = vscode.debug.onDidStartDebugSession(session => { if (session.configuration.__server === mark) found.resolve(session); });
    try {
      const folder = vscode.workspace.workspaceFolders?.[0];
      const started = await vscode.debug.startDebugging(folder, { name: 'Server', cwd: folder?.uri.fsPath, ...options, type: options.command ? 'node-terminal' : 'node', request: 'launch', __server: mark });
      if (!started) throw new Error("The server didn't start.");
      const session = await found.promise;
      return { stop: () => void vscode.debug.stopDebugging(session) };
    } finally {
      watch.dispose();
    }
  },
});
