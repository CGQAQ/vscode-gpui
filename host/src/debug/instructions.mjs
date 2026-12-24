// The instructions of a program and the bytes of its memory, for the views
// that show them. Memory references belong to the debugger, so the window
// gives them back as it got them.
import { isAbsolute } from 'node:path';
import { sourceInfo, sourcePath } from './source.mjs';

const count = value => Number.isSafeInteger(value) ? value : 0;
const text = value => typeof value === 'string' && value ? value : undefined;

/** Adapters may name a source only at its first instruction. */
export function instructionRows(instructions, first, session) {
  let source;
  return (Array.isArray(instructions) ? instructions : []).filter(Boolean).map((item, i) => {
    if (item.location) {
      const generated = sourceInfo(item.location, session);
      const path = sourcePath(item.location.path);
      source = generated ? { uri: generated.uri.toString() } : path && isAbsolute(path) ? { path } : undefined;
    }
    const line = count(item.line) > 0 ? item.line : undefined;
    return {
      step: first + i, address: String(item.address), bytes: text(item.instructionBytes), text: String(item.instruction ?? ''),
      ...line && source, line,
      endLine: line && count(item.endLine) > line ? item.endLine : undefined,
    };
  });
}

/** Instructions around a reference, and the address that it stands for. */
export async function disassemble(session, { id, reference, first, count: size }) {
  const ask = (instructionOffset, instructionCount) => session.request('disassemble', {
    memoryReference: reference, offset: 0, instructionOffset, instructionCount, resolveSymbols: true,
  });
  const update = { kind: 'instructions', id, reference, items: [] };
  try {
    // Fewer instructions than asked for can come before the first one.
    const [reply, base] = await Promise.all([ask(first, size), first < 0 && ask(0, 1).catch(() => {})]);
    update.items = instructionRows(reply?.instructions, first, session.id);
    update.base = base ? instructionRows(base.instructions, 0)[0]?.address : update.items.find(item => !item.step)?.address;
  } catch (error) {
    update.message = error.message;
  }
  return update;
}

/** Bytes come as Base64, together with the number of them that nobody can read. */
export async function readMemory(session, { id, reference, offset, count: size }) {
  const update = { kind: 'memory', id, reference, offset };
  try {
    const reply = await session.request('readMemory', { memoryReference: reference, offset, count: size });
    Object.assign(update, { address: text(reply?.address), data: text(reply?.data) ?? '', unreadable: count(reply?.unreadableBytes) });
  } catch (error) {
    update.message = error.message;
  }
  return update;
}
