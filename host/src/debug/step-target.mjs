// Step-in and jump target IDs are only valid for this frame. The native picker
// receives opaque list indices, never adapter IDs or executable commands.
import { say } from '../words.mjs';

export async function pickDebugTarget(session, token, request, send, location) {
  const operation = location ? 'gotoTargets' : 'stepInTargets';
  const args = location ? { source: location.source, line: location.line, column: location.column }
    : { frameId: session.frameId };
  const body = await session.request(operation, args, 10000);
  if (token.isCancellationRequested) return;
  if (!Array.isArray(body?.targets)) throw new Error('Invalid ' + operation + ' response');
  const targets = body.targets.filter(t => Number.isSafeInteger(t?.id) && typeof t.label === 'string' && t.label.trim());
  if (!targets.length) {
    send({ type: 'message', level: 'info', text: location ? 'No executable code at the cursor.' : 'No step targets available.' });
    return;
  }
  if (location && targets.length === 1) return targets[0].id;
  const reply = await request({
    type: 'pick', title: location ? say('Jump to Cursor') : say('Step Into Target'),
    placeholder: location ? say('Choose the specific location') : 'Select a call to step into',
    items: targets.map(({ label, line, column }, handle) => ({
      label, handle,
      description: Number.isSafeInteger(line) ? say`Line ${line}` + (Number.isSafeInteger(column) ? ':' + column : '') : undefined,
    })),
  }, token);
  if (reply.ok && Number.isInteger(reply.value)) return targets[reply.value]?.id;
}
