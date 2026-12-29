// The synchronous extension API and the native message service live in
// the same host. Keep grants here for this host only, never as credentials.
import { Emitter, Event } from 'vs/base/common/event.js';
import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { raceCancellationError } from 'vs/base/common/async.js';
import { CancellationError } from 'vs/base/common/errors.js';
import { countForLifetime } from './token-count.mjs';
import { say } from './words.mjs';

const changed = new Emitter();
const models = new Map();
// Another extension host has its own copy of the models and asks its user itself.
let told = {};
const share = listener => { told = listener; };

/** What the user decided in another host. */
function decide(caller, id, allowed) {
  models.get(id)?.decisions.set(caller, allowed);
}

function check(from, id) {
  const model = models.get(id);
  if (!model) return undefined;
  const caller = from.value.toLowerCase();
  if (!model.auth || caller === model.owner) return true;
  return model.decisions.get(caller);
}

function information(from, providersChanged) {
  const caller = from.value.toLowerCase();
  return {
    onDidChange: Event.any(providersChanged, Event.signal(Event.filter(changed.event,
      affected => !affected || affected === caller))),
    canSendRequest: chat => check(from, chat.vendor + '/' + chat.id),
  };
}

function update(entry, next, messages) {
  let reset = false;
  for (const id of entry.models.keys()) {
    const model = models.get(id);
    const replacement = next.get(id);
    if (replacement && !!model.auth === !!replacement.auth
      && model.auth?.accountLabel === replacement.auth?.accountLabel
      && model.version === replacement.version) continue;
    models.delete(id);
    model.source.dispose(true);
    if (replacement) reset = true;
  }
  for (const [id, metadata] of next) {
    if (models.has(id)) continue;
    models.set(id, {
      owner: metadata.extension.value.toLowerCase(), auth: metadata.auth, version: metadata.version,
      decisions: new Map(), pending: new Map(), source: new CancellationTokenSource(), messages,
    });
  }
  told.changed?.(entry.vendor, [...next].map(([id, { extension, auth, version }]) => [id, { extension: { value: extension.value },
    auth: auth && { accountLabel: auth.accountLabel }, version }]));
  if (reset) changed.fire(undefined);
}

function confirm(model, caller, id, justification) {
  const detail = [
    'Requesting extension: ' + caller, 'Provider: ' + model.owner, 'Model: ' + id,
    model.auth.accountLabel && 'Account: ' + model.auth.accountLabel,
    'This applies to requests and token counts until the extension host restarts.',
    justification && 'Reason supplied by ' + caller + ':\n' + justification,
  ].filter(Boolean).join('\n\n');
  return model.messages.$showMessage(2, 'Allow ' + caller + ' to use this language model?', { modal: true, detail }, [
    { handle: 0, title: say('Cancel'), isCloseAffordance: true },
    { handle: 1, title: 'Deny for Session' },
    { handle: 2, title: 'Allow for Session' },
  ]);
}

async function request(from, id, justification, token = CancellationToken.None) {
  if (token.isCancellationRequested) throw new CancellationError();
  const decision = check(from, id);
  if (decision !== undefined) return decision;
  const model = models.get(id);
  if (!model) return false;
  const caller = from.value.toLowerCase();
  let prompt = model.pending.get(caller);
  if (!prompt) {
    const result = raceCancellationError(confirm(model, caller, id, justification), model.source.token);
    prompt = { result, waiters: 0 };
    model.pending.set(caller, prompt);
  }
  // A cancelled caller cannot grant access. Other callers of the same
  // extension may still be waiting for this prompt's answer.
  prompt.waiters++;
  try {
    const choice = await raceCancellationError(prompt.result, token);
    if (token.isCancellationRequested || model !== models.get(id)) throw new CancellationError();
    if (choice !== 1 && choice !== 2) return false;
    const allowed = choice === 2;
    if (model.decisions.get(caller) !== allowed) {
      model.decisions.set(caller, allowed);
      told.decided?.(caller, id, allowed);
      changed.fire(caller);
    }
    return allowed;
  } finally {
    if (--prompt.waiters === 0) model.pending.delete(caller);
  }
}

function countTokens(id, token, count) {
  return countForLifetime(models.get(id)?.source.token, token, count);
}

export const modelAccess = { update, information, request, check, countTokens, share, decide };
