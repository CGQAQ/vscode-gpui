// Runs Git on the computer that has the folder, for a window on another one.
// It does nothing by itself: the window says what to run and which files to
// read. Both sides only exchange messages, through two commands that nobody
// but the workbench finds.
import { deflateRaw } from 'node:zlib';
import { promisify } from 'node:util';
import { homedir } from 'node:os';
import { commands, workspace } from 'vscode';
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
  let looked = 0, names = readNames();

  /** Only the settings of this computer can name another Git, never a folder. */
  async function look() {
    const turn = ++looked;
    const setting = name => workspace.getConfiguration('git').inspect(name)?.globalRemoteValue;
    const git = await findGit(setting('path')), clones = setting('defaultCloneDirectory');
    if (turn !== looked) return;
    runs.use(git?.path);
    tell({ ready: { system: process.platform, home: homedir(), git, clones: typeof clones === 'string' && clones || undefined } });
  }

  async function files({ id, files }) {
    tell({ id, files: await answerFiles(files, { pack, names }) });
  }

  const kinds = { run: runs.start, stop: runs.stop, files, answer: asking.answer, look };
  context.subscriptions.push(asking, runs,
    commands.registerCommand('_codeGpui.git.send', messages => { for (const message of messages) kinds[message.op]?.(message); }),
    commands.registerCommand('_codeGpui.git.next', next),
    workspace.onDidChangeWorkspaceFolders(() => { names = readNames(); }),
    workspace.onDidChangeConfiguration(event => { if (['git.path', 'git.defaultCloneDirectory'].some(name => event.affectsConfiguration(name))) look(); }));
  look();
}
