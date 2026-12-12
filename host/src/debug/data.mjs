// Only the adapter can mint a data ID. Never turn a variable name into an ID,
// or show a stale picker result to a later frame with the same references.
import { randomUUID } from 'node:crypto';

const access = new Map([
  ['write', 'Break on Value Change'],
  ['read', 'Break on Value Read'],
  ['readWrite', 'Break on Value Access'],
]);

export function validDataPoint(bp) {
  return [bp.id, bp.dataId, bp.debugType, bp.label].every(s => typeof s === 'string' && s.length)
    && typeof bp.enabled === 'boolean' && (bp.accessType == null || access.has(bp.accessType));
}

export async function chooseDataPoint(session, event, request, send) {
  const { name, context } = event;
  const notice = text => send({ type: 'message', level: 'info', text });
  const info = await session.dataInfo(event);
  if (!info || !context || context !== session.context || !session.supportsData) return;
  if (!info.dataId || typeof info.dataId !== 'string') {
    return notice(info.description || 'This variable does not support data breakpoints.');
  }
  // An absent list requests the adapter's default. Never downgrade an
  // unrecognized type to "write" or send a type the adapter didn't advertise.
  const choices = info.accessTypes == null ? [undefined]
    : [...new Set(info.accessTypes)].filter(type => access.has(type));
  if (!choices.length) return notice('No supported data breakpoint access type.');
  let accessType = choices[0];
  if (choices.length > 1) {
    const answer = await request({
      type: 'pick', title: 'Data Breakpoint', placeholder: info.description || name,
      items: choices.map((type, handle) => ({ label: access.get(type), handle })),
    }, session.dataToken);
    if (!answer.ok || !Number.isInteger(answer.value) || !choices[answer.value]) return;
    accessType = choices[answer.value];
  }
  return {
    id: randomUUID(), type: 'data', debugType: session.dto.type, enabled: true,
    label: info.description || name, dataId: info.dataId, canPersist: info.canPersist === true, accessType,
  };
}
