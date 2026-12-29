# Develop an extension

- [Try it in a window of its own](#try-it-in-a-window-of-its-own)
- [Change it and look again](#change-it-and-look-again)
- [Run its tests](#run-its-tests)
- [Write a configuration](#write-a-configuration)
- [Debug its pages](#debug-its-pages)
- [Start such a window yourself](#start-such-a-window-yourself)
- [What is missing](#what-is-missing)

Extensions for Code GPUI are extensions for VS Code. You write them in the same way, and you can try and test them here. You need [Node.js](https://nodejs.org) on your `PATH`.

Other pages are about [tools for extension authors](developer-tools.md) and about [what extensions can do](../host/README.md#compatibility).

## Try it in a window of its own

1. Open the folder of your extension, the one with its `package.json`.
2. If you write it in TypeScript, compile it first, for example with `npm run compile`.
3. Press **F5**.

A second window opens. Its title starts with **[Extension Development Host]**, and your extension runs there. Your other extensions run there, too. If one of them is an installed copy of the same extension, yours takes its place.

Set breakpoints in your own files. The extension stops there from its first line on, also in TypeScript. What it writes to the console is in the Debug Console of the first window. [Debugging](debugging.md) explains the rest.

**Stop** closes the second window. If a file there isn't saved, that window asks you first. Click **Stop** again to close it without an answer. If you close that window yourself, debugging ends.

The second window has your settings. It doesn't add folders to your recent list, and opens the last one again when you come back.

## Change it and look again

After a change, compile and then do one of these:

- Press **Ctrl+Shift+F5** in the first window, or click the round arrow in the toolbar.
- Press **Ctrl+R** in the second window.

The second window stays where it is and loads again, with the new code and all your breakpoints.

## Run its tests

Tests run in such a window as well, so they can use everything in the `vscode` module. They need a module with a function `run` that starts them, as in VS Code:

```js
exports.run = async () => {
  // Start Mocha here, for example. An error means that the tests have failed.
};
```

Start them from a terminal or a script:

```sh
code-gpui --extensionDevelopmentPath=/path/to/extension --extensionTestsPath=/path/to/extension/out/test/suite/index
```

What the tests print comes out in the terminal. The window closes after the last test. The exit code is 0 if all went well, and 1 if not.

Tests start in an empty window, unless you name a folder at the end. They trust that folder, and nothing that they leave in the window comes back. Add `--disable-extensions` to run without your other extensions. With `--user-data-dir` and `--extensions-dir` they don't see your settings either.

The package `@vscode/test-electron` passes these options to a copy of VS Code that it downloads. Give it the path of `code-gpui` as `vscodeExecutablePath` to run your tests here instead.

To stop at breakpoints in the tests, use a configuration.

## Write a configuration

A configuration in [`launch.json`](debugging.md#write-a-configuration) has the type `extensionHost`. The file suggests one for the extension and one for its tests:

```json
{
  "name": "Extension Tests",
  "type": "extensionHost",
  "request": "launch",
  "args": [
    "--extensionDevelopmentPath=${workspaceFolder}",
    "--extensionTestsPath=${workspaceFolder}/out/test/suite/index"
  ],
  "outFiles": ["${workspaceFolder}/out/**/*.js"],
  "preLaunchTask": "${defaultBuildTask}"
}
```

| Property | What it does |
| --- | --- |
| `args` | Options and paths for the second window, as [on the command line](command-line.md). A folder there opens in it |
| `outFiles` | Where the compiled files are |
| `preLaunchTask` | Compiles the extension first |
| `env`, `envFile` | Variables for the window and the extension |
| `runtimeExecutable` | Another copy of the app. Without it, the window is one of the app that you use |
| `debugWebviews` | With `true`, [pages of your extension](#debug-its-pages) are debugged as well |
| `testConfiguration` | [A file with your tests](#tests-with-the-test-cli) |
| `autoAttachChildProcesses` | With `true`, Node.js programs that your extension starts are debugged as well |
| `skipFiles` | [Files that you don't want to see](debugging-javascript.md#files-that-you-dont-want-to-see). The files of the app are among them |

Configurations that you wrote for VS Code work, too.

### Tests with the test CLI

The package `@vscode/test-cli` keeps your tests in a file such as `.vscode-test.mjs`. Name this file instead of the paths in `args`:

```json
{
  "name": "Extension Tests",
  "type": "extensionHost",
  "request": "launch",
  "testConfiguration": "${workspaceFolder}/.vscode-test.mjs"
}
```

If the file has several configurations, you choose one from a list. `testConfigurationLabel` names it at once. The package has to be installed in the folder of the file or above it.

## Debug its pages

On Windows and Linux, write `"debugWebviews": true` in the configuration to stop in the scripts of webviews, views and custom editors, too. The call stack lists each of them, with the title of its document if it has one.

Breakpoints work in the files that a page loads with `asWebviewUri`, also in the sources that a source map names. For a script inside the HTML, open it from **Loaded Scripts**. A page waits until the debugger knows your breakpoints. Notebooks and Markdown previews are such pages, too.

Without a debugger, **Developer: Open Webview Developer Tools** shows the [tools of the browser](developer-tools.md).

## Start such a window yourself

| Option | What it does |
| --- | --- |
| `--extensionDevelopmentPath FOLDER` | Opens the window for this extension. Repeat it for more. A folder with several extensions stands for all of them |
| `--extensionTestsPath MODULE` | Runs these tests, and closes the window after them |
| `--disable-extensions` | Leaves out the extensions that you have installed |
| `--inspect-brk-extensions PORT` | The extensions wait for a debugger that you connect yourself |

In the extension, `context.extensionMode` is `Development` in such a window, and `Test` while tests run.

## What is missing

- The second window can't be on another computer.
- On macOS, `debugWebviews` does nothing. WebKit only has [developer tools](developer-tools.md) in a window of their own.
- An extension for browsers runs in Node.js here, too, as the [compatibility table](../host/README.md#compatibility) says. The debugger reaches it like any other, without `debugWebWorkerHost`.
