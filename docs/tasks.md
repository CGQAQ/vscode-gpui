# Tasks and extension terminals

Use **Tasks: Run Task** to [choose a task](#choose-a-task). **Tasks: Run Build Task** (⇧⌘B) and **Tasks: Run Test Task** filter the list by group. The host starts on demand even if you have no extensions loaded.

The host checks registered task capabilities and task-definition conditions before review and again before starting a task. It resolves local executable locations and editor variables before showing the plan. Extensions using the `taskProblemMatcherStatus` proposal receive start and end events for each watch cycle. Custom terminal execution can finish through a process exit or an explicit completion for the matching task ID.

The **Tasks** panel previews the executable and arguments, working directory and names of overridden environment variables. For a custom execution it shows the extension and task definition. Review them and click **Run** or **Cancel**. This also applies to calls from the VS Code tasks API. Opening a workspace never runs its tasks automatically.

On the desktop, each approved process or shell task runs in a real terminal. Click its pane to type, paste, resize or send **Ctrl+C**. Extension pseudoterminals receive keyboard input and resize events too. Closing a running task terminal cancels that task. Parallel steps have separate terminals. The **Tasks** panel combines the log for the whole group, and problem matchers read the same output.

[Decide how its terminal looks](#decide-how-the-terminal-of-a-task-looks) with `presentation` and `icon`. The workbench retains up to 32 completed task panes.

Watch the output and exit status in **Tasks**, use **Copy Output** to copy it, and click **Stop** or run **Tasks: Terminate Task** to cancel. The same panel is available from **Tasks: Show Task Output**.

On Windows, shell tasks default to Windows PowerShell without a startup profile. You can [choose another shell](#choose-the-shell-for-tasks). Use a process task to pass arguments directly to an executable. **Stop** uses Windows taskkill to end the running task and its child processes. If taskkill is unavailable, only the launched process is stopped.

The scripts of a `package.json` are in the list without any setup, behind **npm**. [Gulp, Grunt and Jake](built-in-extensions.md#gulp-grunt-and-jake) can be there, too.

## Choose a task

The list begins with the tasks that ran last in this workspace, then come those of your `tasks.json` files. Below them is a row for each kind of task that extensions know, such as **npm** or **typescript**. Choose it to see its tasks. **Go back** returns to the first list, and **Show All Tasks...** gets the tasks of all extensions at once.

Each row of a task has buttons. The gear opens the task in its `tasks.json`. For a task of an extension it adds one there first, which you can then change. The cross removes a task from the ones that ran last, and the pin keeps a row at the top of the list.

Some tasks don't say how to find problems in their output. When you choose such a task, a second list offers all the problem matchers. Your choice goes into `tasks.json`, which opens at this place. You can also go on without one, for this time, for this task or for all tasks of its kind.

These settings change the list and what comes with a task:

| Setting | What it does |
| --- | --- |
| `task.quickOpen.history` | How many of the last tasks are at the top, `30` at most. With `0` there are none |
| `task.quickOpen.detail` | `false` leaves out the second line with the `detail` of a task |
| `task.quickOpen.skip` | `true` runs a task without the list if it is the only one |
| `task.quickOpen.showAll` | `true` shows the tasks of all extensions at once. This can take longer |
| `task.autoDetect` | `off` doesn't ask extensions for their tasks. Those that `tasks.json` names still work |
| `task.problemMatchers.neverPrompt` | `true` never asks how to find problems. `{ "shell": true }` leaves out the question for one kind of task |
| `task.saveBeforeRun` | `always` saves your files before a task, `never` does not and `prompt` asks. Files without a name are left out |
| `task.notifyWindowOnTaskCompletion` | When a task ends that ran for this many milliseconds and you use another program, the system shows a notification. `0` is for every task, `-1` for none. It is `60000` at first, one minute |
| `task.verboseLogging` | `true` writes every step of a task to [its log](#see-what-happened) |

## Configure tasks

In a trusted workspace, run **Tasks: Configure Task** and choose a folder or the saved workspace. Pick an existing task to jump to its definition. To add one, create a shell or process task, or use **Configure Detected Task** to choose a definition from an enabled provider. Review the destination and proposed change before choosing **Save Task Configuration**.

Use **Tasks: Configure Default Build Task** or **Tasks: Configure Default Test Task** to choose a default for that file. **Clear Default** leaves the tasks in place. Saving preserves comments and defaults in other files. Running the task still requires a separate review.

Save any edits to the configuration before you begin. If the file changes during review, reopen the command. Automatic edits support UTF-8 JSON with comments up to 2 MiB and 4,096 tasks. Edit conditional defaults and complex provider definitions directly in the configuration file.

**Tasks: Open Workspace Tasks** goes to the tasks in a saved `.code-workspace` file. If it has none yet, you can create the first one.

## Your own tasks

Run **Tasks: Open User Tasks** to keep tasks that you want in every folder. They are in `tasks.json` in your profile folder and look like the ones of a project. The list of **Tasks: Run Task** shows them with the word **User**. They start in the first folder unless `options.cwd` says otherwise, and you review them like all others.

If a project has a task with the same name, `dependsOn` and launch configurations in the project mean that one. If it has none, launch configurations can use yours. A default build or test task of the project also comes before yours. Your own tasks never start when a folder opens.

## Build, test, clean and rebuild

Put a task into a group with `"group": "build"`, `"test"`, `"clean"` or `"rebuild"`. **Tasks: Run Build Task**, **Run Test Task**, **Run Clean Task** and **Run Rebuild Task** list the tasks of their group. A default task of the group goes straight to its review.

A default can count for some files only. With `"group": { "kind": "build", "isDefault": "**/*.cpp" }` on one task and `"**/*.ts"` on another, **Tasks: Run Build Task** takes the one for the file in front.

## Review folder-open tasks

Set `"runOptions": { "runOn": "folderOpen" }` on a task in a local folder or saved workspace configuration. When you open a trusted workspace, the Tasks panel offers these tasks for review. Use **Tasks: Manage Automatic Tasks** to review or skip a task, skip all pending tasks in this window or turn off prompts across workspaces.

Choosing **Review** shows the normal execution approval for the selected task. Check the command, arguments and folder before choosing **Run**. Changes to the task file, workspace or trust can invalidate a pending review.

Set `"task.allowAutomaticTasks": "off"` in user settings to suppress prompts globally. The `"on"` setting enables prompts and still requires approval. Discovery offers up to 256 tasks. Provider tasks need a local configuration entry.

## Tasks for a new worktree

Set `"runOptions": { "runOn": "worktreeCreated" }` on a task that prepares a new [worktree](git.md#worktrees), such as one that installs packages:

```json
{
  "label": "Install",
  "type": "shell",
  "command": "npm ci",
  "runOptions": { "runOn": "worktreeCreated" }
}
```

After **Git: Create Worktree…** each of these tasks asks with its command and folder before it runs. It runs in the folder of the worktree, once the [ignored files](git.md#worktrees) are there. `${workspaceFolder}` still means the folder that is open. The tasks it depends on don't run, and a task that only has `dependsOn` is left out.

With `"task.allowAutomaticTasks": "off"` nothing is offered.

## Decide how the terminal of a task looks

A terminal begins with the command that it runs. Once the task is done, it says how a task failed and stays until you press a key in it. The next task goes on below the text of the last one. Change this with `presentation` in a task, or at the top of the file for all of them.

| Property | What it does |
| --- | --- |
| `reveal` | `always` shows the terminal, `never` leaves the panel as it is. `silent` shows it only if the task fails or a problem matcher finds an error. |
| `revealProblems` | `always` shows **Problems** when the task starts, `onProblem` when a matcher finds something. The usual `never` does not. |
| `focus` | The terminal takes the keyboard. |
| `echo` | `false` leaves out the line with the command. |
| `showReuseMessage` | `false` leaves out the line about the next key. A key still closes the terminal. |
| `panel` | `shared` uses the terminal of any task that is done, `dedicated` only that of the same task. `new` gets a new one each time. |
| `clear` | Begins with an empty terminal. |
| `group` | Tasks with the same text here run side by side. |
| `close` | Closes the terminal when the task ends. |
| `preserveTerminalName` | The name of the terminal stays the name of the task, without how it ended. |

`"icon": { "id": "rocket", "color": "terminal.ansiGreen" }` gives the terminal of a task an icon and a color.

## Run tasks together

Use **Tasks: Run Task** again while a build or watcher is running. Each run has its own approvals, output, exit status and terminal. If another request arrives while you are reading a command, the current review stays on screen. Use the selector in the Tasks panel to switch between pending reviews, running tasks and recent results. Each entry includes its run number and source.

**Tasks: Show Running Tasks** lists active runs. Choose **Tasks: Terminate Task** to stop one, or **Tasks: Terminate All Tasks** to stop all groups, including pending reviews and debugger watches. **Tasks: Restart All Running Tasks** requests fresh approvals for standalone tasks. Debugger watches belong to their own launch and finish independently.

By default you can run one instance of each root task at a time. To allow two copies of the same task, add `"runOptions": { "instanceLimit": 2 }` to its definition. Pending reviews reserve slots too.

If all of them are in use, you can choose which one to end, so that the task starts again. `"instancePolicy"` in `runOptions` decides in advance: `terminateNewest`, `terminateOldest`, `warn` for a message, or `silent` for nothing. The usual one is `prompt`.

A dependency shared by two independently reviewed groups runs separately in each group.

## Repeat a task

Choose **Tasks: Rerun Last Task** to repeat the last standalone task or group started during this extension host session. If the history is empty, the task picker opens. Choose **Tasks: Restart Running Task** to choose a standalone run and review a fresh one. The **Restart** and **Rerun** buttons in the panel operate on the selected run. A build owned by a debug session stays under debugger control.

Press **Ctrl+Shift+R** in the terminal of a task to run that task again, even if you started others since. A task that still runs ends first. If the terminal belongs to a group of tasks, the whole group runs again.

The workbench fetches configured and provider tasks again in the original folder. If the task is missing or ambiguous, select it again. For tasks created directly by an extension, the original execution definition supplies the next plan. You approve each run. Inputs are asked again, too, with your last answer. With `"runOptions": { "reevaluateOnRerun": false }` the task runs with the same values as before, without questions. If its command changed in the file, the questions come again.

To restart a particular task from the keyboard, add a binding like this to your user `keybindings.json`. Replace `Watch` with the exact label. The shortcut leaves a different running task alone.

```json
{
  "key": "ctrl+alt+r",
  "command": "workbench.action.tasks.restartTask",
  "args": "Watch"
}
```

Use `workbench.action.tasks.runTask` with the same argument to start the task, or `workbench.action.tasks.reRunTask` without arguments to repeat the last one.

## Debug tasks

In `.vscode/launch.json`, set `preLaunchTask` to a task label such as `Build`, a task definition, or `${defaultBuildTask}`. Use `postDebugTask` for a task to offer when the session finishes. Both go through command review, including their dependencies. A declined or cancelled prerequisite stops the launch. After a failed one, Code GPUI asks whether to start the program anyway. Set `debug.onTaskErrors` to [decide in advance](debugging.md#what-happens-around-a-program).

### Wait for a background build

Add this task to the `tasks` array in `.vscode/tasks.json` and set `"preLaunchTask": "Watch"` in your launch configuration.

```json
{
  "label": "Watch",
  "type": "process",
  "command": "tsc",
  "args": ["--watch"],
  "isBackground": true,
  "problemMatcher": "$tsc-watch"
}
```

The debugger waits for the initial compilation to finish. It keeps the watcher running during the session and stops it before the post-debug task. When you run the watcher on its own, use **Stop** to finish it.

For another compiler, use a problem matcher with a `background` section. Set `beginsPattern` and `endsPattern` to regular expressions that identify the start and end of a build. Set `activeOnStart` to true if the first build starts without a message. Such a matcher needs a `pattern` too. For a program that prints no problems, take any of the names, like `"pattern": "$gcc"`.

## Multiple folders

The task picker reads each folder’s `.vscode/tasks.json` and the `tasks` object of a saved `.code-workspace` file. A folder task resolves dependencies in that folder first. Workspace and global tasks start in the first folder unless `options.cwd` overrides it. Use `${workspaceFolder:Web}` to refer to the folder named **Web** from another task. Check the resolved directory in the review panel before running.

## Try a workspace task

Create a file named `.vscode/tasks.json` in a scratch project.

```jsonc
{
  "version": "2.0.0",
  "tasks": [
    {
      "label": "Print workspace name",
      "type": "process",
      "command": "node",
      "args": ["-e", "console.log('Project', process.argv[1])", "--", "${workspaceFolderBasename}"],
      "group": "build"
    },
    {
      "label": "Print a custom greeting",
      "type": "gpui-greeting",
      "text": "Hello from tasks.json"
    }
  ]
}
```

The first task works without an extension. To resolve the second task, load the [Greeting Task extension](../examples/tasks-extension). It contributes a provider and an additional task named **Say hello**. The **GPUI: Run Greeting Task** command exercises `vscode.tasks.fetchTasks` and `executeTask`.

## Ask for input before running

Use `promptString` for text or `pickString` for a list. In `.vscode/tasks.json`, put `inputs` next to `tasks`. For a debug launch, put `inputs` next to `configurations` in `.vscode/launch.json`. A saved workspace can define its own inputs inside its `tasks` and `launch` sections.

```json
{
  "version": "2.0.0",
  "tasks": [{
    "label": "Run tests",
    "type": "process",
    "command": "cargo",
    "args": ["test", "--profile", "${input:profile}", "${input:filter}"]
  }],
  "inputs": [
    { "id": "profile", "type": "pickString", "description": "Build profile", "options": [{ "label": "Development", "value": "dev" }, "release"], "default": "dev" },
    { "id": "filter", "type": "promptString", "description": "Test name", "default": "" }
  ]
}
```

Each input is requested once per configuration per run, including dependencies. **Escape** cancels the run. The next time, the question begins with your last answer. Check the resolved command and arguments in **Tasks** before approving.

Add `"password": true` to a `promptString` to hide what you type. The review, the log and the terminal show `${input:…}` in place of a password, and nobody keeps it for the next time. The program gets the password in its arguments or variables, and other programs of yours can see those.

### Variables

Tasks and launch configurations know the variables of VS Code, among them `${workspaceFolder}`, `${file}` with its parts, `${lineNumber}`, `${columnNumber}`, `${selectedText}`, `${userHome}`, `${env:NAME}`, `${config:editor.fontSize}`, `${extensionInstallFolder:publisher.name}` and `${execPath}`. One with another name stays as it is, so that a shell can read it.

### Get a value from an extension

A `command` input calls a registered command. For example, an extension that provides `example.chooseTarget` can receive a single JSON argument and return the target name as a string. Reference this definition with `${input:target}`.

```json
{
  "id": "target",
  "type": "command",
  "command": "example.chooseTarget",
  "args": { "kind": "application" }
}
```

Direct variables such as `${command:example.chooseTarget}` pass the launch configuration or a list of task variables. The **Tasks** panel shows the command ID, argument and workspace for review. **Run Command** runs that command immediately. It may change your workspace before the final task review. **Cancel** rejects the command. **Stop Waiting** ignores any late result and cancels the launch or task. It cannot undo work the extension has already done.

The command must return a string. A cancelled picker or missing result stops the launch. A task still needs separate approval once its arguments have been resolved.

## Run a group of tasks

Add a compound task to the `tasks` array to combine existing task labels.

```json
{
  "label": "Check and build",
  "dependsOrder": "sequence",
  "dependsOn": ["Check", "Build"]
}
```

The workbench asks you to review every executable before starting any of them. Use **Approve & Continue**, then **Run All**. Cancelling any review skips the entire group. Dependencies run in parallel by default. Set `dependsOrder` to `sequence` for ordered work. A parent with its own command runs that command after its dependencies succeed. Shared prerequisites run once. The panel combines their logs. A failed step stops its siblings and skips dependent commands.

References can use a label or a task definition. A task marked `"hide": true` can be a dependency without appearing in the picker. A group can contain up to 64 tasks. The runner rejects circular, ambiguous or missing dependencies. A background dependency or debug hook requires a readiness matcher.

## Show compiler errors in Problems

A folder with a `tsconfig.json` has tasks to build and to watch the project, [without a `tasks.json`](typescript.md#build-a-project). To name one yourself, add it like this. It replaces the one in the list:

```json
{
  "label": "Compile",
  "type": "typescript",
  "tsconfig": "tsconfig.json",
  "problemMatcher": ["$tsc"]
}
```

Set `"problemMatcher": "$tsc"` on a TypeScript build task to populate **Problems** while the compiler runs. Others are `$tsc-watch`, `$gcc`, `$msCompile`, `$lessCompile`, `$gulp-tsc`, `$jshint`, `$jshint-stylish`, `$eslint-compact`, `$eslint-stylish`, `$go` and those of extensions. A matcher of your own has one regular expression or a list of them, for output that needs several lines for one problem. It can start from another one: `{ "base": "$gcc", "fileLocation": ["relative", "${workspaceFolder}/build"] }`. If something is wrong with a matcher, a message says what, and the task runs without it.

For a tool that prints a filename followed by several lines like `12:4 warning Unused variable`, use a repeating last pattern. Each match inherits the filename.

```json
{
  "problemMatcher": {
    "owner": "checker",
    "fileLocation": "relative",
    "pattern": [
      { "regexp": "^File: (.+)$", "file": 1 },
      { "regexp": "^(\\d+):(\\d+) (warning|error) (.+)$", "line": 1, "column": 2, "severity": 3, "message": 4, "loop": true }
    ]
  }
}
```

If a compiler prints only a filename or the end of a path, set `"fileLocation": "search"` in the matcher. For example, `"fileLocation": ["search", { "include": ["${workspaceFolder:Library}/src", "${cwd}"], "exclude": "${workspaceFolder:Library}/src/build" }]` searches the Library source tree first and skips the build directory.

Use directory paths inside the workspace. The lookup skips symlinks, visits directories in the specified order and uses the first matching filename or path suffix. A miss keeps the original diagnostic path. Each watch build refreshes its index. A scan stops with a warning at 32,768 entries, 8 MiB of path text or two seconds.

When the task runs again, its earlier problems stay until the new run is done. A file without problems then leaves the list. The problems of an extension stay, unless the `owner` of the matcher has the name of its list: then the task takes over the files that it reports.

Lines with more than 4,096 characters and expressions that take too long are skipped.

## Quotes in arguments

A shell task can have its arguments in `args`. One with a blank gets the strong quotes of the shell, `'` for Bash and PowerShell and `"` for the Command Prompt. To decide yourself, write `{ "value": "a $b", "quoting": "weak" }`. `escape` puts the escape character of the shell before each special one, `strong` keeps the text as it is, and in `weak` quotes the shell still fills in variables. For a shell that Code GPUI does not know, describe the quotes in `options.shell.quoting`.

## Choose the shell for tasks

Shell tasks that don't name a shell of their own run in the one of `terminal.integrated.automationProfile.windows`, `.osx` or `.linux` in your user settings:

```json
"terminal.integrated.automationProfile.windows": {
  "path": "C:\\Program Files\\Git\\bin\\bash.exe",
  "args": ["-l"],
  "env": { "CI": "true" }
}
```

Code GPUI adds the flag that runs a command: `-c`, `-Command` for PowerShell, or `/d /c` for the Command Prompt. The review before a task shows the whole command. The setting has no effect in the settings of a folder.

## See what happened

**Tasks: Show Task Log** opens a log in [Output](output.md). It says when each task started, how it ended, and what is wrong with a `tasks.json` that cannot be read. The output of the tasks is in their terminals and in the Tasks panel.

## Coverage

- Local JSONC tasks use version 2.0.0, including process and shell tasks, group selection, environment, working directory, shell choice and common workspace, environment and active-file variables. A `windows`, `osx` or `linux` section in a task can change its command, arguments, options and `presentation`, but not its label or group. At the top of the file it can also have `tasks` of its own. Files of the version 0.1.0 are not read. Shell command lines are evaluated by the configured shell. Process arguments are passed directly.
- The host uses the Code - OSS task APIs for provider activation, discovery, resolution, execution, task start and end, process start and end, and termination. It supports `ProcessExecution`, `ShellExecution` and `CustomExecution`. Custom executions use extension pseudoterminals. Each group has a separate plain-text log with up to 2,000 lines and 1 MiB of text. The panel retains up to 16 finished runs. High-volume output may be truncated.
- As in VS Code, `promptOnClose` has no effect. `terminal.integrated.confirmOnExit` decides whether a window [asks about running terminals](terminal.md). The desktop PTY combines stdout and stderr. A standalone host without a desktop terminal uses separate output pipes and closed stdin.
- Extensions can use `vscode.window.createTerminal` for a local process or a pseudoterminal. GPUI renders these sessions alongside **Shell**. The bridge handles open, show, hide, selection, keyboard input, `sendText`, resize, process ID, exit and disposal. The editor's own local shell is independent of the extension host, but gets the variables that extensions [add to shells](terminal.md#choose-the-shell-and-its-environment). Contributed profiles, links in extension terminals and environment collections are supported. Collections [stay after a restart](terminal.md#choose-the-shell-and-its-environment), unless the extension says no. Extensions can split a terminal beside a parent terminal or the active pane.

Only load trusted extensions. Task approval applies to the tasks API. Extensions can also start their own processes and terminals with your account's permissions. Closing the workbench or restarting its host ends the current task and extension terminals.

## Shell integration

Extension-created interactive Bash and Zsh sessions under `/bin` and `/usr/bin` use Code - OSS shell integration. Wait for `window.onDidChangeTerminalShellIntegration` before using `terminal.shellIntegration`. Extensions can run a command with `executeCommand`, stream its output with `execution.read()`, and observe the working directory and exit code.

The bridge keeps the workbench's own local shell independent. Windows shells, custom pseudoterminals, noninteractive commands and terminals with `strictEnv` skip the integration scripts.
