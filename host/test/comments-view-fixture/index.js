const v = require('vscode');

// Four discussions in two files: with and without a state, and of different age.
exports.activate = context => {
  let controller;
  const stop = () => { controller?.dispose(); controller = undefined; };
  const note = (name, body, day) => ({
    author: { name }, body, mode: v.CommentMode.Preview, timestamp: new Date(`2025-${day}T03:04:05.000Z`),
  });
  const start = () => {
    stop();
    controller = v.comments.createCommentController('gpui.discuss', 'Code Review');
    controller.commentingRangeProvider = {
      provideCommentingRanges: doc => [new v.Range(0, 0, doc.lineCount - 1, 0)],
    };
    const { uri } = v.workspace.workspaceFolders[0];
    const open = (file, line, comments, state) => {
      const thread = controller.createCommentThread(v.Uri.joinPath(uri, file), new v.Range(line, 0, line, 5), comments);
      thread.label = comments[0].body.value ?? comments[0].body;
      if (state !== undefined) thread.state = state;
      return thread;
    };
    const { Resolved, Unresolved } = v.CommentThreadState;
    open('src/app.js', 1, [
      note('Ada', new v.MarkdownString('Please **rename** this value.'), '01-02'),
      note('Lin', 'Which name is better?', '02-20'),
      note('Ada', 'Call it total.', '03-01'),
    ], Unresolved);
    open('src/app.js', 3, [note('Lin', 'Fixed with the last change.', '02-01')], Resolved);
    open('src/app.js', 60, [note('Bo', 'Is this still used?', '03-20')], {
      resolved: Unresolved, applicability: v.CommentThreadApplicability.Outdated,
    });
    open('notes.md', 0, ['Add a title.', 'Which one?', 'Release notes.', 'For which release?', 'The next one.', 'Done.']
      .map((body, i) => note(i % 2 ? 'Lin' : 'Ada', body, `04-0${i + 1}`)));
  };
  context.subscriptions.push(
    { dispose: stop },
    v.commands.registerCommand('discuss.start', start),
    v.commands.registerCommand('discuss.stop', stop),
    v.commands.registerCommand('discuss.reply', ({ thread, text }) => {
      thread.comments = [...thread.comments, note('Me', text, '05-01')];
    }),
  );
  start();
};
