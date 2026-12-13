// Run extension tools through the same ExtHostLanguageModelTools object that
// implements vscode.lm. No model, chat session or credentials are required.
import { raceCancellationError, timeout } from 'vs/base/common/async.js';
import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { CancellationError } from 'vs/base/common/errors.js';
import { ContextKeyExpr } from 'vs/platform/contextkey/common/contextkey.js';
import { toToolVariableEntry } from 'vs/workbench/contrib/chat/common/attachments/chatVariableEntries.js';
import { isProposedApiEnabled } from 'vs/workbench/services/extensions/common/extensions.js';
import { SerializableObjectWithBuffers } from 'vs/workbench/services/extensions/common/proxyIdentifier.js';

const array = value => Array.isArray(value) ? value : [];
const text = value => typeof value === 'string' ? value : value?.value;
const nonempty = value => typeof value === 'string' && !!value.trim();

function contribution(extension, tool, dynamic) {
  const id = dynamic ? tool?.id : tool?.name;
  if (!nonempty(id) || !/^[\w-]+$/.test(id) || !nonempty(tool.displayName) || !nonempty(tool.modelDescription)) return;
  if (tool.tags && (!Array.isArray(tool.tags) || !tool.tags.every(nonempty))) return;
  if ([id, ...array(tool.tags)].some(tag => /^(vscode|copilot)_/.test(tag)) && !isProposedApiEnabled(extension, 'chatParticipantPrivate')) return;
  if (tool.canBeReferencedInPrompt && !nonempty(tool.toolReferenceName)) return;
  if (tool.inputSchema != null && (typeof tool.inputSchema !== 'object' || Array.isArray(tool.inputSchema))) return;

  const owner = extension.identifier.value.toLowerCase();
  const source = { type: 'extension', label: extension.displayName ?? extension.name, extensionId: extension.identifier };
  const { displayName, modelDescription, toolReferenceName, tags, inputSchema } = tool;
  const data = { id, displayName, modelDescription, toolReferenceName, tags, inputSchema, source };
  const sets = array(extension.contributes?.languageModelToolSets);
  const set = sets.find(item => dynamic
    ? tool.toolSet && item?.name === tool.toolSet
    : toolReferenceName && array(item?.tools).includes(toolReferenceName));
  // Code - OSS groups manifest tools without an explicit tool set under
  // their extension ID. Dynamic definitions opt in via userDescription.
  const referenced = dynamic ? tool.userDescription && !tool.toolSet : !sets.length || tool.canBeReferencedInPrompt;
  const prefix = set?.referenceName ?? set?.name ?? (referenced ? owner : undefined);
  const reference = prefix && prefix + '/' + (toolReferenceName ?? displayName);
  const when = nonempty(tool.when) ? ContextKeyExpr.deserialize(tool.when) : undefined;
  // lm.tools also exposes implicit tool-set names. Only explicit prompt
  // contributions are eligible for the picker and #name syntax.
  const inPrompt = tool.canBeReferencedInPrompt === true && /^[\w-]+$/.test(toolReferenceName)
    && (tool.when === undefined || !!when);
  return { owner, data, reference, when, dynamic, inPrompt };
}

async function validate(schema, input) {
  if (!schema) return;
  if (input === undefined) throw new Error('Invalid tool input: missing input');
  const [{ getLanguageService }, { TextDocument }] = await Promise.all([
    import('vscode-json-languageservice'), import('vscode-languageserver-textdocument'),
  ]);
  // No schema request service: external references cannot trigger network
  // or file access. Resolving local $refs can mutate the copy being checked.
  const json = getLanguageService({});
  const doc = TextDocument.create('gpui://tool/arguments.json', 'json', 1, JSON.stringify(input));
  const diagnostics = await json.doValidation(doc, json.parseJSONDocument(doc),
    { schemaValidation: 'error', schemaRequest: 'error' }, structuredClone(schema));
  const problem = diagnostics.find(item => item.severity === 1);
  if (problem) throw new Error('Invalid tool input: ' + problem.message);
}

