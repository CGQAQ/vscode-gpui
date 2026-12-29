import { CancellationToken } from 'vs/base/common/cancellation.js';
import { HierarchicalKind } from 'vs/base/common/hierarchicalKind.js';
import { Selection } from 'vs/editor/common/core/selection.js';
import {
  CodeActionAutoApply, CodeActionCommandArgs, CodeActionKind, filtersAction, mayIncludeActionsOfKind,
} from 'vs/editor/contrib/codeAction/common/types.js';
import { editorQueries } from './editor-queries.mjs';
import { documentSettings } from './settings.mjs';
import { resourceOf } from './texts.mjs';
import { say } from './words.mjs';

const none = CancellationToken.None;
const Invoke = 1, Auto = 2;
const { IfSingle, Never } = CodeActionAutoApply;

const groups = [
  [CodeActionKind.QuickFix, say('Quick Fix')],
  [CodeActionKind.RefactorExtract, say('Extract'), 'wrench'],
  [CodeActionKind.RefactorInline, say('Inline'), 'wrench'],
  [CodeActionKind.RefactorRewrite, say('Rewrite'), 'wrench'],
  [CodeActionKind.RefactorMove, say('Move'), 'wrench'],
  [CodeActionKind.SurroundWith, say('Surround With'), 'surround-with'],
  [CodeActionKind.Source, say('Source Action'), 'symbol-file'],
  [HierarchicalKind.Empty, say('More Actions...')],
];
// Actions that may show their changes first, even if they come without any.
const previewed = [
  CodeActionKind.RefactorExtract, CodeActionKind.RefactorInline, CodeActionKind.RefactorRewrite,
  CodeActionKind.RefactorMove, CodeActionKind.Source,
];

// "No refactorings available", or "No preferred refactorings for 'kind' available".
function nothing(name, args, kind) {
  const preferred = args.preferred ? 'preferred ' : '';
  return `No ${preferred}${name}${kind === undefined ? '' : ` for '${kind}'`} available`;
}

/** What a command looks for, and what it does with the answer. */
function plan(id, input) {
  const parse = (kind, apply) => CodeActionCommandArgs.fromUser(input, { kind, apply });
  const named = typeof input?.kind === 'string' ? input.kind : undefined;
  switch (id) {
    case 'editor.action.codeAction': {
      const args = parse(HierarchicalKind.Empty, IfSingle);
      return {
        title: 'Code Actions', apply: args.apply, none: nothing('code actions', args, named),
        filter: { include: args.kind, includeSourceActions: true, onlyIncludePreferredActions: args.preferred },
      };
    }
    case 'editor.action.refactor': {
      const args = parse(CodeActionKind.Refactor, Never);
      const include = CodeActionKind.Refactor.contains(args.kind) ? args.kind : HierarchicalKind.None;
      return {
        title: say('Refactor'), apply: args.apply, none: nothing('refactorings', args, named),
        filter: { include, onlyIncludePreferredActions: args.preferred },
      };
    }
    case 'editor.action.sourceAction': {
      const args = parse(CodeActionKind.Source, Never);
      const include = CodeActionKind.Source.contains(args.kind) ? args.kind : HierarchicalKind.None;
      return {
        title: say('Source Action'), apply: args.apply, none: nothing('source actions', args, named),
        filter: { include, includeSourceActions: true, onlyIncludePreferredActions: args.preferred },
      };
    }
    case 'editor.action.organizeImports': return {
      title: say('Organize Imports'), apply: IfSingle, none: say('No organize imports action available'),
      filter: { include: CodeActionKind.SourceOrganizeImports, includeSourceActions: true },
    };
    case 'editor.action.fixAll': return {
      title: say('Fix All'), apply: IfSingle, none: say('No fix all action available'),
      filter: { include: CodeActionKind.SourceFixAll, includeSourceActions: true },
    };
    case 'editor.action.autoFix': return {
      title: 'Auto Fix', apply: IfSingle, none: say('No auto fixes available'),
      filter: { include: CodeActionKind.QuickFix, onlyIncludePreferredActions: true },
    };
    // The fixes of a problem that a hover shows.
    case 'hover': return {
      title: say('Quick Fix'), none: say('No quick fixes available'), filter: { include: CodeActionKind.QuickFix },
    };
    default: return { title: say('Quick Fix'), none: say('No code actions available'), filter: {}, nearby: true };
  }
}

const isFix = ({ action }) => !!action.kind && CodeActionKind.QuickFix.contains(new HierarchicalKind(action.kind));
const byTitle = (item, index, all) => all.findIndex(other => other.action.title === item.action.title) === index;

