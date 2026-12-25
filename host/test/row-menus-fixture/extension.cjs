const { comments, commands, debug, scm, tests, window, workspace, EventEmitter, Range, TestMessage, TestRunProfileKind, Uri } = require('vscode');

const folder = workspace.workspaceFolders[0].uri;
const file = Uri.joinPath(folder, 'test.js');

/** The arguments of a command, with the names of what stands for something. */
function plain(value) {
  if (value instanceof Uri) return value.scheme + ':' + value.path.split('/').pop();
  if (value?.sendText) return { terminal: value.name };
  if (value?.uri && value.children) return { test: value.id, parent: value.parent?.id };
  if (value?.resourceUri) return { resource: plain(value.resourceUri) };
  if (value?.createResourceGroup) return { provider: value.id };
  if (value?.comments) return { talk: value.comments[0].body };
  if (value?.contextValue && value.message) return { message: value.message };
  if (Array.isArray(value)) return value.map(plain);
  if (value && typeof value === 'object') return Object.fromEntries(Object.entries(value).map(([key, v]) => [key, plain(v)]));
  return value;
}

exports.activate = context => {
  const controller = tests.createTestController('rows', 'Rows');
  const maths = controller.createTestItem('maths', 'Maths');
  const adds = controller.createTestItem('adds', 'adds', file);
  maths.children.add(adds);
  controller.items.add(maths);
  controller.createRunProfile('Run', TestRunProfileKind.Run, request => {
    const run = controller.createTestRun(request, 'Task');
    const message = new TestMessage('Does not match');
    message.contextValue = 'snapshot';
    run.failed(adds, [message, new TestMessage('Something else')]);
    run.end();
  }, true);

  const provider = scm.createSourceControl('rows', 'Rows', folder);
  provider.contextValue = 'ready';
  const changed = provider.createResourceGroup('changed', 'Changed');
  changed.resourceStates = ['a.js', 'b.js', 'c.js'].map(name => ({ resourceUri: Uri.joinPath(folder, 'src', name) }));
  provider.quickDiffProvider = { provideOriginalResource: uri => uri.with({ scheme: 'rows' }) };
  const review = comments.createCommentController('rows', 'Rows');
  for (const body of ['Open', 'Closed']) {
    const thread = review.createCommentThread(file, new Range(0, 0, 0, 1), [{ author: { name: 'Ada' }, body, mode: 0 }]);
    Object.assign(thread, { contextValue: 'talk', canReply: body === 'Open' });
  }
  context.subscriptions.push(controller, provider, review,
    workspace.registerTextDocumentContentProvider('rows', { onDidChange: new EventEmitter().event, provideTextDocumentContent: () => 'before\n' }),
    commands.registerCommand('rows.tell', (...args) => window.showInformationMessage(JSON.stringify(plain(args)))),
    commands.registerCommand('rows.other', () => {}),
    commands.registerCommand('rows.on', () => commands.executeCommand('setContext', 'rows.on', true)));
};
