# Node extension host

Extensions run in a Node.js process beside the window. This page is for people who work on that process, and for authors who want to know [what their extension can use](#compatibility).

The process has the [extension host of Code - OSS 1.150.0](https://github.com/microsoft/vscode/tree/1.150.0/src/vs/workbench/api) inside. So the module `vscode`, its types, its checks and the way extensions start are those of VS Code. The files in [`src`](src) are what stands behind them: they answer the calls of extensions and talk to the window. The window is written in Rust. It owns the open files and draws everything but web pages.

**An extension is a program with the rights of your account.** The process of its own keeps a crash away from the window, but it is no protection. Until a folder is trusted, only extensions run that [support Restricted Mode](../docs/extensions.md#extensions-in-restricted-mode). If you start the host by hand, without the window, it takes every folder as trusted.

## Build and test

You need Node.js 24, npm, curl and tar. From the main folder of the project:

```sh
npm ci --prefix host
npm run build --prefix host
npm test --prefix host
cargo run -- . --extension examples/workbench-extension
```

Open a file and run **GPUI: Inspect Active Document** to see the example at work. `--extension` takes a folder or a VSIX file and can be there several times. A folder needs the manifest, the built program and the modules that it uses at run time. The host never runs the install scripts of an extension.

The first build loads the sources of Code - OSS from GitHub into `.cache` and checks their SHA-256. The result is in `dist`. `CODE_GPUI_NODE` names another Node.js for the app, and `CODE_GPUI_DATA_DIR` another place for its data than `~/.code-gpui`.

| In `host` | What it does |
| --- | --- |
| `node --test test/completion.test.mjs` | Runs one file of tests. They start the real process with folders of their own |
| `npm run test:protocol` | Runs all tests, and checks that every call of the protocol has an answer and that the tests make it. The lists are in [coverage.md](protocol/coverage.md) |
| `npm run test:upstream` | Runs some of [Microsoft's example extensions](https://github.com/microsoft/vscode-extension-samples/tree/ea85cf9019d7d777b666445e6988a712096e0cd9) without changes. It loads them from the network once |
| `node ../scripts/api-tests.mjs` | Runs [the tests that VS Code has for its API](../scripts/README.md#tests-of-the-extension-api) in the app |

Some files are made from the sources of Code - OSS. Run these after a change of the release:

| Command | Writes |
| --- | --- |
| `npm run languages`, `npm run rules` | [Languages](src/languages.json) with their comments and snippets, and the [rules for Enter and brackets](src/language-rules.json) |
| `npm run themes` | [Color themes](src/themes.json), and the usual value of every color |
| `npm run words` | The tables of texts that language packs translate: [one for the window](../src/workbench/locale/words.json), [one for its settings](../src/workbench/locale/settings.json) and [one for the host](src/words.json). Also run it after you changed texts of the app |
| `npm run parity`, `npm run keys` | Lists of [commands and settings](protocol/parity.md), and of [shortcuts](protocol/keys.md) |
| `npm run menus`, `npm run conditions` | Lists of [menus](protocol/menus.md), and of [names in conditions](protocol/conditions.md) |
| `npm run settings` | The [comparison of the settings](protocol/settings.md) with what VS Code registers, and the [list](../src/workbench/settings/registered.json) that the Settings page takes scopes, limits and usual values from. A setting that differs on purpose needs an entry in [the reasons](protocol/setting-reasons.mjs) |
| `npm run record:protocol` | The numbers of a complete run of the tests in the roadmap |

[Packages](../scripts/README.md) hold `dist`, the npm modules that the host needs at run time, and the [license of Code - OSS](CODE-OSS-LICENSE.txt).

### Texts for people

A text that the host shows to people goes through `say` of [words.mjs](src/words.mjs), as in `say('Deny')`, or `` say`Manage '${name}'` `` with names in it. Use the words of VS Code where it has a text for the same thing, because only these can be translated. Names that a program compares or that extensions read stay as they are.

The bundled modules of Code - OSS look up their own texts. [build-words.mjs](build-words.mjs) gives each of them a `localize` that knows its module.

Schemas and descriptions of settings are made during the build, in English. [build-schemas.mjs](build-schemas.mjs) also writes down which module each text is from. With a language pack, [schema-texts.mjs](src/schema-texts.mjs) replaces the texts when a schema is read, but never names and values. The window has the names of the descriptions in a table of its own. `described` in [ui-words.mjs](ui-words.mjs) leaves out sentences that would be wrong here, so these settings keep our own words.

## How it works

- [host.mjs](src/host.mjs) puts the services together, and starts both sides of VS Code's protocol in one process: the extension host itself, and in place of VS Code's window our services.
- The services talk to the window with [lines of JSON](#gpui-protocol).
- Extensions for browsers, and those in `extensions.experimental.affinity`, run in more processes of the same file ([apart](src/apart)). [routes.mjs](src/apart/routes.mjs) says which process a call is for. Look there when you use a new `ExtHost…` method.
- Pages of extensions are web views of the system. Their files have addresses that begin with `vscode-resource://local/` on macOS and `https://vscode-resource.local/` on Windows. The app answers them itself.
- [Scope rules](protocol/scope.mjs) name the calls that are left out, such as those of the chat.

### The server for remote folders

[`build-server.mjs`](build-server.mjs) bundles the server that VS Code runs on another computer. It comes from the pinned archive and stays in `host/.cache`. It never becomes part of the app. The tests build it when they need it.

```sh
node host/build-server.mjs --start
```

This starts the server on a free port of `127.0.0.1` and prints its port, token and folder. Press Ctrl+C to stop it. The [test extension](test/remote-fixture/extension.cjs) has a resolver for the prefix `test` and starts the same server. The server stands for another computer, so it has its own home and temporary folders, and `CODE_GPUI_SIDE` is `there` in its environment. Its terminals are pipes without a screen, and a small program stands in for ripgrep. Agents, telemetry and the web page are left out.

### Windows for remote folders

A path of another computer starts with a mark that contains the character NUL (`src/remote.rs`). No system accepts that in a file name, so code that knows nothing about remote folders fails and never takes a file or a program of this computer by mistake. Extensions and files on the disk only see addresses such as `vscode-remote://ssh-remote+box/work`.

- `src/disk.rs` reads, writes and lists files here and there. The thread that draws the window never waits for an answer.
- `remote::here(path, what)` comes before everything that starts a program or uses the disk of this computer. For a remote folder it gives an error that the window shows.
- [`link.mjs`](src/remote/link.mjs) is a process of its own for each remote computer. It speaks VS Code's protocol with the server and connects again if the network was away.
- An extension runs here or in the server over there ([`choice.mjs`](src/remote/choice.mjs)). For the window, the host over there is one more beside those of this computer ([`host.mjs`](src/remote/host.mjs)).
- Nothing of the folder runs on this computer, also when the user trusts it: `trust.trusted` stays off in such a window, and `is_trusted()` has the user's answer. [`restricted.mjs`](src/restricted.mjs) and `src/workbench/restricted.rs` say what is open. A new message for something over there needs an entry in both.
- Each folder has extensions of its own, so a new window takes the one that finds the computer from a folder that has it already (`src/installed/reaching.rs`).
- The recent list, the list of open windows and the memory of trust keep addresses, never the mark.

`cargo test guard` fails if a file that already serves remote folders uses `std::fs` or `Command` in a new place. The desktop workflows with `REMOTE_` in their names use folders of the server above.

## Bundled language services

These are extensions, too. The build takes them from the sources of Code - OSS, or they use the same libraries. Those for JavaScript and TypeScript, for notebooks and for Git need a trusted folder. Turn one off with its setting, and open the folder again or restart the extension host.

| For | Setting | Where |
| --- | --- | --- |
| [JavaScript and TypeScript](../docs/typescript.md) | `codeGPUI.typescript.enabled` | The extension of VS Code, from [build-typescript.mjs](build-typescript.mjs), with TypeScript 5.9.3. The file lists what differs |
| [JSON](../docs/json.md) | `codeGPUI.json.enabled` | [builtin/json](builtin/json) |
| [CSS, SCSS and Less](../docs/web-languages.md#css-scss-and-less) | `codeGPUI.css.enabled` | [builtin/css](builtin/css) |
| [HTML](../docs/web-languages.md#html) | `codeGPUI.html.enabled` | [builtin/html](builtin/html). [embedded.mjs](builtin/html/embedded.mjs) finds the styles and scripts in a page and gives them to the services for CSS and TypeScript |
| [Emmet](../docs/web-languages.md#emmet) | `codeGPUI.emmet.enabled` | The extension of VS Code, from [build-emmet.mjs](build-emmet.mjs) |
| [Markdown](../docs/markdown.md) | `codeGPUI.markdown.enabled` | [markdown](markdown) for links, headings and names. The previews are those of VS Code, from [build-markdown.mjs](build-markdown.mjs) |
| [Jupyter notebooks](../docs/notebooks.md) | `codeGPUI.notebooks.enabled` | The extension that reads and writes the files, from [build-notebooks.mjs](build-notebooks.mjs) |
| [Git](../docs/git.md#extensions-that-use-git) | `git.enabled` | [src/git](src/git), with version 1 of the API of `vscode.git` and its commands `git.api.*` |
| [Small extensions of VS Code](../docs/built-in-extensions.md) | Disable them in the Extensions view | [build-extensions.mjs](build-extensions.mjs) |

JSON, CSS and HTML each have a [worker](builtin/language.cjs). A question to it has three seconds, and a text can have 2,097,152 characters. The services know unsaved text. They never run code of a page.

The window finds the repositories and runs each Git process, also for `vscode.git`, so that Git can ask for a password there. The extension reads the state again when the window tells it about a change, and after each command `git.*` of another extension.

## Compatibility

Extensions get the whole module `vscode` of version 1.150.0. Every call that isn't [out of scope](../ROADMAP.md#scope) has an answer, and the tests that VS Code has for its API pass but for a few. This table says what does less than in VS Code, or something else.

| Area | What is different |
| --- | --- |
| Chat | There is none, and `vscode.chat` is undefined. `vscode.lm` works with [models and tools of extensions](#language-models-and-tools) |
| Accounts | `authentication.getSession` needs an extension that brings the account. `github` and `microsoft` are not built in |
| Telemetry | `env.isTelemetryEnabled` is always `false`. `env.machineId` is a [random number](../docs/extensions.md#the-number-of-your-installation) |
| Clipboard | `env.clipboard` asks the user before each read and each write |
| Tasks | `tasks.executeTask` asks before each run |
| Links | `env.openExternal` asks, unless the user trusts the site. For other programs than the browser it asks every time |
| Edits | `workspace.applyEdit` asks before something gets lost: see [Edit files](#edit-files) |
| Language servers | They work. A server that is a program of its own has to be there for the system of the user |
| Search program | `rg` is [where VS Code has it](#the-search-program), but it is a program of its own. `-P` knows lookaround and references to groups, not all of PCRE2 |
| Native modules | They have to fit the Node.js of the app, not the one of VS Code |
| Restricted Mode | No terminals, tasks, tests, notebooks, debugging, browser tabs and forwarded ports |
| Folders on other computers | Extensions run [on the side that their manifest says](../docs/remote.md#extensions-on-the-other-computer). Those over there can't use language models, and only they get the API of Git |
| Virtual workspaces | [Folders of a `FileSystemProvider`](../docs/virtual-folders.md) have no Git, no shells and no forwarded ports |
| Editors on the screen | `window.visibleTextEditors` also has the output, peeks and both sides of comparisons. There, `TextEditor.options` changes nothing. The small comparison below a changed line and the merge editor aren't in it |
| Comments | Commenting ranges are not asked for the cells of a notebook. A comparison in one column has comments for the modified text only, as in VS Code |
| Gray suggestions | While the list of suggestions is open, this text only shows if the selected suggestion keeps the letters that are there |
| Pages | A hidden page always keeps its content, also without `retainContextWhenHidden`. `portMapping` only works with the same port on both sides on macOS. On Linux an [installed browser](../docs/extension-ui.md#pages-on-linux) draws them |
| Dialogs | macOS shows no titles above its dialogs, as in VS Code. On Linux, one dialog can't choose files and folders together |
| Pages with a debugger | [`debugWebviews`](../docs/extension-development.md#debug-its-pages) does nothing on macOS |
| Terminals | The Command Prompt of Windows has no shell integration, as in VS Code. `creationOptions.env` of the user's own terminals is left out |
| `extensions.onDidChange` | Fires for extensions that the user installs or turns on. After an update, or without one of them, [all start again](../docs/install-extensions.md#when-extensions-restart) |
| Settings | Names with `password`, `token` and the like are not on the Settings page. They work in the file |
| Icons | `contributes.icons` can have 2,048 icons in all extensions together |
| Shortcuts | [Keys by their place](../docs/shortcuts.md#name-a-key-by-its-place), such as `[KeyA]`, are those of the United States on Linux, whatever the layout is |
| MCP servers | The user can look at [what a server offers](../docs/extension-services.md#inspect-an-mcp-server). Nothing uses its tools |

These lists name what is missing one by one: [menus](protocol/menus.md#menus-of-extensions), [names in conditions](protocol/conditions.md), [commands and settings](protocol/parity.md). The commands of VS Code have the same names here, and an extension can run them. Exceptions are those for trust, for the transfer of profiles and for quitting the app. A command that starts something ends when it has started, not when its dialog closes.

If an extension fails, open **Output** for its errors. **Developer: Show Running Extensions** says what started it, how long that took and what it didn't catch.

### Limits

| What | Limit |
| --- | --- |
| A text that an extension opens | 50 MiB. Files of a `FileSystemProvider` or a content provider: 16 MiB |
| `TextEditor.setDecorations` | 100,000 ranges for a call |
| File decorations | A provider has five seconds for up to 64 files |
| `onWillSaveTextDocument`, formatters | The user can [skip](../docs/saving.md) a slow one |
| `onWillCreateFiles`, `onWillRenameFiles`, `onWillDeleteFiles` | `files.participants.timeout`, usually 60 seconds. After three seconds the user can go on without the extension |
| Snippets | 2 MiB for a file, and 16 MiB for all |
| Texts of language packs | 2 MiB for a file |
| Pages after a restart | `setState` and serializers can keep 1 MiB for a page, for 16 pages |

### Proposed interfaces

An extension that lists a proposal in `enabledApiProposals` can use it here, too. The tests cover these:

| Proposal | What works |
| --- | --- |
| `resolvers` | [Folders on other computers](../docs/remote.md), and a [check of a connection](../docs/network.md#check-a-connection-of-an-extension) |
| `browser` | [Browser tabs](../docs/browser.md). After a question, a session for developer tools speaks with the page through VS Code's own proxy, as [browser-tools.mjs](src/browser-tools.mjs) says. It gets the domains that are about a page, in [tools.rs](../src/webview/tools.rs), also for frames and workers. Methods that reach further, such as `Network.getAllCookies`, are errors. Messages for a page without a `sessionId` go to a part that only reads, [browser-reader.mjs](src/browser-reader.mjs). On macOS a session has only this part: it can't run scripts, and it sees no frames and no shadow roots. On Linux an [installed browser](../docs/browser.md#on-linux) draws the tabs |
| `editorInsets` | [Pages between the lines](#pages-between-lines) of a text |
| `customTextEditorNavigation` | Symbols, breadcrumbs and **Go to Line** in an editor of an extension |
| `tunnels`, `tunnelFactory`, `portsAttributes` | [Forward ports](../docs/network.md#forward-a-port) of this computer, up to 32 |
| `speech` | [Dictation and reading aloud](../docs/extension-services.md#speech) |
| `chatProvider`, `embeddings`, `aiRelatedInformation`, `aiTextSearchProvider`, `aiSettingsSearch` | [Services with a question before each use](../docs/extension-services.md) |
| `mcpServerDefinitions`, `mcpToolDefinitions` | The inspection of a server |
| `shareProvider`, `externalUriOpener` | **Share**, and a choice of who opens a web address |
| `terminalCompletionProvider`, `terminalQuickFixProvider` | [Suggestions](../docs/terminal.md#suggestions-while-you-type) and [fixes](../docs/terminal-fixes.md) in terminals |
| `scmHistoryProvider`, `scmArtifactProvider`, `scmValidation`, `scmProviderOptions`, `quickDiffProvider`, `textEditorDiffInformation` | The graph, branches and tags of a repository, hints below its message, and changed lines |
| `findTextInFiles`, `findTextInFiles2`, `textSearchProvider2` | Search in files, and in files of a provider |
| `fileSearchProvider`, `textSearchProvider` | [Search in a folder](../docs/virtual-folders.md#search) that the extension provides |
| `contribViewsRemote`, `contribRemoteHelp` | [Views and help](../docs/remote.md#for-extension-authors) in Remote Explorer |
| `contribAccessibilityHelpContent` | [Help for a view or an editor](../docs/accessibility.md#help-that-extensions-bring) |
| `documentSyntaxHighlighting`, `tokenInformation` | The colors and the kind of a word in open texts of up to 2 MiB |
| `workspaceEditUndoStops`, `structuralDiff`, `diffCommand` | Edits in steps, and comparisons of texts |
| `notebookKernelSource`, `notebookVariableProvider`, `notebookMessaging`, `notebookReplDocument`, `notebookExecution` | [Kernels, variables and the REPL](../docs/notebooks.md) |
| `testRelatedCode` | [From code to its tests](../docs/testing.md#from-code-to-its-tests-and-back), and back |
| `testObserver`, `debugVisualization` | Results of tests of other extensions, and views for a value while a program is paused |
| `environmentPower`, `envIsConnectionMetered` | Battery, sleep and lock on Windows and macOS, and [connections that cost by volume](../docs/extensions.md#save-data-on-a-metered-connection) |
| `profileContentHandlers`, `canonicalUriProvider`, `editSessionIdentityProvider` | Transfer of [profiles](../docs/profiles.md), and [names of folders](../docs/extension-services.md#names-of-folders) |

### Language models and tools

There is no chat view. Check for `vscode.chat` before you use it, and bring a page of your own if you need one.

- Declare `languageModelChatProviders` in the manifest and call `vscode.lm.registerLanguageModelChatProvider`. The extension starts when another one asks for its models. With `requiresAuthorization` on a model, the user is asked before another extension sends something.
- `context.languageModelAccessInformation.canSendRequest(model)` is `undefined` until the user has decided. `onDidChange` tells when that changes.
- Declare `languageModelTools` and call `vscode.lm.registerTool`. Others use `vscode.lm.tools` and `vscode.lm.invokeTool`. The arguments are checked first, and a confirmation counts for one call.

[The example](../examples/language-models) has both sides and needs no network.

## For authors of extensions

### Edit files

A `WorkspaceEdit` runs in the order that you give it, with the events and errors of VS Code. It can hold texts, cells of notebooks, whole folders, files outside of the workspace and files of a `FileSystemProvider`. If a step fails, the rest doesn't run, and what came before stays.

- Changed texts open as tabs that aren't saved. Tabs follow a file that you move, with their unsaved text.
- Replaced and deleted files go to the Recycle Bin or the Trash. [One Undo](../docs/refactoring.md#undo) takes back all of it.
- The user is asked before edits with `needsConfirmation`, deletions with `skipTrashBin` or while `files.enableTrash` is off, and when files with unsaved changes or files of a provider would be replaced or deleted.
- Listeners of `onWillRenameFiles` and the like can give any edit to `waitUntil`. The user sees it before it is applied.

`workspace.fs` works everywhere on the disk and sends no events about files, as in VS Code.

### The search program

VS Code brings [ripgrep](https://github.com/BurntSushi/ripgrep) along, and many extensions start it. Code GPUI has its own `rg` in the same places below `env.appRoot`. It takes the options of ripgrep 15 and writes the same output, also with `--json` and `--vimgrep`. To find it, do as in VS Code:

- `require('@vscode/ripgrep').rgPath`, with the folder `node_modules` of `env.appRoot` in front, has the path of the program. The names `vscode-ripgrep` and `@vscode/ripgrep-universal` work too.
- The program itself is in `node_modules/@vscode/ripgrep/bin` and in `node_modules/@vscode/ripgrep-universal/bin/win32-x64`, or with the name of another system.

If you build Code GPUI yourself, `cargo build` makes the program too, and the app puts it there when it starts. `cargo run` alone doesn't make it.

### Pages

Use `webview.asWebviewUri` for files and `webview.cspSource` in the content security policy, because the addresses differ between the systems. A page reads files from `localResourceRoots` only.

While you work on a page, **Developer: Reload Webviews** loads all pages again. A page keeps what it saved with `setState`. With a serializer (`registerWebviewPanelSerializer`), it comes back after a restart. Pages can't use the camera or the microphone.

### Workers in pages

A page with scripts can start a worker from a Blob:

1. Fetch the built script with its address from `asWebviewUri`. The policy needs the source in `connect-src`.
2. Start the worker from a Blob URL. The policy needs `worker-src blob:`. You can take the URL back once the worker runs.

Such a worker can be a module (`type: 'module'`) with `import` lines, or load files with `importScripts`. Write the whole addresses from `asWebviewUri`. The policy needs `webview.cspSource` in `worker-src` for `import`, and in `script-src` for `importScripts`.

The [test extension](test/serializer-fixture/worker-panel.cjs) shows all of this.

### Pages between lines

With the `editorInsets` proposal, a page can stand below a line of a text. It belongs to one editor, also in a split, moves with the text and goes away with its editor. In a comparison it can stand below the lines of the modified side, until the comparison is read again. There can be 128 of them, each up to 4,096 lines high.

### Extensions for browsers

An extension with only `browser` in its manifest runs in [a process of its own](../docs/extensions.md#extensions-that-run-apart-from-the-others). If it also has `main`, that one runs. It can be a CommonJS bundle or a module. Modules have to name the whole file, and packages have to be in the bundle.

It has `self`, `navigator`, `fetch` and workers, and none of the modules of Node.js. Workers can come from files of the extension or from a Blob, be modules, and start more workers. `importScripts` only works in workers. There is no DOM and no storage of a browser. [The example](../examples/browser-worker) counts words in a worker.

### Menus and conditions

An extension can add to the Command Palette, to the menus of editors, tabs and Explorer, and to its own views, as in VS Code. The conditions in `when` are read by the code of VS Code. **Developer: Inspect Context Keys** shows all names with their values, and [a list](protocol/conditions.md) has those that are missing. A condition with a name that nobody knows doesn't hold.

A command that starts with `-` in `contributes.keybindings` takes its key away from other extensions and from the app, never from the user. If several extensions have the same key, the order is that of VS Code, and extensions win over built-in ones.

These places are in views of the window. A command gets the same arguments as in VS Code:

| Place in `contributes.menus` | Where |
| --- | --- |
| `debug/callstack/context`, `debug/variables/context`, `debug/watch/context`, `debug/toolBar` | The views of the debugger and its toolbar. The numbers after `@` in `navigation` put a button between the usual ones |
| `testing/item/context`, `testing/profiles/context` | The rows of Testing, and the arrow beside **Run All Tests** |
| `testing/item/gutter` | The menu of the button beside the line of a test |
| `extension/context` | The menu of an extension in the Extensions view and on its page. The command gets the ID, and the version, place and link of the extension |
| `terminal/context`, `terminal/title/context` | The menu of a terminal, and that of its tab. The command gets the terminal, and a list of all chosen ones |
| `testing/item/result`, `testing/message/context`, `testing/message/content` | The rows of Test Results, and a button over a message |
| `scm/title`, `scm/sourceControl`, `scm/repository` | A repository: its title, its context menu and the buttons in its row |
| `scm/resourceGroup/context`, `scm/resourceFolder/context`, `scm/resourceState/context` | The rows in Source Control. A command on a folder gets each file in it |
| `scm/change/title` | The comparison below a changed line |
| `scm/inputBox` | A button in the field for the message of a commit. The command gets the folder, the files of each group and a token, which stops it when the user presses the button again |
| `scm/repositories/title` | The title of the list of repositories |
| `scm/history/title`, `scm/historyItem/context`, `scm/historyItemRef/context` | The graph: its title, a commit, and each branch or tag at the commit, which has a submenu |
| `scm/artifactGroup/context`, `scm/artifact/context` | The branches, stashes, tags and worktrees below a repository |
| `ports/item/context`, `ports/item/port/inline`, `ports/item/origin/inline` | A row in Ports: its menu, and buttons in two of its columns |
| `viewContainer/title` | The title of Run and Debug, with `viewContainer == workbench.view.debug` in the condition, as in VS Code |
| `debug/createConfiguration` | More entries behind **Add Configuration...** |
| `mergeEditor/result/title` | The title of the result of a merge |
| `editor/inlineCompletions/actions` | **…** at the toolbar of a suggestion in the text |
| `titleBar` | The title bar. The group `0_leading` is before the buttons for the layout |
| `statusBar/remoteIndicator` | The button at the start of the status bar lists the commands |
| `issue/reporter` | The extension takes the report about it from **Help: Report Issue...** |

The rows of Git have the values of VS Code's Git extension: `scmProvider` is `git`, and a file has `resourceUri`, `type`, `letter` and `resourceGroupType`.

Editors have places for buttons, too: `editor/content` over a text, `multiDiffEditor/content` over a comparison of many files, `diffEditor/gutter/hunk` beside a change and `diffEditor/gutter/selection` beside selected lines.

An entry with `alt` has a second command, for a click with Alt (⌥ on macOS) or Shift. Context menus only have the first one.

Some places need a proposal in `enabledApiProposals`, as in VS Code. [The test extension for menus](test/every-menu-fixture/package.json) has one entry in each place.

### Review comments

Use `comments.createCommentController`. Threads, texts and what is kept of them belong to the extension. **Comments** in the panel lists them all, and [the guide](../docs/comments.md) says what users see.

| Place in `contributes.menus` | What the command gets |
| --- | --- |
| `comments/commentThread/title` | The thread |
| `comments/commentThread/context` | The thread and the text of the reply. If the command returns `false`, the text stays in the field |
| `comments/comment/title` | The comment and its thread |
| `comments/comment/context` | The comment with its new text |

Conditions can use `commentController`, `commentThread`, `comment`, `commentThreadIsEmpty` and `commentIsEmpty`. A comment can have 65,536 characters.

### Editors of extensions

[The examples](../examples/custom-editors) are a checklist, which uses the text of the file, and an editor for bytes. A `CustomTextEditorProvider` shares the text, the unsaved changes and Undo with the text editor. A `CustomEditorProvider` owns its data and gets the calls to save, undo and back up. After a crash it gets its last backup with `backupId`. Backups are plain files, also when the document is a secret.

### Debuggers

[The example](../examples/counter-debug) is a debugger without a program. An adapter can be a program, a server, a pipe or a part of the extension. The window only offers what the adapter says that it can do, such as going back, changing a value, reading memory or stopping when data changes. Users read about it in [Debug programs](../docs/debugging.md).

- A session with `parentSession` belongs to its parent. `lifecycleManagedByParent`, `compact`, `consoleMode` and the `suppress…` options work.
- When an adapter asks for a terminal with `runInTerminal`, the user confirms it once for each start.
- A configuration of an adapter's `startDebugging` is reviewed like one of the user.

### Translations

Texts of the manifest come from `package.nls.json` and `package.nls.<language>.json`, those of the program from `vscode.l10n` with `bundle.l10n.<language>.json`. If there is no file for `pt-br`, the one for `pt` counts. [A language pack](../docs/display-language.md) can translate the app, its built-in extensions and other extensions. A text of the app that VS Code doesn't have stays in English.

## GPUI protocol

The window writes to the standard input of the host and reads from its standard output. Each line is one JSON object in UTF-8 with a `type`. What extensions print goes to the standard error output. The host ends its extensions when its input closes.

The messages of the window are the table `events` in [host.mjs](src/host.mjs). Those of the host are the enum `Event` in [host.rs](../src/host.rs). For a new message, add it there and handle it on the other side. Some rules hold for all of them:

- **Places** count lines and UTF-16 units from 0. Lines and columns of debuggers count from 1, as in their protocol.
- **Files** have absolute paths. Everything else has its whole address.
- **`requestId`** marks a question of the host. The window answers with `result`, `requestId`, `ok` and a `value`.
- **`session`** marks a question of the window, for example for suggestions. A newer question or an edit ends the older one, and late answers are dropped.
- **`version`** goes with every text. An edit counts for one version. If the text has changed since, the window refuses the edit and the host asks again or gives up.
- **Order** matters. After an open, an edit or a save, the window first sends the document or `save`, and then the `result`. So an extension that waits for its edit already sees the new text.
- **Groups of editors** have the numbers 0 to 8 for the first nine, and −2 for the group beside the active one.
- **Conditions** of menus come as 32 bits, one for each state of focus, selection and unsaved changes, so that a key needs no question to the host. Names that only the window knows go the other way with `conditions`.
- **Waiting** for the window must not hold up a message. Messages are handled one after the other, so start work that ends with a question or a dialog with `dispatch`.

Never log what goes through `secret`, `clipboard` or a field for a password.
