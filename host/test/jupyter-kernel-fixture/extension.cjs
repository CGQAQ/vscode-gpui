// Stands in for a kernel. A cell names what to show, and no code runs.
const vscode = require('vscode');
const { NotebookCellOutput: Output, NotebookCellOutputItem: Item } = vscode;

const esc = '\u001b';
const stack = count => [
  `${esc}[0;31m${'-'.repeat(75)}${esc}[0m`,
  `${esc}[0;31mValueError${esc}[0m                                Traceback (most recent call last)`,
  `${esc}[0;32mCell In[${count}], line 1${esc}[0m`,
  `${esc}[0;32m----> 1${esc}[0;31m ${esc}[38;5;28mfail${esc}[39m()${esc}[0m`,
  '',
  `${esc}[0;31mValueError${esc}[0m: no such number`,
].join('\n');

const shows = {
  async print(execution, output, words) {
    for (const word of words) await execution.appendOutputItems(Item.stdout(word + '\n'), output);
  },
  // The next line takes the place of the one before.
  async progress(execution, output) {
    for (const part of [10, 60, 100]) await execution.appendOutputItems(Item.stdout(part + '%\r'), output);
    await execution.appendOutputItems(Item.stdout('done\n'), output);
  },
  html: execution => execution.appendOutput(new Output([Item.text('<b id="bold">bold</b>', 'text/html'), Item.text('bold')])),
};

exports.activate = context => {
  const controller = vscode.notebooks.createNotebookController('test.jupyter', 'jupyter-notebook', 'Test Kernel');
  controller.supportedLanguages = ['python', 'julia'];
  controller.supportsExecutionOrder = true;
  let count = 0;
  controller.executeHandler = async cells => {
    for (const cell of cells) {
      const execution = controller.createNotebookCellExecution(cell);
      execution.executionOrder = ++count;
      execution.start(Date.now());
      await execution.clearOutput();
      const [name, ...words] = cell.document.getText().split(/\s+/);
      if (name === 'fail') {
        await execution.replaceOutput(new Output([Item.error({ name: 'ValueError', message: 'no such number', stack: stack(count) })]));
      } else {
        const output = new Output([]);
        if (name !== 'html') await execution.replaceOutput(output);
        await shows[name]?.(execution, output, words);
      }
      execution.end(name !== 'fail', Date.now());
    }
  };
  context.subscriptions.push(controller);
};
