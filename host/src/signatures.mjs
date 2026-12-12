import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { SignatureHelpTriggerKind as Kind } from 'vs/editor/common/languages.js';

const clamp = (index, count) => Number.isInteger(index) ? Math.max(0, Math.min(index, count - 1)) : 0;
const text = (value, limit) => typeof value === 'string' ? value.slice(0, limit).toWellFormed() : '';
function docsOf({ documentation }, limit) {
  if (typeof documentation === 'string') return text(documentation, limit) || undefined;
  const value = text(documentation?.value, limit);
  return value ? { kind: 'markdown', value } : undefined;
}

// Numeric offsets are UTF-16 indices into the complete signature label. A bad
// span suppresses only the highlight, preserving the other parameter indices.
function parameterLabel(label, span) {
  if (typeof span === 'string') return text(span, 256);
  if (!Array.isArray(span) || span.length !== 2 || span[0] > span[1]) return '';
  return span.every(n => Number.isInteger(n) && n >= 0 && n <= label.length &&
    !/[\uDC00-\uDFFF]/.test(label[n])) ? span : '';
}

function display(result) {
  const signatures = result?.signatures.slice(0, 32).map(item => {
    const label = text(item.label, 2048);
    const parameters = item.parameters.slice(0, 48).map(p => ({
      label: parameterLabel(label, p.label), documentation: docsOf(p, 512),
    }));
    const activeParameter = item.activeParameter == null ? undefined : clamp(item.activeParameter, parameters.length);
    return { label, documentation: docsOf(item, 2048), parameters, activeParameter };
  }) ?? [];
  const activeSignature = clamp(result?.activeSignature, signatures.length);
  const activeParameter = clamp(result?.activeParameter, signatures[activeSignature]?.parameters.length ?? 0);
  return { signatures, activeSignature, activeParameter };
}

export function createSignatures({ ext, docs, active, activate, providers, send }) {
  const features = ext.ExtHostLanguageFeatures;
  const registry = new Map();
  const triggers = new Map();
  let pending, visible;

  // The native editor can avoid an RPC for ordinary keystrokes until a
  // hint is active. Selectors are still evaluated against the actual file.
  function publishTriggers() {
    const opening = new Set(), continuing = new Set();
    for (const { open, retrigger } of triggers.values()) {
      for (const ch of open) opening.add(ch);
      for (const ch of retrigger) continuing.add(ch);
    }
    const chars = set => [...set].filter(c => typeof c === 'string' && /^.$/u.test(c)).join('');
    send({ type: 'signatureTriggers', open: chars(opening), retrigger: chars(continuing) });
  }

  function release(result) {
    if (result) features.$releaseSignatureHelp(result.handle, result.value.id).catch(console.warn);
  }

  function cancel() {
    pending?.source.cancel();
    pending = undefined;
    release(visible);
    visible = undefined;
  }

  function fresh({ event, languageId, text }) {
    const doc = docs.get(event.path);
    const pos = doc?.activePosition ?? doc?.anchor;
    return doc && event.path === active() && doc.version === event.version &&
      doc.languageId === languageId && doc.text === text &&
      (pos?.line ?? 0) === event.position.line && (pos?.character ?? 0) === event.position.character;
  }

  // Keep the previous result across edits. Its cache id restores extension-
  // private state on the next retrigger, even when a newer query was cancelled.
  function invalidate() {
    if (visible && (visible.event.path !== active() || docs.get(active())?.languageId !== visible.languageId)) cancel();
    else if (pending && !fresh(pending)) pending.source.cancel();
  }

  async function query(doc, position, event, prior, state) {
    const token = state?.source.token ?? CancellationToken.None;
    await activate('onLanguage:' + doc.languageId);
    if (token.isCancellationRequested) return;
    let handles = providers(registry, doc);
    let triggerKind = Kind.Invoke;
    let triggerCharacter = event.triggerCharacter ?? undefined;
    if (event.automatic) {
      const matching = handles.filter(handle => {
        const t = triggers.get(handle);
        return triggerCharacter && (t.open.has(triggerCharacter) || (prior && t.retrigger.has(triggerCharacter)));
      });
      if (matching.length) {
        handles = matching;
        triggerKind = Kind.TriggerCharacter;
      } else {
        if (!prior || !handles.includes(prior.handle)) return;
        handles = [prior.handle];
        triggerKind = Kind.ContentChange;
        triggerCharacter = undefined;
      }
    }
    for (const handle of handles) {
      if (token.isCancellationRequested) return;
      if (!registry.has(handle)) continue;
      if (state) state.handle = handle;
      // Cache ids are scoped to one provider. Never forward an id to another.
      const previous = prior?.handle === handle ? prior.value : undefined;
      const activeSignatureHelp = previous && {
        ...previous, activeSignature: clamp(event.activeSignature ?? previous.activeSignature, previous.signatures.length),
      };
      const context = { triggerKind, triggerCharacter, isRetrigger: !!previous, activeSignatureHelp };
      try {
        const value = await features.$provideSignatureHelp(handle, URI.file(doc.path), position, context, token);
        if (value) return { handle, value };
      } catch (error) {
        if (!token.isCancellationRequested) console.warn(error);
      }
    }
  }

  function reply({ session, path, version }, value) {
    send({ type: 'signatures', session, path, version, ...display(value) });
  }

  async function request(event) {
    const doc = docs.get(event.path);
    if (!visible || visible.event.session !== event.previous ||
        visible.event.path !== event.path || visible.languageId !== doc?.languageId) cancel();
    else pending?.source.cancel();
    const source = new CancellationTokenSource();
    const state = pending = { event, source, languageId: doc?.languageId, text: doc?.text };
    let result;
    try {
      const { line, character } = event.position;
      const pos = { lineNumber: line + 1, column: character + 1 };
      if (fresh(state)) result = await query(doc, pos, event, visible, state);
    } catch (error) {
      if (!source.token.isCancellationRequested) console.warn(error);
    } finally {
      const cancelled = source.token.isCancellationRequested;
      source.dispose();
      if (pending === state) {
        pending = undefined;
        if (!cancelled) {
          release(visible);
          visible = undefined;
          if (result?.value.signatures.length && fresh(state)) {
            visible = { ...result, event, languageId: state.languageId };
            result = undefined;
          }
          reply(event, visible?.value);
        }
      }
      release(result);
    }
  }

  return {
    request, cancel, invalidate,
    dismiss({ session }) {
      if (session === pending?.event.session || session === visible?.event.session) cancel();
    },
    register(handle, selector, metadata) {
      registry.set(handle, selector);
      triggers.set(handle, {
        open: new Set(metadata?.triggerCharacters), retrigger: new Set(metadata?.retriggerCharacters),
      });
      publishTriggers();
    },
    unregister(handle) {
      if (pending?.handle === handle || visible?.handle === handle) {
        reply((pending ?? visible).event);
        cancel();
      }
      registry.delete(handle);
      if (triggers.delete(handle)) publishTriggers();
    },
    // vscode.executeSignatureHelpProvider uses 1-based internal positions and
    // consumes the full DTO independently of the native editor's hint session.
    async execute(resource, position, triggerCharacter) {
      const doc = docs.get(URI.revive(resource).fsPath);
      if (!doc) return;
      const result = await query(doc, position, { triggerCharacter });
      release(result);
      return result?.value;
    },
  };
}
