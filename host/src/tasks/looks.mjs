// How the terminal of a task looks, from `presentation` and `icon`. The
// extension API has numbers for some of the words.
import { say } from '../words.mjs';

const reveals = ['always', 'silent', 'never'], panels = ['shared', 'dedicated', 'new'], problems = ['never', 'onproblem', 'always'];
const pick = (value, names) => names[value - 1] ?? names.find(name => name === String(value).toLowerCase()) ?? names[0];

export function looks({ presentationOptions: own, isBackground }) {
  own ??= {};
  return {
    echo: own.echo !== false, focus: own.focus === true, clear: own.clear === true,
    reveal: pick(own.reveal, reveals), panel: pick(own.panel, panels),
    problems: pick(own.revealProblems, problems),
    close: own.close === true, tellsReuse: own.showReuseMessage !== false, keepsName: own.preserveTerminalName === true,
    group: typeof own.group === 'string' && own.group ? own.group : undefined, isBackground: !!isBackground,
  };
}

/** The icon and its color, if a task has its own. Tasks in a shell that test something get one, too. */
export function icon({ icon, group, execution }) {
  const inShell = execution && !execution.customExecution && execution.process == null;
  return { icon: icon?.id ?? (inShell && group?._id === 'test' ? 'beaker' : undefined), color: icon?.color };
}

// formatMessageForTerminal of VS Code.
const message = (text, below) => (below ? '\r\n' : '') + '\x1b[0m\x1b[7m * \x1b[0m ' + text + ' \x1b[0m\n\r';

/** The line above the output. */
export function opening(task, plan, folder) {
  const line = plan.custom ? task.name : task.execution.process == null ? plan.args.at(-1) : [plan.executable, ...plan.args].join(' ');
  return message(folder && !plan.custom ? say`Executing task in folder ${folder}: ${line}` : say`Executing task: ${line}`) + '\r\n';
}

/** What the terminal says once the task is done. */
export function closing(plan, code, { panel, tellsReuse }) {
  let text = '';
  if (code) {
    const line = plan.custom ? '' : ` "${plan.executable}${plan.args.map(arg => ` '${arg}'`).join()}"`;
    text += message(`The terminal process${line} terminated with exit code: ${code}.`, true);
  }
  if (panel === 'new') text += message(say('Press any key to close the terminal.'));
  else if (tellsReuse) text += message(say('Terminal will be reused by tasks, press any key to close it.'));
  return text;
}
