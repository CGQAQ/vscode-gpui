const v = require('vscode');
const { basename } = require('node:path');
exports.activate = context => {
  const report = value => v.window.showInformationMessage(JSON.stringify(value));
  const register = (name, fn) => context.subscriptions.push(v.commands.registerCommand('historyTest.' + name, fn));
  const changes = new v.EventEmitter(), workspace = new v.EventEmitter();
  const privateToken = Symbol('private');
  const calls = [], pending = [];
  let count = 0, delay = false, last, many = false, lazy = false, diff = false, pair = false;
  const time = Date.now() - 60000;
  const files = v.workspace.registerTimelineProvider('test', 'Snapshots', ['other', 'file'], {
    onDidChangeTimeline: changes.event,
    async provideTimeline(uri, options, token) {
      last = uri;
      const file = basename(uri.fsPath);
      calls.push([file, options.cursor, options.limit, options.triggerKind === v.TimelineTriggerKind.Invoke]);
      const version = ++count;
      if (delay) {
        const wait = new Promise(resolve => pending.push(resolve));
        token.onCancellationRequested(() => report(['cancelled', file]));
        report(['waiting', file]);
        await wait;
      }
      if (options.cursor) {
        const old = new v.TimelineItem(v.Uri.joinPath(uri, '..', 'snapshot.txt'), time - 100000);
        old.id = 'older';
        const items = [old];
        if (many) for (let i = 0; i < 40; i++) items.push(new v.TimelineItem('Saved ' + i, time - 200000 - i));
        return { items, cursor: 'offset' };
      }
      const item = new v.TimelineItem('Saved ' + file + ' #' + version, time);
      item.tooltip = new v.MarkdownString('Recent version');
      item.description = 'Workspace';
      item.iconPath = new v.ThemeIcon('history');
      item.id = 'recent';
      item.command = lazy ? { command: 'lazyTimeline', title: 'Lazy' }
        : { command: 'historyTest.open', title: 'Inspect', arguments: [privateToken, uri, item] };
      if (pair) {
        const old = new v.TimelineItem('Older', time - 5);
        old.resourceUri = v.Uri.joinPath(uri, '..', 'snapshot.txt');
        item.resourceUri = uri;
        return { items: [item, old, new v.TimelineItem('No resource', time - 9)] };
      }
      if (diff) item.command = { command: 'vscode.diff', title: 'Compare',
        arguments: [v.Uri.joinPath(uri, '..', 'snapshot.txt'), uri, 'Saved comparison'] };
      return { items: [item], cursor: 'offset' };
    },
  });
  const all = v.workspace.registerWorkspaceTimelineProvider('test', 'Snapshots', {
    onDidChangeWorkspaceTimeline: workspace.event,
    provideWorkspaceTimeline() {
      return { items: [new v.TimelineItem('Whole workspace #' + ++count, time)] };
    },
  });
  const other = v.workspace.registerTimelineProvider('ignored', 'Ignored', 'other', {
    provideTimeline() { return { items: [new v.TimelineItem('Wrong scheme', time)] }; },
  });
  context.subscriptions.push(files, all, other, changes, workspace);
  register('open', (secret, uri, item) => report([secret === privateToken, uri instanceof v.Uri,
    item instanceof v.TimelineItem, item.label]));
  register('calls', () => report(calls.splice(0)));
  register('change', () => changes.fire([v.Uri.joinPath(last, '..', 'other'), last]));
  register('unrelated', () => changes.fire(v.Uri.joinPath(last, '..', 'other')));
  register('workspace', () => workspace.fire());
  register('dispose', () => files.dispose());
  register('disposeWorkspace', () => all.dispose());
  register('many', () => { many = true; report('ready'); });
  register('diff', () => { diff = true; changes.fire(); });
  register('pair', () => { pair = true; changes.fire(); });
  register('pin', () => v.commands.executeCommand('files.openTimeline', last));
  register('lazy', () => { lazy = true; changes.fire(); });
  register('delay', () => { delay = true; changes.fire(last); });
  register('release', () => { delay = false; for (const resume of pending.splice(0)) resume(); report('released'); });
  register('another', () => {
    const extra = v.workspace.registerTimelineProvider('extra', 'All files', '*', {
      provideTimeline() { return { items: [new v.TimelineItem('Latest', time + 50000)] }; },
    });
    context.subscriptions.push(extra);
  });
  register('block', () => {
    const slow = v.workspace.registerTimelineProvider('slow', 'Slow', '*', {
      provideTimeline(uri, options, token) {
        report('blocked');
        return new Promise(resolve => token.onCancellationRequested(() => resolve(undefined)));
      },
    });
    context.subscriptions.push(slow);
  });
  register('fail', () => {
    context.subscriptions.push(v.workspace.registerTimelineProvider('fail', 'Fails', '*', {
      provideTimeline() { throw new Error('provider stopped'); },
    }));
  });
};
