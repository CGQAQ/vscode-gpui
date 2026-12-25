const v = require('vscode');
const fs = require('node:fs');

// Rows of Source Control with icons, and discussions with faces in two files.
exports.activate = context => {
  const { uri: root } = v.workspace.workspaceFolders[0];
  const file = name => v.Uri.joinPath(root, name);
  const own = name => v.Uri.joinPath(context.extensionUri, name);
  const passed = new v.ThemeIcon('pass', new v.ThemeColor('testing.iconPassed'));
  const repo = v.scm.createSourceControl('faces', 'Faces', root);
  const group = repo.createResourceGroup('changes', 'Changes');
  group.resourceStates = [
    ['a.txt', { iconPath: passed }],
    ['b.txt', { light: { iconPath: own('dot.svg') }, dark: { iconPath: new v.ThemeIcon('warning') } }],
    ['c.txt', { iconPath: own('dot.svg').fsPath }],
    ['d.txt', { tooltip: 'Nothing' }],
    ['e.txt', { dark: { iconPath: v.Uri.parse('https://pictures.invalid/a.png') } }],
  ].map(([name, decorations]) => ({ resourceUri: file(name), decorations }));

  const controller = v.comments.createCommentController('gpui.faces', 'Faces');
  const asked = [];
  controller.commentingRangeProvider = {
    provideCommentingRanges(doc) {
      asked.push(doc.uri.path.split('/').pop());
      return [new v.Range(0, 0, doc.lineCount - 1, 0)];
    },
  };
  controller.reactionHandler = async (comment, { label }) => {
    comment.reactions = comment.reactions.map(item => item.label !== label ? item
      : { ...item, count: item.count + (item.authorHasReacted ? -1 : 1), authorHasReacted: !item.authorHasReacted });
    for (const thread of threads) thread.comments = [...thread.comments];
  };
  const inside = 'data:image/svg+xml;base64,' + fs.readFileSync(own('face.svg').fsPath).toString('base64');
  const note = (name, iconPath, body) => ({
    author: { name, iconPath }, body, mode: v.CommentMode.Preview,
    reactions: [
      { label: 'Agree', iconPath: own('dot.svg'), count: 2, authorHasReacted: false },
      { label: 'Laugh', iconPath: '', count: 0, authorHasReacted: false },
    ],
  });
  const threads = ['a.txt', 'b.txt'].map(name => {
    const thread = controller.createCommentThread(file(name), new v.Range(1, 0, 1, 3), [
      note('Ada', own('face.svg'), 'From a file in ' + name),
      note('Lin', v.Uri.parse(inside), 'From an address'),
      note('Bo', undefined, 'Without a face'),
    ]);
    thread.canReply = { name: 'Me', iconPath: own('face.svg') };
    thread.collapsibleState = v.CommentThreadCollapsibleState.Expanded;
    return thread;
  });
  context.subscriptions.push(repo, controller,
    v.commands.registerCommand('faces.asked', () => v.window.showInformationMessage(JSON.stringify(asked))),
    v.commands.registerCommand('faces.reply', ({ thread, text }) => {
      thread.comments = [...thread.comments, note('Me', undefined, text)];
    }));
};
