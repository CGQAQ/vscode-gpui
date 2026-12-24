import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { raceCancellation, timeout } from 'vs/base/common/async.js';
import { MarshalledId } from 'vs/base/common/marshallingIds.js';
import { URI } from 'vs/base/common/uri.js';
import { Range } from 'vs/editor/common/core/range.js';
import { EditPositions } from './text-edits.mjs';
import { submitsReview } from './review-menus.mjs';
import { resourceOf } from './texts.mjs';

// Keep provider-owned objects and Markdown trust metadata on the extension
// side. The workbench receives display data and stable comment identities.
const textLimit = 64 * 1024;
const text = (value, limit = 512) => typeof value === 'string' ? value.slice(0, limit).toWellFormed() : undefined;
const key = thread => ({ controller: thread.owner.handle, handle: thread.handle });
const find = (thread, id) => thread.comments.find(entry => entry.uniqueIdInThread === id);
const tuple = range => range && [range.startLineNumber - 1, range.startColumn - 1, range.endLineNumber - 1, range.endColumn - 1];
const valid = range => Array.isArray(range) && range.length === 4 &&
  range.every(n => Number.isInteger(n) && n >= 0 && n < 0x7fffffff) &&
  (range[0] < range[2] || (range[0] === range[2] && range[1] <= range[3]));

function checked(positions, range) {
  if (!valid(range) || range[2] > positions.textLength.lineCount) return;
  const [sl, sc, el, ec] = range.map(n => n + 1);
  try {
    positions.offset(sl, sc);
    positions.offset(el, ec);
    return new Range(sl, sc, el, ec);
  } catch { return; }
}

// Extensions often name a whole line with a column that is much too large. An
// editor then takes the end of the line, and the last line for one after it.
function inside(positions, range) {
  if (!valid(range)) return;
  const last = positions.textLength.lineCount;
  const end = line => positions.getLineLength(line + 1);
  const place = (line, column) => line > last ? [last, end(last)] : [line, Math.min(column, end(line))];
  return checked(positions, [...place(range[0], range[1]), ...place(range[2], range[3])]);
}

function localPath(uri) {
  if (uri.scheme === 'file' && !uri.authority && !uri.query && !uri.fragment && uri.path.startsWith('/')) return uri.fsPath;
}

function commandArguments(thread, comment, form, input) {
  const ref = { $mid: MarshalledId.CommentThread, commentControlHandle: thread.owner.handle, commentThreadHandle: thread.handle };
  if (form === 'reply') return [{ $mid: MarshalledId.CommentThreadReply, thread: ref, text: input }];
  if (!comment) return [ref];
  const node = { thread: ref, commentUniqueId: comment.uniqueIdInThread };
  if (form === 'edit') return [{ ...node, $mid: MarshalledId.CommentThreadNode, text: input }];
  return [{ ...node, $mid: MarshalledId.CommentNode }, ref];
}

