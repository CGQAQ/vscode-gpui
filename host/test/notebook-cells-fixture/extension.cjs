// Tells what an extension sees of a notebook that the user changes.
const v = require('vscode');
exports.activate = context => {
  const seen = [];
  const cells = new Map();
  const report = data => v.window.showInformationMessage(JSON.stringify(data));
  const text = cell => cell.document.getText();
  const track = book => book.getCells().forEach(cell => cells.has(cell) || cells.set(cell, cells.size));
  context.subscriptions.push(
    v.workspace.onDidChangeNotebookDocument(({ notebook, contentChanges, cellChanges }) => {
      track(notebook);
      for (const { range, removedCells, addedCells } of contentChanges) {
        seen.push([range.start, removedCells.map(text), addedCells.map(text)]);
      }
      for (const { cell, outputs, executionSummary, document } of cellChanges) {
        seen.push([text(cell), outputs?.length ?? null, executionSummary?.executionOrder ?? null, document?.languageId ?? null]);
      }
    }),
    v.commands.registerCommand('test.cells', () => {
      const { notebook } = v.window.activeNotebookEditor;
      track(notebook);
      return report({
        seen: seen.splice(0), dirty: notebook.isDirty,
        cells: notebook.getCells().map(cell => [text(cell), cell.kind, cell.document.languageId,
          cell.outputs.map(output => Buffer.from(output.items[0].data).toString()), cell.metadata.tag ?? null, cells.get(cell)]),
      });
    }),
    v.commands.registerCommand('test.commands', async (id, ...args) => {
      await v.commands.executeCommand(id, ...args);
      return report({ ran: id });
    }),
    v.commands.registerCommand('cells.look', () => report({ look: true })),
  );
};
