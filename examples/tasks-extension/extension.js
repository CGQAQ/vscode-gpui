const vscode = require('vscode');
const type = 'gpui-greeting';

function greeting(definition, name, scope) {
  // Treat the greeting as data, including any shell metacharacters.
  const execution = new vscode.ProcessExecution(process.execPath, [
    '-e', 'console.log(process.argv[1])', '--', definition.text,
  ]);
  const task = new vscode.Task(definition, scope, name, 'Greeting', execution);
  task.detail = 'Print a greeting in the task output';
  return task;
}

exports.activate = context => {
  const provider = vscode.tasks.registerTaskProvider(type, {
    provideTasks() {
      return [greeting({ type, text: 'Hello from a VS Code task!' }, 'Say hello', vscode.TaskScope.Workspace)];
    },
    resolveTask(task) {
      if (typeof task.definition.text === 'string') return greeting(task.definition, task.name, task.scope);
    },
  });
  const command = vscode.commands.registerCommand('gpui.runGreeting', async () => {
    const tasks = await vscode.tasks.fetchTasks({ type });
    const task = tasks.find(task => task.name === 'Say hello');
    if (task) {
      try { await vscode.tasks.executeTask(task); }
      catch (err) { vscode.window.showWarningMessage(err.message); }
    }
  });
  context.subscriptions.push(provider, command);
};
