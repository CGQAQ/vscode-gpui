const v = require('vscode');
exports.activate = context => {
  const changes = new v.EventEmitter();
  const secret = Symbol();
  const report = value => v.window.showInformationMessage(JSON.stringify(value));
  const register = (id, fn) => context.subscriptions.push(v.commands.registerCommand('clock.' + id, fn));
  const now = Date.now();
  let version = 0, delay = false, resume;
  function item(uri, id, index, contextValue = 'snapshot') {
    const entry = new v.TimelineItem('Saved ' + id, now - index * 60000);
    return Object.assign(entry, { id, secret, contextValue, version, resourceUri: uri,
      command: { command: 'clock.open', title: 'Open' } });
  }
  const files = v.workspace.registerTimelineProvider('clock', 'Snapshots', 'file', {
    onDidChangeTimeline: changes.event,
    async provideTimeline(uri) {
      version++;
      const items = [item(uri, 'one', 1), item(uri, 'two', 2), item(undefined, 'three', 3, 'note')];
      if (delay) {
        const wait = new Promise(resolve => { resume = resolve; });
        report('waiting');
        await wait;
      }
      return { items };
    },
  });
  const other = v.workspace.registerTimelineProvider('extra', 'More snapshots', 'file', {
    provideTimeline(uri) { return { items: [item(uri, 'four', 4)] }; },
  });
  const workspace = v.workspace.registerWorkspaceTimelineProvider('clock', 'Snapshots', {
    provideWorkspaceTimeline() { return { items: [item(undefined, 'all', 0)] }; },
  });
  context.subscriptions.push(files, other, workspace, changes);
  for (const id of ['inspect', 'selection', 'single', 'compare', 'info']) {
    register(id, (entry, uri, source, selected) => report([id, entry.id, entry instanceof v.TimelineItem,
      entry.secret === secret, source, uri?.scheme, selected?.map(e => e.id) ?? 'single', entry.version]));
  }
  for (const id of ['title', 'pinned', 'workspace']) {
    register(id, uri => report([id, uri instanceof v.Uri, uri?.scheme, uri === undefined]));
  }
  register('open', () => report('opened row'));
  register('lock', () => v.commands.executeCommand('setContext', 'clock.locked', true));
  register('delay', () => { delay = true; changes.fire(); });
  register('reload', () => { delay = false; changes.fire(); });
  register('release', () => { resume(); report('released'); });
  register('dispose', () => files.dispose());
  register('done', () => report('done'));
};
