import { URI } from 'vs/base/common/uri.js';
import { TerminalCompletionList } from 'vs/workbench/api/common/extHostTypeConverters.js';

/**
 * Asks a provider for a shell of the workbench, which is no terminal of the
 * extension API. The provider learns its name, folder and kind, and what is
 * typed at the prompt, but it can't write to it.
 */
export async function shellCompletions(service, provider, context, { name, shell, cwd, path }, token) {
  if (!provider) return;
  const terminal = Object.freeze({
    name, processId: Promise.resolve(undefined), creationOptions: Object.freeze({}), exitStatus: undefined,
    state: Object.freeze({ isInteractedWith: true, shell }),
    shellIntegration: cwd ? Object.freeze({ cwd: URI.file(cwd), env: undefined, executeCommand() {
      throw new Error('This terminal belongs to the workbench');
    } }) : undefined,
    sendText() {}, show() {}, hide() {}, dispose() {},
  });
  // The suggestions of VS Code look at the default shell to tell the two kinds
  // of PowerShell apart, before they wait for anything.
  const usual = service._defaultProfile;
  if (shell === 'pwsh' && path) service._defaultProfile = { ...usual, path };
  let answer;
  try { answer = provider.provideTerminalCompletions(terminal, context, token); }
  finally { service._defaultProfile = usual; }
  const list = await answer;
  return list ? TerminalCompletionList.from(list, process.platform !== 'win32' || shell === 'gitbash' ? '/' : '\\') : undefined;
}
