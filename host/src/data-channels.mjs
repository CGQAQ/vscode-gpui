import { Emitter } from 'vs/base/common/event.js';
import { URI } from 'vs/base/common/uri.js';
import { MainThreadDataChannels } from 'vs/workbench/api/browser/mainThreadDataChannels.js';
import {
  DataChannelService, LinkPresentationService, linkPresentationProviderKinds,
} from 'vs/workbench/services/dataChannel/browser/dataChannelService.js';

const changeReason = 'editor.inlineSuggest.logChangeReason.commandId';

export function createDataChannels({ activate, configuration, docs, ext, extensions, log, storage }) {
  const data = new DataChannelService();
  const changes = new Emitter();
  const enablements = new Map();
  const logger = { warn: log, error: log };
  const getValue = key => {
    for (const layer of [configuration.workspace, configuration.userLocal, configuration.defaults]) {
      const value = layer.getValue(key);
      if (value !== undefined) return value;
    }
  };
  // Use the pinned service for provider ownership, activation, watcher
  // sharing, stale results, validation and the bounded profile cache.
  const links = new LinkPresentationService({ activateByEvent: activate }, logger,
    { getValue, onDidChangeConfiguration: changes.event }, {
      // Reserve a key outside the publisher.name namespace. The host storage
      // adapter reads JSON strings and serializes values on write.
      get(key) {
        try { return storage.$initializeExtensionStorage(true, 'workbench/' + key); }
        catch (error) { log(error.message); }
      },
      store(key, value) {
        try { storage.$setValue(true, 'workbench/' + key, JSON.parse(value)); }
        catch (error) { log(error.message); }
      },
    });
  for (const extension of extensions) {
    const providers = extension.contributes?.linkPresentationProviders;
    if (!Array.isArray(providers) || !Array.isArray(extension.enabledApiProposals)
      || !extension.enabledApiProposals.includes('linkPresentation')) continue;
    for (const provider of providers) {
      if (typeof provider?.id !== 'string' || !provider.id.trim() || typeof provider.uriPattern !== 'string'
        || !linkPresentationProviderKinds.includes(provider.kind)
        || (provider.enablement !== undefined && typeof provider.enablement !== 'string')) continue;
      try {
        links.declareExtensionLinkPresentationProvider(extension.identifier.value, provider);
        if (provider.enablement) enablements.set(provider.enablement, getValue(provider.enablement));
      } catch (error) { log(error.message); }
    }
  }
  const service = new MainThreadDataChannels({ getProxy: () => ext.ExtHostDataChannels }, data, links, logger);
  const reasons = data.getDataChannel('structuredLogger:' + changeReason);
  let recording = false;

  // Code OSS's TextModelChangeRecorder reports the model version after
  // change listeners have run. GPUI snapshots don't carry an edit source.
  async function changed(event) {
    const id = event.type === 'document' ? event.path : 'virtual:' + event.uri;
    const before = recording ? docs.editorDocument(id)?.version : undefined;
    await docs.events[event.type](event);
    if (!recording || before === undefined || event.version <= before) return;
    const doc = docs.editorDocument(id);
    if (!doc || doc.version !== event.version
      || ![...docs.visibleEditors().keys()].some(editor => docs.editorDocument(editor) === doc)) return;
    reasons.sendData({
      sourceId: 'TextModel.setChangeReason', source: 'unknown', time: Date.now(),
      modelUri: doc.uri ?? URI.file(doc.path), modelVersion: doc.version,
    });
  }

  return {
    service,
    events: { document: changed, virtualChanged: changed },
    setContext(key, value) {
      if (key === 'structuredLogger.enabled:' + changeReason) recording = !!value;
    },
    refresh() {
      const affected = new Set();
      for (const [key, previous] of enablements) {
        const current = getValue(key);
        if (current !== previous) {
          enablements.set(key, current);
          affected.add(key);
        }
      }
      if (affected.size) changes.fire({ affectsConfiguration: key => affected.has(key) });
    },
    shutdown() {
      links.dispose();
      service.dispose();
      data.dispose();
      changes.dispose();
    },
  };
}
