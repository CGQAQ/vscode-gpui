import { raceCancellationError } from 'vs/base/common/async.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { CancellationError, isCancellationError } from 'vs/base/common/errors.js';
import { localProgressId } from './ui-native.mjs';
import { COMMAND, SETTING, RANKED, EMBEDDED, CANCELED, queryText, requestedTypes } from './related-data.mjs';
import { say } from './words.mjs';

export const searchRelated = 'workbench.action.searchSettingsAndCommandsWithProvider';
const title = 'Search Settings and Commands with Extension';
const limit = 5;
const label = entry => entry.type === COMMAND ? 'Related commands' : entry.type === SETTING ? 'Related settings' : 'Settings search';
const live = entry => entry.registry.get(entry.handle) === entry;

export function createRelated({ extensions, ext, activate, request, ui, send }) {
  const owners = new Map(extensions.map(e => [e.identifier.value, e.enabledApiProposals ?? []]));
  const enabled = (owner, proposal) => owners.get(owner)?.includes(proposal) && /^[\w.-]+$/.test(owner);
  const available = [...owners.keys()].some(id => enabled(id, 'aiRelatedInformation') || enabled(id, 'aiSettingsSearch'));
  const related = new Map(), searches = new Map(), calls = new Set();
  const progress = ui.services.MainThreadProgress;
  let current, stopped = false;

  function register(registry, handle, owner, type) {
    if (stopped || registry.has(handle) || !enabled(owner, registry === related ? 'aiRelatedInformation' : 'aiSettingsSearch')) return;
    if (registry === related && type !== COMMAND && type !== SETTING) return;
    registry.set(handle, { registry, handle, owner, type });
  }

  function remove(registry, handle) {
    const entry = registry.get(handle);
    if (!entry) return;
    registry.delete(handle);
    for (const call of calls) if (call.entries.includes(entry)) call.source.cancel();
    if (current?.entry === entry) current.source.cancel();
  }

  async function approve(call, requester) {
    const { token } = call.source;
    const recipients = new Map();
    for (const entry of call.entries) {
      if (!recipients.has(entry.owner)) recipients.set(entry.owner, new Set());
      recipients.get(entry.owner).add(label(entry));
    }
    // Group by extension, and complete all consent checks before any provider
    // receives the query. Approval applies only to this registration snapshot.
    for (const [owner, kinds] of recipients) {
      const detail = ['Requested by ' + requester, 'Provider ' + owner, [...kinds].join(', '),
        'This extension may send the search text to an external service.',
        'Search text (' + call.query.length + ' characters)'].join('\n');
      const ask = (text, buttons) => raceCancellationError(
        ui.modalMessage('warn', 'Share this search with the extension?', text, buttons, token), token);
      const buttons = [{ handle: 0, title: say('Cancel'), isCloseAffordance: true }, { handle: 1, title: say('Allow Once') }];
      let answer = await ask(detail, [...buttons, { handle: 2, title: 'Preview Text' }]);
      if (answer === 2 && !token.isCancellationRequested) {
        const text = JSON.stringify(call.query).replace(/[\p{Cf}\p{Zl}\p{Zp}]/gu, c =>
          '\\u{' + c.codePointAt(0).toString(16) + '}');
        answer = await ask(detail + '\n\n' + text, buttons);
      }
      if (answer !== 1 || token.isCancellationRequested) throw new CancellationError();
    }
  }

  async function run(entries, query, requester, parent) {
    if (stopped || parent?.isCancellationRequested) throw new CancellationError();
    if (!entries.length) throw new Error('No related information providers registered for the given types');
    if (calls.size >= 8) throw new Error('Too many pending extension searches.');
    const call = { entries, query: queryText(query), source: new CancellationTokenSource(parent), batches: new Map() };
    const { token } = call.source;
    calls.add(call);
    let timer, timedOut = false;
    try {
      await approve(call, requester);
      if (token.isCancellationRequested || !entries.every(live)) throw new CancellationError();
      call.progress = localProgressId();
      progress.$startProgress(call.progress, { title: 'Searching settings and commands', cancellable: true });
      timer = setTimeout(() => { timedOut = true; call.source.cancel(); }, 10_000);
      const first = entries[0];
      if (first.registry === searches) {
        await raceCancellationError(ext.ExtHostAiSettingsSearch.$startSearch(
          first.handle, query, { limit, embeddingsOnly: false }, call.progress, token), token);
        if (token.isCancellationRequested || !live(first)) throw new CancellationError();
        // Prefer ranked results without losing unique embedded matches.
        const keys = new Set([...(call.batches.get(RANKED) ?? []), ...(call.batches.get(EMBEDDED) ?? [])]);
        return [...keys].slice(0, limit).map(setting => ({ type: SETTING, setting }));
      }
      const responses = await raceCancellationError(Promise.allSettled(entries.map(entry =>
        ext.ExtHostAiRelatedInformation.$provideAiRelatedInformation(entry.handle, query, token))), token);
      if (token.isCancellationRequested || !entries.every(live)) throw new CancellationError();
      return responses.flatMap((response, i) => response.status === 'fulfilled'
        ? response.value.filter(item => item.type === entries[i].type) : []);
    } catch (error) {
      if (timedOut) return [];
      if (token.isCancellationRequested || isCancellationError(error)) throw new CancellationError();
      throw new Error('The extension search failed.');
    } finally {
      clearTimeout(timer);
      if (call.progress !== undefined) progress.$progressEnd(call.progress);
      calls.delete(call);
      call.source.dispose();
    }
  }

  // Ignore command arguments and never return text or matches to the caller.
  // A choice opens a native filter. It never executes a suggested command.
  async function search() {
    current?.source.cancel();
    const job = current = { source: new CancellationTokenSource() };
    const { token } = job.source;
    const pick = options => request({ type: 'pick', title, ...options }, token);
    const notify = text => { if (!token.isCancellationRequested) send({ type: 'message', level: 'info', text }); };
    try {
      await raceCancellationError(activate('onCommand:' + searchRelated), token);
      const providers = [...searches.values(), ...related.values()];
      if (!providers.length) return notify('No settings or command search providers are registered.');
      const chosen = await pick({ placeholder: 'Choose one provider', options: { matchDescription: true },
        items: providers.map((entry, handle) => ({ handle, label: entry.owner, description: label(entry) })) });
      const entry = job.entry = chosen.ok && Number.isSafeInteger(chosen.value) && providers[chosen.value];
      if (!entry || !live(entry) || token.isCancellationRequested) return;
      const input = await pick({ placeholder: entry.type === COMMAND ? 'Describe a command' : 'Describe a setting',
        options: { prompt: entry.owner } });
      if (!input.ok || token.isCancellationRequested) return;
      let query;
      try { query = queryText(input.value); } catch (error) { return notify(error.message); }
      const items = await run([entry], query, title, token);
      if (!live(entry) || token.isCancellationRequested) return;
      const keys = [...new Set(items.sort((a, b) => (b.weight ?? 0) - (a.weight ?? 0)).map(r => r.setting ?? r.command))];
      if (!keys.length) return notify('No matching settings or commands.');
      const setting = entry.type !== COMMAND;
      const selected = await pick({ placeholder: setting ? 'Show in Settings' : 'Show in Command Palette',
        items: keys.map((key, handle) => ({ handle, label: key, description: entry.owner })) });
      const key = selected.ok && Number.isSafeInteger(selected.value) && keys[selected.value];
      if (key && live(entry) && !token.isCancellationRequested) send({ type: 'revealRelated', setting, key });
    } catch (error) {
      if (!isCancellationError(error)) notify('The extension could not complete the search.');
    } finally {
      if (current === job) current = undefined;
      job.source.dispose();
    }
  }

  return {
    contributions: available ? [{ id: searchRelated, title: title + '...' }] : [], search,
    services: {
      MainThreadAiRelatedInformation: {
        $registerAiRelatedInformationProvider: (handle, type, owner) => register(related, handle, owner, type),
        $unregisterAiRelatedInformationProvider: handle => remove(related, handle),
        $getAiRelatedInformation(query, types, requester, token) {
          if (!enabled(requester, 'aiRelatedInformation')) throw new Error('Unknown related information requester.');
          const entries = requestedTypes(types).flatMap(type => [...related.values()].filter(entry => entry.type === type));
          return run(entries, query, requester, token);
        },
      },
      MainThreadAiSettingsSearch: {
        $registerAiSettingsSearchProvider: (handle, owner) => register(searches, handle, owner),
        $unregisterAiSettingsSearchProvider: handle => remove(searches, handle),
        $handleSearchResult(handle, result, requestId) {
          const call = [...calls].find(candidate => candidate.progress === requestId);
          if (!call || !Number.isSafeInteger(requestId) || call.source.token.isCancellationRequested ||
              call.entries[0] !== searches.get(handle) || result.query !== call.query) return;
          if (result.kind === CANCELED) return call.source.cancel();
          const previous = call.batches.get(result.kind) ?? [];
          call.batches.set(result.kind, [...new Set([...previous, ...result.settings])].slice(0, limit));
        },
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
      current?.source.cancel();
      for (const call of calls) call.source.cancel();
      searches.clear();
      related.clear();
    },
  };
}