export function createLanguageModelTools({ ext, activate, extensions, ui, report, send, toolContext }) {
  const api = ext.ExtHostLanguageModelTools;
  const progress = ui.services.MainThreadProgress;
  const owners = new Map();
  const tools = new Map();
  let promptTools = new Map();
  const inline = new Map();
  const calls = new Map();
  let context, enabled = false, stopped = false, published = [];
  // Native progress handles are u64. The normal API allocates from zero.
  let progressId = Number.MAX_SAFE_INTEGER;

  for (const extension of extensions) {
    if (extension.isBuiltin) continue;
    owners.set(extension.identifier.value.toLowerCase(), extension);
    for (const tool of array(extension.contributes?.languageModelTools)) {
      const entry = contribution(extension, tool, false);
      if (entry && !tools.has(entry.data.id)) tools.set(entry.data.id, entry);
    }
  }

  function publish() {
    if (stopped) return;
    const next = [];
    const eligible = new Map();
    // lm.tools uses getAllToolsIncludingDisabled. A when clause controls
    // prompt references, not direct invocation from another extension.
    if (enabled) for (const entry of tools.values()) {
      const { data, reference, when } = entry;
      const fullReferenceName = !when || when.evaluate(context) ? reference : undefined;
      next.push({ data, fullReferenceName });
      if (entry.inPrompt && fullReferenceName) eligible.set(data.id, entry);
    }
    if (next.length === published.length && next.every(({ data, fullReferenceName }, i) =>
      data === published[i].data && fullReferenceName === published[i].fullReferenceName)) return;
    published = next;
    api.$onDidChangeTools(list()).catch(report);
    if (eligible.size === promptTools.size && [...eligible].every(([id, entry]) => promptTools.get(id) === entry)) return;
    promptTools = eligible;
    inline.clear();
    const items = [];
    for (const { owner, data } of promptTools.values()) {
      const { id, toolReferenceName: name, displayName } = data;
      // A picker selection carries its owner and ID even when the short
      // name is ambiguous. Never guess a provider for an inline name.
      inline.set(name, inline.has(name) ? undefined : id);
      items.push({ id, name, displayName, extensionId: owner });
    }
    send({ type: 'chatTools', tools: items });
  }

  function resolveReferences(items = [], prompt) {
    if (!Array.isArray(items) || items.length > 16) throw new Error('Expected up to 16 chat tool references.');
    const entries = new Map();
    for (const item of items) {
      const entry = promptTools.get(item?.id);
      if (!entry || entry.owner !== item.extensionId) throw new Error('The referenced chat tool is no longer available.');
      const { id, toolReferenceName: name } = entry.data;
      let range;
      if (item.range !== undefined) {
        if (inline.get(name) !== id) throw new Error('Ambiguous chat tool reference. Choose a tool from the picker.');
        const offsets = array(item.range);
        const [start, endExclusive] = offsets;
        // Match Rust char::is_whitespace, including Unicode NEXT LINE.
        if (offsets.length !== 2 || !Number.isSafeInteger(start) || start < 0
          || endExclusive !== start + name.length + 1 || prompt.slice(start, endExclusive) !== '#' + name
          || (start && !/\p{White_Space}/u.test(prompt[start - 1])) || /[\w-]/.test(prompt[endExclusive] ?? '')) {
          throw new Error('Invalid inline chat tool reference.');
        }
        range = { start, endExclusive };
      }
      entries.set(id + ':' + (range?.start ?? ''), toToolVariableEntry(entry.data, range));
    }
    return [...entries.values()];
  }

  function list() {
    return published.map(({ data, fullReferenceName }) => ({ ...data, fullReferenceName }));
  }

  function refresh(current, policy) {
    context = current;
    enabled = context.getValue('config.chat.extensionTools.enabled') !== false
      && context.getValue('config.chat.agent.enabled') !== false
      && policy.getValue('chat.mcp.access') !== 'none';
    if (!enabled) for (const call of calls.values()) call.source.cancel();
    publish();
  }

  async function confirm(entry, requester, messages, token) {
    const title = text(messages.title) || 'Run extension tool?';
    const detail = ['Requested by ' + requester, entry.owner + ' · ' + entry.data.id, text(messages.message)].filter(Boolean).join('\n\n');
    const reply = await raceCancellationError(ui.services.MainThreadMessageService.$showMessage(
      2, title, { modal: true, detail }, [
        { handle: 0, title: 'Cancel', isCloseAffordance: true },
        { handle: 1, title: 'Allow Once', isCloseAffordance: false },
      ]), token);
    if (reply !== 1) throw new CancellationError();
  }

  function reportProgress(call, message, percent) {
    if (call.source.token.isCancellationRequested) return;
    if (call.handle === undefined) {
      call.handle = progressId--;
      progress.$startProgress(call.handle, { title: call.entry.data.displayName }, call.entry.owner);
    }
    const increment = Number.isFinite(percent) ? percent - call.percent : undefined;
    if (increment !== undefined) call.percent = percent;
    progress.$progressReport(call.handle, { message: text(message), increment });
  }

  async function invoke(dto, parent) {
    const { toolId, callId, parameters, chatRequestId, chatInteractionId, preToolUseResult } = dto;
    if (!enabled || stopped) throw new Error('Extension tools are disabled');
    const chat = dto.context && toolContext(dto);
    if (preToolUseResult?.permissionDecision === 'deny') throw new CancellationError();
    const entry = tools.get(toolId);
    if (!entry) throw new Error('Tool ' + toolId + ' was not contributed');
    const source = new CancellationTokenSource(parent ?? CancellationToken.None);
    const finished = chat?.token.onCancellationRequested(() => source.cancel());
    const call = { entry, source, percent: 0 };
    calls.set(callId, call);
    const token = source.token;
    try {
      // A pre-cancelled parent notifies its child on the next timer turn.
      await timeout(0, token);
      await raceCancellationError(validate(entry.data.inputSchema, parameters), token);
      if (token.isCancellationRequested) throw new CancellationError();
      if (!entry.registration) await raceCancellationError(activate('onLanguageModelTool:' + toolId), token);
      if (token.isCancellationRequested) throw new CancellationError();
      const { registration } = entry;
      if (!registration) throw new Error('Tool ' + toolId + ' does not have an implementation registered');
      const prepared = await raceCancellationError(api.$prepareToolInvocation(toolId, {
        parameters, toolCallId: callId, chatRequestId: chat?.context.requestId ?? chatRequestId, chatInteractionId, registration,
        chatSessionResource: chat?.context.sessionResource, modelId: chat?.modelId,
      }, token), token);
      if (token.isCancellationRequested) throw new CancellationError();
      const messages = prepared?.confirmationMessages;
      if (messages || preToolUseResult?.permissionDecision === 'ask') {
        await confirm(entry, dto.requester, messages ?? { message: preToolUseResult.permissionDecisionReason }, token);
      }
      if (token.isCancellationRequested || entry.registration !== registration) throw new CancellationError();
      const result = await raceCancellationError(api.$invokeTool({
        ...dto, registration, context: chat?.context, modelId: chat?.modelId, chatRequestId: chat?.context.requestId ?? chatRequestId,
      }, token), token);
      const binary = result instanceof SerializableObjectWithBuffers;
      const { content, toolMetadata, toolResultError } = binary ? result.value : result;
      const out = { content, toolMetadata, toolResultError };
      return binary ? new SerializableObjectWithBuffers(out) : out;
    } finally {
      calls.delete(callId);
      finished?.dispose();
      source.dispose();
      if (call.handle !== undefined) progress.$progressEnd(call.handle);
    }
  }

  const service = {
    $getTools: list,
    $registerTool(id, owner, registration) {
      const entry = tools.get(id);
      if (entry && !entry.dynamic && entry.owner === owner.value.toLowerCase()) entry.registration = registration;
    },
    $registerToolWithDefinition(owner, tool, registration) {
      const extension = owners.get(owner.value.toLowerCase());
      if (!extension || tools.has(tool.id)) return;
      const entry = contribution(extension, tool, true);
      if (!entry) return;
      entry.registration = registration;
      tools.set(tool.id, entry);
      publish();
    },
    $unregisterTool(id) {
      const entry = tools.get(id);
      if (!entry) return;
      entry.registration = undefined;
      for (const call of calls.values()) if (call.entry === entry) call.source.cancel();
      if (entry.dynamic) {
        tools.delete(id);
        publish();
      }
    },
    $invokeTool: invoke,
    $countTokensForInvocation(callId, input, token) {
      const call = calls.get(callId);
      if (!call) throw new Error('Tool invocation call ' + callId + ' not found');
      return api.$countTokensForInvocation(callId, input, token ?? call.source.token);
    },
    $acceptToolProgress(callId, step) {
      const call = calls.get(callId);
      if (call) reportProgress(call, step.message, step.progress * 100);
    },
  };
  return {
    service, refresh, resolveReferences,
    shutdown() {
      stopped = true;
      for (const call of calls.values()) call.source.cancel();
    },
  };
}
