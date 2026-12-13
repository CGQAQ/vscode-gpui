// Contributed chat participants use the same upstream actor as vscode.chat.
// Keep request DTOs, command arguments and result metadata in the host.
import { stat } from 'node:fs/promises';
import { isAbsolute } from 'node:path';
import { raceCancellationError } from 'vs/base/common/async.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { CancellationError } from 'vs/base/common/errors.js';
import { URI } from 'vs/base/common/uri.js';
import { generateUuid } from 'vs/base/common/uuid.js';
import { AmbiguousCharacters, InvisibleCharacters } from 'vs/base/common/strings.js';
import { Range } from 'vs/editor/common/core/range.js';
import { ContextKeyExpr } from 'vs/platform/contextkey/common/contextkey.js';
import { isProposedApiEnabled } from 'vs/workbench/services/extensions/common/extensions.js';
import { toFileVariableEntry } from 'vs/workbench/contrib/chat/common/attachments/chatVariableEntries.js';
import { ChatAgentLocation } from 'vs/workbench/contrib/chat/common/constants.js';
import { LocalChatSessionUri } from 'vs/workbench/contrib/chat/common/model/chatUri.js';
import { modelAccess } from './model-access.mjs';
import { EditPositions } from './text-edits.mjs';

const many = value => Array.isArray(value) ? value : [];
const label = value => typeof value === 'string' ? value.trim() : '';
const nameValid = name => typeof name === 'string' && /^[\w-]+$/.test(name);

function condition(raw) {
  if (!raw) return () => true;
  const expression = typeof raw === 'string' && ContextKeyExpr.deserialize(raw);
  return context => !!(expression && context && expression.evaluate(context));
}

function contribution(extension, item, dynamic = false) {
  const id = label(item?.id);
  if (!id || !nameValid(item.name)) return;
  const fullName = label(item.fullName);
  if (fullName && (AmbiguousCharacters.getInstance(new Set()).containsAmbiguousCharacter(fullName)
    || InvisibleCharacters.containsInvisibleCharacter(fullName.replaceAll(' ', '')))) return;
  if ((item.isDefault || item.modes) && !isProposedApiEnabled(extension, 'defaultChatParticipant')) return;
  if (item.locations && (!isProposedApiEnabled(extension, 'chatParticipantAdditions')
    || (item.locations.length && !many(item.locations).includes(ChatAgentLocation.Chat)))) return;
  const commands = new Map();
  for (const command of many(item.commands)) {
    if (!nameValid(command?.name) || commands.has(command.name)) continue;
    commands.set(command.name, {
      visible: condition(command.when), name: command.name, description: label(command.description),
    });
  }
  return {
    id, name: item.name, extensionId: extension.identifier.value.toLowerCase(),
    fullName: fullName || item.name, description: label(item.description),
    visible: condition(item.when), commands, dynamic,
  };
}

const maxText = 256 * 1024;
const maxTurns = 20;
const maxSessions = 16;
const replaced = 'The model or account changed. Start a new chat to continue.';
const validId = value => Number.isSafeInteger(value) && value >= 0;

// A selection points at the live editor, including unsaved changes.
// EditPositions validates UTF-16 endpoints and Range sorts reversed selections.
function selectionRange(range, positions) {
  const { start, end } = range;
  if (![start?.line, start?.character, end?.line, end?.character].every(validId)) {
    throw new Error('Invalid chat selection range.');
  }
  const first = positions.offset(start.line + 1, start.character + 1, 'chat selection');
  const last = positions.offset(end.line + 1, end.character + 1, 'chat selection');
  if (first === last) throw new Error('Empty chat selection.');
  return new Range(start.line + 1, start.character + 1, end.line + 1, end.character + 1);
}

