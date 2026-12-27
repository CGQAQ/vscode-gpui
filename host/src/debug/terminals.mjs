// DAP reverse requests go through a single-use approval owned by the native
// process launcher. Never build a shell command or publish the debuggee's
// input, output or environment through the extension terminal APIs.
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';

const valid = value => typeof value === 'string' && value.length <= 32768
  && value.isWellFormed() && !value.includes('\0');

function proposal(session, params, workspace, computer) {
  if (!params || !['integrated', 'external', undefined].includes(params.kind)) {
    return { message: 'This kind of debug terminal is not supported.' };
  }
  if (computer.provided) return { message: 'A debugger can\'t start a program in a terminal for a virtual folder yet.' };
  // Nobody would see its window.
  if (params.kind === 'external' && computer.far) return { message: 'A program on another computer can only run in the integrated terminal.' };
  if (params.argsCanBeInterpretedByShell !== undefined && params.argsCanBeInterpretedByShell !== false) {
    return { message: 'The debug terminal requires literal arguments.' };
  }
  const { args, env = {}, cwd, title = 'Debug' } = params;
  if (!valid(session.dto.type) || !valid(session.label) ||
    !Array.isArray(args) || !args[0] || args.length > 512 || !args.every(valid)
    || !valid(cwd) || !valid(title) || title.length > 256
    || typeof env !== 'object' || !env || Array.isArray(env)) return;
  const variables = Object.entries(env);
  if (variables.length > 256 || variables.some(([name, value]) =>
    !valid(name) || !name || name.includes('=') || (value !== null && !valid(value)))) return;
  const size = args.reduce((n, arg) => n + arg.length, 0) +
    variables.reduce((n, [name, value]) => n + name.length + (value?.length ?? 0), 0);
  if (size > 128 * 1024) return;
  const folder = URI.revive(session.dto.folderUri) ??
    (workspace.folders.length === 1 ? workspace.folders[0].uri : undefined);
  let dir = cwd;
  if (!computer.paths.isAbsolute(dir)) {
    if (!folder || !computer.has(folder) || (!computer.far && folder.authority)) return;
    // Preserve symlink/.. semantics for the native filesystem check.
    const root = computer.path(folder);
    dir = dir ? root + computer.paths.sep + dir : root;
  }
  return { config: { args, cwd: dir, far: computer.far || undefined, title, env: Object.fromEntries(variables),
    adapter: session.dto.type, session: session.label, external: params.kind === 'external' } };
}

export function debugTerminals({ send, request, workspace, computer }) {
  const owners = new Map();
  const close = reviewId => send({ type: 'closeDebugTerminal', reviewId });
  function dispose(session) {
    const owner = owners.get(session);
    if (!owner) return;
    owners.delete(session);
    owner.pending?.cancel();
    for (const id of owner.running) close(id);
  }
  async function run(session, params) {
    if (session.stopping) return { message: 'Debug session ended.' };
    const result = proposal(session, params, workspace, computer);
    if (!result?.config) return result ?? { message: 'Invalid debug terminal arguments.' };
    const owner = owners.get(session) ?? { running: new Set() };
    if (owner.pending || owner.running.size >= 32) return { message: 'Another terminal is pending or the session limit was reached.' };
    owners.set(session, owner);
    const source = owner.pending = new CancellationTokenSource();
    const active = () => owners.get(session) === owner && !session.stopping && !source.token.isCancellationRequested;
    let reviewId;
    try {
      const review = await request({ type: 'debugTerminalReview', config: result.config }, source.token);
      if (!review.ok || review.value !== true || !Number.isSafeInteger(review.requestId)) {
        return { message: 'Debug terminal was not approved.' };
      }
      reviewId = review.requestId;
      if (!active()) return { message: 'Debug terminal cancelled.' };
      // Pass only the reviewed handle back. Never allow a second command,
      // environment or working directory to replace the reviewed payload.
      const start = await request({ type: 'startDebugTerminal', reviewId }, source.token);
      // A window of another program has no process ID, and nobody here closes it.
      if (result.config.external && active() && start.ok) return { body: {} };
      if (active() && !start.ok && typeof start.value === 'string') return { message: start.value };
      if (!active() || !start.ok || !Number.isSafeInteger(start.value) || start.value <= 0 || start.value > 0x7fffffff) {
        return { message: 'Could not launch the reviewed debug terminal.' };
      }
      owner.running.add(reviewId);
      reviewId = undefined;
      return { body: { processId: start.value } };
    } finally {
      if (reviewId !== undefined) close(reviewId);
      owner.pending = undefined;
      source.dispose();
    }
  }
  return { run, dispose, reset() { for (const session of owners.keys()) dispose(session); } };
}
