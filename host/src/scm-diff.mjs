// Resource actions stay bound to their SCM provider. For the active editor
// also offer matching standalone providers contributed by extensions.
import { createDiffInformation } from './scm-diff-info.mjs';
import { resourceOf } from './texts.mjs';
import { basename } from 'node:path';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { extUriBiasedIgnorePathCase } from 'vs/base/common/resources.js';
import { URI } from 'vs/base/common/uri.js';
import { score } from 'vs/editor/common/languageSelector.js';

export function createScmDiff({ ext, docs, request, send, diff, providers, watchEditors, dispatch, places }) {
  const info = createDiffInformation({ ext, docs, diff, choices, watchEditors, dispatch, request, send, places });
  const standalone = new Map();
  let current;
  const notice = text => send({ type: 'message', level: 'info', text });
  const applies = (provider, uri) => !provider.root || extUriBiasedIgnorePathCase.isEqualOrParent(uri, provider.root);

  function invalidate() {
    if (current && !current.valid()) current.source.cancel();
  }

  function update(handle, p, features) {
    const primary = 'hasQuickDiffProvider' in features;
    const secondary = 'hasSecondaryQuickDiffProvider' in features;
    if (!primary && !secondary) return;
    const register = (enabled, label, method) => enabled ? {
      label: label || p.label, root: p.root,
      resolve: (uri, token) => ext.ExtHostSCM[method](handle, uri, token),
    } : undefined;
    if (primary) p.primary = register(features.hasQuickDiffProvider, features.quickDiffLabel, '$provideOriginalResource');
    if (secondary) p.secondary = register(features.hasSecondaryQuickDiffProvider, features.secondaryQuickDiffLabel,
      '$provideSecondaryOriginalResource');
    p.diffVersion++;
    info.schedule(true);
  }

  function choices(uri, languageId) {
    const matches = [];
    for (const p of providers.values()) {
      for (const key of ['primary', 'secondary']) {
        const provider = p[key];
        if (provider && applies(provider, uri)) matches.push({
          provider, primary: key === 'primary', valid: () => p[key] === provider && providers.get(p.handle) === p,
        });
      }
    }
    for (const [handle, provider] of standalone) {
      if (applies(provider, uri) && score(provider.selector, uri, languageId, true)) {
        matches.push({ provider, valid: () => standalone.get(handle) === provider });
      }
    }
    return matches.sort((a, b) => (b.provider.root?.path.length ?? 0) - (a.provider.root?.path.length ?? 0));
  }

  async function compare(uri, matches) {
    current?.source.cancel();
    if (!matches.length) return notice('No source control comparison is available for this file.');
    const source = new CancellationTokenSource();
    const pending = { source, valid: () => true };
    current = pending;
    try {
      let choice = matches[0];
      if (matches.length > 1) {
        const items = matches.map(({ provider }, handle) => ({ handle, label: provider.label,
          description: provider.root?.fsPath }));
        const selected = await request({ type: 'pick', title: 'Compare With', items }, source.token);
        if (!selected.ok || !matches[selected.value]) return;
        choice = matches[selected.value];
      }
      pending.valid = choice.valid;
      const valid = () => !source.token.isCancellationRequested && choice.valid();
      if (!valid()) return;
      const original = URI.revive(await choice.provider.resolve(uri, source.token));
      if (!valid()) return;
      if (!original) return notice('No original version is available for ' + basename(uri.path) + '.');
      await diff.show([original, uri, basename(uri.path) + ' (' + choice.provider.label + ')'], valid);
    } catch (error) {
      if (!source.token.isCancellationRequested) throw error;
    } finally {
      if (current === pending) current = undefined;
      source.dispose();
    }
  }

  async function active() {
    const doc = docs.activeDocument();
    if (!doc?.path && !doc?.uri) return notice('Open a file to compare it with source control.');
    const uri = doc.uri ?? resourceOf(doc.path);
    return compare(uri, choices(uri, doc.languageId));
  }

  function resource(p, item, { group, secondary, diffVersion }) {
    const key = secondary ? 'secondary' : 'primary';
    const provider = p[key];
    if (!provider || diffVersion !== p.diffVersion) return;
    return compare(item.uri, [{ provider, valid: () => providers.get(p.handle) === p && p[key] === provider
      && p.groups.get(group)?.items.includes(item) }]);
  }

  const service = {
    ...info.service,
    $registerQuickDiffProvider(handle, selector, id, label, root) {
      standalone.set(handle, { selector, label: label || id, root: URI.revive(root),
        resolve: (uri, token) => ext.ExtHostQuickDiff.$provideOriginalResource(handle, uri, token) });
      info.schedule(true);
    },
    $unregisterQuickDiffProvider(handle) { standalone.delete(handle); invalidate(); info.schedule(true); },
  };
  docs.formatting.modifiedLines = info.modifiedLines;
  return { update, invalidate, resource, active, service, info,
    shutdown() { current?.source.cancel(); info.shutdown(); } };
}
