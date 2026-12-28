# Extensions that come with the editor

Code GPUI includes some of the small extensions of VS Code. They have the same IDs and, except for the formulas and the drawing of diagrams, the same code. Search for `@builtin` in the Extensions view to see them. Most of them also run in [Restricted Mode](extensions.md#extensions-in-restricted-mode). They load after the window is open, and most of them only when you need them.

To turn one off, right-click it in the list and choose **Disable (Workspace)**, or open its page and use the button there. This counts for the workspace or for your named profile. The extension stays in the list, and **Enable (Workspace)** brings it back. With a named profile, the entries are **Disable** and **Enable**.

| Extension | What it does |
| --- | --- |
| `vscode.merge-conflict` | [Actions and colors for conflicts](#conflicts-in-a-file) in an ordinary file |
| `vscode.references-view` | [A view with references and calls](#references-and-calls) |
| `vscode.npm` | [Scripts of a `package.json`](#scripts-of-a-packagejson) in a view, as tasks and in hovers |
| `vscode.gulp`, `vscode.grunt`, `vscode.jake` | [Their tasks](#gulp-grunt-and-jake) in the list of tasks |
| `vscode.php-language-features` | [Help with PHP](#php) |
| `vscode.simple-browser` | [Pages in a tab](#pages-in-a-tab) for other extensions |
| `vscode.markdown-math` | [Formulas](markdown.md#formulas) in the preview of Markdown |
| `vscode.mermaid-markdown-features` | [Diagrams](markdown.md#diagrams) in the preview of Markdown |
| `vscode.configuration-editing` | [Help with settings, shortcuts, tasks and launch files](#settings-and-other-configuration-files) |
| `vscode.debug-server-ready` | [Opens the page of a server](debugging.md#open-the-page-of-a-server) when it is ready |
| `gpui.javascript-debug` | Debugs JavaScript and TypeScript in [Node.js](debugging-javascript.md), [pages](debugging-pages.md) in Chrome and Edge, and [extensions](extension-development.md) |
| `gpui.javascript-profiles` | Shows [performance profiles](debugging-javascript.md#performance-profiles) and heap snapshots of JavaScript programs |
| `vscode.debug-auto-launch` | [Auto Attach](debugging-javascript.md#the-debug-terminal) for programs in all terminals |
| `vscode.extension-editing` | [Help with the files of an extension](#files-of-an-extension) |
| `vscode.git-base` | Languages for commit messages, `git-rebase-todo` and `.gitignore`, with colors and folding |
| `vscode.search-result` | Colors, links, definitions and an outline for the results in a [Search Editor](search.md#use-a-search-editor) |
| `vscode.terminal-suggest` | [Suggestions in terminals](terminal.md#suggestions-while-you-type): commands, their arguments, files and folders |

Shortcuts are the same on all systems.

## Conflicts in a file

A file with conflict markers shows both sides in color. Above each conflict there are **Accept Current Change**, **Accept Incoming Change**, **Accept Both Changes** and **Compare Changes**. The [merge editor](merging.md) does more, and this works in any file, also outside of a repository.

The arrows in the title of the editor go to the next and the previous conflict. The Command Palette has these and the following under **Merge Conflict**:

- **Accept All Current**, **Accept All Incoming** and **Accept All Both** resolve all conflicts of the file.
- **Accept Selection** takes the side that the cursor is in.

| Setting | What it does |
| --- | --- |
| `merge-conflict.codeLens.enabled` | Turn off to hide the actions above conflicts |
| `merge-conflict.decorators.enabled` | Turn off to hide the colors |
| `merge-conflict.autoNavigateNextConflict.enabled` | Turn on to go to the next conflict after you resolve one |
| `merge-conflict.diffViewPosition` | Where **Compare Changes** opens: `Current` for the same group, `Beside` or `Below` |

## References and calls

| Press | To list |
| --- | --- |
| **Shift+Alt+F12** | All references to the symbol at the cursor |
| **Shift+Alt+H** | The functions that call this one |

**References: Find All Implementations** and **Types: Show Type Hierarchy** in the Command Palette do the same for implementations and types. The language needs an extension that knows these places.

A view opens in the side bar. References are listed below their files. Calls and types are a tree: open an entry to see who calls it in turn. A button in the title of the view switches between callers and calls from the function, and between supertypes and subtypes.

Click an entry to go there. **F4** and **Shift+F4** go to the next and the previous one. The cross of an entry removes it from the list. **Clear** in the title empties the view and shows your earlier searches. Click one of them to run it again.

Set `references.preferredLocation` to `view` to open this view from the actions above a function too, such as **4 references**. The default, `peek`, shows the places [below the line](definitions.md).

## Scripts of a package.json

The view **NPM Scripts** lists the scripts of every `package.json` in the folder. It is hidden at first. Right-click the title of the Explorer and choose it there.

Click a script to see it in its file. The buttons of a row run it or debug it. A script runs as a [task](tasks.md), and you see the command before it starts. Right-click a `package.json` in the view for **Run Install**.

A script that you debug runs in a [debug terminal](debugging-javascript.md#the-debug-terminal). If you have turned off **JavaScript Debugger**, a message offers to show it in the Extensions view.

Rest the mouse on the name of a script in a `package.json` for **Run Script** and **Debug Script**. The scripts are also in the list of **Tasks: Run Task**, behind **npm**.

Rest the mouse on the name of a dependency to see what the package does and its latest version. The editor asks your package registry for this, and for names and versions while you type. Turn off `npm.fetchOnlinePackageInfo` to stop all of these requests.

| Setting | What it does |
| --- | --- |
| `npm.packageManager` | Who installs packages: `auto`, `npm`, `yarn`, `pnpm` or `bun`. `auto` looks at the lock file. |
| `npm.scriptRunner` | Who runs scripts. `node` is possible, too. |
| `npm.scriptExplorerAction` | Set it to `run` to run a script with a click |
| `npm.scriptExplorerExclude` | Patterns for scripts that the view leaves out |
| `npm.exclude` | Patterns for folders without scripts |
| `npm.autoDetect` | `off` finds no scripts at all |
| `npm.runSilent` | Run with `--silent` |
| `npm.enableRunFromFolder` | Add **Run NPM Script in Folder…** to the menu of folders in the Explorer |
| `npm.scriptHover` | Turn off to have no links on the names of scripts |

## Gulp, Grunt and Jake

Set `gulp.autoDetect`, `grunt.autoDetect` or `jake.autoDetect` to `on` in your own settings, and **Tasks: Run Task** lists the tasks of these programs, behind the name of the program. To find them, the editor runs the program in your folder.

## Settings and other configuration files

You get names, descriptions, values and problems while you write in these files:

- `settings.json` for you, a profile, a workspace or a folder. All settings of the editor and of your extensions are there. Settings that only work for you as a user are marked in the files of a folder.
- `keybindings.json`, with all commands, their arguments, and the names for `when`.
- `launch.json`, with the debuggers of your extensions and their templates.
- `tasks.json`, with the kinds of tasks and the problem matchers of your extensions.
- `extensions.json`, `mcp.json`, snippets and `.code-workspace` files.

Type `${` in a task or a launch configuration for the list of variables.

**Preferences: Import Profile** can also read a profile from a gist on GitHub. Choose **GitHub** and enter the ID of the gist.

## PHP

The editor knows the functions, constants and keywords of PHP. You get suggestions while you write, the parameters after `(`, and a description when you rest the mouse on a name. Variables of the file are suggested, too. For your own functions and classes in other files, install an extension for PHP.

With PHP on your computer, a file is checked for mistakes when you open or save it. If the editor doesn't find PHP, a message leads to the setting for its place.

| Setting | What it does |
| --- | --- |
| `php.validate.executablePath` | The program, such as `C:\php\php.exe` |
| `php.validate.run` | `onSave`, or `onType` to check while you write |
| `php.validate.enable` | Turn off to check nothing |
| `php.suggest.basic` | Turn off to have no suggestions. Do this if another extension brings its own. |

## Pages in a tab

Links to web pages open in your browser. The editor can show pages in a [browser tab](browser.md) instead:

| Setting | What it does |
| --- | --- |
| `workbench.browser.openLocalhostLinks` | Turn on to open pages of servers on this computer in a tab, such as `http://localhost:3000` |
| `workbench.externalUriOpeners` | Choose who opens an address. This is for links in files and from extensions. |
| `workbench.externalBrowser` | The browser for all other pages: `edge`, `chrome`, `firefox` or the whole path of a program. Without it, your default browser opens them. Only your user settings count. |

```json
"workbench.externalUriOpeners": {
  "*.example.org": "workbench.integratedBrowser"
}
```

Before a page opens in your browser, the editor [asks if you trust the site](links.md).

## Files of an extension

In the `package.json` of an extension you get suggestions, descriptions and problems for everything that VS Code allows there, such as `contributes`. Conditions in `when` are checked, and so are pictures and activation events. Color themes, icon themes and language configurations are checked by their names, for example `my-color-theme.json` and `language-configuration.json`.

Your extension can bring schemas for its own files with `contributes.jsonValidation`. A path that starts with `./` is a file of the extension. An address is [loaded from the web](json.md#schemas-from-the-web). `contributes.jsonValidationRegistry` names files with lists of schemas.
