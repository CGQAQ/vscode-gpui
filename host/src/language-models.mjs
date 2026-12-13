// The extension host contains both ends of a chat: the public model object
// and the extension implementing it. Keep prompts and streaming parts inside
// Code - OSS RPC, including its binary buffers and serialized provider errors.
import { raceCancellationError, raceTimeout, timeout } from 'vs/base/common/async.js';
import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { CancellationError, transformErrorForSerialization } from 'vs/base/common/errors.js';
import { ExtensionIdentifier } from 'vs/platform/extensions/common/extensions.js';
import { modelAccess } from './model-access.mjs';
import { indexModelVendors } from './model-vendors.mjs';
import { LanguageModelChatMessage2 as Message, LanguageModelError, LanguageModelPartAudience } from 'vs/workbench/api/common/extHostTypes.js';
import { LanguageModelChatMessage2 as convert } from 'vs/workbench/api/common/extHostTypeConverters.js';
import { SerializableObjectWithBuffers } from 'vs/workbench/services/extensions/common/proxyIdentifier.js';

export function createLanguageModels({ ext, activate, extensions, report, ui, send }) {
  const api = ext.ExtHostChatProvider;
  const owners = indexModelVendors(extensions);
  const providers = new Map();
  const ignoredFiles = new Set();
  const consumers = new Map();
  const requests = new Map();
  let sequence = 0;
  let stopped = false;
  const native = createNativeChat({ api, providers, select, send, report, extensions, nextId: () => --sequence });

  function replaceModels(entry, models = new Map()) {
    modelAccess.update(entry, models, ui.services.MainThreadMessageService);
    entry.models = models;
    if (!stopped) native.changed();
  }

  function notify() {
    if (!stopped) api.$onChatModelsChange().catch(report);
  }

  // Resolve each vendor once per concurrent lookup. If the provider changes
  // during discovery, finish the old call first so its local cache cannot
  // overwrite a newer result. Only changes to the ID set trigger listeners.
  async function discover(entry) {
    const { vendor, source } = entry;
    // A provider may fire onDidChange while returning every response.
    // Coalesce one trailing refresh without starting an endless loop.
    for (let attempt = 0; attempt < 2; attempt++) {
      entry.dirty = false;
      const info = await raceCancellationError(api.$provideLanguageModelChatInfo(
        vendor, { silent: true }, source.token), source.token);
      if (providers.get(vendor) !== entry) return;
      if (entry.dirty && attempt === 0) continue;
      const models = new Map();
      for (const { identifier, metadata } of info) {
        // ExtHostLanguageModels keeps the last entry for each identifier.
        models.delete(identifier);
        if (metadata.vendor === vendor && metadata.extension.value.toLowerCase() === owners.get(vendor)
          && typeof metadata.id === 'string' && metadata.id && identifier === vendor + '/' + metadata.id) {
          models.set(identifier, metadata);
        }
      }
      const changed = entry.models.size !== models.size || [...models.keys()].some(id => !entry.models.has(id));
      entry.error = undefined;
      replaceModels(entry, models);
      if (changed) notify();
      break;
    }
  }

  function refresh(entry) {
    entry.lookup ??= discover(entry).catch(err => {
      if (providers.get(entry.vendor) !== entry) return;
      entry.error = err?.message || 'A model provider failed to load.';
      const hadModels = entry.models.size > 0;
      replaceModels(entry);
      if (hadModels) notify();
      report(err);
    }).finally(() => { entry.lookup = undefined; });
    return entry.lookup;
  }

  async function select(selector) {
    if (stopped) return [];
    const vendors = [...owners.keys()].filter(v => selector.vendor === undefined || selector.vendor === v);
    const matches = await Promise.all(vendors.map(async vendor => {
      if (!providers.has(vendor)) {
        // A provider can query other vendors during its own activation.
        if (selector.extension?.value.toLowerCase() === owners.get(vendor)) return [];
        await activate('onLanguageModelChatProvider:' + vendor);
      }
      const entry = providers.get(vendor);
      if (!entry) return [];
      // An aggregator may itself call selectChatModels while discovering
      // its models. Use its last result instead of awaiting its own promise.
      if (!entry.lookup || selector.extension?.value.toLowerCase() !== owners.get(vendor)) await refresh(entry);
      if (providers.get(vendor) !== entry) return [];
      return [...entry.models].filter(([, model]) => ['id', 'family', 'version'].every(
        key => selector[key] === undefined || selector[key] === model[key])).map(([id]) => id);
    }));
    return matches.flat();
  }

  function forget(call) {
    consumers.delete(call.consumer);
    requests.delete(call.provider);
    call.cancellation.dispose();
  }

  function cancel(call) {
    if (!call || !requests.has(call.provider)) return;
    forget(call);
    api.$cancelLanguageModelChatRequest(call.provider).catch(report);
    // Some providers ignore cancellation. Close the consumer immediately
    // and discard any later parts, including the eventual terminal event.
    api.$acceptResponseDone(call.consumer, transformErrorForSerialization(new CancellationError())).catch(report);
  }

  function unregister(vendor) {
    const entry = providers.get(vendor);
    if (!entry) return;
    providers.delete(vendor);
    entry.source.dispose(true);
    for (const call of requests.values()) if (call.entry === entry) cancel(call);
    const hadModels = entry.models.size > 0;
    replaceModels(entry);
    if (hadModels) notify();
  }

  function modelEntry(model) {
    const entry = providers.get(model.split('/', 1)[0]);
    if (!entry?.models.has(model)) throw LanguageModelError.NotFound('Language model is no longer available.');
    return entry;
  }

  const service = {
    $registerLanguageModelProvider(vendor) {
      if (stopped || !owners.has(vendor)) return;
      unregister(vendor);
      const entry = { vendor, source: new CancellationTokenSource(), models: new Map() };
      providers.set(vendor, entry);
      refresh(entry);
    },
    $unregisterProvider: unregister,
    $onLMProviderChange(vendor) {
      const entry = providers.get(vendor);
      if (!entry) return;
      entry.dirty = true;
      refresh(entry);
    },
    $selectChatModels: select,
    $countTokens(model, value, token) {
      modelEntry(model);
      return api.$provideTokenLength(model, value, token);
    },
    async $tryStartChatRequest(from, model, consumer, messages, options, token) {
      if (token.isCancellationRequested) throw new CancellationError();
      // An already-cancelled parent token notifies the extension host's
      // child source on its next timer turn. Let that cancellation arrive
      // before calling a provider that may immediately spend tokens.
      await timeout(0, token);
      const entry = modelEntry(model);
      // A provider can be replaced between the consent check and RPC.
      if (modelAccess.check(from, model) !== true) throw LanguageModelError.NoPermissions();
      // ExtHostLanguageModels stores both cancellation sources in one map.
      // Its consumer IDs are nonnegative. Use a separate namespace here.
      const call = { entry, consumer, provider: --sequence };
      consumers.set(consumer, call);
      requests.set(call.provider, call);
      call.cancellation = token.onCancellationRequested(() => cancel(call));
      try {
        // Return once the provider starts. Awaiting completion here would
        // prevent a consumer from reading a live stream or cancelling it.
        await api.$startChatRequest(model, call.provider, from, messages, options, token);
      } catch (err) {
        if (requests.has(call.provider)) forget(call);
        throw err;
      }
    },
    $cancelLanguageModelChatRequest(id) { cancel(consumers.get(id)); },
    $reportResponsePart(id, part) {
      const call = requests.get(id);
      if (call) return api.$acceptResponsePart(call.consumer, part);
      native.progress(id, part.value);
    },
    $reportResponseDone(id, error) {
      const call = requests.get(id);
      if (!call) return native.done(id, error);
      forget(call);
      return api.$acceptResponseDone(call.consumer, error);
    },
    $registerFileIgnoreProvider(handle) { ignoredFiles.add(handle); },
    $unregisterFileIgnoreProvider(handle) { ignoredFiles.delete(handle); },
    async $fileIsIgnored(uri, token = CancellationToken.None) {
      if (token.isCancellationRequested) throw new CancellationError();
      const handle = ignoredFiles.values().next().value;
      if (handle === undefined) return false;
      return await raceCancellationError(api.$isFileIgnored(handle, uri, token), token) && ignoredFiles.has(handle);
    },
  };

  function shutdown() {
    stopped = true;
    native.shutdown();
    for (const vendor of providers.keys()) unregister(vendor);
    ignoredFiles.clear();
  }
  return { service, shutdown, chat: native.chat, hasModel: native.hasModel };
}

