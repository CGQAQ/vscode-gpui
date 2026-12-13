import { commands, window } from 'vscode';

export function activate(context) {
  async function countWords(inline) {
    const editor = window.activeTextEditor;
    if (!editor) return;
    const text = editor.document.getText(editor.selection.isEmpty ? undefined : editor.selection);
    const entry = new URL('./worker.js', import.meta.url);
    // Blob URLs are opaque. Resolve imports against this file first.
    const url = inline ? URL.createObjectURL(new Blob(['import ' + JSON.stringify(entry.href)], {
      type: 'text/javascript',
    })) : entry;
    let worker;
    try {
      worker = new Worker(url, { type: 'module' });
    } finally {
      if (inline) URL.revokeObjectURL(url);
    }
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
  }
  context.subscriptions.push(
    commands.registerCommand('gpui.countWords', () => countWords(false)),
    commands.registerCommand('gpui.countWordsInBlob', () => countWords(true)),
  );
}
