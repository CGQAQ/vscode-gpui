// Only the adapter can mint a data ID. Never turn a variable name into an ID,
// or show a stale picker result to a later frame with the same references.
import { randomUUID } from 'node:crypto';
import { say } from '../words.mjs';

const access = new Map([
  ['write', say('Break on Value Change')],
  ['read', say('Break on Value Read')],
  ['readWrite', say('Break on Value Access')],
]);

/** Memory is named by its address, also for extensions. Each program has its own ID for it. */
const isMemory = bp => bp.address != null;

export function validDataPoint(bp) {
  return [bp.id, bp.dataId, bp.debugType, bp.label].every(s => typeof s === 'string' && s.length)
    && (!isMemory(bp) || (typeof bp.address === 'string' && Number.isSafeInteger(bp.bytes) && bp.bytes >= 0))
    && typeof bp.enabled === 'boolean' && (bp.accessType == null || access.has(bp.accessType));
}

const same = (a, b) => a.debugType === b.debugType && a.owner === b.owner && a.accessType === b.accessType &&
  (isMemory(a) ? a.address === b.address && a.bytes === b.bytes : !isMemory(b) && a.dataId === b.dataId);

/** The breakpoint that already stops for the same reason. */
export const findDataPoint = (all, bp) => all.find(other => other.type === 'data' && same(other, bp));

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
  const wanted = access.get(event.accessType);
  if (wanted) {
    if (info.accessTypes ? !choices.includes(event.accessType) : event.accessType !== 'write') {
      return notice('This debugger does not support "' + wanted + '" here.');
    }
    accessType = event.accessType;
  } else if (choices.length > 1) {
    const answer = await request({
      type: 'pick', title: say('Data Breakpoint'), placeholder: info.description || name,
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

/** A breakpoint for some bytes of memory, which the user has typed. */
export async function memoryDataPoint(session, { address, bytes }, request, send) {
  if (typeof address !== 'string' || !Number.isSafeInteger(bytes) || bytes < 0) return;
  let info;
  try {
    info = await session.memoryInfo(address, bytes);
    if (!info?.dataId) throw new Error(info?.description || 'The debugger cannot watch this memory');
  } catch (error) {
    send({ type: 'message', level: 'error', text: say`Failed to set data breakpoint at ${address}: ${error.message}` });
    return;
  }
  const choices = [...new Set(info.accessTypes)].filter(type => access.has(type));
  let accessType = choices[0] ?? 'write';
  if (choices.length > 1) {
    const { ok, value } = await request({ type: 'pick', title: say('Data Breakpoint'), placeholder: say('Select the access type to monitor'),
      items: choices.map((label, handle) => ({ label, description: access.get(label), handle })) });
    if (!ok || !choices[value]) return;
    accessType = choices[value];
  }
  return { id: randomUUID(), type: 'data', debugType: session.dto.type, enabled: true,
    label: info.description || address, dataId: address, address, bytes, canPersist: true, accessType };
}

/** What a program gets, with its own IDs for memory. Others say why they are left out. */
export async function dataRows(session, points) {
  const rows = [];
  for (const point of points) {
    const { accessType, condition, hitCondition } = point;
    let { dataId } = point, message;
    if (isMemory(point)) {
      dataId = undefined;
      try {
        const info = await session.memoryInfo(point.address, point.bytes);
        dataId = info?.dataId;
        message = info?.description;
      } catch (error) { message = error.message; }
    }
    rows.push(dataId ? { point, row: { dataId, accessType, condition, hitCondition } }
      : { point, message: message || 'The debugger cannot watch this memory' });
  }
  return rows;
}
