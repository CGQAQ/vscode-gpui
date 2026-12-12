import { Worker } from 'node:worker_threads';
import { Limiter } from 'vs/base/common/async.js';
import { Event } from 'vs/base/common/event.js';
import { PositionOffsetTransformer } from 'vs/editor/common/core/text/positionToOffset.js';
import { StructuralDiffs } from 'vs/editor/contrib/structuralDiff/common/structuralDiff.js';

const workers = new Limiter(2);

async function compare(original, modified, options, token) {
  if (token.isCancellationRequested) return;
  const worker = new Worker(STRUCTURAL_DIFF_WORKER, { eval: true, workerData: { original, modified, options } });
  const cancellation = token.onCancellationRequested(() => worker.terminate());
  try {
    return await new Promise((resolve, reject) => {
      worker.once('message', resolve);
      worker.once('error', reject);
      worker.once('exit', () => resolve(undefined));
    });
  } finally {
    cancellation.dispose();
    await worker.terminate();
  }
}

// StructuralDiffs validates both the provider's tree and its coverage of
// every change. The calling query's token tracks both model lifetimes.
function model(doc) {
  const text = doc.text.replace(/\r\n?/g, '\n');
  const positions = new PositionOffsetTransformer(text);
  return {
    uri: doc.uri, text, isDisposed: () => false, getVersionId: () => doc.version,
    getFullModelRange: () => positions.textLength.toRange(),
    getPositionAt: offset => positions.getPosition(offset),
    getOffsetAt: pos => positions.getOffset(pos),
    onWillDispose: Event.None, onDidChangeContent: Event.None, onDidChangeLanguage: Event.None,
  };
}

export function structuralDiff(features, handles, before, after, configuration, token) {
  if (!handles.length) return;
  const original = model(before), modified = model(after);
  const { defaults, userLocal, workspace } = configuration;
  const settings = defaults.merge(userLocal, workspace).override(after.languageId);
  return StructuralDiffs.compute({
    computeDiff: (_a, _b, options) => workers.queue(() => compare(original.text, modified.text, options, token)),
  }, {
    getValue: (_uri, key) => settings.getValue(key),
  }, {
    ordered: () => handles.map(handle => ({
      provideStructuralDiff: (_a, _b, context, cancellation) => features.$provideStructuralDiff(
        handle, before.uri, before.version, after.uri, after.version, context, cancellation),
    })),
  }, original, modified, token);
}
