import { raceCancellationError } from 'vs/base/common/async.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { CancellationError, isCancellationError } from 'vs/base/common/errors.js';
import { localProgressId } from './ui-native.mjs';
import { embeddingInput } from './embedding-data.mjs';
import { say } from './words.mjs';

export const compareEmbeddings = 'workbench.action.compareTextEmbeddings';

// Divide by the largest component first to handle very large or very small
// finite embeddings without overflowing or underflowing their squared norm.
function unit(values) {
  const scale = values.reduce((max, n) => Math.max(max, Math.abs(n)), 0);
  if (!scale) return;
  const length = Math.sqrt(values.reduce((sum, n) => sum + (n / scale) ** 2, 0));
  return values.map(n => n / scale / length);
}

export function createEmbeddings({ ext, extensions, activate, request, send, ui, report }) {
  const api = ext.ExtHostEmbeddings;
  const progress = ui.services.MainThreadProgress;
  const models = new Map(), vectors = new Map(), calls = new Set();
  const owners = new Map(extensions.map(e => [e.identifier.value, e.enabledApiProposals ?? []]));
  const enabled = (owner, proposal) => owners.get(owner)?.includes(proposal) && /^[\w.-]+$/.test(owner);
  const contributions = [...owners.keys()].some(id => enabled(id, 'embeddings') || enabled(id, 'aiRelatedInformation'))
    ? [{ id: compareEmbeddings, title: 'Compare Text Embeddings...' }] : [];
  let comparison, stopped = false;

  function publish() {
    if (!stopped) api.$acceptEmbeddingModels([...models.values()].map(entry => entry.model)).catch(report);
  }

  function register(registry, handle, model, owner) {
    const legacy = registry === vectors;
    if (stopped || !enabled(owner, legacy ? 'aiRelatedInformation' : 'embeddings') || registry.has(handle)) return;
    registry.set(handle, { registry, handle, model, owner, legacy });
    if (!legacy) publish();
  }

  function remove(registry, handle) {
    const entry = registry.get(handle);
    if (!entry) return;
    registry.delete(handle);
    for (const call of calls) if (call.entry === entry) call.source.cancel();
    if (comparison?.entry === entry) comparison.source.cancel();
    if (registry === models) publish();
  }

  async function compute(entry, input, requester, parent) {
    if (parent?.isCancellationRequested || stopped || entry.registry.get(entry.handle) !== entry) throw new CancellationError();
    const { texts, bytes } = embeddingInput(input);
    if (!texts.length) return [];
    if (calls.size >= 8) throw new Error('Too many pending embedding requests.');
    const call = { entry, source: new CancellationTokenSource(parent) };
    const { token } = call.source;
    const { owner, model, handle, legacy } = entry;
    calls.add(call);
    let timer, timedOut = false;
    try {
      const detail = ['Requested by ' + requester, 'Provider ' + owner, 'Model ' + model,
        texts.length + (texts.length === 1 ? ' text' : ' texts') + ' (' + bytes + ' bytes)',
        'The provider may send this text to an external service.'].join('\n');
      const title = 'Share text with this embedding provider?';
      const buttons = [{ handle: 0, title: say('Cancel'), isCloseAffordance: true }, { handle: 1, title: say('Allow Once') }];
      // The native queue can be blocked by an unrelated consent dialog.
      // Cancel immediately, even while the request is still queued.
      const ask = (body, actions) => raceCancellationError(ui.modalMessage('warn', title, body, actions, token), token);
      let answer = await ask(detail, [...buttons, { handle: 2, title: 'Preview Text' }]);
      if (answer === 2 && !token.isCancellationRequested) {
        const text = JSON.stringify(texts);
        const preview = text.slice(0, 1024).toWellFormed().replace(/[\p{Cf}\p{Zl}\p{Zp}]/gu, '\uFFFD');
        answer = await ask(detail + '\n\n' + preview +
          (text.length > 1024 ? '\n[Preview truncated]' : ''), buttons);
      }
      if (answer !== 1 || token.isCancellationRequested || entry.registry.get(handle) !== entry) throw new CancellationError();
      call.progress = localProgressId();
      progress.$startProgress(call.progress, { title: 'Computing embeddings · ' + owner, cancellable: true });
      // Never race multiple providers with the same text. Consent applies
      // to exactly one registration, including for legacy vector providers.
      timer = setTimeout(() => { timedOut = true; call.source.cancel(); }, legacy ? 10_000 : 60_000);
      const result = await raceCancellationError(legacy
        ? ext.ExtHostAiEmbeddingVector.$provideAiEmbeddingVector(handle, texts, token)
        : api.$provideEmbeddings(handle, texts, token), token);
      if (token.isCancellationRequested || entry.registry.get(handle) !== entry) throw new CancellationError();
      if (!result || result.length !== texts.length) throw new Error();
      return result;
    } catch (error) {
      if (timedOut) throw new Error('The embedding provider timed out.');
      if (token.isCancellationRequested || isCancellationError(error)) throw new CancellationError();
      // Provider exceptions may contain private input text.
      throw new Error('The embedding provider failed or returned invalid vectors.');
    } finally {
      clearTimeout(timer);
      if (call.progress !== undefined) progress.$progressEnd(call.progress);
      calls.delete(call);
      call.source.dispose();
    }
  }

  // Neither an extension invocation nor a keyboard shortcut can supply
  // snippets, choose a provider or retrieve user input from this command.
  async function compare() {
    comparison?.source.cancel();
    const job = comparison = { source: new CancellationTokenSource() };
    const { token } = job.source;
    const notify = (text, level = 'warn') => {
      if (!token.isCancellationRequested) send({ type: 'message', level, text });
    };
    const title = 'Compare Text Embeddings';
    try {
      await raceCancellationError(activate('onCommand:' + compareEmbeddings), token);
      const entries = [...models.values(), ...vectors.values()];
      if (!entries.length) return notify('No embedding providers are registered.');
      const choice = await request({ type: 'pick', title, placeholder: 'Choose one provider',
        items: entries.map(({ owner, model, legacy }, handle) => ({
          handle, label: model, description: owner, detail: legacy ? 'Embedding Vector' : 'Embeddings',
        })), options: { matchDescription: true },
      }, token);
      const entry = job.entry = choice.ok && Number.isSafeInteger(choice.value) && entries[choice.value];
      if (!entry || entry.registry.get(entry.handle) !== entry) return;
      const input = [];
      for (const placeholder of ['Enter the first text', 'Enter the second text']) {
        const answer = await request({ type: 'pick', title, placeholder, options: { prompt: entry.model + ' · ' + entry.owner } }, token);
        if (!answer.ok || typeof answer.value !== 'string' || !answer.value.trim()) return;
        input.push(answer.value);
      }
      const result = await compute(entry, input, title, token);
      const [a, b] = result.map(row => unit(entry.legacy ? row : row.values));
      if (!a || !b) return notify('Cannot compare a zero-length embedding vector.');
      const similarity = a.reduce((sum, x, i) => sum + x * b[i], 0);
      notify('Cosine similarity ' + Math.max(-1, Math.min(1, similarity)).toFixed(4) + ' · ' + entry.model, 'info');
    } catch (error) {
      if (!isCancellationError(error)) notify('The selected provider could not compare these texts.');
    } finally {
      if (comparison === job) comparison = undefined;
      job.source.dispose();
    }
  }

  return {
    compare, contributions,
    services: {
      MainThreadEmbeddings: {
        $registerEmbeddingProvider: (handle, model, owner) => register(models, handle, model, owner),
        $unregisterEmbeddingProvider: handle => remove(models, handle),
        async $computeEmbeddings(model, input, requester, token) {
          if (!enabled(requester, 'embeddings')) throw new Error('Unknown embedding requester.');
          const entry = [...models.values()].find(item => item.model === model);
          if (!entry) throw new Error('No embeddings provider registered for this model.');
          return compute(entry, input, requester, token);
        },
      },
      MainThreadAiEmbeddingVector: {
        $registerAiEmbeddingVectorProvider: (model, handle, owner) => register(vectors, handle, model, owner),
        $unregisterAiEmbeddingVectorProvider: handle => remove(vectors, handle),
      },
    },
    cancelProgress(id) {
      if (!Number.isSafeInteger(id)) return false;
      for (const call of calls) {
        if (call.progress !== id) continue;
        call.source.cancel();
        return true;
      }
      return false;
    },
    shutdown() {
      stopped = true;
      comparison?.source.cancel();
      for (const call of calls) call.source.cancel();
      models.clear();
      vectors.clear();
    },
  };
}