// The native chat view is a separate consumer of the same provider RPC.
// Its request IDs share the negative allocator, never the extension's IDs.
function createNativeChat({ api, providers, select, send, report, extensions, nextId }) {
  const from = new ExtensionIdentifier('code-gpui.chat');
  const reserved = extensions.some(e => e.identifier.value.toLowerCase() === from.value);
  const sessions = new Map();
  const streams = new Map();
  const maxPrompt = 64 * 1024, maxText = 256 * 1024;
  const replaced = 'The model or account changed. Start a new chat to continue.';
  let subscribed = false, discovery, lastList, stopped = false;

  function selectable(model) {
    return !!model && model.isUserSelectable !== false && !model.targetChatSessionType;
  }

  function lookup(id) {
    return typeof id === 'string' && providers.get(id.split('/', 1)[0])?.models.get(id);
  }

  const hasModel = id => selectable(lookup(id));

  function publish(force, error) {
    if (stopped) return;
    const models = [];
    for (const { vendor, models: entries, error: failure } of providers.values()) {
      error ??= failure;
      for (const [id, model] of entries) {
        if (!selectable(model)) continue;
        const name = typeof model.name === 'string' && model.name.trim() ? model.name : model.id;
        const version = typeof model.version === 'string' ? model.version : undefined;
        models.push({ id, name, vendor, version, extensionId: model.extension.value });
      }
    }
    const event = { type: 'chatModels', models, error };
    const key = JSON.stringify(event);
    if (force || lastList !== key) send(event);
    lastList = key;
  }

  function changed() {
    // Old history and pending replies belong to one registration, model
    // version and account. Never silently transfer them to a replacement.
    for (const state of sessions.values()) {
      if (hasModel(state.model) && modelAccess.identity(state.model) === state.scope) continue;
      if (state.active) stop(state.active, replaced);
      state.scope = undefined;
      state.history.length = 0;
      state.size = 0;
    }
    if (subscribed && !discovery) publish(false);
  }

  function clear(session) {
    const state = sessions.get(session);
    if (state?.active) stop(state.active);
    sessions.delete(session);
  }

  function finish(turn, error, cancelled = false) {
    const { state, request, source, prompt, text, identity } = turn;
    if (state.active !== turn) return;
    state.active = undefined;
    streams.delete(request);
    source.dispose();
    if (!error && !cancelled) {
      if (!turn.visible) error = 'The model returned no text.';
      else if (text) {
        state.history.push({ prompt, text });
        state.size += prompt.length + text.length;
        while (state.history.length > 20 || state.size > maxText) {
          const old = state.history.shift();
          state.size -= old.prompt.length + old.text.length;
        }
      }
    }
    if (!stopped) send({ type: 'chatDone', ...identity, error, cancelled: cancelled || undefined });
  }

  function stop(turn, error) {
    turn.source.cancel();
    if (streams.has(turn.request)) api.$cancelLanguageModelChatRequest(turn.request).catch(report);
    finish(turn, error, !error);
  }

  function progress(id, parts) {
    const turn = streams.get(id);
    if (!turn) return;
    for (const part of Array.isArray(parts) ? parts : [parts]) {
      if (part.type === 'tool_use') return stop(turn, 'Direct chat does not support tool calls.');
      // Respect the audience separately for the transcript and for future
      // model context. Never replay a user-only part back to the model.
      if (part.type !== 'text' || typeof part.value !== 'string' || !part.value) continue;
      if (part.audience && !Array.isArray(part.audience)) continue;
      turn.size += part.value.length;
      if (turn.size > maxText) return stop(turn, 'The model response exceeded the chat size limit.');
      if (!part.audience || part.audience.includes(LanguageModelPartAudience.Assistant)) turn.text += part.value;
      if (!part.audience || part.audience.includes(LanguageModelPartAudience.User)) {
        turn.visible = true;
        send({ type: 'chatProgress', ...turn.identity, text: part.value });
      }
    }
  }

  function done(id, error) {
    const turn = streams.get(id);
    if (!turn) return;
    if (error?.name === 'Canceled') finish(turn, undefined, true);
    else finish(turn, error ? error.message || 'The model request failed.' : undefined);
  }

  async function withAccess({ model, scope }, token, run) {
    const entry = providers.get(model.split('/', 1)[0]);
    // A metadata refresh might replace the account while a token count,
    // permission prompt or another request is in flight.
    while (entry?.lookup) await raceCancellationError(entry.lookup, token);
    if (token.isCancellationRequested) throw new CancellationError();
    if (!scope || modelAccess.identity(model) !== scope || !hasModel(model)) throw new Error(replaced);
    if (modelAccess.check(from, model) !== true) throw new Error('Language model access changed.');
    return raceCancellationError(run(), token);
  }

  async function conversation(turn, limit, token) {
    const { model, history } = turn.state;
    const messages = [convert.from(Message.User(turn.prompt))];
    // Include only complete turns that fit, most recent first. A model's
    // token counter also receives user data, so approval must precede this.
    const bounded = Number.isFinite(limit) && limit > 0;
    const count = value => withAccess(turn.state, token, () => api.$provideTokenLength(model, value, token));
    let remaining = bounded ? limit - await count(turn.prompt) : Infinity;
    if (remaining < 0) throw new Error('The prompt exceeds the selected model’s token limit.');
    for (let i = history.length - 1; i >= 0; i--) {
      const pair = history[i];
      if (bounded) {
        pair.tokens ??= await count(pair.prompt) + await count(pair.text);
        remaining -= pair.tokens;
        if (remaining < 0) break;
      }
      messages.unshift(convert.from(Message.User(pair.prompt)), convert.from(Message.Assistant(pair.text)));
    }
    return new SerializableObjectWithBuffers(messages);
  }

  async function submit({ session, id, model, prompt, attachments = [], toolReferences = [] }) {
    const identity = { session, id };
    const reject = error => send({ type: 'chatDone', ...identity, error });
    if (!Array.isArray(attachments) || attachments.length) {
      return reject('Choose a chat participant with @ to send attachments.');
    }
    if (!Array.isArray(toolReferences) || toolReferences.length) {
      return reject('Choose a chat participant with @ to send tool references.');
    }
    const current = lookup(model);
    if (!selectable(current)) return reject('The selected language model is no longer available.');
    if (typeof prompt !== 'string' || !prompt.trim()) return reject('Enter a message.');
    if (prompt.length > maxPrompt) return reject('The prompt exceeds the chat size limit.');
    if (reserved && current.auth) return reject('An extension is using Chat’s reserved identifier.');
    let state = sessions.get(session);
    if (!state) {
      if (sessions.size >= 16) {
        const idle = [...sessions].find(([, s]) => !s.active);
        if (!idle) return reject('Stop another chat before starting a new session.');
        clear(idle[0]);
      }
      state = { model, scope: modelAccess.identity(model), history: [], size: 0 };
      sessions.set(session, state);
    }
    if (state.model !== model) return reject('Start a new chat to switch models.');
    if (!state.scope || state.scope !== modelAccess.identity(model)) return reject(replaced);
    if (id <= state.last) return;
    if (state.active) return reject('A reply is already in progress.');
    state.last = id;
    const source = new CancellationTokenSource();
    const token = source.token;
    const turn = { identity, prompt, state, source, request: nextId(), text: '', visible: false, size: 0 };
    state.active = turn;
    try {
      const allowed = await modelAccess.request(from, model, undefined, token);
      if (!allowed) throw new Error('Permission to use the selected language model was not granted.');
      if (token.isCancellationRequested) return;
      const messages = await conversation(turn, current.maxInputTokens, token);
      await withAccess(state, token, () => {
        streams.set(turn.request, turn);
        return api.$startChatRequest(model, turn.request, from, messages, {}, token);
      });
    } catch (err) {
      if (err?.name === 'Canceled') finish(turn, undefined, true);
      else finish(turn, err?.message || 'The model request failed.');
    }
  }

  async function chat(event) {
    if (stopped) return;
    if (event.op === 'models') {
      subscribed = true;
      // One stalled provider cannot indefinitely hide the others. Late
      // registrations and provider responses publish through changed().
      discovery ??= raceTimeout(select({}), 5000)
        .then(ids => publish(true, ids ? undefined : 'Some model providers are still loading.'),
          err => publish(true, err?.message || 'Model discovery failed.'))
        .finally(() => { discovery = undefined; });
      return discovery;
    }
    const { session, op, id } = event;
    if (op === 'clear') return clear(session);
    if (op === 'send') return submit(event);
    const turn = sessions.get(session)?.active;
    if (op === 'cancel' && turn && turn.identity.id === id) stop(turn);
  }

  function shutdown() {
    stopped = true;
    for (const session of sessions.keys()) clear(session);
  }

  return { chat, changed, progress, done, hasModel, shutdown };
}
