// Runs Git on the computer that has the folder, for a window on another one.
// The window says what to run and which files to read. Both sides exchange
// messages, through two commands that nobody but the workbench finds. The
// extension also has the API of VS Code's Git extension for others over there.
import { deflateRaw } from 'node:zlib';
import { promisify } from 'node:util';
import { homedir } from 'node:os';
import { commands, workspace } from 'vscode';
import { activate as activateApi } from '../extension.mjs';
import { createApi } from './api.mjs';
import { createAsking } from './asking.mjs';
import { answerFiles } from './files.mjs';
import { findGit } from './finding.mjs';
import { createNames } from './names.mjs';
import { createRuns } from './runs.mjs';

const deflate = promisify(deflateRaw);
const SMALL = 1024;

/** Bytes as a text. Much of what Git says is the same again and again. */
export async function pack(bytes) {
  return bytes.length < SMALL ? '=' + bytes.toString('base64') : '~' + (await deflate(bytes, { level: 3 })).toString('base64');
}

/** Messages wait until the window asks for them. It always asks again. */
function createPost() {
  let waiting = [], came;
  return {
    tell(message) {
      waiting.push(message);
      came?.();
    },
    async next() {
      if (!waiting.length) await new Promise(resolve => { came = resolve; });
      came = undefined;
      // What the same moment brings goes along.
      await new Promise(setImmediate);
      const all = waiting;
      waiting = [];
      return all;
    },
  };
}

export function activate(context) {
  const { tell, next } = createPost();
  const asking = createAsking({ tell, folder: context.extensionPath });
  const runs = createRuns({ tell, asking, pack });
  const readNames = () => createNames((workspace.workspaceFolders ?? []).map(({ uri }) => uri.fsPath));
  const api = createApi({ tell, log: text => tell({ api: { op: 'log', text } }), async program() {
    await known;
    if (!git) throw new Error('Git not found.');
    return git;
  } });
  let looked = 0, names = readNames(), git;

  /** Only the settings of this computer can name another Git, never a folder. */
  async function look() {
    const turn = ++looked;
    const setting = name => workspace.getConfiguration('git').inspect(name)?.globalRemoteValue;
    const found = await findGit(setting('path')), clones = setting('defaultCloneDirectory');
    if (turn !== looked) return;
    git = found;
    for (const one of [runs, api]) one.use(git?.path);
    tell({ ready: { system: process.platform, home: homedir(), git, clones: typeof clones === 'string' && clones || undefined } });
  }

  async function files({ id, files }) {
    tell({ id, files: await answerFiles(files, { pack, names }) });
  }

  const kinds = { run: runs.start, stop: runs.stop, files, answer: asking.answer, look };
  context.subscriptions.push(asking, runs, api,
    commands.registerCommand('_codeGpui.git.send', async messages => {
      const news = messages.filter(({ op }) => op === 'api').map(api.hear);
      for (const message of messages) kinds[message.op]?.(message);
      await Promise.all(news);
    }),
    commands.registerCommand('_codeGpui.git.next', next),
    workspace.onDidChangeWorkspaceFolders(() => { names = readNames(); }),
    workspace.onDidChangeConfiguration(event => { if (['git.path', 'git.defaultCloneDirectory'].some(name => event.affectsConfiguration(name))) look(); }));
  const known = look();
  return activateApi(context);
}
