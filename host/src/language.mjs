import { extname } from 'node:path';
import { URI } from 'vs/base/common/uri.js';
import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { Range } from 'vs/editor/common/core/range.js';
import { Selection } from 'vs/editor/common/core/selection.js';
import { createRenameSuggestions } from './rename-suggestions.mjs';
import { createFoundNames } from './found-names.mjs';
import { createProviderCommands } from './provider-commands.mjs';
import { sortedPlaces, wordAt } from './locations.mjs';
import { debugExpression } from './debug/hover.mjs';
import { createHierarchies } from './hierarchies.mjs';
import { createEditorProviders } from './editor-providers.mjs';
import { createCodeActions } from './code-actions.mjs';
import { createHovers, definitionHover, hoverPart } from './hovers.mjs';
import { provider as snippetActions, withSnippetActions } from './snippet-actions.mjs';
import { isSide, resourceOf } from './texts.mjs';

const none = CancellationToken.None;
const asPosition = p => ({ lineNumber: p.line + 1, column: p.character + 1 });
const asRange = r => ({
  start: { line: r.startLineNumber - 1, character: r.startColumn - 1 },
  end: { line: r.endLineNumber - 1, character: r.endColumn - 1 },
});
const providerCommands = new Map([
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

// The names under which conditions ask for ways to get from one place to another.
const placeKeys = {
  definition: 'editorHasDefinitionProvider', declaration: 'editorHasDeclarationProvider',
  typeDefinition: 'editorHasTypeDefinitionProvider', implementation: 'editorHasImplementationProvider',
  references: 'editorHasReferenceProvider', renameSymbol: 'editorHasRenameProvider',
};

export function createLanguage({
  ext, docs, activate, send, request, execute, readDocument, applyEdits, providers, background,
  workspaceSymbols, formatting, active, configuration, edit, selections, sameSelections, lookup: words, fromDisk, snippetFiles, opens, readText, tokenKinds, offers, elsewhere: seenElsewhere,
}) {
  const api = new Map(providerCommands);
  for (const name of ['Hover', 'Definition', 'Declaration', 'TypeDefinition', 'Implementation', 'Reference']) {
    const id = '_execute' + name + 'Provider';
    api.set(id + '_recursive', api.get(id));
  }
  // Some providers implement a family of commands that share registration.
  const hierarchies = createHierarchies({ ext, docs, activate, providers, active, readDocument, send, changed: () => featuresChanged() });
  const editorProviders = createEditorProviders({
    ext, docs, activate, providers, active, configuration, edit, request, send, inlayHints: background.inlayHints, tokenKinds,
  });
  const families = { formatting, hierarchies, editorProviders, ...background };
  for (const [name, provider] of Object.entries(families)) {
    for (const id of provider.api ?? []) api.set(id, name);
  }
  const features = withSnippetActions(ext.ExtHostLanguageFeatures, { docs, snippetFiles, configuration });
  const registries = {};
  const prepareRename = new Set();
  const resolveAction = new Set();
  const actionKinds = new Map();
  const actionOwners = new Map();
  const actionLabels = new Map();
  const actionPages = new Map();
  const register = name => {
    const registry = registries[name] = new Map();
    return (handle, selector) => {
      registry.set(handle, selector);
      if (name === 'hover' || name === 'codeAction' || name in placeKeys) featuresChanged();
    };
  };
  const hovers = createHovers({ features, send });
  const rename = register('renameSymbol');
  const renameSuggestions = createRenameSuggestions({
    features, providers, prepareRename, renameEdits, applyEdits, request, send, configuration,
  });
  const foundNames = createFoundNames({ registry: registries.renameSymbol, providers, execute, applyEdits, renameEdits });
  const action = register('codeAction');
  const codeActions = createCodeActions({
    features, docs, registry: registries.codeAction, kinds: actionKinds, pages: actionPages, resolvable: resolveAction,
    activate, providers, send, request, execute, applyEdits, configuration,
  });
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
      actionPages.set(handle, metadata?.documentation);
      actionOwners.set(handle, extension?.value?.toLowerCase());
      actionLabels.set(handle, label);
      if (canResolve) resolveAction.add(handle);
    },
  };
  function unregister(handle) {
    hierarchies.unregister(handle);
    editorProviders.unregister(handle);
    hovers.unregister(handle);
    for (const preview of previews.values()) if (preview.handles?.includes(handle)) preview.source.cancel();
    for (const registry of Object.values(registries)) registry.delete(handle);
    prepareRename.delete(handle);
    resolveAction.delete(handle);
    actionKinds.delete(handle);
    actionPages.delete(handle);
    actionOwners.delete(handle);
    actionLabels.delete(handle);
  }

  // A name with one use leads there from its declaration, instead of asking
  // which of the two places is meant.
  async function references(handle, uri, pos, compact, token) {
    const all = await features.$provideReferences(handle, uri, pos, { includeDeclaration: true }, token);
    if (!compact || all?.length !== 2) return all;
    const uses = await features.$provideReferences(handle, uri, pos, { includeDeclaration: false }, token);
    return uses?.length === 1 ? uses : all;
  }

  async function query(feature, handles, uri, pos, token, compact) {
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
        case 'references': return references(handle, uri, pos, compact, token);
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

  const actionProviders = { selectors: registries.codeAction, kinds: actionKinds, owners: actionOwners, labels: actionLabels, resolve: resolveAction };
  const apiQueries = createProviderCommands({
    features, docs, providers, registries, activate, readDocument, configuration,
    query, renameEdits, prepareRename, actionProviders,
  });

  // The extension API wraps these internal commands and converts their results
  // back to typed objects including Location, Hover and CompletionList.
  async function runApi(id, args) {
    const feature = api.get(id);
    if (feature === 'hierarchies') return hierarchies.execute(id, ...args);
    if (feature === 'workspaceSymbols') return workspaceSymbols.execute(...args);
    const [resource] = args;
    const provider = families[feature];
    if (provider) {
      const uri = id === '_executeColorPresentationProvider' ? args[1]?.uri : resource;
      await readDocument(uri);
      return provider.api ? provider.execute(id, ...args) : provider.execute(...args);
    }
    return apiQueries.execute(feature, args, id.endsWith('_recursive'));
  }

  // What conditions of menus and key bindings can ask about the active editor.
  let supported, changes = 0;
  function publish() {
    const doc = docs.get(active());
    const key = doc && [changes, doc.path, doc.languageId].join();
    if (key === supported?.key) return;
    const previous = supported?.contexts ?? {};
    const actions = doc ? providers(registries.codeAction, doc) : [];
    const contexts = {
      editorHasHoverProvider: !!doc && providers(registries.hover, doc).length > 0,
      editorHasCodeActionsProvider: actions.length > 0,
      supportedCodeAction: actions.flatMap(handle => actionKinds.get(handle) ?? []).join(' '),
    };
    const places = Object.entries(placeKeys).map(([name, key]) => [key, !!doc && providers(registries[name], doc).length > 0]);
    const all = { ...contexts, ...Object.fromEntries(places), ...hierarchies.contexts(doc), ...offers.contexts(doc) };
    supported = { key, contexts: all };
    const changed = Object.keys(all).filter(name => all[name] !== (previous[name] ?? (name === 'supportedCodeAction' ? '' : false)));
    if (!changed.length) return;
    if (changed.some(name => name in contexts)) send({ type: 'editorFeatures', contexts });
    if (changed.some(name => !(name in contexts))) {
      send({ type: 'editorPlaces', names: Object.keys(all).filter(name => !(name in contexts) && all[name]) });
    }
    for (const name of changed) execute('setContext', [name, all[name]]).catch(console.warn);
  }
  function featuresChanged() {
    changes++;
    setTimeout(publish).unref();
  }
  offers.onChange(featuresChanged);
  const editorFeatures = { invalidate: publish, cancel() {}, unregister: featuresChanged };
  registries.codeAction.set(snippetActions.handle, snippetActions.selector);
  actionKinds.set(snippetActions.handle, snippetActions.kinds);

  async function definitionPart(doc, uri, pos, token) {
    const results = await query('definition', providers(registries.definition, doc), uri, pos, token);
    const word = words.word(doc.languageId, doc.text.split(/\r\n|\n|\r/)[pos.lineNumber - 1], pos.column);
    const range = word && new Range(pos.lineNumber, word.startColumn, pos.lineNumber, word.endColumn);
    return definitionHover(results, range, async target => {
      const open = docs.at(target);
      if (open) return { text: open.text, language: open.languageId };
      const { scheme, fsPath } = URI.revive(target);
      if (scheme !== 'file') return;
      const language = extname(fsPath) === extname(doc.path) ? doc.languageId : extname(fsPath).slice(1);
      return { text: (await fromDisk(fsPath)).text, language };
    }).catch(console.warn);
  }

  // The editor reads files itself. What else a view of several places shows
  // comes along with them.
  async function placeTexts(links) {
    const found = new Set(links.map(link => link.targetUri).filter(uri => !uri.startsWith('file:')));
    if (!found.size) return;
    const texts = await Promise.all([...found].slice(0, 50).map(async uri => {
      const text = docs.get(uri)?.text ?? await readText(URI.parse(uri, true)).catch(console.warn);
      return typeof text === 'string' && text.length < 1024 * 1024 ? [[uri, text]] : [];
    }));
    return Object.fromEntries(texts.flat());
  }

  // A hover does not end when Ctrl asks for the definition under the mouse.
  const previews = new Map();
  function cancelLookup(id) {
    for (const preview of previews.values()) if (id == null || preview.id === id) preview.source.cancel();
  }
  // Requests for places, which Escape stops.
  const asks = new Map();
  const stopLookup = ({ ask }) => asks.get(ask)?.cancel();
  function invalidateLookup() {
    for (const preview of previews.values()) if (!preview.current()) preview.source.cancel();
  }
  async function language(event, debug) {
    const { feature, id, ask, compact, path, version, position, anchor = position, character, debugContext, hint } = event;
    if (feature === 'formatOnType') return editorProviders.typed(path, version, position, character);
    // A hover can be in an editor that has no tab.
    const find = () => feature === 'hover' && seenElsewhere(path) || docs.get(path);
    const doc = find();
    // Capture the selection before activation. An extension may take time to
    // start, and the same document version can outlive many caret positions.
    const autoInsert = feature === 'htmlAutoInsert';
    const before = (feature === 'renameSymbol' || autoInsert) && doc ? selections(doc) : undefined;
    const current = () => {
      const next = find();
      // The mouse can be over an editor that is not the active one.
      return (active() === path || isSide(path) || feature === 'hover' && !debugContext) && next && doc && next.version === version &&
        next.model === doc.model && next.languageId === doc.languageId && next.text === doc.text &&
        (!before || sameSelections(before, selections(next)));
    };
    const reply = { type: 'lookup', id, ask, feature, path, version };
    const lookup = !autoInsert && feature !== 'renameSymbol' && feature !== 'codeAction' && feature !== 'watchExpression';
    const source = id != null || ask != null ? new CancellationTokenSource() : undefined;
    if (ask != null) asks.set(ask, source);
    if (id != null) {
      previews.get(feature)?.source.cancel();
      previews.set(feature, { id, source, current });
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
      const uri = feature === 'hover' && seenElsewhere(path)?.uri || resourceOf(path);
      const pos = asPosition(position);
      if (feature === 'watchExpression') {
        const found = await debugExpression(doc, pos, providers(registries.evaluatableExpression, doc), handle =>
          features.$provideEvaluatableExpression(handle, uri, pos, token));
        if (!current()) return;
        if (found) return debug.addWatch(found.expression);
        return send({ type: 'message', level: 'info', text: 'Place the cursor on a name or select the text to watch.' });
      }
      const handles = providers(registries[feature], doc);
      if (!lookup) {
        const versions = docs.versions();
        if (feature === 'renameSymbol') return renameSuggestions.run(handles, uri, pos, current, versions, doc);
        return codeActions.run(event, handles, uri, Selection.fromPositions(asPosition(anchor), pos), doc, current, versions);
      }
      if (feature === 'hover' && hint) {
        const parts = await background.inlayHints.hovers(hint);
        if (current() && !token.isCancellationRequested) reply.hovers = parts;
        return;
      }
      if (feature === 'hover' && source && debugContext) {
        const expressions = providers(registries.evaluatableExpression, doc);
        previews.get(feature).handles = expressions;
        const value = await debug.hover(debugContext, path, token, hoverToken =>
          debugExpression(doc, pos, expressions, handle =>
            features.$provideEvaluatableExpression(handle, uri, pos, hoverToken)));
        if (!current() || token.isCancellationRequested) return;
        if (value) {
          reply.markdown = value.markdown;
          reply.hovers = [hoverPart([{ value: value.markdown }], value.range, { value: value.value })];
          reply.debugContext = debugContext;
          return;
        }
      }
      if (feature === 'hover') {
        const link = background.documentLinks.hover(path, pos);
        const first = link ? [hoverPart([{ value: link.text }], link.range)] : [];
        const partial = parts => { if (current()) send({ type: 'hoverParts', id, hovers: [...first, ...parts] }); };
        const [definition, parts] = await Promise.all([
          event.definition && definitionPart(doc, uri, pos, token),
          hovers.provide(id, handles, uri, pos, token, partial),
        ]);
        if (!current() || token.isCancellationRequested) return hovers.release({ id });
        if (definition) first.push(definition);
        reply.hovers = [...first, ...parts];
        reply.markdown = reply.hovers.flatMap(hover => hover.contents.map(text => text.value)).join('\n\n---\n\n');
      } else {
        const results = await query(feature, handles, uri, pos, token, compact);
        if (!current() || token.isCancellationRequested) return;
        Object.assign(reply, sortedPlaces(results, opens), { word: wordAt(doc.text, pos) });
        const texts = await placeTexts(reply.links);
        if (!current() || token.isCancellationRequested) return;
        if (texts) reply.texts = texts;
      }
    } finally {
      if (source && source === previews.get(feature)?.source) previews.delete(feature);
      asks.delete(ask);
      if (lookup && (id != null || current() && !token.isCancellationRequested)) send(reply);
      source?.dispose();
    }
  }
  const { linkedEditing, cellValues } = editorProviders;
  return {
    services, unregister, hierarchies, renameSuggestions, linkedEditing, cellValues, language, cancelLookup, stopLookup, invalidateLookup, api, runApi,
    actionProviders, apiQueries, hovers, codeActions, editorFeatures, placeTexts, foundNames,
  };
}