async function attachments(items = [], docs) {
  if (!Array.isArray(items) || items.length > 16) throw new Error('Expected up to 16 chat attachments.');
  const files = new Set();
  const positions = new Map();
  const selections = new Map();
  const entries = new Map();
  for (const item of items) {
    const { path, range } = item ?? {};
    if (typeof path !== 'string' || !isAbsolute(path) || !path.isWellFormed() || path.includes('\0')
      || path.length > 32768 || (process.platform === 'win32' && !/^[a-z]:[\\/]/i.test(path))) {
      throw new Error('A chat attachment must be a local file.');
    }
    const uri = URI.file(path);
    if (uri.authority) throw new Error('A chat attachment must be a local file.');
    const file = uri.fsPath;
    const text = docs.text(file);
    let selection;
    if (range != null) {
      if (text === undefined) throw new Error('The chat selection is no longer open.');
      const version = docs.editorDocument(file)?.version;
      if (item.version != null && item.version !== version) throw new Error('Stale chat selection.');
      selections.set(file, version);
      if (!positions.has(file)) positions.set(file, new EditPositions(text));
      selection = selectionRange(range, positions.get(file));
    } else if (text === undefined) {
      files.add(file);
    }
    // Upstream IDs include normalized ranges. Coalesce repeats in insertion order.
    const entry = toFileVariableEntry(uri, selection);
    entries.set(entry.id, entry);
  }
  // Closed files can be attached by the picker. Check them before activation
  // without opening a document or appending any file content to the prompt.
  await Promise.all([...files].map(async file => {
    const info = await stat(file).catch(() => undefined);
    if (!info?.isFile()) throw new Error('A chat attachment is missing or is not a file.');
  }));
  return {
    variables: [...entries.values()],
    checkSelections() {
      for (const [file, version] of selections) {
        if (docs.editorDocument(file)?.version !== version) throw new Error('Stale chat selection.');
      }
    },
  };
}

function treeText(root) {
  const lines = [];
  function visit(item, depth) {
    if (!item || lines.length >= 256 || depth > 32) return;
    lines.push('    ' + '  '.repeat(depth) + label(item.label).replace(/[\r\n]/g, ' ').slice(0, 250));
    for (const child of many(item.children)) visit(child, depth + 1);
  }
  visit(root, 0);
  return '\n\n' + lines.join('\n') + '\n\n';
}

