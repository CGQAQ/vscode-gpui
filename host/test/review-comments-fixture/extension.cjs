const v = require('vscode');

exports.activate = context => {
  let controller, thread, note, reaction, lastReply, rejectSave, reportRanges;
  let holdReply, releaseReply;
  const calls = [], replies = [], requests = [];
  const command = (name, callback) => context.subscriptions.push(v.commands.registerCommand('review.' + name, callback));
  const body = comment => typeof comment.body === 'string' ? comment.body : comment.body.value;
  const range = r => r && [r.start.line, r.start.character, r.end.line, r.end.character];
  const dispose = () => { controller?.dispose(); controller = undefined; };
  context.subscriptions.push({ dispose });

  const ranges = {
    resourceHints: { schemes: ['file'] },
    provideCommentingRanges(doc) {
      requests.push([doc.uri.toString(), doc.version]);
      if (reportRanges) {
        const version = doc.version;
        setImmediate(() => v.window.showInformationMessage(JSON.stringify({ supplied: version })));
      }
      const end = doc.lineAt(Math.min(doc.lineCount - 1, 3)).range.end;
      return { ranges: [new v.Range(new v.Position(0, 0), end)], enableFileComments: true };
    },
  };
  command('seed', resource => {
    dispose();
    const doc = v.window.activeTextEditor.document;
    const uri = resource ? v.Uri.parse(resource) : doc.uri;
    controller = v.comments.createCommentController('gpui.review', 'Code Review');
    controller.options = { prompt: 'Start a discussion', placeHolder: 'Write a reply' };
    controller.commentingRangeProvider = ranges;
    controller.reactionHandler = async (comment, item) => {
      calls.push(comment === note ? 'reaction' : 'wrong comment');
      reaction = [item.label, item.count, item.authorHasReacted, item.reactors?.map(r => r.name)];
      note.reactions = [{ ...item, authorHasReacted: !item.authorHasReacted,
        count: item.count + (item.authorHasReacted ? -1 : 1) }];
      thread.comments = [...thread.comments];
    };
    note = {
      author: { name: 'Ada' }, body: new v.MarkdownString('Check **this** line.'), mode: v.CommentMode.Preview,
      contextValue: 'note', label: 'Reviewer', timestamp: new Date('2025-01-02T03:04:05.000Z'),
      reactions: [{ label: 'Agree', count: 1, authorHasReacted: false, iconPath: v.Uri.joinPath(context.extensionUri, 'reaction.svg'),
        reactors: [{ name: 'Lin' }] }],
    };
    thread = controller.createCommentThread(uri, doc.lineAt(Math.min(1, doc.lineCount - 1)).range, [note]);
    thread.contextValue = 'discussion';
    thread.collapsibleState = v.CommentThreadCollapsibleState.Expanded;
    thread.state = v.CommentThreadState.Unresolved;
    thread.label = 'Check this line';
  });
  command('resolve', value => {
    calls.push(value === thread ? 'resolve' : 'wrong thread');
    value.state = v.CommentThreadState.Resolved;
  });
  command('pin', value => {
    calls.push(value === thread ? 'pin' : 'wrong thread');
    value.label = 'Pinned';
  });
  command('reply', async ({ thread: value, text }) => {
    if (holdReply) {
      holdReply = false;
      await new Promise(resolve => {
        releaseReply = resolve;
        v.window.showInformationMessage(JSON.stringify('posting'));
      });
    }
    calls.push(value === thread ? 'reply' : 'create');
    replies.push(text);
    lastReply = { uri: value.uri.toString(), range: range(value.range) };
    value.contextValue = 'discussion';
    value.comments = [...value.comments, { body: text, author: { name: 'Lin' }, mode: v.CommentMode.Preview }];
  });
  command('edit', (comment, owner) => {
    calls.push(comment === note && owner === thread ? 'edit' : 'wrong edit target');
    comment.mode = v.CommentMode.Editing;
    thread.comments = [...thread.comments];
  });
  command('preview', item => {
    const preview = item === note ? body(item) : item.thread === thread ? item.text : undefined;
    v.window.showInformationMessage(JSON.stringify({ preview }));
  });
  command('save', comment => {
    if (rejectSave) throw new Error('Review save rejected');
    calls.push(comment === note && comment.body instanceof v.MarkdownString ? 'save' : 'wrong save target');
    comment.mode = v.CommentMode.Preview;
    thread.comments = [...thread.comments];
  });
  command('hidden', () => calls.push('hidden'));
  command('reveal', (focus = v.CommentThreadFocus.Reply) => thread.reveal(note, { focus }));
  command('hide', () => thread.hide());
  command('dispose', dispose);
  command('configure', async (op, value) => {
    switch (op) {
      case 'commands': {
        const available = await v.commands.getCommands();
        for (const id of value) await v.commands.executeCommand(id, { fileComment: true });
        v.window.showInformationMessage(JSON.stringify(value.filter(id => available.includes(id))));
        break;
      }
      case 'lock': return v.commands.executeCommand('setContext', 'review.locked', value);
      case 'toolbar': return v.commands.executeCommand('setContext', 'review.toolbar', true);
      case 'holdReply': holdReply = true; break;
      case 'releaseReply': releaseReply(); break;
      case 'rejectSave': rejectSave = value; break;
      case 'reportRanges': reportRanges = true; break;
      case 'reply': thread.canReply = value; break;
      case 'outdated': thread.state = { resolved: v.CommentThreadState.Resolved, applicability: v.CommentThreadApplicability.Outdated }; break;
      case 'context': thread.contextValue = value; break;
      case 'range': thread.range = new v.Range(...value); break;
      case 'remove': thread.dispose(); break;
      case 'ranges': controller.commentingRangeProvider = value ? ranges : undefined; break;
      case 'wide':
        controller.commentingRangeProvider = {
          provideCommentingRanges: () => value.map(range => new v.Range(...range)),
        };
        break;
      case 'delay': {
        let first = true;
        controller.commentingRangeProvider = {
          ...ranges,
          provideCommentingRanges(doc, token) {
            if (!first) return ranges.provideCommentingRanges(doc);
            first = false;
            return new Promise(resolve => {
              token.onCancellationRequested(() => {
                v.window.showInformationMessage(JSON.stringify('cancelled'));
                resolve([new v.Range(0, 0, 0, 1)]);
              });
              v.window.showInformationMessage(JSON.stringify('waiting'));
            });
          },
        };
        break;
      }
      case 'reactions': controller.reactionHandler = undefined; break;
    }
  });
  command('inspect', () => {
    v.window.showInformationMessage(JSON.stringify({
      review: true, active: controller?.activeCommentThread === thread, state: thread.state,
      expanded: thread.collapsibleState === v.CommentThreadCollapsibleState.Expanded,
      comments: thread.comments.map(body), replies, calls, lastReply, reaction, requests,
    }));
  });
};
