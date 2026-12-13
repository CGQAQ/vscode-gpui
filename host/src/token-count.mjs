import { raceCancellationError } from 'vs/base/common/async.js';
import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { CancellationError } from 'vs/base/common/errors.js';

// A count may outlive its requester, model registration or tool invocation.
// Notify the callback and stop waiting even when it ignores cancellation.
export async function countForLifetime(lifetime, token = CancellationToken.None, count) {
  if (!lifetime || lifetime.isCancellationRequested || token.isCancellationRequested) throw new CancellationError();
  const source = new CancellationTokenSource(lifetime);
  const cancel = token.onCancellationRequested(() => source.cancel());
  try {
    return await raceCancellationError(count(source.token), source.token);
  } finally {
    cancel.dispose();
    source.dispose();
  }
}
