// The extension host contains both the public model object and its provider.
// Keep streaming parts, binary buffers and provider errors inside Code - OSS RPC.
import { raceCancellationError, timeout } from 'vs/base/common/async.js';
import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { CancellationError, transformErrorForSerialization } from 'vs/base/common/errors.js';
import { modelAccess } from './model-access.mjs';
import { indexModelVendors } from './model-vendors.mjs';
import { LanguageModelError } from 'vs/workbench/api/common/extHostTypes.js';

export function createLanguageModels({ ext, activate, extensions, report, ui }) {
  const api = ext.ExtHostChatProvider;
  const owners = indexModelVendors(extensions);
  const providers = new Map();
  const ignoredFiles = new Set();
  const consumers = new Map();
  const requests = new Map();
  let sequence = 0;
  let stopped = false;

  function replaceModels(entry, models = new Map()) {
    modelAccess.update(entry, models, ui.services.MainThreadMessageService);
    entry.models = models;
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
      replaceModels(entry, models);
      if (changed) notify();
      break;
    }
  }

  function refresh(entry) {
    entry.lookup ??= discover(entry).catch(err => {
      if (providers.get(entry.vendor) !== entry) return;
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
      return modelAccess.countTokens(model, token, linked => api.$provideTokenLength(model, value, linked));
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
    },
    $reportResponseDone(id, error) {
      const call = requests.get(id);
      if (!call) return;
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
    for (const vendor of providers.keys()) unregister(vendor);
    ignoredFiles.clear();
  }
  return { service, shutdown };
}
