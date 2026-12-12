const vscode = require('vscode');
const { commands, window } = vscode;
exports.activate = context => {
  const report = result => window.showInformationMessage(JSON.stringify(result));
  let token;
  function register(name, handler) {
    context.subscriptions.push(commands.registerCommand('quick.' + name, handler));
  }
  register('cancel', () => token?.cancel());
  register('testLivePick', () => {
    const picker = window.createQuickPick();
    const refresh = { iconPath: new vscode.ThemeIcon('refresh'), tooltip: 'Refresh' };
    const remove = { iconPath: new vscode.ThemeIcon('trash'), tooltip: 'Remove' };
    const alpha = { label: 'Alpha' };
    const beta = { label: 'Beta', detail: 'Example detail', buttons: [remove] };
    const fallback = { label: 'Other', alwaysShow: true };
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
  register('testMasked', async () => {
    const value = await window.showInputBox({ password: true, title: 'Masked test', value: 'masked-test' });
    return report(value === undefined ? 'cancelled' : 'received ' + value.length);
  });
};
