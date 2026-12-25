// Menus of extensions in the call stack, in Variables and in Watch: what their
// conditions can ask about a row, and what their commands receive.
import { URI } from 'vs/base/common/uri.js';

const isReadOnly = hint => !!hint?.attributes?.includes('readOnly') || !!hint?.lazy;

export function variableKeys(session, variable, canReadMemory) {
  return {
    variableName: variable.name, variableType: variable.type, variableValue: variable.value,
    debugType: session.dto.type, debugProtocolVariableMenuContext: variable.variableMenuContext || '',
    variableEvaluateNamePresent: !!variable.evaluateName, variableIsReadonly: isReadOnly(variable.presentationHint),
    canViewMemory: !!canReadMemory && variable.memoryReference !== undefined,
  };
}

const watchKeys = (session, value, watchItemType, canReadMemory) => ({
  watchItemType, variableEvaluateNamePresent: watchItemType === 'variable', variableType: value.type,
  variableIsReadonly: isReadOnly(value.presentationHint), debugType: session.dto.type,
  canViewMemory: !!canReadMemory && value.memoryReference !== undefined,
});

const plain = ({ name, variablesReference, memoryReference, value, type, evaluateName }) =>
  ({ name, variablesReference: variablesReference || 0, memoryReference, value, type, evaluateName });

const sessionKeys = session => ({
  callStackItemType: 'session', callStackSessionIsAttach: session.attached, callStackItemStopped: session.status === 'paused',
  callStackSessionHasOneThread: session.threadCount === 1,
  threadHasMultipleStackFrames: session.threadCount === 1 && (session.frameCount > 1 || session.hasMoreFrames),
});
const threadKeys = stopped => ({ callStackItemType: 'thread', callStackItemStopped: stopped });
const frameKeys = frame => ({ callStackItemType: 'stackFrame', stackFrameSupportsRestart: frame.canRestart });

function frameArguments(session, { frame, index, thread, source = { name: 'Unknown Source' } }) {
  const { name: frameName, uri, path, line, column, endLine = line, endColumn = column } = frame;
  const threadId = 'thread:' + session.id + ':' + thread;
  const name = source.name || (path ?? uri ?? '').split(/[\\/]/).pop();
  return [path ? URI.file(path).toString() : source.path || source.sourceReference || name, {
    sessionId: session.id, threadId, frameId: ['stackframe', threadId, index, name].join(':'), frameName,
    frameLocation: { range: { startLineNumber: line, startColumn: column, endLineNumber: endLine, endColumn }, source },
  }];
}

export function debugMenus(places, sessions) {
  const live = id => {
    const session = sessions.get(id);
    return session?.stopping ? undefined : session;
  };
  const stack = places.add('debug/callstack/context', ({ session: id, thread, frame }) => {
    const session = live(id), sessionId = id;
    if (!session) return;
    if (frame != null) {
      const row = session.frameRow(frame);
      return row && { values: frameKeys(row.frame), args: frameArguments(session, row) };
    }
    if (thread == null) return { values: sessionKeys(session), args: [id, { sessionId }] };
    const stopped = session.threadStopped(thread);
    if (stopped === undefined) return;
    return { values: threadKeys(stopped), args: [thread, { sessionId, threadId: 'thread:' + id + ':' + thread }] };
  });
  // A value from before the last step has another meaning now.
  const at = context => [...sessions.values()].find(session => session.context === context);
  const values = (name, isWatch) => places.add(name, ({ context, parent, index, expression }) => {
    const session = context && at(context);
    const row = session?.valueRow(parent, index, isWatch ? expression : undefined);
    if (!row) return;
    const { value, container, readsMemory } = row;
    return {
      says: () => session.dataAccess({ context, parent, name: value.name ?? expression }),
      values: isWatch ? watchKeys(session, value, container ? 'variable' : 'expression', readsMemory) : variableKeys(session, value, readsMemory),
      args: [{ sessionId: session.id, container, variable: plain(value) }],
    };
  });
  const variables = values('debug/variables/context', false);
  const watch = values('debug/watch/context', true);
  const tools = places.add('debug/toolBar', () => sessions.size ? { values: {}, args: [] } : undefined);
  tools.fix([{}]);
  const shown = new WeakMap();
  /** `single` and `deep` say which buttons of a thread the row has, and whether it can step out. */
  function rowOf(session) {
    const values = sessionKeys(session);
    const row = { menu: stack.number(values), single: values.callStackSessionHasOneThread, deep: values.threadHasMultipleStackFrames };
    shown.set(session, JSON.stringify(row));
    return row;
  }

  return {
    begin() { variables.begin(); watch.begin(); },
    session: rowOf,
    /** Whether the row of a session has another menu or other buttons now. */
    changes(session) { return shown.has(session) && shown.get(session) !== JSON.stringify(rowOf(session)); },
    thread: stopped => stack.number(threadKeys(stopped)),
    frame: frame => stack.number(frameKeys(frame)),
    variable: (session, value, readsMemory) => value.value ? variables.number(variableKeys(session, value, readsMemory)) : undefined,
    watched: (session, value, type, readsMemory) => watch.number(watchKeys(session, value, type, readsMemory)),
    flush() { for (const place of [stack, variables, watch, tools]) place.flush(); },
  };
}
