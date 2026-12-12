import { commands, window } from 'vscode';

export function activate(context) {
  context.subscriptions.push(commands.registerCommand('gpui.countWords', async () => {
    const editor = window.activeTextEditor;
    if (!editor) return;
    const text = editor.document.getText(editor.selection.isEmpty ? undefined : editor.selection);
    const worker = new Worker(new URL('./worker.js', import.meta.url), { type: 'module' });
    try {
      const count = await new Promise((resolve, reject) => {
        worker.onmessage = event => resolve(event.data);
        worker.onerror = event => reject(event.error);
        worker.postMessage(text);
      });
      await window.showInformationMessage(count + (count === 1 ? ' word' : ' words'));
    } finally {
      worker.terminate();
    }
  }));
}
