import { URI } from 'vs/base/common/uri.js';
import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { Range } from 'vs/editor/common/core/range.js';
import { createRenameSuggestions } from './rename-suggestions.mjs';
import { createProviderCommands } from './provider-commands.mjs';
import { debugExpression } from './debug/hover.mjs';
import { createHierarchies } from './hierarchies.mjs';
import { createEditorProviders } from './editor-providers.mjs';

const none = CancellationToken.None;
const asPosition = p => ({ lineNumber: p.line + 1, column: p.character + 1 });
const asRange = r => ({
  start: { line: r.startLineNumber - 1, character: r.startColumn - 1 },
  end: { line: r.endLineNumber - 1, character: r.endColumn - 1 },
});
const providerCommands = new Map([
  ['editor.action.linkedEditing', 'linkedEditing'],
  ['_executeHoverProvider', 'hover'], ['_executeDefinitionProvider', 'definition'],
  ['_executeImplementationProvider', 'implementation'], ['_executeTypeDefinitionProvider', 'typeDefinition'],
  ['_executeDeclarationProvider', 'declaration'], ['_executeReferenceProvider', 'references'],
  ['_executePrepareRename', 'prepareRename'],
  ['_executeDocumentRenameProvider', 'renameSymbol'],
  ['_executeCodeActionProvider', 'codeAction'],
  ['_executeStructuralDiffProvider', 'structuralDiff'],
  ['_executeLinkProvider', 'documentLinks'],
  ['_executeSignatureHelpProvider', 'signature'],
  ['_executeCompletionItemProvider', 'completion'],
  ['_executeDocumentSymbolProvider', 'documentSymbols'],
  ['_executeFoldingRangeProvider', 'folding'],
  ['_executeSelectionRangeProvider', 'selectionRanges'],
  ['_executeInlayHintProvider', 'inlayHints'],
  ['_executeCodeLensProvider', 'codeLenses'],
  ['_executeDocumentHighlights', 'documentHighlights'],
  ['_executeWorkspaceSymbolProvider', 'workspaceSymbols'],
]);

