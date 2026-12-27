# Debug JavaScript and TypeScript

- [Start](#start)
- [The debug terminal](#the-debug-terminal)
- [Programs that run already](#programs-that-run-already)
- [Write a configuration](#write-a-configuration)
- [TypeScript and other languages that become JavaScript](#typescript-and-other-languages-that-become-javascript)
- [Files that you don't want to see](#files-that-you-dont-want-to-see)
- [What is missing](#what-is-missing)

The app has its own debugger for programs that run in [Node.js](https://nodejs.org). You need Node.js on your `PATH`, but no extension. The page [Debugging](debugging.md) explains breakpoints, values and the Debug Console.

The debugger is in the list of [built-in extensions](built-in-extensions.md) as **JavaScript Debugger**. It is off in [Restricted Mode](trust.md), because it runs the code of the folder. If you install the debugger of VS Code (`ms-vscode.js-debug`), that one takes its place.

## Start

Open a file and press **F5**. It runs at once, without a configuration, and stops at your breakpoints. **Ctrl+F5** runs it without the debugger.

Without such a file, F5 offers the program of the `package.json`.

To debug a script of a `package.json`, click **Debug** above its scripts, or rest the mouse on its name and choose **Debug Script**. The view [NPM Scripts](built-in-extensions.md#scripts-of-a-packagejson) has a button for it, too.

## The debug terminal

Every Node.js program that you start in a **JavaScript Debug Terminal** gets the debugger, also if another program starts it. Use this for test runners, build tools and commands with many arguments.

Open one with **Debug: JavaScript Debug Terminal**, with the button in Run and Debug, or from the arrow beside **+** in the terminal.

**Debug: Toggle Auto Attach** does the same for all terminals. Choose what counts:

| Choice | Which programs get the debugger |
| --- | --- |
| **Always** | All |
| **Smart** | Those in your folder, and well-known test runners and build tools. Other programs in `node_modules` don't |
| **Only With Flag** | Those that you start with `--inspect` |
| **Disabled** | None |

The status bar shows the choice. Terminals that are open already need a [new start](terminal.md) to notice a change.

`npm`, `npx`, `yarn` and `pnpm` don't stop at breakpoints themselves, only the programs that they start.

## Programs that run already

**Debug: Attach to Node Process** lists the Node.js programs of this computer. Choose one to connect. **Disconnect** leaves it running.

To connect by itself, or to another computer, use `"request": "attach"` in a configuration, with `port` and `address`, or with `"processId": "${command:PickProcess}"`.

## Write a configuration

A configuration in [`launch.json`](debugging.md#write-a-configuration) has the type `node`. The file suggests all properties and explains them. These are the most common ones:

| Property | What it does |
| --- | --- |
| `program`, `args` | The file to run, and its arguments |
| `cwd`, `env`, `envFile` | The folder, variables, and a file with variables |
| `runtimeExecutable`, `runtimeArgs` | Another program instead of `node`, such as `npm` with `["run", "start"]` |
| `runtimeVersion` | A version of Node.js that nvm, nvs or fnm has installed |
| `console` | `internalConsole` for the Debug Console, `integratedTerminal` or `externalTerminal` |
| `stopOnEntry` | Stops at the first line |
| `restart` | Connects again when the program starts again |
| `outFiles`, `sourceMaps`, `sourceMapPathOverrides` | Where compiled files are, and how to find their sources |
| `skipFiles` | [Files that you don't want to see](#files-that-you-dont-want-to-see) |

The type `node-terminal` runs a line in the debug terminal: `"command": "npm test"`. The types of VS Code, `pwa-node` for example, mean the same.

These settings count for all configurations:

| Setting | What it does |
| --- | --- |
| `debug.javascript.defaultRuntimeExecutable` | The program that runs your code, `{ "pwa-node": "node" }` at first |
| `debug.javascript.terminalOptions` | Properties for programs in the debug terminal, for example `skipFiles` |
| `debug.javascript.pickAndAttachOptions` | The same for programs that you choose from the list |
| `debug.javascript.codelens.npmScripts` | Where **Debug** is in a `package.json`: above the list with `top`, above each script with `all`, or `never` |
| `debug.javascript.breakOnConditionalError` | Stops if the condition of a breakpoint fails |

## TypeScript and other languages that become JavaScript

Set breakpoints in your own files. The debugger reads the source maps of the files that run, and shows your code, its lines and its names.

This works for compiled files with a map, for bundles, and for tools that compile in memory. Node.js can also run many TypeScript files as they are.

If you start a TypeScript file that has a compiled one, that one runs. Say in `outFiles` where such files are, and use `preLaunchTask` to compile first.

A breakpoint that stays hollow has no code yet. Rest the mouse on it to see why.

## Files that you don't want to see

`skipFiles` is a list of patterns. Steps don't stop in these files, and the call stack shows them in gray. New configurations have `<node_internals>/**`, which are the files of Node.js itself. Add `${workspaceFolder}/node_modules/**` for packages.

Right-click a line of the call stack and choose **Toggle Skipping this File** to skip a file from now on, or to see it again.

## What is missing

- The debugger is only for Node.js. For pages in Chrome and Edge, install an extension that can debug them.
- If a file is an ES module, an exception outside of its functions doesn't count as uncaught. Node.js catches it first and prints it. Turn on **Caught Exceptions** to stop there.
- There are no performance profiles.
