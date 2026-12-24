import { URI } from 'vs/base/common/uri.js';
import { TerminalCompletionList } from 'vs/workbench/api/common/extHostTypeConverters.js';

/**
 * Asks a provider for a shell that someone opened. The workbench may know its
 * folder, kind and variables although the shell doesn't tell them.
 */
export async function shellCompletions(service, provider, context, { name, shell, cwd, path, env, real }, token) {
  if (!provider) return;
  let terminal = service.getTerminalById(real)?.value;
  if (!terminal?.shellIntegration?.cwd) {
    const usual = terminal ?? { name, processId: Promise.resolve(undefined), creationOptions: Object.freeze({}), exitStatus: undefined };
    const { executeCommand } = terminal?.shellIntegration ?? {};
    const variables = env ? Object.freeze({ isTrusted: true, value: Object.freeze(env) }) : undefined;
    terminal = Object.create(usual, Object.getOwnPropertyDescriptors({
      state: Object.freeze({ isInteractedWith: true, shell }),
      shellIntegration: cwd ? Object.freeze({ cwd: URI.file(cwd), env: variables, executeCommand }) : undefined,
    }));
  }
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
