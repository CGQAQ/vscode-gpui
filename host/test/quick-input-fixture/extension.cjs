const vscode = require('vscode');
const { commands, window } = vscode;
exports.activate = context => {
  const report = result => window.showInformationMessage(JSON.stringify(result));
  let token;
  function register(name, handler) {
    context.subscriptions.push(commands.registerCommand('quick.' + name, handler));
  }
  register('cancel', () => token?.cancel());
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
