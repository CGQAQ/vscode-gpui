const { commands, env, MarkdownString, ProgressLocation, StatusBarAlignment, ThemeColor, Uri, window } = require('vscode');

exports.activate = context => {
  const status = window.createStatusBarItem('test-native');
  status.name = 'Test status';
  status.tooltip = 'Open status';
  status.command = 'uiTest.status';
  context.subscriptions.push(status, commands.registerCommand('uiTest.status', text => {
    if (text == null) return status.hide();
    status.text = text;
    status.show();
  }));

  const action = window.createStatusBarItem('status-action', StatusBarAlignment.Right, 101.25);
  const opaque = { private: 'status argument' };
  opaque.self = opaque;
  const clicks = [];
  context.subscriptions.push(action,
    commands.registerCommand('uiTest.statusAction', mode => {
      if (!mode) return action.hide();
      action.text = 'A $(check) B $(refresh~spin)\\$(add) $(check)';
      action.tooltip = new MarkdownString('**Click** ' + mode);
      action.color = mode === 'raw' ? '#123abc' : new ThemeColor('editor.foreground');
      action.backgroundColor = new ThemeColor('statusBarItem.' + mode + 'Background');
      action.command = { command: 'uiTest.clicked', title: 'Click', arguments: [opaque, mode, 42] };
      action.show();
    }),
    commands.registerCommand('uiTest.clicked', (value, mode, number) => {
      clicks.push([value === opaque, mode, number]);
      return window.showInformationMessage(JSON.stringify(clicks));
    }),
  );

  function register(name, action) {
    context.subscriptions.push(commands.registerCommand('uiTest.' + name, async (...args) => {
      let reply;
      try { reply = await action(...args); }
      catch (error) { reply = { error: error.message }; }
      return window.showInformationMessage(JSON.stringify(reply ?? null));
    }));
  }

  let source;
  context.subscriptions.push(commands.registerCommand('uiTest.cancelPick', () => source?.cancel()));
  register('pick', async (many = true) => {
    const { CancellationTokenSource, QuickPickItemKind } = require('vscode');
    source = new CancellationTokenSource();
    const values = [
      { label: 'Alpha', picked: true },
      { label: 'Other', kind: QuickPickItemKind.Separator },
      { label: 'Beta' }, { label: 'Alpha', description: 'Another', picked: true },
    ];
    try {
      const result = await window.showQuickPick(Promise.resolve(values),
        { placeHolder: 'Select values', canPickMany: many }, source.token);
      if (result === undefined) return 'pick dismissed';
      return many ? result.map(item => values.indexOf(item)) : values.indexOf(result);
    } finally { source.dispose(); }
  });

  register('model', async () => {
    const v = require('vscode');
    const [model] = await v.lm.selectChatModels({ vendor: 'gpui-test' });
    const access = context.languageModelAccessInformation;
    const before = access.canSendRequest(model);
    const response = await model.sendRequest([v.LanguageModelChatMessage.User('hello')]);
    const [call] = await Array.fromAsync(response.stream);
    const result = await v.lm.invokeTool(call.name, { input: call.input });
    return ['model', before, access.canSendRequest(model), result.content[0].value];
  });

  register('modal', async mode => {
    if (mode === 'plain') return window.showWarningMessage('Quick action', 'Continue', 'Stop');
    if (mode === 'strings') return window.showInformationMessage('Pick one', { modal: true }, '&&Open', 'More(&&M)');
    if (mode === 'serial') {
      const first = window.showInformationMessage('First', { modal: true }, 'Continue');
      const second = window.showOpenDialog();
      const third = window.showInformationMessage('Third', { modal: true }, 'Done');
      return Promise.all([first, second, third]);
    }
    const acknowledged = await window.showInformationMessage('Sync complete', { modal: true });
    const actions = [{ title: 'Stay', isCloseAffordance: true }, { title: '&&Save & exit' }, { title: '&&Save & exit' }];
    actions[2].self = actions[2]; // Never serialize the provider's opaque values.
    const choice = await window.showWarningMessage('Save changes?', {
      modal: true, detail: 'Two copies remain.\nChoose one.',
    }, ...actions);
    const dismiss = { title: 'Ignore', isCloseAffordance: true };
    const failure = await window.showErrorMessage('Save failed', { modal: true }, dismiss, { title: 'Retry' });
    return ['modal', acknowledged === undefined, actions.indexOf(choice), failure === dismiss];
  });

  register('clipboard', async (operation, text) => {
    if (operation === 'write') return env.clipboard.writeText(text);
    return env.clipboard.readText();
  });

  register('dialog', async (operation, options) => {
    if (options?.defaultUri) options.defaultUri = Uri.parse(options.defaultUri);
    const path = uri => {
      if (!(uri instanceof Uri) || uri.scheme !== 'file') throw new Error('Expected a local URI');
      return uri.fsPath;
    };
    if (operation === 'save') {
      const destination = await window.showSaveDialog(options);
      return destination && path(destination);
    }
    const selected = await window.showOpenDialog(options);
    return selected?.map(path);
  });

  register('progress', mode => window.withProgress({
    location: mode === 'wait' ? ProgressLocation.Notification : ProgressLocation.Window,
    title: 'Indexing', cancellable: mode === 'wait',
  }, async (progress, token) => {
    progress.report({ message: 'Preparing', increment: 12.5 });
    if (mode === 'fail') throw new Error('Test interruption');
    if (mode !== 'wait') return 'complete';
    await new Promise(resolve => {
      token.onCancellationRequested(resolve);
      progress.report({ message: 'Waiting', increment: 25 });
    });
    return token.isCancellationRequested ? 'cancelled' : 'complete';
  }));
};
