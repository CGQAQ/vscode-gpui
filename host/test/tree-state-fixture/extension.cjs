const { commands, window, workspace, EventEmitter, MarkdownString, ProgressLocation, StatusBarAlignment, TreeItem, TreeItemCheckboxState, Uri } = require('vscode');

exports.activate = context => {
  const changed = new EventEmitter();
  const say = value => void window.showInformationMessage(JSON.stringify(value));
  const inside = { oak: ['acorn', 'leaf'], pine: ['cone', 'branch'], branch: ['needle', 'twig'], twig: ['bud'] };
  const above = name => Object.keys(inside).find(key => inside[key].includes(name));
  const names = {};
  const boxes = { oak: 0, acorn: 0, leaf: 0 };
  let asked = [], fails = false;
  const text = (value, trusted) => Object.assign(new MarkdownString(value, true), { isTrusted: trusted });
  const tree = window.createTreeView('grove.list', { treeDataProvider: {
    onDidChangeTreeData: changed.event,
    getParent: above,
    getChildren(name) {
      asked.push(name ?? 'top');
      if (fails) throw new Error('The grove is closed');
      return name ? inside[name] : ['oak', 'pine', 'note', 'file', 'quiet'];
    },
    getTreeItem(name) {
      const item = new TreeItem(names[name] ?? name, name === 'pine' || !inside[name] ? inside[name] ? 1 : 0 : name === 'oak' ? 2 : 1);
      item.id = name;
      if (name in boxes) item.checkboxState = name === 'oak' ? { state: boxes[name], tooltip: 'Take the oak' } : boxes[name];
      if (name === 'note') item.tooltip = text('$(info) A **note** with a [command](command:grove.asked)', true);
      if (name === 'file') Object.assign(item, { label: undefined, resourceUri: Uri.joinPath(workspace.workspaceFolders[0].uri, 'src/tree.js'), description: true });
      if (name === 'quiet') item.tooltip = '';
      return item;
    },
    resolveTreeItem(item) {
      asked.push('resolve ' + item.id);
      if (item.id === 'pine') item.tooltip = text('Found $(check) late');
      return item;
    },
  } });
  const seen = [];
  const log = (kind, name) => seen.push(kind + ' ' + name);
  tree.onDidExpandElement(({ element }) => log('open', element));
  tree.onDidCollapseElement(({ element }) => log('close', element));
  tree.onDidChangeCheckboxState(({ items }) => log('box', items.map(([name, state]) => name + state).join()));
  tree.onDidChangeSelection(({ selection }) => log('select', selection.join()));
  const season = window.createStatusBarItem('season', StatusBarAlignment.Right, 1);
  const lazy = window.createStatusBarItem('lazy', StatusBarAlignment.Left);
  Object.assign(lazy, { text: '$(beaker) Lazy' });
  lazy.tooltip2 = async () => { asked.push('tip'); return text('Asked $(beaker)'); };
  lazy.show();
  const noted = window.createStatusBarItem('noted', StatusBarAlignment.Left);
  Object.assign(noted, { text: 'Noted', tooltip: text('*Noted* by a [command](command:grove.asked)', { enabledCommands: ['grove.asked'] }) });
  noted.show();
  let finish;
  const run = {
    asked: () => { say(asked); asked = []; },
    seen: () => say(seen.splice(0)),
    rename: () => { names.pine = 'fir'; changed.fire('pine'); },
    all: () => changed.fire(),
    fail: () => { fails = true; changed.fire(); },
    heal: () => { fails = false; changed.fire(); },
    message: () => { tree.message = text('All **trees**\n[Ask](command:grove.asked)\n\nSee $(book) [more](https://example.com)', true); },
    plain: () => { tree.message = 'Only *text*'; },
    quiet: () => { tree.message = ''; },
    reveal: () => tree.reveal('pine', { select: false, focus: true, expand: 2 }),
    deep: () => tree.reveal('bud'),
    unknown: () => { window.createTreeView('grove.nowhere', { treeDataProvider: { getChildren: () => [], getTreeItem: () => undefined } }); },
    work: () => { void window.withProgress({ location: { viewId: 'grove.list' }, title: 'Growing' }, () => new Promise(done => { finish = done; })); },
    git: () => { void window.withProgress({ location: ProgressLocation.SourceControl, title: 'Counting' }, () => new Promise(done => { finish = done; })); },
    done: () => finish(),
    winter: () => { season.text = '$(snowflake) Winter'; say([season.name, season.alignment, season.priority]); },
    pick: () => { void window.showQuickPick([{ label: 'One', tooltip: text('The **first**') }, { label: 'Two', tooltip: 'Second' }]); },
  };
  for (const [name, act] of Object.entries(run)) context.subscriptions.push(commands.registerCommand('grove.' + name, act));
};