export function createLanguage({
  ext, docs, activate, send, request, execute, open, virtual, applyEdits, providers, background,
  workspaceSymbols, formatting, active, configuration, edit, selections, sameSelections,
}) {
  const api = new Map(providerCommands);
  for (const name of ['Hover', 'Definition', 'Declaration', 'TypeDefinition', 'Implementation', 'Reference']) {
    const id = '_execute' + name + 'Provider';
    api.set(id + '_recursive', api.get(id));
  }
  // Some providers implement a family of commands that share registration.
  const hierarchies = createHierarchies({ ext, docs, activate, providers, active, open, send });
  const editorProviders = createEditorProviders({
    ext, docs, activate, providers, active, configuration, edit, request, send, inlayHints: background.inlayHints,
  });
  const families = { formatting, hierarchies, editorProviders, ...background };
  for (const [name, provider] of Object.entries(families)) {
    for (const id of provider.api ?? []) api.set(id, name);
  }
  const features = ext.ExtHostLanguageFeatures;
  const registries = {};
  const prepareRename = new Set();
  const resolveAction = new Set();
  const actionKinds = new Map();
  const register = name => {
    const registry = registries[name] = new Map();
    return (handle, selector) => { registry.set(handle, selector); };
  };
  const rename = register('renameSymbol');
  const renameSuggestions = createRenameSuggestions({
    features, providers, prepareRename, renameEdits, applyEdits, request, send,
  });
  const action = register('codeAction');
  const services = {
    ...hierarchies.services,
    ...editorProviders.services,
    $registerStructuralDiffProvider: register('structuralDiff'),
    $registerHoverProvider: register('hover'),
    $registerEvaluatableExpressionProvider: register('evaluatableExpression'),
    $registerDefinitionSupport: register('definition'),
    $registerDeclarationSupport: register('declaration'),
    $registerTypeDefinitionSupport: register('typeDefinition'),
    $registerImplementationSupport: register('implementation'),
    $registerReferenceSupport: register('references'),
    $registerNewSymbolNamesProvider: renameSuggestions.register,
    $registerRenameSupport(handle, selector, canPrepare) {
      rename(handle, selector);
      if (canPrepare) prepareRename.add(handle);
    },
    $registerCodeActionSupport(handle, selector, metadata, label, extension, canResolve) {
      action(handle, selector);
      actionKinds.set(handle, metadata?.providedKinds);
      if (canResolve) resolveAction.add(handle);
    },
  };
  function unregister(handle) {
    hierarchies.unregister(handle);
    editorProviders.unregister(handle);
    if (preview?.handles?.includes(handle)) preview.source.cancel();
    for (const registry of Object.values(registries)) registry.delete(handle);
    prepareRename.delete(handle);
    resolveAction.delete(handle);
    actionKinds.delete(handle);
  }

  async function query(feature, handles, uri, pos, token) {
    const results = await Promise.allSettled(handles.map(async handle => {
      switch (feature) {
        case 'hover': {
          const hover = await features.$provideHover(handle, uri, pos, undefined, token);
          if (hover) await features.$releaseHover(handle, hover.id);
          return hover;
        }
        case 'definition': return features.$provideDefinition(handle, uri, pos, token);
        case 'declaration': return features.$provideDeclaration(handle, uri, pos, token);
        case 'typeDefinition': return features.$provideTypeDefinition(handle, uri, pos, token);
        case 'implementation': return features.$provideImplementation(handle, uri, pos, token);
        case 'references': return features.$provideReferences(handle, uri, pos, { includeDeclaration: true }, token);
      }
    }));
    // One faulty extension must not suppress another extension's answers.
    return results.flatMap(result => {
      if (result.status === 'fulfilled') return result.value ?? [];
      if (!token.isCancellationRequested) console.warn(result.reason);
      return [];
    });
  }

  async function renameEdits(handles, uri, pos, name, token = none) {
    let reason;
    for (const handle of handles) {
      if (token.isCancellationRequested) return;
      const result = await features.$provideRenameEdits(handle, uri, pos, name, token);
      if (result?.edits) return result;
      reason ??= result?.rejectReason;
    }
    throw new Error(reason || 'Cannot rename this symbol.');
  }

  const actionProviders = { selectors: registries.codeAction, kinds: actionKinds, resolve: resolveAction };
  const apiQueries = createProviderCommands({
    features, docs, virtual, providers, registries, activate, open, configuration,
    query, renameEdits, prepareRename, actionProviders,
  });

  // The extension API wraps these internal commands and converts their results
  // back to typed objects including Location, Hover and CompletionList.
  async function runApi(id, args) {
    const feature = api.get(id);
    if (feature === 'hierarchies') return hierarchies.execute(id, ...args);
    if (feature === 'linkedEditing') return editorProviders.linkedEditing();
    if (feature === 'workspaceSymbols') return workspaceSymbols.execute(...args);
    const [resource] = args;
    const provider = families[feature];
    if (provider) {
      // Querying another file must not take focus from an active editor,
      // dismiss its popup or change its current selection.
      const uri = id === '_executeColorPresentationProvider' ? args[1]?.uri : resource;
      await open(uri, false, { background: !!active() });
      return provider.api ? provider.execute(id, ...args) : provider.execute(...args);
    }
    return apiQueries.execute(feature, args, id.endsWith('_recursive'));
  }

  async function codeActions(handles, uri, range, current, versions) {
    const lists = new Map();
    try {
      const groups = await Promise.all(handles.map(async handle => {
        try {
          const list = await features.$provideCodeActions(handle, uri, range, { trigger: 1 }, none);
          if (!list) return [];
          lists.set(handle, list.cacheId);
          return list.actions.map(action => ({ action, handle }));
        } catch (err) {
          console.warn(err);
          return [];
        }
      }));
      if (!current()) return;
      const actions = groups.flat().sort((a, b) => +!!b.action.isPreferred - +!!a.action.isPreferred);
      if (!actions.length) return send({ type: 'message', level: 'info', text: 'No code actions available.' });
      const items = actions.map(({ action }, handle) => ({
        handle, label: action.title, description: action.disabled || action.kind,
      }));
      const { ok, value } = await request({ type: 'pick', title: 'Quick Fix', placeholder: 'Select a code action', items });
      if (!ok || !current() || !actions[value]) return;
      const { action, handle } = actions[value];
      if (action.disabled) throw new Error(action.disabled);
      const resolved = !action.edit && action.cacheId && resolveAction.has(handle)
        ? await features.$resolveCodeAction(handle, action.cacheId, none) : {};
      if (!current()) return;
      const edit = resolved.edit ?? action.edit;
      const command = resolved.command ?? action.command;
      if (edit && !await applyEdits(edit.edits, versions)) throw new Error('Could not apply this code action. Check for changes or unsupported edits.');
      if (command) await execute(command.id, command.arguments);
    } finally {
      for (const [handle, id] of lists) await features.$releaseCodeActions(handle, id);
    }
  }

  let preview;
  function cancelLookup(id) {
    if (preview && (id == null || preview.id === id)) preview.source.cancel();
  }
  function invalidateLookup() {
    if (preview && !preview.current()) preview.source.cancel();
  }
  async function language({ feature, id, path, version, position, anchor = position, character, debugContext }, debug) {
    if (feature === 'formatOnType') return editorProviders.typed(path, version, position, character);
    const doc = docs.get(path);
    // Capture the selection before activation. An extension may take time to
    // start, and the same document version can outlive many caret positions.
    const autoInsert = feature === 'htmlAutoInsert';
    const before = (feature === 'renameSymbol' || autoInsert) && doc ? selections(doc) : undefined;
    const current = () => {
      const next = docs.get(path);
      return active() === path && next && doc && next.version === version &&
        next.model === doc.model && next.languageId === doc.languageId && next.text === doc.text &&
        (!before || sameSelections(before, selections(next)));
    };
    const reply = { type: 'lookup', id, feature, path, version };
    const lookup = !autoInsert && feature !== 'renameSymbol' && feature !== 'codeAction';
    const source = id != null ? new CancellationTokenSource() : undefined;
    if (source) {
      preview?.source.cancel();
      preview = { id, source, current };
    }
    const token = source?.token ?? none;
    try {
      if (!doc || !current()) return;
      await Promise.all([activate('onLanguage:' + doc.languageId), activate('onLanguage')]);
      if (!current() || token.isCancellationRequested) return;
      if (autoInsert) {
        if (process.env.CODE_GPUI_BUILTIN_HTML !== '1' || doc.languageId !== 'html' ||
            !['>', '/', '='].includes(character) || !position || before.length !== 1) return;
        const pos = asPosition(position);
        const s = before[0];
        if (s.positionLineNumber !== pos.lineNumber || s.positionColumn !== pos.column ||
            s.selectionStartLineNumber !== pos.lineNumber || s.selectionStartColumn !== pos.column) return;
        const result = await execute('_gpui.html.autoInsert', [path, version, position, character], current);
        if (!result || !current()) return;
        const after = { line: position.line, character: position.character + result.advance };
        const selection = { before: [position, position], after: [after, after] };
        return edit(path, version, [{ range: Range.fromPositions(pos), text: result.text }], { selection });
      }
      const handles = providers(registries[feature], doc);
      const uri = URI.file(path);
      const pos = asPosition(position);
      if (!lookup) {
        const versions = new Map([...docs].map(([path, d]) => [path, d.version]));
        if (feature === 'renameSymbol') return renameSuggestions.run(handles, uri, pos, current, versions, doc);
        return codeActions(handles, uri, Range.fromPositions(asPosition(anchor), pos), current, versions);
      }
      if (feature === 'hover' && source && debugContext) {
        const expressions = providers(registries.evaluatableExpression, doc);
        preview.handles = expressions;
        const value = await debug.hover(debugContext, path, token, hoverToken =>
          debugExpression(doc, pos, expressions, handle =>
            features.$provideEvaluatableExpression(handle, uri, pos, hoverToken)));
        if (!current() || token.isCancellationRequested) return;
        if (value) {
          reply.markdown = value.markdown;
          reply.range = asRange(value.range);
          reply.debugContext = debugContext;
          return;
        }
      }
      const results = await query(feature, handles, uri, pos, token);
      if (!current() || token.isCancellationRequested) return;
      if (feature === 'hover') {
        const link = background.documentLinks.hover(path, pos);
        reply.markdown = [link, ...results.flatMap(hover => hover.contents.map(c => c.value))].filter(Boolean).join('\n\n---\n\n');
      } else {
        const unique = new Map();
        for (const { uri, range, targetSelectionRange } of results) {
          if (uri.scheme !== 'file') continue;
          const targetUri = URI.revive(uri).toString();
          const selection = asRange(targetSelectionRange ?? range);
          unique.set(JSON.stringify([targetUri, selection]), {
            targetUri, targetRange: asRange(range), targetSelectionRange: selection,
          });
        }
        reply.links = [...unique.values()];
      }
    } finally {
      if (source === preview?.source) preview = undefined;
      source?.dispose();
      if (lookup && (id != null || current())) send(reply);
    }
  }
  return { services, unregister, hierarchies, renameSuggestions, language, cancelLookup, invalidateLookup, api, runApi, actionProviders, apiQueries };
}
