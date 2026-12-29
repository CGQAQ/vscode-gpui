// A debugger may ask for its program in a terminal. As in VS Code the line of
// the program goes into a shell there, which stays when the program is done and
// serves the next start. Only a terminal outside of the app needs the window.
import { URI } from 'vs/base/common/uri.js';

const valid = value => typeof value === 'string' && value.length <= 32768
  && value.isWellFormed() && !value.includes('\0');

/** What starts, or the reason why nothing does. */
function proposal(session, params, workspace, computer) {
  if (!params || !['integrated', 'external', undefined].includes(params.kind)) {
    return { message: 'This kind of debug terminal is not supported.' };
  }
  const { args, env, cwd = '', title = '', kind = 'integrated' } = params;
  if (computer.provided) return { message: 'A debugger can\'t start a program in a terminal for a virtual folder yet.' };
  // Nobody would see its window.
  if (kind === 'external' && computer.far) return { message: 'A program on another computer can only run in the integrated terminal.' };
  const wrong = { message: 'Invalid debug terminal arguments.' };
  if (!Array.isArray(args) || !args[0] || !args.every(valid) || !valid(cwd) || !valid(title)
    || env != null && (typeof env !== 'object' || Array.isArray(env))) return wrong;
  const variables = Object.entries(env ?? {});
  if (variables.some(([name, value]) => !valid(name) || !name || name.includes('=') || (value !== null && !valid(value)))) return wrong;
  const folder = URI.revive(session.dto.folderUri) ?? (workspace.folders.length === 1 ? workspace.folders[0].uri : undefined);
  let dir = cwd;
  if (!computer.paths.isAbsolute(dir) && folder && computer.has(folder) && (computer.far || !folder.authority)) {
    const root = computer.path(folder);
    dir = dir ? root + computer.paths.sep + dir : root;
  }
  return { start: { kind, title: title || undefined, cwd: dir, args: [...args],
    argsCanBeInterpretedByShell: params.argsCanBeInterpretedByShell === true, env: variables.length ? Object.fromEntries(variables) : undefined } };
}

export function debugTerminals({ api, request, workspace, computer }) {
  return {
    async run(session, params) {
      const { start, message } = proposal(session, params, workspace, computer);
      if (!start) return { message };
      if (start.kind === 'external') {
        const { args, cwd, env = {} } = start;
        const { ok, value } = await request({ type: 'debugOutside', args, cwd, env });
        // A window of another program has no process ID, and nobody here closes it.
        return ok ? { body: {} } : { message: typeof value === 'string' ? value : 'The terminal could not start.' };
      }
      const shellProcessId = await api.$runInTerminal(start, session.dto.id);
      return { body: { shellProcessId: shellProcessId ?? undefined } };
    },
  };
}