function compare({ action: a }, { action: b }) {
  const weigh = action => (action.isAI ? 4 : 0) + (action.diagnostics?.length ? 0 : 2) + (action.isPreferred ? 0 : 1);
  return weigh(a) - weigh(b);
}

function headings(items) {
  const lists = groups.map(() => []);
  for (const item of items) {
    const kind = item.action.kind ? new HierarchicalKind(item.action.kind) : HierarchicalKind.None;
    lists[groups.findIndex(([group]) => group.contains(kind))]?.push(item);
  }
  const used = groups.filter((_, index) => lists[index].length);
  return {
    groups: used.map(([, title, icon]) => ({ title, icon })),
    rows: lists.filter(list => list.length).flatMap((list, group) => list.map(item => ({ ...item, group }))),
  };
}

const span = range => [
  { line: range.startLineNumber - 1, character: range.startColumn - 1 },
  { line: range.endLineNumber - 1, character: range.endColumn - 1 },
];

/** What the list shows of an action. */
function row({ action, group }) {
  const { diagnostics = [], ranges = [] } = action;
  const kind = action.kind && new HierarchicalKind(action.kind);
  const label = action.title.replace(/\r\n|\r|\n/g, ' ');
  return {
    group,
    // Without groups a reason takes the place of the title.
    label: group === undefined && action.disabled || label,
    kind: action.kind, preferred: !!action.isPreferred, disabled: action.disabled,
    icon: action.isAI && group !== undefined ? 'sparkle' : undefined,
    preview: !!action.edit?.edits.length || !!kind && group !== undefined && previewed.some(other => other.contains(kind)),
    // A fix for several problems shows all of them.
    marks: (ranges.length && diagnostics.length < 2 ? ranges : diagnostics).map(span),
    problem: diagnostics.length ? span(diagnostics[0])[0] : undefined,
  };
}

/** The page of a provider about the wanted kind, or else about one of its actions. */
function documentation(pages, actions, only) {
  const all = (pages ?? []).map(({ kind, command }) => ({ kind: new HierarchicalKind(kind), command }));
  const about = only ? all.filter(({ kind }) => kind.contains(only)) : [];
  if (about.length) return about.reduce((best, page) => best.kind.contains(page.kind) ? page : best).command;
  for (const { kind } of actions) {
    const page = kind && all.find(page => page.kind.contains(new HierarchicalKind(kind)));
    if (page) return page.command;
  }
}

