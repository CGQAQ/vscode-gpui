// The four stable comment menus need no proposal. Other comment actions
// share the same thread, comment, reply or edit arguments.
export const reviewProposals = new Map([
  ['comments/comment/editorActions', 'contribCommentEditorActionsMenu'],
  ['comments/commentThread/additionalActions', 'contribCommentThreadAdditionalMenu'],
  ['comments/commentThread/title/context', 'contribCommentPeekContext'],
  ['comments/commentThread/comment/context', 'contribCommentPeekContext'],
  ['commentsView/commentThread/context', 'contribCommentsViewThreadMenus'],
]);

export function reviewScope(controller, resource, thread, comment) {
  return {
    review: true, resource, comment,
    values: {
      commentController: controller,
      commentThread: thread.contextValue ?? undefined,
      comment: comment?.contextValue ?? undefined,
      commentThreadIsEmpty: !thread.comments?.length,
      canReply: thread.canReply !== false,
      workspaceHasCommenting: true, commentingEnabled: true,
      commentWidgetVisible: true, commentFocused: true,
    },
  };
}

// An editor toolbar command receives the same arguments as a form submission
// but leaves the draft in place. Keep that distinction local to the host, even
// if a command is contributed to both menus under different conditions.
const submitMask = Symbol('review form states');
export function submitsReview(action, input) {
  return !!(action[submitMask] & (input.length ? 2 : 1));
}

// The native composer switches between empty and nonempty locally. Carry both
// states through every submenu and merge duplicate contributions by command.
function actions(build, ...names) {
  const result = new Map();
  function collect(items, parent, form) {
    for (const item of items) {
      const visible = parent & item.visible;
      if (!visible) continue;
      if (item.children) {
        collect(item.children, visible, form);
        continue;
      }
      const enabled = visible & item.enabled;
      const existing = result.get(item.id);
      result.set(item.id, {
        id: item.id, label: item.title, icon: item.icon, iconId: item.iconId,
        whenEmpty: !!(enabled & 1 || existing?.whenEmpty),
        whenFilled: !!(enabled & 2 || existing?.whenFilled),
        [submitMask]: (existing?.[submitMask] ?? 0) | (form ? enabled : 0),
      });
    }
  }
  for (const name of names) {
    collect(build(name), 3, name === 'comments/commentThread/context' || name === 'comments/comment/context');
  }
  return [...result.values()];
}

export function reviewActions(scope, build) {
  if (scope.comment) {
    return {
      actions: actions(build, 'comments/comment/title', 'comments/commentThread/comment/context'),
      editActions: scope.comment.mode === 0 /* CommentMode.Editing */
        ? actions(build, 'comments/comment/context', 'comments/comment/editorActions') : [],
    };
  }
  return {
    actions: actions(build, 'comments/commentThread/title', 'comments/commentThread/title/context',
      'comments/commentThread/additionalActions'),
    replyActions: scope.values.canReply
      ? actions(build, 'comments/commentThread/context', 'comments/comment/editorActions') : [],
  };
}