export function createReviewComments({ ext, docs, menus, send, activate, log }) {
  const api = ext.ExtHostComments;
  const editors = docs.services.MainThreadTextEditors;
  const controllers = new Map();
  const templates = new Map();
  const get = (controller, handle) => controllers.get(controller)?.threads.get(handle);
  let revision = 0, generation = 0, last, scheduled, stopped = false;
  let model, active;

  function actions(thread, comment) {
    return menus.reviewActions(thread.owner.id, thread.uri, thread, comment);
  }

  function row(thread) {
    const { owner, uri } = thread;
    return {
      ...key(thread), revision: thread.revision, owner: owner.label, uri: uri.toString(), path: localPath(uri),
      range: tuple(thread.range), label: text(thread.label), resolved: thread.state === 1, unresolved: thread.state === 0, outdated: thread.applicability === 1,
      expanded: thread.collapseState === 1, draft: thread.draft, canReply: thread.canReply !== false,
      placeholder: text(owner.options?.placeHolder ?? owner.options?.prompt), ...actions(thread),
      comments: thread.comments.map(comment => {
        const markdown = typeof comment.body !== 'string';
        const body = markdown ? comment.body?.value : comment.body;
        const menu = actions(thread, comment);
        // A truncated body must never seed a destructive edit.
        if (body?.length > textLimit) menu.editActions = [];
        return {
          id: comment.uniqueIdInThread, author: text(comment.userName) ?? '', body: text(body, textLimit) ?? '',
          markdown, label: text(comment.label), timestamp: text(comment.timestamp), editing: comment.mode === 0,
          reactions: (comment.commentReactions ?? []).map(reaction => ({
            label: text(reaction.label) ?? '', count: Number.isSafeInteger(reaction.count) && reaction.count > 0 ? reaction.count : 0,
            active: !!reaction.hasReacted, enabled: !!owner.reactionHandler,
          })),
          ...menu,
        };
      }),
    };
  }

  function publish(extra) {
    if (stopped || (!controllers.size && !last)) return;
    const snapshot = {
      type: 'reviewComments', resource: model?.uri.toString(), path: model?.path,
      controllers: [...controllers.values()].map(({ handle, label, ranges, fileComments }) =>
        ({ handle, label, ranges: ranges.map(tuple), fileComments })),
      threads: [...controllers.values()].flatMap(owner => [...owner.threads.values()].map(row)),
    };
    const serialized = JSON.stringify(snapshot);
    if (extra || serialized !== last) send({ ...snapshot, ...extra });
    last = controllers.size ? serialized : undefined;
  }

  function refresh() {
    if (scheduled || stopped || (!controllers.size && !last)) return;
    scheduled = setImmediate(() => {
      scheduled = undefined;
      publish();
    });
  }

  function current(snapshot) {
    const doc = docs.activeDocument();
    if (!doc || !snapshot) return !doc && !snapshot;
    return doc.path === snapshot.path && doc.model === snapshot.model && doc.version === snapshot.version &&
      doc.languageId === snapshot.language && doc.text === snapshot.text;
  }

  function assignRanges(owner, ranges, fileComments) {
    if (owner.fileComments === fileComments && owner.ranges.length === ranges.length &&
      ranges.every((range, index) => range.equalsRange(owner.ranges[index]))) return;
    owner.ranges = ranges;
    owner.fileComments = fileComments;
    refresh();
  }

  async function query(owner, source, target, debounce) {
    const timer = setTimeout(() => source.cancel(), 10000);
    const live = () => owner.source === source && current(target);
    try {
      if (debounce) await timeout(100, source.token);
      const result = await raceCancellation(api.$provideCommentingRanges(owner.handle, target.uri, source.token), source.token);
      if (!live()) return;
      const ranges = [];
      for (const range of result?.ranges?.slice(0, 4096) ?? []) {
        const value = inside(target.positions ??= new EditPositions(target.text), tuple(range));
        if (value) ranges.push(value);
      }
      assignRanges(owner, ranges, !!result?.fileComments);
    } catch (error) {
      if (live()) assignRanges(owner, [], false);
      if (!source.token.isCancellationRequested) log('Commenting ranges for ' + owner.id + ': ' + error.message);
    } finally {
      clearTimeout(timer);
      if (owner.source === source) {
        owner.source = undefined;
        owner.pending = undefined;
      }
      source.dispose();
    }
  }

  function ranges(owner, sameResource = false) {
    owner.source?.dispose(true);
    owner.source = owner.pending = undefined;
    if (!model || !owner.hasProvider || (owner.schemes && !owner.schemes.includes(model.uri.scheme))) {
      return assignRanges(owner, [], false);
    }
    // Keep the previous ranges on screen while typing. Creation and movement
    // wait for the new version, and identical results need no fresh snapshot.
    if (!sameResource) assignRanges(owner, [], false);
    owner.source = new CancellationTokenSource();
    owner.pending = query(owner, owner.source, model, sameResource);
  }

  function observe() {
    if (stopped || !controllers.size || current(model)) return;
    const doc = docs.activeDocument();
    const uri = doc && (doc.uri ?? resourceOf(doc.path));
    const sameResource = uri && model?.uri.toString() === uri.toString();
    model = doc && { text: doc.text, path: doc.path, uri, language: doc.languageId, version: doc.version, model: doc.model };
    if (!sameResource) refresh();
    for (const owner of controllers.values()) ranges(owner, !!sameResource);
  }
  const unsubscribe = docs.virtual.onChange(observe);

  async function select(thread, comment) {
    const previous = active;
    active = thread;
    const updates = [];
    if (previous && previous.owner !== thread?.owner) updates.push(api.$setActiveComment(previous.owner.handle, undefined));
    if (thread) updates.push(api.$setActiveComment(thread.owner.handle, {
      commentThreadHandle: thread.handle, uniqueIdInThread: comment?.uniqueIdInThread,
    }));
    await Promise.all(updates);
  }

  function expand(thread, expanded) {
    const collapseState = expanded ? 1 : 0;
    if (thread.collapseState === collapseState) return;
    thread.collapseState = collapseState;
    refresh();
    return api.$updateCommentThread(thread.owner.handle, thread.handle, { collapseState });
  }

  async function reveal(thread, comment, { preserveFocus = false, focusReply = false } = {}) {
    const { owner, handle, uri } = thread;
    if (uri.scheme === 'file' && !localPath(uri)) return;
    const request = ++generation;
    const live = () => request === generation && get(owner.handle, handle) === thread &&
      (!comment || find(thread, comment.uniqueIdInThread));
    const id = await editors.$tryShowTextDocument(uri, { preserveFocus });
    if (!live() || !id) return;
    const doc = docs.editorDocument(id);
    const range = thread.range && doc && inside(new EditPositions(doc.text), tuple(thread.range));
    if (range) {
      editors.$trySetSelections(id, [{
        selectionStartLineNumber: range.startLineNumber, selectionStartColumn: range.startColumn,
        positionLineNumber: range.endLineNumber, positionColumn: range.endColumn,
      }]);
      editors.$tryRevealRange(id, range, 2);
    }
    await Promise.all([expand(thread, true), select(thread, comment)]);
    if (live()) publish({ reveal: { ...key(thread), comment: comment?.uniqueIdInThread, preserveFocus, focusReply } });
  }

  function targetRange(owner, event) {
    if (owner.pending || !model || !current(model) || event.uri !== model.uri.toString()) return;
    if (event.range == null) return owner.fileComments ? { uri: model.uri } : undefined;
    const range = checked(model.positions ??= new EditPositions(model.text), event.range);
    if (range && owner.ranges.some(allowed => allowed.containsRange(range))) return { uri: model.uri, range };
  }

  async function create(owner, event) {
    const target = targetRange(owner, event);
    if (!target) return;
    const id = 'review:' + ++generation;
    templates.set(id, { model, owner, event });
    try {
      await api.$createCommentThreadTemplate(owner.handle, target.uri, target.range, id);
    } finally { templates.delete(id); }
  }

  async function command(thread, comment, event) {
    const { id, form, token } = event;
    const input = event.text ?? '';
    if (typeof id !== 'string' || typeof input !== 'string' || input.length > textLimit || !input.isWellFormed()) return;
    const menu = form === 'title' ? 'actions' : form === 'edit' && comment ? 'editActions'
      : form === 'reply' && !comment ? 'replyActions' : undefined;
    if (!menu || (form === 'edit' && (comment.body?.value ?? comment.body)?.length > textLimit)) return;
    const action = () => get(event.controller, event.handle) === thread && thread.revision === event.revision &&
      actions(thread, comment)[menu]?.find(item => item.id === id && (input.length ? item.whenFilled : item.whenEmpty));
    const initial = action();
    if (!initial) return;
    const submit = submitsReview(initial, input);
    const slot = comment?.uniqueIdInThread ?? 'reply';
    const originalComments = thread.comments;
    let submission;
    if (submit) {
      const pending = thread.submissions.get(slot);
      if (pending) {
        // GPUI tracks the latest token per composer. Coalesce a double click
        // without clearing any different text typed during the request.
        if (pending.id === id && pending.input === input && Number.isSafeInteger(token)) {
          pending.token = token;
          if (pending.accepted) send({ type: 'reviewSubmitted', token });
        }
        return;
      }
      submission = { id, input, token };
      thread.submissions.set(slot, submission);
    }
    try {
      await activate('onCommand:' + id);
      if (!action()) return;
      await select(thread, comment);
      const current = action();
      if (!current || submitsReview(current, input) !== submit) return;
      // The argument processor updates the extension's original Comment even
      // before its command runs. Only a successful form command clears input.
      const result = await ext.ExtHostCommands.$executeContributedCommand(id, ...commandArguments(thread, comment, form, input));
      if (submission && result !== false) {
        submission.accepted = true;
        if (Number.isSafeInteger(submission.token)) send({ type: 'reviewSubmitted', token: submission.token });
      }
    } finally {
      if (submission) {
        const release = () => {
          if (thread.submissions.get(slot) === submission) thread.submissions.delete(slot);
        };
        // ExtHostComments debounces thread updates for 100ms. Keep the old
        // draft protected until comments arrive, with a fallback for commands
        // that succeed without updating the local thread.
        if (submission.accepted && thread.comments === originalComments) setTimeout(release, 250).unref();
        else release();
      }
    }
  }

  async function handle(event) {
    observe();
    const { op, controller, handle, revision: expected } = event;
    if (op === 'active' && controller == null && handle == null) return select();
    const owner = controllers.get(controller);
    if (!owner) return;
    if (owner.pending && (op === 'create' || op === 'move')) {
      const previous = model;
      await owner.pending;
      if (model !== previous || controllers.get(controller) !== owner) return;
    }
    if (op === 'create') return create(owner, event);
    const thread = owner.threads.get(handle);
    if (!thread) return;
    const comment = find(thread, event.comment);
    if (event.comment != null && !comment) return;
    if (op === 'active') return select(thread, comment);
    if (op === 'reveal') return reveal(thread, comment, { focusReply: event.reply === true });
    if (op === 'collapse' && typeof event.expanded === 'boolean') return expand(thread, event.expanded);
    if (expected !== thread.revision) return;
    if (op === 'command') return command(thread, comment, event);
    if (op === 'reaction' && owner.reactionHandler && Number.isSafeInteger(event.index)) {
      const reaction = comment?.commentReactions?.[event.index];
      if (!reaction) return;
      await select(thread, comment);
      if (get(controller, handle) !== thread || expected !== thread.revision || !owner.reactionHandler) return;
      return api.$toggleReaction(controller, handle, thread.uri, comment, reaction);
    }
    if (!thread.draft || thread.submissions.has('reply')) return;
    if (op === 'discard') return api.$deleteCommentThread(controller, handle);
    if (op === 'move' && thread.uri.toString() === event.uri) {
      const target = targetRange(owner, event);
      if (target?.range) return api.$updateCommentThreadTemplate(controller, handle, target.range);
    }
  }

  const focus = () => send({ type: 'focusComments' });
  const commands = new Map([['workbench.panel.comments', focus], ['workbench.action.focusCommentsPanel', focus]]);
  for (const id of [
    'workbench.action.addComment', 'workbench.action.focusCommentOnCurrentLine',
    'editor.action.nextCommentThreadAction', 'editor.action.previousCommentThreadAction',
    'editor.action.nextCommentedRangeAction', 'editor.action.previousCommentedRangeAction',
    'editor.action.nextCommentingRange', 'editor.action.previousCommentingRange',
    'editor.action.submitComment', 'workbench.action.hideComment', 'workbench.action.toggleCommenting',
    'workbench.action.collapseAllComments', 'workbench.action.collapseVisibleComments',
    'workbench.action.expandAllComments', 'workbench.action.expandUnresolvedComments',
    'workbench.actions.workbench.panel.comments.toggleUnResolvedComments',
    'workbench.actions.workbench.panel.comments.toggleResolvedComments',
    'workbench.actions.workbench.panel.comments.toggleSortByResource',
    'workbench.actions.workbench.panel.comments.toggleSortByUpdatedAt',
    'comments.collapse', 'comments.expand', 'commentsFocusFilter', 'commentsClearFilterText', 'commentsFocusViewFromFilter',
  ]) {
    commands.set(id, options => send({
      type: 'commentCommand', id,
      file: id === 'workbench.action.addComment' && options?.fileComment === true ? true : undefined,
    }));
  }
  return {
    handle, observe, refresh, commands,
    shutdown() {
      stopped = true;
      clearImmediate(scheduled);
      unsubscribe();
      for (const owner of controllers.values()) owner.source?.dispose(true);
      controllers.clear();
    },
    service: {
      $registerCommentController(handle, id, label, extensionId) {
        controllers.set(handle, { handle, id, label: text(label) || id, extensionId, threads: new Map(), ranges: [], fileComments: false });
        observe();
        refresh();
      },
      $unregisterCommentController(handle) {
        const owner = controllers.get(handle);
        if (!owner) return;
        owner.source?.dispose(true);
        controllers.delete(handle);
        if (!controllers.size) model = undefined;
        refresh();
        if (active?.owner === owner) return select();
      },
      $updateCommentControllerFeatures(handle, features) {
        const owner = controllers.get(handle);
        if (!owner) return;
        if (Object.hasOwn(features, 'reactionHandler')) owner.reactionHandler = !!features.reactionHandler;
        if (Object.hasOwn(features, 'options') || !Object.keys(features).length) owner.options = features.options;
        refresh();
      },
      $updateCommentingRanges(handle, hints) {
        const owner = controllers.get(handle);
        if (!owner) return;
        owner.hasProvider = true;
        owner.schemes = Array.isArray(hints?.schemes) ? hints.schemes : undefined;
        ranges(owner);
      },
      $createCommentThread(controller, handle, id, resource, range, comments, extension, isTemplate, editorId) {
        const owner = controllers.get(controller);
        if (!owner || owner.extensionId !== extension.value || (range && !valid(tuple(range)))) return;
        const uri = URI.revive(resource);
        if (isTemplate) {
          const pending = templates.get(editorId);
          if (pending?.owner !== owner || pending.model !== model || !targetRange(owner, pending.event)) {
            return api.$deleteCommentThread(controller, handle);
          }
        }
        const thread = { owner, handle, id, uri, range, comments, revision: ++revision, submissions: new Map(),
          collapseState: isTemplate ? 1 : 0, draft: isTemplate, canReply: true };
        owner.threads.set(handle, thread);
        refresh();
        if (isTemplate) {
          publish({ reveal: { controller, handle, focusReply: true, preserveFocus: false } });
          return select(thread);
        }
      },
      $updateCommentThread(controller, handle, id, resource, changes) {
        const thread = get(controller, handle);
        if (!thread || thread.id !== id || thread.uri.toString() !== URI.revive(resource).toString()) return;
        if (changes.range && !valid(tuple(changes.range))) return;
        for (const field of ['label', 'contextValue', 'canReply', 'state', 'applicability', 'comments', 'range', 'collapseState']) {
          if (Object.hasOwn(changes, field)) thread[field] = changes[field] ?? undefined;
        }
        // The initial debounced Expanded update clears the upstream template
        // flag even when the user hasn't submitted their first comment yet.
        if (thread.comments.length) thread.draft = false;
        if (changes.comments) {
          for (const [slot, submission] of thread.submissions) {
            if (submission.accepted) thread.submissions.delete(slot);
          }
        }
        if (Object.keys(changes).some(k => k !== 'collapseState' && k !== 'isTemplate')) thread.revision = ++revision;
        refresh();
      },
      $deleteCommentThread(controller, handle) {
        const thread = get(controller, handle);
        if (!thread) return;
        thread.owner.threads.delete(handle);
        refresh();
        if (active === thread) return select();
      },
      $revealCommentThread(controller, handle, comment, options) {
        const thread = get(controller, handle);
        if (thread) return reveal(thread, find(thread, comment), options);
      },
      async $hideCommentThread(controller, handle) {
        const thread = get(controller, handle);
        if (!thread) return;
        generation++;
        await Promise.all([expand(thread, false), active === thread && select()]);
        if (get(controller, handle) === thread) publish({ hide: key(thread) });
      },
    },
  };
}