export function createCodeActions({
  features, docs, registry, kinds, pages, resolvable, activate, providers, send, request, execute, applyEdits, configuration,
}) {
  const queries = { lightbulb: editorQueries(docs, send), hover: editorQueries(docs, send) };

  async function collect(handles, uri, range, trigger, filter, token) {
    const lists = new Map(), help = new Map();
    handles = handles.filter(handle => !kinds.get(handle)
      || kinds.get(handle).some(kind => mayIncludeActionsOfKind(filter, new HierarchicalKind(kind))));
    const found = await Promise.all(handles.map(async handle => {
      try {
        const list = await features.$provideCodeActions(handle, uri, range, { only: filter.include?.value, trigger }, token);
        if (!list) return [];
        lists.set(handle, list.cacheId);
        const actions = list.actions.filter(action => filtersAction(filter, action));
        const page = documentation(pages.get(handle), actions, filter.include);
        if (page) help.set(handle, page);
        return actions.map(action => ({ action, handle }));
      } catch (error) {
        if (!token.isCancellationRequested) console.warn(error);
        return [];
      }
    }));
    const items = found.flat().sort(compare);
    return {
      items, valid: items.filter(({ action }) => !action.disabled),
      help: handles.flatMap(handle => help.get(handle) ?? []),
      release() { for (const [handle, id] of lists) features.$releaseCodeActions(handle, id).catch(console.warn); },
    };
  }

  function setting(doc, key) {
    return documentSettings(configuration, doc).getValue('editor.codeActionWidget.' + key) !== false;
  }

  /** Fixes of problems elsewhere on the line, if there is none at the cursor. */
  async function searchLine(handles, uri, range, filter, nearby, results) {
    const [here] = results;
    if (here.valid.some(item => isFix(item) && !item.action.isAI)) return here;
    let distance = Infinity;
    const [items, valid] = [[...here.items], [...here.valid]];
    for (const { line, character } of nearby) {
      const at = new Selection(line + 1, character + 1, line + 1, character + 1);
      const more = await collect(handles, uri, at, Invoke, { ...filter, include: filter.include ?? CodeActionKind.QuickFix }, none);
      results.push(more);
      const away = Math.abs(range.positionColumn - character - 1);
      if (more.valid.length) {
        if (!here.items.length) items.push(...more.items);
        if (away < distance) valid.unshift(...more.valid);
        else valid.push(...more.valid);
      }
      distance = away;
    }
    return { items, valid: valid.filter(byTitle), help: here.help };
  }

  async function apply({ action, handle }, current, versions, preview) {
    send({ type: 'signal', name: 'codeActionTriggered' });
    const resolved = !action.edit && action.cacheId && resolvable.has(handle)
      ? await features.$resolveCodeAction(handle, action.cacheId, none) : {};
    if (!current()) return;
    const edit = resolved.edit ?? action.edit;
    const command = resolved.command ?? action.command;
    const applied = !edit?.edits.length || await applyEdits(edit.edits, versions, undefined, { preview, refactoring: true, title: action.title });
    if (applied === null) return;
    if (!applied) throw new Error('Could not apply this code action. Check for changes or unsupported edits.');
    if (command) await execute(command.id, command.arguments);
    send({ type: 'signal', name: 'codeActionApplied' });
  }

  return {
    /** Asks for actions, and applies one or lets the user choose. */
    async run({ command, args, nearby = [] }, handles, uri, range, doc, current, versions) {
      const { title, apply: auto, filter, none: message, nearby: looks } = plan(command, args);
      const results = [await collect(handles, uri, range, Invoke, filter, none)];
      try {
        if (!current()) return;
        const { items, valid, help } = nearby.length && (looks || filter.include?.contains(CodeActionKind.QuickFix))
          && setting(doc, 'includeNearbyQuickFixes')
          ? await searchLine(handles, uri, range, filter, nearby, results) : results[0];
        if (!current()) return;
        const inform = text => send({ type: 'message', level: 'info', text });
        const kind = filter.include;
        const single = auto === IfSingle;
        if (kind) {
          if (valid.length && (auto === CodeActionAutoApply.First || single && valid.length === 1)) {
            return await apply(valid[0], current, versions);
          }
          const refused = auto === CodeActionAutoApply.First && !valid.length || single && items.length === 1;
          const reason = refused && items.find(({ action }) => action.disabled)?.action.disabled;
          if (reason) return inform(reason);
        }
        // Without a wanted kind nobody asks why something can't run.
        const shown = kind ? items : valid;
        if (!shown.length) return inform(message);
        const { rows, groups } = setting(doc, 'showHeaders') ? headings(shown) : { rows: shown, groups: [] };
        const pages = args?.lightbulb ? [] : help;
        const { ok, value } = await request({
          type: 'codeActionList', path: doc.path, title, groups, items: rows.map(row),
          documentation: pages.map(({ title, tooltip }) => ({ title, tooltip })),
        });
        if (!ok) return;
        const page = pages[value?.documentation];
        if (page) return await execute(page.id, page.arguments);
        const chosen = rows[value?.index];
        if (!current() || !chosen) return;
        if (chosen.action.disabled) throw new Error(chosen.action.disabled);
        await apply(chosen, current, versions, !!value.preview);
      } finally {
        for (const { release } of results) release();
      }
    },
    /** Tells whether there is something to do, for the lightbulb or a problem in a hover. */
    count({ session, path, version, start, end, purpose }) {
      const reply = { type: 'codeActions', purpose, session, path, version, count: 0, preferred: false };
      return queries[purpose].request(reply, async (doc, token) => {
        await Promise.all([activate('onLanguage:' + doc.languageId), activate('onLanguage')]);
        if (token.isCancellationRequested) return;
        const range = new Selection(start.line + 1, start.character + 1, end.line + 1, end.character + 1);
        const [filter, trigger] = purpose === 'hover'
          ? [{ include: CodeActionKind.QuickFix }, Invoke]
          : [{ excludes: [CodeActionKind.Notebook] }, Auto];
        const { valid, release } = await collect(providers(registry, doc), resourceOf(path), range, trigger, filter, token);
        release();
        return {
          count: valid.length,
          preferred: valid.some(item => isFix(item) && !!item.action.isPreferred),
        };
      });
    },
    // The protocol of queries that end with their document.
    cancel() { for (const query of Object.values(queries)) query.cancel(); },
    invalidate() { for (const query of Object.values(queries)) query.invalidate(); },
    unregister() {},
  };
}
