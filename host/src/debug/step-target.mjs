// Step-in target IDs are only valid for this frame. The native picker
// receives opaque list indices, never adapter IDs or executable commands.
export async function pickStepTarget(session, token, request, send) {
  const body = await session.request('stepInTargets', { frameId: session.frameId }, 10000);
  if (token.isCancellationRequested) return;
  if (!Array.isArray(body?.targets)) throw new Error('Invalid stepInTargets response');
  const targets = body.targets.filter(t => Number.isSafeInteger(t?.id) && typeof t.label === 'string' && t.label.trim());
  if (!targets.length) {
    send({ type: 'message', level: 'info', text: 'No step targets available.' });
    return;
  }
  const reply = await request({
    type: 'pick', title: 'Step Into Target', placeholder: 'Select a call to step into',
    items: targets.map(({ label, line, column }, handle) => ({
      label, handle,
      description: Number.isSafeInteger(line) ? 'Line ' + line + (Number.isSafeInteger(column) ? ':' + column : '') : undefined,
    })),
  }, token);
  if (reply.ok && Number.isInteger(reply.value)) return targets[reply.value]?.id;
}
