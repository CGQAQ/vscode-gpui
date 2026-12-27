// The commands that take performance profiles of programs that are debugged.
import { basename, join } from 'node:path';
import vscode from 'vscode';
import { fileName } from './profile.mjs';

export const START = 'extension.js-debug.startProfile', STOP = 'extension.js-debug.stopProfile';
const CONTEXT = 'jsDebugIsProfiling';
const DEBUGS = /^(node|node-terminal|chrome|msedge|pwa-(node|chrome|msedge))$/;
const LANGUAGES = /\.([cm]?[jt]sx?|vue|svelte|html?)$/i;

const kinds = [
  { kind: 'cpu', label: 'CPU Profile', description: 'How long each function runs. Makes a .cpuprofile file' },
  { kind: 'heap', label: 'Heap Profile', description: 'Which functions take memory. Makes a .heapprofile file' },
  { kind: 'snapshot', label: 'Heap Snapshot', description: 'What is in the memory now. Makes a .heapsnapshot file' },
];
const ends = [
  { type: 'manual', label: 'Manual', description: 'Run until manually stopped' },
  { type: 'duration', label: 'Duration', description: 'Run for a specific amount of time' },
  { type: 'breakpoint', label: 'Breakpoint', description: 'Run until a specific breakpoint is hit' },
];

/** The session and the thread of a row in the call stack, or those in front. */
function placeOf(sessions, asked, more) {
  const { sessionId, threadId } = more ?? {};
  const item = vscode.debug.activeStackItem;
  const session = asked?.customRequest ? asked : sessionId ? sessions.get(sessionId)
    : DEBUGS.test(vscode.debug.activeDebugSession?.type) ? vscode.debug.activeDebugSession : [...sessions.values()].at(-1);
  if (threadId) return { session, threadId: Number(threadId.split(':').at(-1)) };
  return { session, threadId: item?.session === session ? item?.threadId : undefined };
}

async function askSeconds() {
  const text = await vscode.window.showInputBox({ title: 'Duration of Profile', prompt: 'Profile duration in seconds, e.g. "5"', value: '5',
    validateInput: text => Number(text) > 0 ? undefined : 'Please enter a number' });
  return text === undefined ? undefined : Number(text);
}

/** The breakpoints that can end a profile, as numbers of the debugger. */
async function askPoints(session) {
  const rows = [];
  for (const point of vscode.debug.breakpoints) {
    const { uri, range } = point.location ?? {};
    if (!uri || !LANGUAGES.test(uri.path) || !point.enabled) continue;
    const { id } = await session.getDebugProtocolBreakpoint(point) ?? {};
    if (id !== undefined) rows.push({ label: `${basename(uri.path)}:${range.start.line + 1}`, description: vscode.workspace.asRelativePath(uri), id, picked: !rows.length });
  }
  if (!rows.length) return void vscode.window.showWarningMessage('There is no breakpoint in the program. Set one where the profile should end.');
  const chosen = await vscode.window.showQuickPick(rows, { canPickMany: true, title: 'Breakpoints That End the Profile', placeHolder: 'Choose where the profile should end' });
  return chosen?.length ? chosen.map(({ id }) => id) : undefined;
}

/** Where the file of a profile goes. */
function fileFor(session, kind) {
  const folder = session.workspaceFolder ?? vscode.workspace.workspaceFolders?.[0];
  return folder?.uri.scheme === 'file' ? join(folder.uri.fsPath, fileName(kind)) : undefined;
}

export function profiling() {
  const sessions = new Map(), running = new Map();
  const status = vscode.window.createStatusBarItem('extension.js-debug.profile', vscode.StatusBarAlignment.Left, 100);
  status.name = 'JavaScript Profile';
  status.command = STOP;
  status.tooltip = 'Click to Stop Profiling';

  function show() {
    const now = [...running.values()];
    void vscode.commands.executeCommand('setContext', CONTEXT, now.some(({ kind }) => kind !== 'snapshot'));
    if (!now.length) return status.hide();
    const only = now.every(({ kind }) => kind === 'snapshot');
    status.text = only ? '$(loading~spin) Taking Heap Snapshot...' : `$(loading~spin) Click to Stop Profiling${now.length > 1 ? ` (${now.length})` : ''}`;
    status.command = only ? undefined : STOP;
    status.show();
  }

  const report = async run => {
    try { return await run(); } catch (error) { void vscode.window.showErrorMessage(`The profile didn't work: ${error.message}`); }
  };

  /** Others can call it with `{ kind, termination: { type, duration, points } }` and get no questions. */
  async function start(asked, more) {
    const { session, threadId } = placeOf(sessions, asked, more);
    if (!session) return void vscode.window.showInformationMessage('Start a JavaScript program in the debugger first.');
    const given = asked?.termination ? asked : more ?? {};
    const kind = given.kind ?? given.type ?? (await vscode.window.showQuickPick(kinds, { title: 'Type of Profile', placeHolder: 'Choose what to look at' }))?.kind;
    if (!kind) return;
    const options = { kind, threadId, file: fileFor(session, kind) };
    if (kind !== 'snapshot') {
      const end = given.termination ?? await vscode.window.showQuickPick(ends, { title: 'How Long to Run the Profile', placeHolder: 'Choose when the profile ends' });
      if (!end) return;
      if (end.type === 'duration' && !(options.duration = end.duration ?? await askSeconds())) return;
      if (end.type === 'breakpoint' && !(options.points = end.points ?? await askPoints(session))) return;
    }
    await report(() => session.customRequest('startProfile', options));
  }

  async function stop(_, more) {
    const only = more?.sessionId;
    const wanted = new Set([...running.values()].map(({ session }) => session).filter(({ id }) => !only || id === only));
    await report(() => Promise.all([...wanted].map(session => session.customRequest('stopProfile', {}))));
  }

  async function heard({ session, event, body }) {
    const key = `${session.id}:${body?.threadId}`;
    if (event === 'profileStarted') running.set(key, { session, kind: body.kind });
    else if (event === 'profileEnded') running.delete(key);
    else return;
    show();
    if (event === 'profileStarted') return;
    if (body.error) return void vscode.window.showErrorMessage(`The profile didn't work: ${body.error}`);
    await vscode.commands.executeCommand('vscode.open', vscode.Uri.file(body.file), { preview: false });
  }

  const { debug, commands } = vscode;
  return [
    status,
    commands.registerCommand(START, start),
    commands.registerCommand(STOP, stop),
    debug.onDidStartDebugSession(session => { if (DEBUGS.test(session.type)) sessions.set(session.id, session); }),
    debug.onDidReceiveDebugSessionCustomEvent(event => void heard(event)),
    debug.onDidTerminateDebugSession(session => {
      sessions.delete(session.id);
      for (const [key, row] of running) if (row.session.id === session.id) running.delete(key);
      show();
    }),
  ];
}
