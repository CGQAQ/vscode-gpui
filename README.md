# Code GPUI

A native code editor that works like VS Code and runs its extensions, for Windows and macOS.

![The editor with a Rust file, Explorer and the minimap](docs/editor.png)

- **A native window.** It is written in Rust and drawn with [GPUI](https://www.gpui.rs), not in a browser.
- **The extensions of VS Code.** They run beside the window in Node.js, with the code of VS Code's own extension host. You find them on [Open VSX](https://open-vsx.org/).
- **The same keys, commands and settings.** Default shortcuts, `settings.json`, tasks, launch configurations, snippets, profiles and themes work as you know them.
- **Much of it without an extension.** Git with a graph and a merge editor, terminals, tests, notebooks, and suggestions and a debugger for JavaScript and TypeScript.
- **Careful with your data.** New folders start in Restricted Mode. There is no telemetry, you need no account, and there is no Copilot.

**Status** Code GPUI is young, and new versions come often. It is made and tested on Windows. On macOS it has been used only a little, and on Linux it has to be built from source. The [roadmap](ROADMAP.md) says [what works and what is missing](ROADMAP.md#what-works-today), and [what nobody has tried yet](ROADMAP.md#behavior-still-to-verify).

- [Get the app](#get-the-app)
- [Open files from the command line](#open-files-from-the-command-line)
- [What you can do](#what-you-can-do)
- [Keyboard shortcuts](#keyboard-shortcuts)
- [What it can't do](#what-it-cant-do)
- [How it is made](#how-it-is-made)
- [Build from source](#build-from-source)
- [Contribute](#contribute)
- [License](#license)

## Get the app

The [releases page](https://github.com/CGQAQ/vscode-gpui/releases) has an installer for each system:

| System | File | The first start |
| --- | --- | --- |
| Windows 10 or later, x64 | `CodeGPUI-…-windows-x64-setup.exe` | Choose **More info**, then **Run anyway** |
| macOS 13.5 or later, Apple silicon | `CodeGPUI-…-macos-arm64.dmg` | Open the app once, then choose **Open Anyway** in **System Settings > Privacy & Security** |
| Linux | None yet | [Build it from source](#build-from-source) |

The systems ask because the installers don't have the signature of a registered publisher. `SHA256SUMS.txt` beside them has their checksums. [New versions](docs/updates.md) explains how the app updates itself.

<a id="workspace-trust"></a>

### Trust a folder

A new folder starts in **Restricted Mode**. You can read and edit its files. Its settings, Git, tasks, debugging and most extensions wait until you choose **Trust Workspace**. Do this only if you trust the people who wrote the files. [Trust](docs/trust.md) explains more.

Extensions can read your files and run programs. Install only those that you trust. Code GPUI keeps everything in its own folder, `~/.code-gpui`, and doesn't touch your VS Code.

<a id="choose-a-window-from-the-shell"></a>
<a id="merge-files-from-the-shell"></a>
<a id="wait-for-an-editor-from-the-shell"></a>

## Open files from the command line

```sh
code-gpui .
code-gpui --goto src/main.rs:42:5 "src/other file.rs:9"
code-gpui --diff before.txt after.txt
code-gpui --wait --merge current.txt incoming.txt base.txt result.txt
```

A file opens in a window that is already open, and `--new-window` (`-n`) opens another one. A file that doesn't exist opens as a new editor with its name. `--wait` (`-w`) lets the shell wait until you close the file. Without anything behind it, `code-gpui` opens the windows of the last time.

[The command line](docs/command-line.md) has all options, how to use the app with Git, and how to install extensions without a window.

## What you can do

Shortcuts here are for Windows and Linux. On macOS use **⌘** for **Ctrl** unless noted.

<a id="edit-lines-and-selections"></a>
<a id="indent-while-typing"></a>
<a id="type-over-existing-text"></a>
<a id="navigate-with-the-minimap"></a>
<a id="sticky-scroll"></a>

### Edit

- **Lines and selections**: [move, copy, sort and join lines](docs/line-commands.md), [select with the mouse and in columns](docs/selecting.md), and [copy](docs/copying.md) with several cursors.
- **Indentation**: [spaces or tabs, automatic indentation and overtype](docs/typing.md), [comments](docs/editor-comments.md) and [brackets](docs/brackets.md).
- **Suggestions**: [accept them](docs/suggestions.md), write [snippets](docs/snippets.md), and read [hovers and quick fixes](docs/hovers.md).
- **Overview**: [minimap, Sticky Scroll, guides and rulers](docs/minimap.md), [line numbers and the cursor](docs/line-display.md), [fonts](docs/fonts.md), [scrolling](docs/scrolling.md) and [breadcrumbs](docs/breadcrumbs.md).
- **Find**: Ctrl+F opens the [find box](docs/find.md), with regular expressions and replacing.

<a id="use-a-language-grammar"></a>
<a id="css-scss-and-less"></a>
<a id="json-and-json-with-comments"></a>

### Languages

The app knows [all languages of VS Code](docs/languages.md), with their colors. These have suggestions, problems, formatting and more without an extension:

- [JavaScript and TypeScript](docs/typescript.md)
- [HTML, CSS, SCSS, Less and Emmet](docs/web-languages.md)
- [JSON](docs/json.md), also with schemas from the web
- [Markdown](docs/markdown.md), with a preview and an editor that looks like it
- [PHP](docs/built-in-extensions.md#php)

Other languages get this from an extension. The guides to [definitions and references](docs/definitions.md), [symbols, parameters and names](docs/symbols.md) and [refactoring](docs/refactoring.md) work for all of them. A file [gets its language](docs/language-detection.md) from its name or its text. Click the language in the status bar to change it.

<a id="work-in-editor-groups"></a>
<a id="move-a-file-into-another-window"></a>

### Tabs, groups and windows

Drag a tab to an edge of an editor to put files beside each other. [Tabs and editor groups](docs/tabs.md) explains tabs, pins, previews and locked groups. [Arrange editors and the panel](docs/layout.md) explains grids of groups, Zen Mode and Centered Layout. A tab can also move to a [window of its own](docs/editor-windows.md).

<a id="move-a-built-in-view"></a>
<a id="move-an-extension-view"></a>
<a id="move-the-panel"></a>

[Navigation, menus and the window](docs/window.md) covers the rest: go back to where you were, move views to another side bar, hide buttons, zoom, and choose what comes back at the next start.

<a id="exclude-files-from-explorer-and-search"></a>
<a id="copy-or-move-a-selection"></a>

### Files and folders

- [Explorer](docs/explorer.md): create, rename, copy, move and delete files, and take that back with Undo.
- [Several folders](docs/workspaces.md) in one window, and patterns to leave files out.
- [Quick Open](docs/quick-open.md) with Ctrl+P, also for commands, symbols and lines.
- [Files up to 50 MB](docs/opening.md), in [49 encodings](docs/file-encoding.md) and with [LF or CRLF](docs/editor-eol.md).
- [Pictures](docs/images.md), [sound and video](docs/sound-and-video.md) and [PDF files](docs/pdf.md).
- [Folders on other computers](docs/remote.md), if an extension can find the computer. Terminals, search, Git, tasks, debuggers and extensions run over there.
- [Virtual folders](docs/virtual-folders.md), which an extension provides from anywhere else.

<a id="restore-local-file-history"></a>

### Save and recover

[Save files](docs/saving.md) covers Auto Save, formatting on save, and files that another program changed. Each save goes into the [local history](docs/local-history.md), so that you can go back to it. Text that you didn't save [comes back](docs/recovery.md) after a restart or a crash.

<a id="open-a-search-editor"></a>
<a id="search-with-an-extension"></a>
<a id="filter-problems"></a>
<a id="follow-a-diagnostic-through-a-quick-fix"></a>

### Search and problems

Ctrl+Shift+F [searches all files](docs/search.md), and Ctrl+Shift+H replaces. A [Search Editor](docs/search.md#use-a-search-editor) keeps the results as a text. [Problems](docs/problems.md) lists what languages, extensions and tasks have found. Press Ctrl+. on one for a [quick fix](docs/hovers.md#fix-a-problem).

<a id="review-changes-in-git"></a>
<a id="stage-part-of-a-file"></a>
<a id="sync-a-branch-or-save-work-in-a-stash"></a>

### Git

- [Start or clone a repository](docs/git.md), and work with worktrees.
- [Commit](docs/commits.md), also single lines. Read the [list of changes](docs/changes.md) and see [changed lines](docs/changed-lines.md) beside the text.
- [Branches, remotes and stashes](docs/branches.md), [several repositories](docs/repositories.md) and [open editors for each branch](docs/branch-editors.md).
- [The graph of commits](docs/graph.md), the [Timeline](docs/timeline.md) of a file, and [who changed a line](docs/timeline.md#see-who-changed-a-line).

<a id="resolve-a-merge-conflict"></a>
<a id="resolve-a-rename-conflict"></a>
<a id="resolve-a-deletion-or-file-mode-change"></a>

- [Resolve conflicts](docs/merging.md) in the merge editor, also of [renamed](docs/merging.md#files-that-both-sides-renamed) and [deleted](docs/merging.md#files-that-one-side-deleted) files.
- [Compare](docs/comparisons.md) two texts, type in both sides, and see many files in one tab.
- [Comments](docs/comments.md) of extensions, such as those on a pull request.

<a id="choose-a-terminal-profile"></a>
<a id="use-a-terminal-in-an-editor"></a>

### Terminal and tasks

[The terminal](docs/terminal.md) has your shells beside each other, in editors or in other windows. It shows how commands ended, suggests commands, and [comes back](docs/terminal.md#terminals-that-come-back) after a restart. [Tasks](docs/tasks.md) run what `tasks.json`, `package.json` and extensions describe. Code GPUI shows a task before it runs. [Output](docs/output.md) has the logs of the app and of extensions.

<a id="break-in-generated-code"></a>
<a id="review-a-debug-terminal"></a>

### Run and debug

Open a file for Node.js, press F9 for a breakpoint and F5 to start. [JavaScript and TypeScript](docs/debugging-javascript.md) need no extension, and neither do [pages in Chrome and Edge](docs/debugging-pages.md). For other languages, install one with a debugger. The [debugging guide](docs/debugging.md) covers breakpoints, values, the call stack, the console and several programs at once.

![Local Counter debugging session with breakpoints, stack, variables and console](docs/debug.png)

<a id="run-tests"></a>
<a id="inspect-test-coverage"></a>
<a id="filter-coverage-by-test"></a>

### Tests

Extensions bring the tests. [Run them](docs/testing.md) from Testing or from the line numbers, debug one, run them again after each change, and see [which lines they ran](docs/testing.md#see-what-the-tests-ran).

### Notebooks

Open and run Jupyter notebooks with an extension that has a kernel. The [guide to notebooks](docs/notebooks.md) covers cells, outputs, variables, comparisons and REPLs.

<a id="open-an-integrated-browser"></a>

### Browser tabs

**Browser: Open Integrated Browser** shows a web page beside your files. On Linux this needs an installed browser. The [guide](docs/browser.md) has the keys and settings, and what an extension may see of a page.

<a id="load-or-install-an-extension"></a>
<a id="install-another-extension-version"></a>
<a id="restore-an-extension-offline"></a>
<a id="update-all-extensions"></a>
<a id="share-an-extension-profile"></a>

### Extensions

Press Ctrl+Shift+X and search. Extensions come from [Open VSX](https://open-vsx.org/), because [Microsoft lets only its own products use its Marketplace](https://code.visualstudio.com/docs/supporting/faq). A question shows the publisher and the version before anything is installed.

![Preview of an extension beside the results of a search](docs/extension-details.png)

- [Install extensions](docs/install-extensions.md): from Open VSX or a file, another version, an earlier one without a network, and what is checked.
- [Find and update extensions](docs/extensions.md): the filters of the [Extensions view](docs/gallery.png), updates, recommendations, and rules for what may run.
- [Lists, questions, views and messages of extensions](docs/extension-ui.md).
- [Extensions that come with the editor](docs/built-in-extensions.md).
- [Develop an extension](docs/extension-development.md): try it in a window of its own, debug it and run its tests.

<a id="extension-accounts"></a>
<a id="use-a-speech-extension"></a>
<a id="inspect-an-mcp-server"></a>
<a id="authorize-an-mcp-inspection"></a>
<a id="use-enterprise-device-sign-in"></a>
<a id="compare-text-embeddings"></a>
<a id="workspace-identity"></a>
<a id="find-settings-and-commands-with-an-extension"></a>

Some extensions offer something to the window or to others: [accounts](docs/accounts.md), and [speech, language models, search and MCP servers](docs/extension-services.md).

<a id="forward-a-local-port"></a>
<a id="verify-a-browser-connection"></a>
<a id="check-a-managed-connection"></a>
<a id="review-proxy-sign-in"></a>
<a id="use-a-kerberos-proxy-on-macos"></a>

[Ports and proxies](docs/network.md) explains how to forward a port of this computer and how Code GPUI uses a proxy.

<a id="webview-workers"></a>
<a id="inline-extension-webviews"></a>

If you write an extension, [the guide to the extension host](host/README.md#compatibility) says what your extension can use.

<a id="preferences-and-keyboard-shortcuts"></a>
<a id="record-a-keyboard-shortcut"></a>
<a id="share-a-setting-between-languages"></a>
<a id="edit-lists-and-maps"></a>
<a id="transfer-profile-preferences"></a>
<a id="transfer-keyboard-shortcuts"></a>

### Settings and looks

- [Settings](docs/settings.md) with Ctrl+, on a page or as JSON, for you, a workspace, a folder or a language.
- [Keyboard shortcuts](docs/shortcuts.md) with Ctrl+K Ctrl+S. All default keys are those of VS Code.
- [Profiles](docs/profiles.md) with their own settings, shortcuts, snippets, tasks and extensions, also from a file of VS Code.
- [Themes and icons](docs/themes.md) of VS Code or of an extension, [your own colors](docs/themes.md#change-colors) and a [color picker](docs/colors.md) in the text.
- [Another language](docs/display-language.md) for the app, with a language pack for VS Code.
- [Rules of an organization](docs/policies.md) for settings.

![Paper color theme applied to the native editor](docs/paper.png)

### Help

[Walkthroughs and a playground](docs/welcome.md) show the first steps. [Accessibility](docs/accessibility.md) covers screen readers, sounds and work without a mouse. [Lists and trees](docs/lists.md) share their keys. [Tools for problems and for extension authors](docs/developer-tools.md) help to find out what is wrong, and to report it.

## Keyboard shortcuts

These are the most important ones. **Preferences: Open Keyboard Shortcuts** has all of them.

| Action | Windows and Linux | macOS |
| --- | --- | --- |
| Command Palette | Ctrl+Shift+P or F1 | ⇧⌘P or F1 |
| Quick Open | Ctrl+P | ⌘P |
| New file, save, Save As | Ctrl+N, Ctrl+S, Ctrl+Shift+S | ⌘N, ⌘S, ⇧⌘S |
| Find, replace | Ctrl+F, Ctrl+H | ⌘F, ⌥⌘F |
| Find in files, replace in files | Ctrl+Shift+F, Ctrl+Shift+H | ⇧⌘F, ⇧⌘H |
| Explorer, Extensions | Ctrl+Shift+E, Ctrl+Shift+X | ⇧⌘E, ⇧⌘X |
| Source Control | Ctrl+Shift+G | ⌃⇧G |
| Run and Debug, Debug Console | Ctrl+Shift+D, Ctrl+Shift+Y | ⇧⌘D, ⇧⌘Y |
| Problems, Output | Ctrl+Shift+M, Ctrl+Shift+U | ⇧⌘M, ⇧⌘U |
| Side bar, secondary side bar, panel | Ctrl+B, Ctrl+Alt+B, Ctrl+J | ⌘B, ⌥⌘B, ⌘J |
| Terminal | Ctrl+\` | ⌃\` |
| Settings, keyboard shortcuts | Ctrl+, and Ctrl+K Ctrl+S | ⌘, and ⌘K ⌘S |
| Color theme | Ctrl+K Ctrl+T | ⌘K ⌘T |
| Split the editor | Ctrl+\\ | ⌘\\ |
| Editor group 1 to 8 | Ctrl+1 to Ctrl+8 | ⌘1 to ⌘8 |
| Tab 1 to 9 of the group | Alt+1 to Alt+9 | ⌃1 to ⌃9 |
| Close the editor, open it again | Ctrl+W, Ctrl+Shift+T | ⌘W, ⇧⌘T |
| Next, previous part of the window | F6, Shift+F6 | F6, ⇧F6 |
| Suggestions | Ctrl+Space | ⌃Space |
| Quick fix, rename a symbol | Ctrl+., F2 | ⌘., F2 |
| Definition, peek, references | F12, Alt+F12, Shift+F12 | F12, ⌥F12, ⇧F12 |
| Symbol in the file, in the workspace | Ctrl+Shift+O, Ctrl+T | ⇧⌘O, ⌘T |
| Line and column | Ctrl+G | ⌃G |
| Add the next occurrence, select all | Ctrl+D, Ctrl+Shift+L | ⌘D, ⇧⌘L |
| Format the document, the selection | Shift+Alt+F, Ctrl+K Ctrl+F | ⇧⌥F, ⌘K ⌘F |
| Word wrap | Alt+Z | ⌥Z |
| Start or go on, stop | F5, Shift+F5 | F5, ⇧F5 |
| Breakpoint, step over, into, out | F9, F10, F11, Shift+F11 | F9, F10, F11, ⇧F11 |

![Command Palette in a GPUI window](docs/palette.png)

## What it can't do

The [roadmap](ROADMAP.md#what-works-today) has a table of what is missing in each area. These are the most important points:

- There is no chat, no Copilot and no sign-in of its own. Extensions can bring [accounts](docs/accounts.md) and [language models](docs/extension-services.md#language-models-and-tools).
- Some extensions are only in Microsoft's Marketplace, so you can't find them here. You can [install a package](docs/install-extensions.md#install-from-a-file) that you have as a file.
- An extension that needs [something the app doesn't have](host/README.md#compatibility) can fail when it starts. **Output** then has the reason.
- Tests, kernels for notebooks and debuggers for languages other than [JavaScript and TypeScript](docs/debugging-javascript.md) need an extension.
- [Folders on other computers](docs/remote.md#what-works) have only been tried with a server on the same computer. In [virtual folders](docs/virtual-folders.md#what-doesnt-work-yet), Git and shells don't work.
- On Linux there is no package. [Browser tabs](docs/browser.md#on-linux) and the pages of extensions need an [installed browser](docs/extension-ui.md#pages-on-linux) such as Chromium.

## How it is made

- [The window](src/workbench) is written in Rust. It draws everything but web pages with GPUI. Web pages use the browser of the system: WebView2 on Windows and WKWebView on macOS. On Linux an installed browser draws them. The window also owns the open files, Git, tasks and terminals. Tree-sitter colors the text of some languages, and TextMate grammars that of the others.
- [Extensions](host/README.md) run in a Node.js process, in the extension host of Code - OSS 1.150.0. The window answers what they ask for.
- [Menus of extensions](src/workbench/menus.rs) use the rules of VS Code for when an entry is there.
- [Pages of extensions](src/webview/panel.rs) have only the permissions and folders that the extension asks for. Each page has a temporary browser profile of its own.

## Build from source

You need Rust through rustup, and Node.js 24 or later with npm. The project uses Rust 1.100.0. Get the sources with `git clone https://github.com/CGQAQ/vscode-gpui`. The first build of the host loads those of VS Code with curl and tar, and checks them.

- **Windows** also needs the MSVC toolchain for Rust, Visual Studio C++ Build Tools, the Windows SDK and the Microsoft Edge WebView2 Runtime.
- **macOS** also needs Xcode with the Metal toolchain.
- **Linux** also needs a C compiler, `pkg-config`, and the development packages of fontconfig, FreeType, xcb, xkbcommon and Wayland. On Debian and Ubuntu these are `build-essential`, `pkg-config`, `libfontconfig-dev`, `libfreetype-dev`, `libxcb1-dev`, `libxkbcommon-x11-dev` and `libwayland-dev`. The list comes from the libraries that the app uses. Please [tell us](CONTRIBUTING.md#report-a-problem) if something is missing.

```sh
# Only the editor
cargo run --locked -- . src/main.rs

# With extensions
npm ci --prefix host
npm run build --prefix host
cargo run --locked -- . src/main.rs --extension examples/workbench-extension
```

### Try the example extension

The last line above starts the app with an [example extension](examples/workbench-extension). Choose **Trust Workspace** if you trust this folder. The extension starts after that.

1. Select a word, open the Command Palette with Ctrl+Shift+P (⇧⌘P on macOS) and run **GPUI: Uppercase Selection**.
2. Press Ctrl+Alt+I (⌥⌘I) in a saved file for the Document Inspector. Select other text and click **Refresh** in it.
3. Run **Show Open Documents** for a view with a tree. Right-click its rows for more commands.
4. Open a saved `.txt` file and type `TO`. Suggestions offer `TODO: `. **Format Document** removes spaces at the ends of lines.

There are more [examples](examples): a [debugger](examples/counter-debug), [custom editors](examples/custom-editors), a [color theme](examples/paper-theme), [snippets](examples/javascript-snippets), [tasks](examples/tasks-extension), [notebooks](examples/notebook-extension), [language models](examples/language-models) and a [worker for the web](examples/browser-worker).

### Package the app

After building the host, build the editor with `cargo build --locked --release`. Then:

| System | Command | What you get |
| --- | --- | --- |
| Windows | `node scripts/package-windows.mjs` | The app with Node.js in `dist\Code GPUI`. See the [guide](scripts/README.md#windows) |
| macOS | `scripts/package-macos.sh` | `dist/Code GPUI.app`, signed for this computer only. `node scripts/smoke-package.mjs` checks it |
| Linux | `node scripts/linux-desktop.mjs` | An [entry in the menu](scripts/README.md#linux) of the desktop |

The workflow **Release** in the **Actions** tab of the repository builds `main` for Windows and macOS and publishes both. See [how to publish a release](scripts/README.md#publish-a-release).

<a id="releases"></a>

The [changelog](CHANGELOG.md) has an entry for each release. `node scripts/version.mjs --check` checks that all files name the same version, and `node scripts/version.mjs 0.x.0` changes it.

<a id="verification"></a>
<a id="run-desktop-checks"></a>

## Contribute

[The guide for contributors](CONTRIBUTING.md) says how to report a problem, what belongs into this project, and how to run the [tests](CONTRIBUTING.md#checks) and the [desktop checks](CONTRIBUTING.md#run-desktop-checks), which use the app in its real window. The [roadmap](ROADMAP.md) has the next steps. Reports from macOS and Linux help the most.

## License

Code GPUI is open source under the [BSD 3-Clause License](LICENSE).

It contains and uses the work of others, under licenses of their own:

- **VS Code (Code - OSS)** by Microsoft, under the [MIT License](host/CODE-OSS-LICENSE.txt). The extension host is built from its sources. Some functions, tests, texts, sounds and lists of settings in this repository come from it, too.
- **[Codicons](https://github.com/microsoft/vscode-codicons)** by Microsoft, the icons in the window. They are unmodified, from `@vscode/codicons@0.0.46-24`, under [CC BY 4.0](assets/codicons/LICENSE).
- **[GPUI](https://www.gpui.rs)**, which draws the window, under the Apache License 2.0.
- **Libraries** for Rust and Node.js. The lock files name all of them. Each package of the app has their licenses, and **Help: View License** shows them.

This is an independent project. It is not made or supported by Microsoft. Visual Studio Code and VS Code are names of Microsoft.