export function createChatParticipants({ ext, activate, extensions, send, report, execute, docs, hasModel, resolveTools }) {
  const api = ext.ExtHostChatAgents2;
  const descriptors = new Map();
  const owners = new Map();
  const registrations = new Map();
  const sessions = new Map();
  const requests = new Map();
  let context, stopped = false, active, last = '[]', nextButton = 0;

  for (const extension of extensions) {
    if (extension.isBuiltin) continue;
    owners.set(extension.identifier.value.toLowerCase(), extension);
    for (const item of many(extension.contributes?.chatParticipants)) {
      const entry = contribution(extension, item);
      if (entry && !descriptors.has(entry.id)) descriptors.set(entry.id, entry);
    }
  }

  function visible(entry, command) {
    return !!entry?.visible(context) && (!command || entry.commands.get(command)?.visible(context));
  }

  function refresh(current) {
    if (stopped || !current) return;
    context = current;
    const participants = [];
    for (const entry of descriptors.values()) {
      if (!visible(entry)) continue;
      const { id, name, fullName, description, extensionId } = entry;
      const commands = [...entry.commands.values()].filter(c => c.visible(context))
        .map(({ name, description }) => ({ name, description }));
      participants.push({ id, name, fullName, description, extensionId, commands });
    }
    const key = JSON.stringify(participants);
    if (key !== last) {
      last = key;
      send({ type: 'chatParticipants', participants });
    }
  }

  function release(session, expired = false) {
    if (!session) return;
    if (!expired) sessions.delete(session.id);
    if (session.expired) return;
    session.expired = expired;
    session.lease.dispose();
    session.turns.length = 0;
    if (expired && session.pending) session.pending.error = new Error(replaced);
    session.pending?.source.cancel();
    if (active === session) {
      active = undefined;
      api.$acceptActiveChatSession(undefined).catch(report);
    }
    api.$releaseSession(session.resource).catch(report);
  }

  function open(id, model) {
    const identity = modelAccess.identity(model);
    if (!identity || !hasModel(model)) throw new Error('The selected language model is no longer available.');
    let session = sessions.get(id);
    if (!session) {
      if (sessions.size >= maxSessions) {
        const idle = [...sessions.values()].find(s => !s.pending);
        if (!idle) throw new Error('Too many active chat sessions.');
        release(idle);
      }
      session = { id, model, resource: LocalChatSessionUri.forSession(generateUuid()), turns: [], size: 0 };
      // Never send previous history to a new provider registration, account or version.
      session.lease = identity.onCancellationRequested(() => release(session, true));
    } else {
      if (session.expired) throw new Error(replaced);
      if (session.model !== model) throw new Error('Start a new chat to switch models.');
      if (session.pending) throw new Error('A chat request is still in progress.');
      sessions.delete(id);
    }
    sessions.set(id, session);
    if (active !== session) {
      active = session;
      api.$acceptActiveChatSession(session.resource).catch(report);
    }
    return session;
  }

  // Buttons are opaque handles scoped to a successful turn. The upstream
  // command converter retains even non-serializable arguments until release.
  function button(turn, command) {
    const title = label(command?.title);
    if (!title || !command.id || turn.buttons.size >= 32) return;
    const handle = ++nextButton;
    turn.buttons.set(handle, command);
    turn.emit({ button: { handle, title: title.slice(0, 512) } });
  }

  function reference(turn, chunk) {
    const ref = chunk.inlineReference ?? chunk.reference;
    const target = ref?.location ?? ref?.value ?? ref;
    const value = target?.uri ?? target;
    const uri = value?.scheme && URI.revive(value);
    const title = label(chunk.name) || label(ref?.name) || label(ref) || uri?.toString() || label(ref?.variableName);
    if (uri && (uri.scheme === 'file' || uri.scheme === 'https')) {
      const range = target.range;
      const options = range && { selection: range };
      button(turn, { id: '_workbench.open', title, arguments: [uri, options] });
    } else if (title) turn.emit({ status: title.slice(0, 1024) });
  }

  function progress(turn, chunk) {
    // Preserve Code - OSS DTOs for typed ChatResponseTurn history. The
    // native workbench receives text and handles, never extension metadata.
    if (['markdownContent', 'treeData', 'inlineReference', 'command'].includes(chunk.kind)) {
      turn.response.push(chunk);
    }
    const value = chunk.content?.value;
    switch (chunk.kind) {
      case 'markdownContent':
      case 'markdownVuln':
        if (typeof value === 'string' && value) turn.emit({ text: value });
        break;
      case 'treeData':
        turn.emit({ text: treeText(chunk.treeData) });
        break;
      case 'progressMessage':
      case 'progressTask':
      case 'progressTaskResult':
      case 'warning':
      case 'info':
        if (typeof value === 'string') turn.emit({ status: value.slice(0, 1024) });
        break;
      case 'inlineReference':
      case 'reference':
        reference(turn, chunk);
        break;
      case 'command':
        button(turn, chunk.command);
        break;
    }
  }

  const service = {
    $registerAgent(handle, extension, id, metadata, dynamicProps) {
      const owner = extension.value.toLowerCase();
      const manifest = owners.get(owner);
      if (!manifest || stopped) return;
      let entry = descriptors.get(id);
      if (dynamicProps && !entry && isProposedApiEnabled(manifest, 'chatParticipantPrivate')) {
        entry = contribution(manifest, { ...dynamicProps, id }, true);
        if (entry) descriptors.set(id, entry);
      }
      if (!entry || entry.extensionId !== owner || entry.registration) return;
      const registration = { handle, entry, followups: !!metadata.hasFollowups };
      entry.registration = registration;
      registrations.set(handle, registration);
      if (entry.dynamic) refresh(context);
    },
    $updateAgent(handle, metadata) {
      const registration = registrations.get(handle);
      if (registration) registration.followups = !!metadata.hasFollowups;
    },
    $unregisterAgent(handle) {
      const registration = registrations.get(handle);
      if (!registration) return;
      registrations.delete(handle);
      registration.entry.registration = undefined;
      for (const session of sessions.values()) {
        if (session.pending?.registration === registration) session.pending.source.cancel();
      }
      if (registration.entry.dynamic) {
        descriptors.delete(registration.entry.id);
        refresh(context);
      }
    },
    $handleProgressChunk(requestId, chunks) {
      const turn = requests.get(requestId);
      if (!turn || turn.source.token.isCancellationRequested) return;
      try {
        for (const item of chunks) {
          const chunk = Array.isArray(item) ? item[0] : item;
          if (!chunk) continue;
          turn.size += JSON.stringify(chunk).length;
          if (turn.size > maxText) throw new Error('The chat participant response exceeded the size limit.');
          progress(turn, chunk);
        }
      } catch (error) {
        turn.error = error;
        turn.source.cancel();
      }
    },
    $handleAnchorResolve(requestId, handle, anchor) {
      const turn = requests.get(requestId);
      if (turn && !turn.source.token.isCancellationRequested) reference(turn, anchor);
    },
  };

  // Resolve only the live token issued to the caller for this handler.
  // Never trust a URI or working directory supplied by a copied token.
  function toolContext(dto) {
    const turn = requests.get(dto.context.requestId);
    if (!turn || turn.source.token.isCancellationRequested
      || turn.registration.entry.extensionId !== dto.requester?.toLowerCase()
      || URI.revive(dto.context.sessionResource)?.toString() !== turn.request.sessionResource.toString()) {
      throw new Error('Unknown chat session');
    }
    return { token: turn.tools.token, modelId: turn.request.userSelectedModelId,
      context: { sessionResource: turn.request.sessionResource, requestId: turn.request.requestId } };
  }

  async function suggestions(turn, history) {
    if (!turn.registration.followups) return;
    // A broken follow-up provider must not turn a completed answer into
    // an error or block future requests indefinitely.
    const source = new CancellationTokenSource(turn.source.token);
    const timer = setTimeout(() => source.cancel(), 3000);
    try {
      const items = await raceCancellationError(api.$provideFollowups(turn.request,
        turn.registration.handle, turn.result, { history }, source.token), source.token);
      const followups = [];
      for (const item of items) {
        const participant = item.agentId;
        const command = item.subCommand;
        const entry = descriptors.get(participant);
        const prompt = label(item.message);
        if (item.kind !== 'reply' || !prompt || prompt.length > 65536
          || !visible(entry, command) || entry.extensionId !== turn.registration.entry.extensionId) continue;
        const title = (label(item.title) || prompt).slice(0, 512);
        followups.push({ title, prompt, participant, command });
        if (followups.length === 8) break;
      }
      return followups;
    } catch (err) {
      if (!source.token.isCancellationRequested) report(err);
    } finally {
      source.dispose();
      clearTimeout(timer);
    }
  }

  async function invoke(session, event, turn) {
    const { participant, prompt, command, model } = event;
    const entry = descriptors.get(participant);
    const token = turn.source.token;
    if (!visible(entry, command)) throw new Error('Unknown or disabled chat participant or command.');
    const { variables, checkSelections } = await attachments(event.attachments, docs);
    if (token.isCancellationRequested) throw new CancellationError();
    let tools = resolveTools(event.toolReferences, prompt);
    if (!entry.registration) {
      await raceCancellationError(activate('onChatParticipant:' + entry.id), token);
      // The participant can change context keys or settings during activation.
      if (tools.length) tools = resolveTools(event.toolReferences, prompt);
    }
    if (token.isCancellationRequested) throw new CancellationError();
    const registration = entry.registration;
    if (!registration || !visible(entry, command)) throw new Error('The chat participant is no longer available.');
    // The user may have edited a selection during stat or lazy activation.
    checkSelections();
    variables.push(...tools);
    if (variables.length) turn.size += JSON.stringify(variables).length;
    turn.registration = registration;
    const request = turn.request = {
      requestId: generateUuid(), sessionResource: session.resource, agentId: entry.id,
      location: ChatAgentLocation.Chat, message: prompt, command, variables: { variables },
      userSelectedModelId: model,
    };
    const history = session.turns.filter(t => t.registration === registration)
      .map(({ request, response, result }) => ({ request, response, result }));
    const { requestId } = request;
    requests.set(requestId, turn);
    let result;
    try {
      result = await raceCancellationError(api.$invokeAgent(registration.handle, request, { history }, token), token);
    } finally {
      requests.delete(requestId);
      turn.tools.dispose(true);
    }
    if (result?.errorDetails) throw new Error(result.errorDetails.message || 'Chat participant failed.');
    turn.result = { metadata: result?.metadata, details: result?.details };
    turn.size += JSON.stringify(turn.result).length + prompt.length;
    const followups = await suggestions(turn, history);
    if (token.isCancellationRequested) throw new CancellationError();
    // Keep only the history payload and actions, not the request's listeners.
    session.turns.push({ id: turn.id, request, response: turn.response, result: turn.result, registration,
      buttons: turn.buttons, size: turn.size });
    session.size += turn.size;
    while (session.turns.length > maxTurns || session.size > maxText) {
      session.size -= session.turns.shift().size;
    }
    return followups;
  }

  async function submit(event) {
    const { session: id, id: turnId, prompt, command } = event;
    const key = { session: id, id: turnId };
    const done = { type: 'chatDone', ...key };
    let session, turn;
    try {
      if (typeof prompt !== 'string' || (!prompt.trim() && !command) || prompt.length > 65536) {
        throw new Error('Enter a chat prompt of at most 65,536 characters.');
      }
      session = open(id, event.model);
      session.last = turnId;
      const source = new CancellationTokenSource();
      turn = session.pending = {
        id: turnId, source, tools: new CancellationTokenSource(source.token),
        buttons: new Map(), response: [], size: 0,
        emit: part => send({ type: 'chatProgress', ...key, ...part }),
      };
      done.followups = await invoke(session, event, turn);
    } catch (err) {
      if (turn?.source.token.isCancellationRequested && !turn.error) done.cancelled = true;
      else done.error = String(turn?.error?.message ?? err?.message ?? err).slice(0, 4096);
    } finally {
      if (turn) {
        turn.tools.dispose(true);
        turn.source.dispose();
        session.pending = undefined;
      }
      if (!stopped) send(done);
    }
  }

  async function chat(event) {
    if (stopped || !validId(event.session)) return;
    const session = sessions.get(event.session);
    if (event.op === 'clear') return release(session);
    if (!validId(event.id)) return;
    if (event.op === 'send') {
      if (event.id <= session?.last) return;
      return submit(event);
    }
    if (!session) return;
    if (event.op === 'cancel') {
      if (session.pending?.id === event.id) session.pending.source.cancel();
      return;
    }
    const turn = session.turns.find(t => t.id === event.id);
    if (!turn) return;
    const { registration } = turn;
    const current = () => sessions.get(session.id) === session && session.turns.includes(turn)
      && registration.entry.registration === registration && visible(registration.entry, turn.request.command);
    if (!current()) return;
    if (event.op === 'button') {
      const command = turn.buttons.get(event.handle);
      if (command) await execute(command.id, command.arguments, current);
    } else if (event.op === 'vote' && typeof event.helpful === 'boolean' && turn.vote !== event.helpful) {
      turn.vote = event.helpful;
      await api.$acceptFeedback(registration.handle, turn.result,
        { kind: 'vote', direction: event.helpful ? 1 : 0 });
    }
  }

  return {
    service, refresh, chat, toolContext,
    shutdown() {
      stopped = true;
      for (const session of sessions.values()) release(session);
    },
  };
}
