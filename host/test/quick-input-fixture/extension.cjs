const vscode = require('vscode');
const { commands, window } = vscode;
exports.activate = context => {
  const report = result => window.showInformationMessage(JSON.stringify(result));
  let token;
  function register(name, handler) {
    context.subscriptions.push(commands.registerCommand('quick.' + name, handler));
  }
  register('cancel', () => token?.cancel());
  // JavaScript doesn't stop anybody from leaving out what must be there.
  register('testUnnamed', async () => {
    window.showInformationMessage(undefined);
    window.showWarningMessage('', 'Retry');
    window.showErrorMessage(5);
    window.showInformationMessage(undefined, { modal: true, detail: 'Only this' });
    const item = await window.showQuickPick([{ description: 'first' }, { label: 'Named' }]);
    window.showInformationMessage(item.description);
  });
  register('testLivePick', () => {
    const picker = window.createQuickPick();
    const refresh = { iconPath: new vscode.ThemeIcon('refresh'), tooltip: 'Refresh' };
    const remove = { iconPath: new vscode.ThemeIcon('trash'), tooltip: 'Remove' };
    const alpha = { label: 'Alpha', tooltip: 'The first letter' };
    const beta = { label: 'Beta', detail: 'Example detail', buttons: [remove] };
    const fallback = { label: 'Other', alwaysShow: true, tooltip: new vscode.MarkdownString('Any **other**') };
    const section = { label: 'More', kind: vscode.QuickPickItemKind.Separator };
    const replace = () => {
      const gamma = { label: 'Gamma', detail: 'Extra detail', buttons: [remove] };
      picker.items = [alpha, section, gamma, fallback];
      picker.selectedItems = [gamma];
      picker.activeItems = [gamma];
      picker.title = 'Updated';
    };
    picker.title = 'Pick a project';
    picker.step = 1;
    picker.totalSteps = 2;
    picker.canSelectMany = true;
    picker.buttons = [vscode.QuickInputButtons.Back, refresh];
    picker.matchOnDetail = true;
    picker.items = [alpha, section, beta, fallback];
    picker.activeItems = [beta];
    picker.selectedItems = [alpha];
    picker.onDidTriggerButton(button => {
      if (button === refresh) replace();
      if (button === vscode.QuickInputButtons.Back) report('back');
    });
    picker.onDidTriggerItemButton(({ item, button }) => report([item === beta, item.label, button === remove]));
    picker.onDidChangeValue(value => { if (value === 'x') replace(); });
    picker.onDidChangeActive(items => report(['active', ...items.map(item => item.label)]));
    picker.onDidChangeSelection(items => report(['selected', ...items.map(item => item.label)]));
    picker.onDidAccept(() => {
      report('accepted ' + picker.selectedItems.map(item => item.label).join(','));
      picker.hide();
    });
    picker.onDidHide(() => { report('picker hidden'); picker.dispose(); });
    picker.show();
  });
  register('testLiveBox', () => {
    const box = window.createInputBox();
    box.value = 'old';
    box.valueSelection = [0, 3];
    box.validationMessage = 'Change the default';
    box.onDidChangeValue(value => {
      if (value === 'x') box.validationMessage = undefined;
    });
    box.onDidAccept(() => {
      report('submitted ' + box.value);
      if (box.value === 'x') {
        box.value = 'next';
        box.valueSelection = [2, 4];
        box.prompt = 'Confirm';
      } else {
        box.hide();
        box.show();
      }
    });
    box.onDidHide(() => report('box hidden'));
    context.subscriptions.push(box);
    box.show();
  });
  register('testFolder', async options => {
    const folders = vscode.workspace.workspaceFolders;
    const selected = await window.showWorkspaceFolderPick(options);
    return report(selected === undefined ? null : {
      path: selected.uri.fsPath, name: selected.name, index: selected.index,
      same: selected === folders[selected.index] && selected === vscode.workspace.getWorkspaceFolder(selected.uri),
    });
  });
  register('testPreview', async () => {
    const items = [{ label: 'A' }, { label: 'B' }];
    const result = await window.showQuickPick(items, {
      onDidSelectItem: item => report(['preview', items.indexOf(item)]),
    });
    return report(['picked', items.indexOf(result)]);
  });
  register('testInput', async () => {
    const source = token = new vscode.CancellationTokenSource();
    let calls = 0;
    try {
      const result = await window.showInputBox({
        title: 'Create a branch', prompt: 'Choose a short name.', placeHolder: 'Name',
        value: '🌍old', valueSelection: [2, 5], ignoreFocusOut: true,
        async validateInput(value) {
          calls++;
          if (value === 'slow') await new Promise(resolve => setTimeout(resolve, 160));
          if (value.endsWith('old') || value === 'slow') return 'Name already taken';
          if (value === 'warn') return { message: 'Check spelling', severity: vscode.InputBoxValidationSeverity.Warning };
          if (value === 'throw') throw new Error('Unexpected value ' + value);
          if (!value) return { message: 'Required', severity: vscode.InputBoxValidationSeverity.Error };
        },
      }, source.token);
      return report([result ?? null, calls]);
    } finally { source.dispose(); }
  });
  let fill;
  register('late', () => fill([{ label: 'A' }, { label: 'B', picked: true }]));
  register('testLate', async () => {
    const source = token = new vscode.CancellationTokenSource();
    const rows = new Promise(resolve => { fill = resolve; });
    const chosen = await window.showQuickPick(rows, { canPickMany: true }, source.token);
    return report(chosen?.map(item => item.label) ?? null);
  });
  register('testLooks', () => {
    const picker = window.createQuickPick();
    const root = vscode.workspace.workspaceFolders[0].uri;
    const file = vscode.ThemeIcon.File;
    const picture = name => vscode.Uri.joinPath(context.extensionUri, name);
    picker.step = 2;
    picker.keepScrollPosition = true;
    picker.prompt = 'See $(book) the [help](command:quick.cancel)';
    picker.items = [
      { label: '$(cloud) Sync $(arrow-right)all', description: '$(loading~spin) now',
        iconPath: new vscode.ThemeIcon('sync~spin', new vscode.ThemeColor('charts.red')) },
      { resourceUri: vscode.Uri.joinPath(root, 'test.js'), iconPath: file },
      { label: 'Others', kind: vscode.QuickPickItemKind.Separator },
      { label: 'Named', resourceUri: vscode.Uri.joinPath(root, 'test.js'), iconPath: file,
        buttons: [{ iconPath: new vscode.ThemeIcon('trash'), tooltip: 'Remove' }] },
      { resourceUri: vscode.Uri.joinPath(root, 'a/very/deep'), iconPath: vscode.ThemeIcon.Folder },
      { label: 'Picture', iconPath: { light: picture('light.svg'), dark: picture('dark.svg') } },
    ];
    const iconPath = new vscode.ThemeIcon('case-sensitive');
    picker.buttons = [{ iconPath }, { iconPath, location: vscode.QuickInputButtonLocation.Inline },
      { iconPath, location: vscode.QuickInputButtonLocation.Input, toggle: { checked: true } }];
    picker.onDidTriggerButton(({ location, toggle }) => report(['button', location, toggle?.checked]));
    picker.show();
  });
  register('testValue', () => {
    const picker = window.createQuickPick();
    picker.onDidChangeValue(value => report(['value', value]));
    picker.onDidChangeActive(items => {
      report(['active', ...items.map(item => item.label)]);
      if (items.length) picker.value = 'b';
    });
    picker.items = [{ label: 'A' }];
    picker.value = 'a';
    picker.show();
  });
  register('testMessage', async () => {
    await window.showInformationMessage('Read this');
    report('closed');
  });
  const { Directory, File } = vscode.FileType;
  const tree = { '/': [['top', Directory]], '/top': [['b.txt', File], ['inner', Directory], ['a.js', File], ['c.png', File]],
    '/top/inner': [['note.txt', File]] };
  const refuse = () => { throw vscode.FileSystemError.NoPermissions(); };
  context.subscriptions.push(vscode.workspace.registerFileSystemProvider('quickfs', {
    createDirectory: refuse, readFile: refuse, writeFile: refuse, delete: refuse, rename: refuse,
    onDidChangeFile: () => ({ dispose() {} }), watch: () => ({ dispose() {} }),
    stat({ path }) {
      const at = path.lastIndexOf('/');
      const type = tree[path] ? Directory : tree[path.slice(0, at) || '/']?.find(([name]) => name === path.slice(at + 1))?.[1];
      if (!type) throw vscode.FileSystemError.FileNotFound(path);
      return { type, ctime: 0, mtime: 0, size: 0 };
    },
    readDirectory: ({ path }) => tree[path] ?? (() => { throw vscode.FileSystemError.FileNotFound(path); })(),
  }));
  register('testOpen', () => commands.executeCommand('quick.testDialog', 'open', { title: 'Load', filters: { Text: ['txt'] } }));
  register('testDialog', async (kind, options) => {
    options = { ...options, defaultUri: vscode.Uri.parse(options.defaultUri ?? 'quickfs:/top') };
    if (kind === 'save') return report((await window.showSaveDialog(options))?.toString() ?? null);
    return report((await window.showOpenDialog(options))?.map(String) ?? null);
  });
  register('testMasked', async () => {
    const value = await window.showInputBox({ password: true, title: 'Masked test', value: 'masked-test' });
    return report(value === undefined ? 'cancelled' : 'received ' + value.length);
  });
};
