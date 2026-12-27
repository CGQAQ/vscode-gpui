# Code GPUI roadmap

**Current release** [0.794.0](CHANGELOG.md) · [User guide](README.md) · [Extension compatibility](host/README.md#compatibility)

**Measured workbench coverage reached 100% at 0.337.0.** Tests reached all 469 in-scope workbench methods in the [Code OSS 1.150.0 extension protocol](https://github.com/microsoft/vscode/blob/1.150.0/src/vs/workbench/api/common/extHost.protocol.ts). All 185 [native workflows](#native-workbench-checklist) passed in one macOS run. These figures cover the pinned methods and current checks. [Untested behavior](#behavior-still-to-verify) remains open.

**Next up** · Files that can’t be opened, Output, the merge editor, categories in Settings, results and coverage of tests, the list of terminals, breadcrumbs, tasks, the graph of commits, snippets and profiles.

## Where we stand

**Protocol** · 469/469 registered and called, 0 review flags. **[Desktop](#native-workbench-checklist)** · 185/185 macOS workflow checks passed at 0.337.0. 241 of 243 passed on Windows at 0.395.0, and the other two need Unix. The [remaining Windows checks](#windows-verification) cover packaging and manual input.

<!-- protocol:start -->
| Code OSS 1.150.0 | Registered | Missing | Flagged for review |
| --- | ---: | ---: | ---: |
| Workbench | 469/469 (100.0%) | 0 | 0 |
| Workbench (original baseline) | 469/473 (99.2%) | 4 | 0 |
| Extension host | 428/428 (100.0%) | 0 | Upstream |
<!-- protocol:end -->

Registered means a method has a callable handler. An extension can still hit unsupported behavior. The [coverage report](host/protocol/coverage.md) lists every missing method and flags simple handlers for review.

<!-- trace:start -->
At **0.337.0**, both suites together called **469/469 workbench methods** and 361/428 extension-host methods. That leaves 0 missing handlers and 0 registered workbench methods without a recorded test call.

| RPC receiver | Integration suite | Additional methods via direct client | Total methods reached |
| --- | ---: | ---: | ---: |
| Workbench | 458 | 11 | 469/469 (100.0%) |
| Extension host | 360 | 1 | 361/428 (84.3%) |
<!-- trace:end -->

### Commands and settings

The protocol totals above say what an extension can call. They don't cover everything VS Code itself offers. A [second comparison](host/protocol/parity.md) asks this editor for each command and setting that the pinned sources declare, outside [Chat, Copilot and the other exclusions](#scope). Names that make no sense here stand at the end of that list with a reason.

<!-- parity:start -->
| Code OSS 1.150.0 | Known by name | Missing |
| --- | ---: | ---: |
| Commands | 1922/1937 (99.2%) | 15 |
| Settings | 1029/1059 (97.2%) | 30 |
<!-- parity:end -->

Known means that this editor has the command, or a row for the setting or reads it. The behavior can still differ. The gap is large, so the [next milestones](#next-milestones) start with the parts used most while editing. Run `npm run parity --prefix host` to update the table and the [list of missing names](host/protocol/parity.md).

Tests reached all 18 notebook kernel methods and all 17 Source Control methods on the workbench side.

The [direct client](host/test/protocol-client.test.mjs) uses the bundled extension host’s RPC endpoint to exercise 11 workbench methods that normal local extension tests bypass. The observer counts each method once, even when both suites call it. This verifies protocol dispatch and the tested effects. The [native checklist](#native-workbench-checklist) tracks desktop behavior separately.

- **Power · 1** — The pinned host reads the blocker’s `isStarted` flag locally. [Power tests](host/test/power.test.mjs) check the workbench query.
- **Test runs · 4** — The host batches four updates into one call. [Run and observer tests](host/test/testing-runtime.test.mjs) verify their effects.
- **Accounts · 1** — The host signs out through a shared service and a reverse call to the provider. [Account tests](host/test/accounts.test.mjs) check both.
- **Ports · 5** — [Port tests](host/test/ports.test.mjs) check provider availability, remote service setup and candidate handling. The direct client sends synthetic candidates through RPC and checks the picker. A live remote workspace remains unverified.

**Finish line** · Every in-scope workbench method has an implementation and a test that checks its effect. Resolve each review flag, check cancellation and disposal where applicable, and verify the corresponding user workflows on macOS and Windows. Keep untested behavior open even when registration reaches 100%.

## Next milestones

The order below reflects current priorities. Each item includes a result we can test.

1. **Editor options** — Long lines, colors to pick, a preview of refactorings, and linked names in separate windows and notebook cells.
2. **Extension views** — Containers in the panel, and moving views of the panel to a side bar. Buttons of empty views should be reachable by keyboard.
3. **Other views** — Notebook, extension, debug and source control commands and settings from the [missing list](host/protocol/parity.md).
4. **Local history** — Follow unambiguous external renames without restoring old contents over a replacement.
5. **Windows package** — Stage the portable package on Windows, then run the desktop checks against it with no other Node.js on PATH.
6. **Browser debugging** — Report changes to individual nodes and measure an element in an approved session.
7. **A published Vim extension** — Edit with one from the gallery. Only a small test extension has [read typed keys](docs/line-commands.md#extensions-that-read-what-you-type) so far.

## Recent milestones

- [x] **0.794** · The app always [ends with its last window](docs/window.md) on Windows, even if it is busy.
- [x] **0.793** · Screen readers say which line of the program wrote something in the [Debug Console](docs/debugging.md#debug-console).
- [x] **0.792** · [Share…](docs/extension-ui.md#share-a-file) and all commands of a [Search Editor](docs/search.md#use-a-search-editor) have the keys of VS Code.
- [x] **0.791** · [Search for a name](docs/explorer.md#search-for-a-name) in the Explorer also finds files on other computers and in folders of extensions.
- [x] **0.790** · [Tasks, debuggers and tests](docs/virtual-folders.md#tasks-debugging-and-tests) of extensions also work in folders that an extension provides.
- [x] **0.789** · [Local history](docs/virtual-folders.md) also counts for files in folders that an extension provides.
- [x] **0.788** · [Search finds texts and files](docs/virtual-folders.md#search) in folders that an extension provides.
- [x] **0.787** · [From code to its tests and back](docs/testing.md#from-code-to-its-tests-and-back), if an extension knows how they belong together.
- [x] **0.786** · [Refactor Preview](docs/refactoring.md#see-the-changes-first) works for files on another computer.
- [x] **0.785** · [Extensions that you write on another computer](docs/remote.md#extensions-on-the-other-computer) run from their folder there.
- [x] **0.784** · [A notebook is a file too](docs/notebooks.md#a-notebook-is-a-file-too), for commands, terminals, variables and buttons of extensions.
- [x] **0.783** · [Edges move together](docs/window.md#edges-and-tooltips) from the corner where they meet, and [lines that stay in view](README.md#sticky-scroll) follow the mouse.
- [x] **0.782** · [Notebooks have a menu for each cell](docs/notebooks.md#the-menu-of-a-cell), and more buttons in their toolbar.
- [x] **0.781** · [Help](docs/accessibility.md#help-for-each-part-of-the-window) for filters, for Find in terminals and pages, and from extensions.
- [x] **0.780** · [Folders that extensions provide](docs/virtual-folders.md#together-with-folders-of-your-computer) and folders of your computer in one workspace.
- [x] **0.779** · [Snippets](docs/snippets.md) in folders on other computers and in folders that extensions provide.
- [x] **0.778** · The [`code` command](docs/remote.md#the-code-command-there) in terminals on other computers.
- [x] **0.777** · Extensions on other computers update, also by themselves, and can be turned off for one folder. See [Extensions on the other computer](docs/remote.md#extensions-on-the-other-computer).
- [x] **0.776** · Terminals on other computers suggest commands, files and folders. See [Terminals](docs/remote.md#terminals).
- [x] **0.775** · Files on other computers have a local history, which stays on this computer. See [Files on other computers](docs/local-history.md#files-on-other-computers).
- [x] **0.774** · Workspace files can be on the other computer, with their settings, tasks and debug configurations. See [Workspace files](docs/remote.md#workspace-files).
- [x] **0.773** · A window for another computer can show [several of its folders](docs/remote.md#several-folders), with their own settings, tasks and repositories, and keep the list in a workspace file.
- [x] **0.772** · [Files copied in Explorer](docs/copying.md#paste-files-into-a-text) paste into texts, cells and other windows.
- [x] **0.771** · [Startup tasks, default tasks](docs/remote.md#tasks) and recommended extensions work for folders on another computer.
- [x] **0.770** · Files on another computer can be [dragged into editors](README.md#drop-files-into-an-editor), texts and views.
- [x] **0.769** · Extensions on another computer draw the [outputs of notebooks](docs/notebooks.md#extension-renderers).
- [x] **0.768** · [Notebooks can be compared](docs/notebooks.md#compare-notebooks) with their saved file and with copied text.
- [x] **0.767** · Open [notebooks](docs/notebooks.md#unsaved-changes) follow their files when another program writes them.
- [x] **0.766** · Links in Markdown cells and outputs of [notebooks](docs/notebooks.md#markdown-cells) lead to headings, files and folders.
- [x] **0.765** · Files that belong to a [notebook type of an extension](docs/notebooks.md#which-files-open-as-notebooks) open as notebooks by themselves.
- [x] **0.764** · Notebooks open, run and are saved on [other computers](docs/remote.md#what-works), and in folders that extensions provide.
- [x] **0.763** · Searches are saved on [other computers](docs/remote.md#what-works) and in folders of extensions, and open as searches again.
- [x] **0.762** · Definitions, references, problems, breakpoints and failed tests lead into closed files of [other computers](docs/remote.md#what-works).
- [x] **0.761** · A closed file that opens at a line shows this line in the [middle of the editor](docs/scrolling.md#space-around-the-cursor).
- [x] **0.760** · [Editors of extensions](docs/opening.md#change-the-kind-of-editor) keep their tabs over a restart of the app or of the extensions.
- [x] **0.759** · Editors of extensions show files of [other computers](docs/remote.md#what-works) and of [virtual folders](docs/virtual-folders.md#what-works).
- [x] **0.758** · Sounds, videos and PDF files of [other computers](docs/remote.md#what-works) play and open.
- [x] **0.757** · Terminals can [show at once what you type](docs/terminal.md#see-at-once-what-you-type).
- [x] **0.756** · Links of other programs can open [folders and files of other computers](docs/remote.md#open-a-folder).
- [x] **0.755** · Windows for other computers can open [files](docs/remote.md#open-a-folder) and [terminals](docs/remote.md#terminals) of your own computer, and install [several extensions at once](docs/remote.md#extensions-on-the-other-computer).
- [x] **0.754** · Windows for other computers have the [settings that you keep there](docs/remote.md#settings), with a tab in Settings and commands of their own.
- [x] **0.753** · [Remote Explorer](docs/remote.md#remote-explorer) shows the views that extensions have for other computers.
- [x] **0.752** · [Folders of an extension](docs/virtual-folders.md) have the name that the extension gave them.
- [x] **0.751** · Extensions with modes, such as Vim emulation, work in cells of notebooks. They [read the keys](docs/notebooks.md#extensions-that-read-keys) and choose the cursor and the line numbers.
- [x] **0.750** · End a selection with **Escape**, in files and in cells of notebooks ([more](docs/selecting.md#select-with-the-mouse)).
- [x] **0.749** · Paste and drop in cells of notebooks as in files, with the ways of extensions, links, paths and pictures ([more](docs/notebooks.md#paste-and-drop-in-cells)).
- [x] **0.748** · [Color boxes](docs/colors.md) and the color picker work in cells of notebooks.
- [x] **0.747** · [Breakpoints in the cells](docs/notebooks.md#breakpoints-in-cells) of notebooks, and programs that stop there.
- [x] **0.746** · Notebooks with cells in [several languages](docs/notebooks.md#select-and-run-cells) find their kernel.
- [x] **0.745** · [Definitions and references below the line](docs/notebooks.md#languages-in-cells) in the cells of notebooks.
- [x] **0.744** · [Folding in the cells of notebooks](docs/notebooks.md#fold-lines-in-a-cell), and by indentation in Python and YAML.
- [x] **0.743** · Editors in [notebooks](docs/notebooks.md#settings-for-the-editors-in-cells) follow all settings for editors, and have settings of their own.
- [x] **0.742** · Cells of [notebooks](docs/notebooks.md#long-cells) are as tall as their text, the page follows the cursor, and long lines can wrap.
- [x] **0.741** · **Undo** takes back [metadata that extensions change](docs/notebooks.md#extension-edits) in notebooks.
- [x] **0.740** · [Color boxes](docs/colors.md) in texts without a name.
- [x] **0.739** · Extensions see [both halves of a split editor](docs/tabs.md#split-an-editor-in-its-tab).
- [x] **0.738** · Comparisons of [images](docs/images.md#compare) and in [editors of extensions](docs/comparisons.md#compare-in-the-editor-of-an-extension) open again after a restart.
- [x] **0.737** · Views for definitions and references show [what the tests ran](docs/testing.md#see-what-the-tests-ran).
- [x] **0.736** · [Debuggers](docs/debugging.md#write-a-configuration) only show where they are of use.
- [x] **0.735** · A light bulb offers [the language of a cell](docs/language-detection.md#in-notebooks).
- [x] **0.734** · [Every window](docs/editor-windows.md) shows what language extensions say about its editor.
- [x] **0.733** · New [browser tabs](docs/browser.md#settings) can open in a window of their own.
- [x] **0.732** · [Shortcuts](docs/shortcuts.md#tell-a-command-what-to-do) can tell more commands what to do.
- [x] **0.731** · Clicks on rows in [Testing](docs/testing.md) open them again.
- [x] **0.730** · [New worktrees](docs/git.md#worktrees) with ignored files, shared folders and tasks of their own.
- [x] **0.729** · [Submodules](docs/repositories.md#changes-of-submodules) in the changes of the repository around them.
- [x] **0.728** · Settings with [names from earlier versions](docs/settings.md#settings-from-an-earlier-version) count, and more of them do what they do in VS Code.
- [x] **0.727** · [Terminals](docs/terminal.md) that move to other windows, large videos everywhere and brackets of every language.
- [x] **0.726** · [Terminals on another computer](docs/remote.md#terminals-that-come-back) that come back with their programs.
- [x] **0.725** · [Files of extensions](docs/virtual-folders.md) that you can copy, move and drop.
- [x] **0.724** · [Notebooks](docs/notebooks.md) with the keyboard alone.
- [x] **0.723** · [Files that move](docs/explorer.md) with their pictures and pages, also to another disk.
- [x] **0.722** · [Settings](docs/settings.md) with the limits, scopes and values of VS Code.
- [x] **0.721** · [Git for extensions on another computer](docs/remote.md).
- [x] **0.720** · [Git on another computer](docs/remote.md).
- [x] **0.719** · [Edges that close](docs/window.md) what is beside them, the middle button and Alt in lists.
- [x] **0.718** · [Menus of extensions](docs/extensions.md) as in VS Code.
- [x] **0.717** · [Tabs](docs/tabs.md) with the keyboard, and a lock for the only group.
- [x] **0.716** · [Folders that extensions provide](docs/virtual-folders.md).
- [x] **0.715** · [Search and Quick Open](docs/remote.md) in folders of other computers.
- [x] **0.714** · [Comments](docs/comments.md) in lists of changed files.
- [x] **0.713** · [Comparisons](docs/comparisons.md) open in other editors, come back, and are easier to read.
- [x] **0.712** · The title bar, [Find](docs/find.md), comparisons and notifications work without a mouse.
- [x] **0.711** · [Source Control](docs/changes.md) has VS Code's buttons and menus.
- [x] **0.710** · [Drag](docs/tabs.md) whole groups, and drop files, matches and problems anywhere.
- [x] **0.709** · [Debugging and tests](docs/remote.md) in folders of other computers.
- [x] **0.708** · [Tasks and ports](docs/remote.md) of folders on other computers.
- [x] **0.707** · Choose several [tabs](docs/tabs.md) to close, move, drag or compare them together.
- [x] **0.706** · [Discussions](docs/comments.md) in both sides of a comparison and below cells of a notebook.
- [x] **0.705** · Headers, rows and buttons of all [side bars](docs/window.md) without a mouse.
- [x] **0.704** · Menus and buttons of [tests](docs/testing.md), searches, problems, Timeline and terminals as in VS Code.
- [x] **0.703** · Interactive windows and REPLs in several editors, and hidden [snippets](docs/snippets.md).
- [x] **0.702** · Extensions can use [terminals](docs/remote.md) of other computers.
- [x] **0.701** · [Scroll bars](docs/scrolling.md) in lists, and a reason for every missing name.
- [x] **0.700** · [Terminals](docs/remote.md) in folders of other computers.
- [x] **0.699** · Messages of [tests](docs/testing.md) in comparisons.
- [x] **0.698** · The [debugger](docs/debugging.md) has the menus and buttons of VS Code.
- [x] **0.697** · [Comparisons](docs/comparisons.md) follow the settings of editors, and every editor shows its test coverage.
- [x] **0.696** · [Find a name](docs/find.md) in every tree.
- [x] **0.695** · Extensions work in both sides of a [merge](docs/merging.md).
- [x] **0.694** · [Breakpoints](docs/debugging.md) and code lenses in every editor of a file.
- [x] **0.693** · Colors and letters of [files](docs/explorer.md) in every list.
- [x] **0.692** · [Extensions](docs/remote.md) that you install on another computer.
- [x] **0.691** · Buttons on [rows](docs/window.md) that you can hide, and buttons of extensions beside lists of changes and merges.
- [x] **0.690** · [Extensions](docs/remote.md) that run on another computer.
- [x] **0.689** · [Search Editors](docs/search.md) that come back after a restart, with colors in long results.
- [x] **0.688** · [Cards](docs/window.md) for the side bars, the panel and the editors, off by default.
- [x] **0.687** · [Comparisons](docs/comparisons.md) in the editors of extensions, with code lenses in lists.
- [x] **0.686** · [Folders on other computers](docs/remote.md) that follow changes and come back with their editors.
- [x] **0.685** · [Answers of several extensions](docs/extensions.md) in the order of VS Code.
- [x] **0.684** · [Local history](docs/local-history.md) in every window and folder.
- [x] **0.683** · [Outline](docs/explorer.md) with a name for each provider, and tests that stop properly.
- [x] **0.682** · [Auto Save](docs/saving.md) for notebooks and the editors of extensions.
- [x] **0.681** · [Tabs](docs/tabs.md) and [encodings](docs/file-encoding.md) that agree with VS Code.
- [x] **0.680** · [The history of the terminal](docs/terminal.md) as long as you like.
- [x] **0.679** · [Search Editors](docs/search.md) with results that are a text.
- [x] **0.678** · [Pasting in cells](docs/copying.md), find in Output and gliding text.
- [x] **0.677** · [Settings](docs/settings.md) that are read, joined and found as in VS Code.
- [x] **0.676** · [Your variables](docs/terminal.md) in the terminals of extensions and tasks.
- [x] **0.675** · [Results of tests](docs/testing.md) are there again the next time.
- [x] **0.674** · [Extensions](docs/extensions.md) can open links of other programs, after a question.
- [x] **0.673** · [A screen reader](docs/accessibility.md) hears searches, debugging and what commands have done.
- [x] **0.672** · Extensions can add entries to [77 of VS Code's 98 menus](docs/extension-ui.md).
- [x] **0.671** · [Messages of tests](docs/testing.md) are shown behind the lines that they are about.
- [x] **0.670** · [Keyboard shortcuts](docs/shortcuts.md) are read, searched and written as VS Code does it.
- [x] **0.669** · [Notebooks](docs/notebooks.md) and [the graph](docs/graph.md) agree with VS Code in more than a thousand cases.
- [x] **0.668** · [Marks of extensions](docs/hovers.md) have hovers in every editor on the screen.
- [x] **0.667** · A window can show [a folder of another computer](docs/remote.md) that an extension finds.
- [x] **0.666** · **Run Task** has [the list of VS Code](docs/tasks.md), with its settings.
- [x] **0.665** · The [Debug Console](docs/debugging.md) shows colors, links and values as VS Code does.
- [x] **0.664** · [Windows of their own](docs/editor-windows.md) have a title bar and a status bar.
- [x] **0.663** · A slow extension no longer holds up [a save](docs/saving.md) without a word.
- [x] **0.662** · [Every kind of editor](docs/editor-windows.md) can go to a window of its own.
- [x] **0.661** · Two versions of [a sound or a video](docs/images.md) are compared side by side.
- [x] **0.660** · [Testing](docs/testing.md) sorts, hides and counts tests, and runs those that are selected.
- [x] **0.659** · [Comparisons](docs/comparisons.md) look like the editors, and take several cursors in both sides.
- [x] **0.658** · [Breakpoints](docs/debugging.md) follow the text and stay after a restart.
- [x] **0.657** · [Links and suggestions in terminals](docs/terminal.md) follow VS Code in every detail.
- [x] **0.656** · One Undo takes back [edits of extensions](docs/explorer.md) that change texts, cells and whole folders.
- [x] **0.655** · Names, patterns and [replacements](docs/search.md) follow VS Code in every detail.
- [x] **0.654** · Extensions see all of a [task](docs/tasks.md), and know merge editors.
- [x] **0.653** · [Tasks](docs/tasks.md), Problems and the Timeline follow VS Code's own tests.
- [x] **0.652** · The app can read and write [files](docs/explorer.md) of a folder on another computer. Windows for such folders come next.
- [x] **0.651** · [Discussions](docs/comments.md) of extensions are in every editor that you see, with pictures of their authors.
- [x] **0.650** · [Windows of their own](docs/editor-windows.md) have text files in tabs and groups, with everything that an editor can do.
- [x] **0.649** · [An administrator](docs/policies.md) can fix settings for everybody on a computer.
- [x] **0.648** · [Merges](docs/merging.md) have Find in every version, edges to drag and Undo for every step, and come back after a restart.
- [x] **0.647** · You can [drag selected text](docs/selecting.md) to other editors, notebooks and windows.
- [x] **0.646** · [Tests](docs/testing.md) are beside the line numbers, where a click runs or debugs them.
- [x] **0.645** · [Line endings](docs/editor-eol.md), indentation and the older comparison agree with VS Code.
- [x] **0.644** · [Snippets, folding and suggestions](docs/languages.md) do what VS Code's own tests expect.
- [x] **0.643** · [Conditions of keys and menus](docs/shortcuts.md) know about 200 more names of VS Code.
- [x] **0.642** · [Dictation ends by itself](docs/accessibility.md), and the Accessible View goes from one piece of code to the next.
- [x] **0.641** · [Terminals get their name in the list](docs/terminal.md), and commands that a program may have invented ask first.
- [x] **0.640** · [Notebooks in several editors](docs/notebooks.md) at once, each with its own cursor and place.
- [x] **0.639** · [Typing, deleting and Undo](docs/line-commands.md) checked with 2,000 more steps of VS Code's tests.
- [x] **0.638** · [The menus of VS Code](docs/window.md), entry by entry, compared by a program.
- [x] **0.637** · Edits of extensions with folders and cells as [one step for Undo](docs/explorer.md).
- [x] **0.636** · [Commands for lines and words](docs/line-commands.md) that agree with VS Code in 2,100 steps of its own tests.
- [x] **0.635** · [Extensions in every editor on the screen](docs/line-display.md), also in the output, peeks, comparisons and search results.
- [x] **0.634** · [Windows that save before they close](docs/saving.md), checked with the steps of VS Code's own smoke test.
- [x] **0.633** · [Pages, stylesheets and Git for extensions](docs/languages.md) as VS Code's own tests ask for.
- [x] **0.632** · [Windows that come in front, files from Finder and an entry in the menu of Linux](docs/window.md).
- [x] **0.631** · [Menus and buttons of terminals](docs/terminal.md) as in VS Code, with a choice of profiles behind an arrow.
- [x] **0.630** · [Lines with their inlay hints](docs/accessibility.md) for screen readers, and a question when one starts.
- [x] **0.629** · [Files open in half the time](docs/opening.md), and many tabs cost less.
- [x] **0.628** · [Files that both sides of a merge renamed](docs/merging.md) can be resolved in the app.
- [x] **0.627** · [Browser tabs come back](docs/browser.md) after a restart.
- [x] **0.626** · [Search finds text in files of any size](docs/search.md).
- [x] **0.625** · [Schemas for JSON](docs/languages.md) from the web, and links in stylesheets.
- [x] **0.624** · [A list of the files](docs/comparisons.md) beside the changes of several files.
- [x] **0.623** · [Menus of extensions](docs/extension-ui.md) for the rows of the Extensions view and for terminals.
- [x] **0.622** · [Notebooks in the file system of an extension](docs/notebooks.md), and cells that extensions run as in VS Code.
- [x] **0.621** · [Semantic colors of extensions](docs/extension-files.md), custom data for CSS and HTML, and a memory of extensions for each profile.
- [x] **0.620** · [Settings that follow their scope](docs/settings.md), and one step for Undo after a whole edit of an extension.
- [x] **0.619** · [Menus of extensions](docs/extension-ui.md) in Source Control, the debugger and Testing.
- [x] **0.618** · [All that tasks can say](docs/tasks.md): passwords, quotes, runs that end others, and terminals as in VS Code.
- [x] **0.617** · [Whole profiles in a file](docs/profiles.md#take-a-profile-to-another-computer), in the format of VS Code.
- [x] **0.616** · [Two editors of one file](docs/tabs.md) that both have its colors, hints, links and folds.
- [x] **0.615** · [Pages in windows of their own](docs/editor-windows.md): pictures, videos, PDF files, settings, profiles and more.
- [x] **0.614** · [Copied code with its colors](docs/copying.md), and the selection clipboard of Linux.
- [x] **0.613** · [Messages of programs, signs of tasks and more settings](docs/terminal.md) in terminals.
- [x] **0.612** · [One step for Undo](docs/notebooks.md) after an edit of cells, texts and files, and notebooks that follow their file.
- [x] **0.611** · [All default keys of VS Code](docs/shortcuts.md), compared by a program for each system, and keys of views and lists that you can change.
- [x] **0.610** · [Buttons of extensions in comparisons](docs/extension-ui.md), and their entries in **File > Share** and **Edit > Copy As**.
- [x] **0.609** · [Debugging in the terminal of your system](docs/debugging.md), and folders that open there.
- [x] **0.608** · [The keyboard stays in the text](docs/window.md) when a window comes to the front.
- [x] **0.607** · [Wrap lines at a column](docs/line-display.md), and words of languages without spaces.
- [x] **0.606** · [Syntax colors](docs/languages.md) that are closer to VS Code.
- [x] **0.605** · [Sticky scroll and line numbers](docs/comparisons.md) in comparisons.
- [x] **0.604** · [Unsaved notebooks](docs/notebooks.md) that come back after a restart.
- [x] **0.603** · [Buttons of views and rows without a mouse](docs/accessibility.md).
- [x] **0.602** · [A button to run files and menus of line numbers](docs/extension-ui.md) for extensions.
- [x] **0.601** · [Type in a list of changes](docs/comparisons.md), and unsaved changes that come back in their comparison.
- [x] **0.600** · [Rules for extensions](docs/extensions.md): which ones can be installed and run.
- [x] **0.599** · [Editors of extensions](docs/extension-ui.md) in several groups, beside the text of the same file.
- [x] **0.598** · [More links of extensions](docs/extension-ui.md), also back to Code GPUI.
- [x] **0.597** · [Pages of extensions](docs/extension-ui.md) with files and servers of their own.
- [x] **0.596** · [Drag terminals and files](docs/terminal.md) within the list, into the editor area and onto a shell.
- [x] **0.595** · [A mistake in one settings file](docs/settings.md) no longer turns off the others.
- [x] **0.594** · [Inlay hints](docs/suggestions.md) with cards, links and menus.
- [x] **0.593** · [Marks of extensions](docs/extension-ui.md) in comparisons and notebooks.
- [x] **0.592** · [Cards about marks of extensions](docs/extension-ui.md) under the mouse.
- [x] **0.591** · [Cursors, names and searches of extensions](docs/suggestions.md), and **Esc** that stops a search for places.
- [x] **0.590** · [Breakpoints that a running program knows at once](docs/debugging.md).
- [x] **0.589** · [Files up to 50 MB](docs/opening.md) open, search and scroll quickly.
- [x] **0.588** · [Extensions work with your terminals](docs/terminal.md): they see them, run commands in them and hear what they print.
- [x] **0.587** · [Files from the command line](docs/command-line.md) open in a window that is already there, and a button for new tabs.
- [x] **0.586** · [Extensions in the order of VS Code](docs/extensions.md), and a number for those that need you.
- [x] **0.585** · [Conditions and shortcuts of extensions](docs/shortcuts.md) know the whole window.
- [x] **0.584** · [The last settings and commands of VS Code's lists](docs/settings.md), such as discussions in windows and grammar logging.
- [x] **0.583** · [New Window and recent folders](docs/window.md) at the icon in the taskbar and the Dock.
- [x] **0.582** · [Explorer, PATH and links](docs/window.md) in the setup program.
- [x] **0.581** · [Links into the app](docs/command-line.md) for files, settings and extensions.
- [x] **0.580** · [Type in a comparison that hides unchanged lines](docs/comparisons.md).
- [x] **0.579** · [A view of forwarded ports](docs/browser.md), and problems marked on files, folders and tabs.
- [x] **0.578** · [Terminals in windows of their own](docs/terminal.md), with tabs and groups.
- [x] **0.577** · [One key for several commands](docs/shortcuts.md), and the same keys in all fields with a history.
- [x] **0.576** · [40 more settings on the Settings page](docs/settings.md), and a language for new files.
- [x] **0.575** · [Suggested changes](docs/suggestions.md) in other places of the file.
- [x] **0.574** · [Rich tooltips, trees and progress of extensions](docs/extension-ui.md), and entries in the status bar from the start.
- [x] **0.573** · [One list of steps](docs/notebooks.md) for a whole notebook, if you want that.
- [x] **0.572** · [Cursors in several cells](docs/notebooks.md) of a notebook at once.
- [x] **0.571** · [Outputs of notebooks](docs/notebooks.md) to select, copy and open in a tab, and failed places as problems.
- [x] **0.570** · [Extensions in Restricted Mode](docs/extensions.md): those that say that they can do without trust run in folders that you don't trust.
- [x] **0.569** · [All looks that extensions give to a text](docs/line-display.md): boxes, frames, letters, and pictures beside words and lines.
- [x] **0.568** · [Messages and lists of extensions](docs/extension-ui.md) with pictures, links and answers as in VS Code.
- [x] **0.567** · [The Settings page works without a mouse](docs/settings.md), with filters to choose from and earlier searches.
- [x] **0.566** · [Menus and questions in the colors of the theme](docs/window.md), and the title bar of your system if you like it better.
- [x] **0.565** · [Hide buttons](docs/window.md) in headers of views, above editors and in the title bar with a right click.
- [x] **0.564** · [A faster start](docs/developer-tools.md), and no waiting for letters in long files.
- [x] **0.563** · [More options on the command line](docs/command-line.md): read from a pipe, add folders to a window, or start with other data.
- [x] **0.562** · [Change how notebooks look](docs/notebooks.md) from the gear above them.
- [x] **0.561** · [Undo after closing](docs/opening.md) works in the cells of notebooks too.
- [x] **0.560** · [Names for screen readers](docs/accessibility.md) in walkthroughs, the welcome page and many other pages.
- [x] **0.559** · [Fold any lines](docs/languages.md), and go from fold to fold.
- [x] **0.558** · [Extensions can change all files](docs/explorer.md): whole folders, files outside of the workspace, and those of other extensions.
- [x] **0.557** · [Old versions follow a file](docs/local-history.md) that another program renames, and a deleted file comes back with its folder.
- [x] **0.556** · [A small editor for breakpoints](docs/debugging.md) below their line, and a view that helps to start a program.
- [x] **0.555** · [A page about trust](docs/trust.md) shows what works in a window, and lists the folders that you trust.
- [x] **0.554** · [Extensions from the command line](docs/command-line.md): install, update, list and remove them without a window.
- [x] **0.553** · [Pictures of the window in an issue report](docs/developer-tools.md), a short form and more repositories.
- [x] **0.552** · [Arrows to moved code](docs/comparisons.md) in comparisons, and what has changed inside it.
- [x] **0.551** · [Every action on the Keyboard Shortcuts page is a command](docs/shortcuts.md), with conditions, menus and searches as in VS Code.
- [x] **0.550** · [Copies of the terminal keep their colors](docs/terminal.md) on macOS.
- [x] **0.549** · [New pictures in the guide](README.md), which one command makes again.
- [x] **0.548** · [One Undo takes back everything that a change did](docs/refactoring.md), also in files, cells and other windows.
- [x] **0.547** · [Pages of extensions get no camera, microphone or location](docs/extensions.md) on Windows either, and many repairs for macOS and Linux.
- [x] **0.546** · What waits for a file, a question or an extension goes on [in the window where it began](docs/editor-windows.md).
- [x] **0.545** · [New versions of the app](docs/updates.md): look for them, download them and restart.
- [x] **0.544** · [A card for each commit](docs/graph.md), in the graph, the Timeline and the status bar.
- [x] **0.543** · [Edit the modified side of a comparison](docs/comparisons.md) as in any other editor.
- [x] **0.542** · [Grips to drag, and menus in the colors of the system](docs/window.md). Themes color more of the app.
- [x] **0.541** · [A list of its own for quick fixes and refactorings](docs/hovers.md), with groups, a filter and links.
- [x] **0.540** · [A ruler and more buttons](docs/notebooks.md) in comparisons of notebooks.
- [x] **0.539** · Shortcuts for the [list of repositories](docs/repositories.md).
- [x] **0.538** · [Drag the line between the two sides of a comparison](docs/comparisons.md).
- [x] **0.537** · [An icon for the app](scripts/README.md): two brackets around a yellow text cursor.
- [x] **0.536** · [One extension for all profiles](docs/profiles.md), and extensions in exported profiles.
- [x] **0.535** · [Commands for single tests](docs/testing.md), which other extensions can use.
- [x] **0.534** · [A bar tells when a window is restricted](docs/trust.md), and nothing loads by itself on a metered connection.
- [x] **0.533** · [Select, copy and find text in comparisons](docs/comparisons.md), and stage the lines that you select.
- [x] **0.532** · [Extensions of each profile](docs/profiles.md): a profile can have its own set.
- [x] **0.531** · [Several repositories](docs/git.md) show their changes in one list, each with its own message and button.
- [x] **0.530** · [Terminals come back](docs/terminal.md) with their text after a restart, and shells go on while a window reloads.
- [x] **0.529** · [Code lenses and changed words in one line](docs/comparisons.md) in comparisons.
- [x] **0.528** · [The Accessible Diff Viewer](docs/comparisons.md) reads a comparison line by line.
- [x] **0.527** · [A question before an extension without a signature](docs/extensions.md) is looked up or downloaded.
- [x] **0.526** · [Extensions that suit your files](docs/extensions.md), and lists of those that need trust or a disk.
- [x] **0.525** · [Extensions for the web](docs/extensions.md) run in a process of their own.
- [x] **0.524** · [Compare commits and branches](docs/graph.md) from the graph, and check out, delete or cherry-pick there.
- [x] **0.523** · [Pictures in the terminal](docs/terminal.md), and programs that tell more keys apart.
- [x] **0.522** · [Terminals as wide as their text](docs/terminal.md), copies with colors, recordings, and commands for several terminals.
- [x] **0.521** · [Always apply the changes of extensions](docs/saving.md) when you move files, and small commands for windows and settings.
- [x] **0.520** · [An editor playground](docs/welcome.md) with pieces of code to practice on.
- [x] **0.519** · [Lines in trees](docs/lists.md) show what belongs together, and columns of the table of problems get wider with the keyboard.
- [x] **0.518** · [Notebooks are compared](docs/notebooks.md) cell by cell, with their inputs, metadata and outputs.
- [x] **0.517** · [The list of commands and settings of VS Code](host/protocol/parity.md) counts by what this app really has.
- [x] **0.516** · [Names for screen readers](docs/accessibility.md) in the graph of commits, comparisons, comments and the merge editor.
- [x] **0.515** · [Walkthroughs](docs/welcome.md) on the welcome page show step by step what there is, also those of extensions.
- [x] **0.514** · [Move single views](docs/window.md) such as Outline, Graph or Variables to another place, or hide them.
- [x] **0.513** · [Variables of a notebook](docs/notebooks.md) in Run and Debug, and their values at the ends of the lines.
- [x] **0.512** · [Extensions that inspect a browser tab](docs/browser.md) hear of changes to single elements and can measure them.
- [x] **0.511** · [Web pages as on a phone or tablet](docs/browser.md) in browser tabs.
- [x] **0.510** · [Profiles with their own snippets and tasks](docs/profiles.md).
- [x] **0.509** · [Branches, stashes, tags and worktrees](docs/git.md) of each repository in a tree.
- [x] **0.508** · [Colors of the window](docs/themes.md) follow the names of VS Code, so themes and `workbench.colorCustomizations` can set about 170 more of them.
- [x] **0.507** · [Names for screen readers](docs/accessibility.md): tabs, side bars, lists, menus, messages and buttons tell what they are, and readers follow the chosen row.
- [x] **0.506** · [Two editors in one tab](docs/tabs.md): split a tab into two halves, and see the default settings beside your own.
- [x] **0.505** · [Settings as files](docs/settings.md) for everyone who prefers `settings.json` to the page, also with the defaults beside them.
- [x] **0.504** · [Folders stay in view](docs/lists.md) while you scroll in a tree, and long names can be read to their end.
- [x] **0.503** · [Git shows its progress, renamed files as one row, and all versions of a file](docs/git.md) in the Timeline.
- [x] **0.502** · [Choose the language of the app](docs/display-language.md) with a language pack for VS Code.
- [x] **0.501** · [Context menus open with the keyboard](docs/window.md) in many more places, and so does the tree of tests.
- [x] **0.500** · [Notebooks that work like a REPL](docs/notebooks.md), as the Python extension shows its own.
- [x] **0.499** · [Browser tabs find text and keep the size of a site](docs/browser.md), and ask before a page uses your camera or saves a file.
- [x] **0.498** · [Start debugging with one click](docs/debugging.md), and see the scripts that a program has loaded.
- [x] **0.497** · [New files get their language from the text](docs/language-detection.md) that you paste or type.
- [x] **0.496** · [Extensions can ask to install others](docs/extensions.md), and you decide.
- [x] **0.495** · [Terminals](docs/terminal.md) get the variables that extensions set, and answer questions that programs ask again and again.
- [x] **0.494** · [The preview of a refactoring](docs/refactoring.md) compares all files in one tab.
- [x] **0.493** · [Extensions show a group of changes in one tab](docs/changes.md), and it follows the group.
- [x] **0.492** · [A question before a website opens](docs/links.md), with a list of sites that you trust.
- [x] **0.491** · [Separate windows](docs/editor-windows.md) have hovers, definitions, links and marks for changes.
- [x] **0.490** · [Choose how to insert what you paste or drop](docs/copying.md), such as with imports, as a link or as plain text.
- [x] **0.489** · [The page of an extension](docs/extensions.md) lists all that the extension adds, with buttons for its themes and settings.
- [x] **0.488** · [Interactive windows](docs/notebooks.md) for extensions with a kernel.
- [x] **0.487** · [Extensions work with Git](docs/git.md) as in VS Code, with logins and places to publish of their own.
- [x] **0.486** · [PDF files](docs/pdf.md) open in the editor, without scripts and without a network.
- [x] **0.485** · Files with long paths can be saved, renamed and moved on Windows.
- [x] **0.484** · Two crashes less, and **Refactor…** with extensions that don't say what they can do.
- [x] **0.483** · [Browser tabs](docs/browser.md) with an address bar that knows your history and favorites.
- [x] **0.482** · [Links in terminals](docs/terminal.md) to files, folders and addresses, and a list of them.
- [x] **0.481** · [A secondary side bar](docs/window.md) as large as the window, and editors that scroll together.
- [x] **0.480** · [All changes in one tab](docs/changes.md): of a Git group, a commit or a stash, with buttons to stage and discard.
- [x] **0.479** · [A box above the editors](docs/modal-editor.md) for Settings, Keyboard Shortcuts and other pages.
- [x] **0.478** · [Notebook cells](docs/notebooks.md) that show their last run, move with the mouse and let the keyboard into their outputs.
- [x] **0.477** · [Disassembly and memory](docs/debugging.md) of programs, with steps and breakpoints on instructions.
- [x] **0.476** · [An Accounts button](docs/accounts.md) for the accounts of extensions, and who may use them.
- [x] **0.475** · [Named layouts](docs/window.md) of the window, and more pages in the Help menu.
- [x] **0.474** · [Trust in publishers](docs/extensions.md), links to extensions, and those that need each other.
- [x] **0.473** · [Git asks in the window](docs/git.md) for names and passwords, and opens commit messages in an editor.
- [x] **0.472** · [Extensions that update themselves](docs/extensions.md), if you want that, and pre-releases of them.
- [x] **0.471** · [Files open at the place where you left them](docs/tabs.md), and a tab that is dragged out of the window gets its own.
- [x] **0.470** · [The outline of a notebook](docs/notebooks.md), its breadcrumbs, and headings that stay in view.
- [x] **0.469** · [Signs beside commands](docs/terminal.md) in the terminal, with sticky scroll and fixes for commands that failed.
- [x] **0.468** · [Breakpoints for values and memory](docs/debugging.md) stop when a value is read, changed or both.
- [x] **0.467** · [The changes of several files](docs/comparisons.md) in one tab, when an extension opens them.
- [x] **0.466** · [Git repositories](docs/repositories.md) below, around and beside your folders are found, and you decide which ones to open.
- [x] **0.465** · [The lists of extensions](docs/extensions.md) are views that you close, move and hide.
- [x] **0.464** · [A file that can't be saved](docs/saving.md) tells why in a message, and offers to compare, overwrite or retry as admin.
- [x] **0.463** · [See an exception below the line](docs/debugging.md) where it stopped the program, and the breakpoints as a tree.
- [x] **0.462** · [Menus open below the name or icon](docs/window.md) that has the keyboard, in every bar.
- [x] **0.461** · [Format notebooks](docs/notebooks.md), and choose the indentation of their cells.
- [x] **0.460** · [All languages of VS Code](docs/languages.md), with their colors, snippets and folding.
- [x] **0.459** · [Notifications](docs/window.md) in a list of their own, with Do Not Disturb.
- [x] **0.458** · [Suggestions in the terminal](docs/terminal.md): commands, flags, files and folders.
- [x] **0.457** · [Comparisons have the colors, hovers and definitions of their language](docs/comparisons.md).
- [x] **0.456** · [Reach the names of the panel, and the buttons of empty views](docs/window.md), without a mouse.
- [x] **0.455** · [Sound and videos play](docs/images.md) in the editor.
- [x] **0.454** · [Report an issue](docs/developer-tools.md) of the app or an extension, and see all that you send first.
- [x] **0.453** · Open context menus with [Shift+F10 or the Menu key](docs/lists.md), and find text on the page of an extension.
- [x] **0.452** · [Drag views and icons](docs/window.md) to another place, and hide icons and badges.
- [x] **0.451** · [PHP has suggestions and checks](docs/built-in-extensions.md), and pages of this computer can open in a tab.
- [x] **0.450** · [See the processes that Code GPUI has started](docs/developer-tools.md), and stop one of them.
- [x] **0.449** · [Read any part of the window as plain text](docs/accessibility.md), and get help about it, with or without a screen reader.
- [x] **0.448** · [Make and clone repositories, and work with worktrees](docs/git.md).
- [x] **0.447** · [All pictures of a folder in one tab](docs/images.md).
- [x] **0.446** · [Find the extension that is slow or causes a problem](docs/developer-tools.md).
- [x] **0.445** · [Run npm scripts from the Explorer, and get help in settings files](docs/built-in-extensions.md).
- [x] **0.444** · [Notebook cells have the features of their language](docs/notebooks.md), like files.
- [x] **0.443** · [Find and replace in all cells of a notebook](docs/notebooks.md), and **New File…** for every kind of file.
- [x] **0.442** · [Move views](docs/window.md) between the panel and the side bars, alone or with everything in their container.
- [x] **0.441** · [All color themes and file icons of VS Code](docs/themes.md), high contrast, and themes that follow the system.
- [x] **0.440** · [Boxes in front of colors, and a picker](docs/colors.md) that changes them in the text.
- [x] **0.439** · A [menu in web pages](docs/markdown.md) and in the Markdown preview, with entries of extensions.
- [x] **0.438** · [Pictures side by side](docs/images.md) in Source Control, the Timeline and comparisons.
- [x] **0.437** · [Pictures open in the editor](docs/images.md), with zoom, copies and animations.
- [x] **0.436** · [Small extensions of VS Code are built in](docs/built-in-extensions.md), for conflicts, references and manifests.
- [x] **0.435** · [Paste and drop pictures, files and links into Markdown](docs/markdown.md), and keep links right when files move.
- [x] **0.434** · [Sync with one click, fetch by itself, and protect branches](docs/branches.md) in Git.
- [x] **0.433** · [Branches, remotes, tags and stashes in Git as in VS Code](docs/branches.md), with the login and hooks of your computer.
- [x] **0.432** · [Sounds and announcements](docs/accessibility.md) for errors, tasks, breakpoints and more.
- [x] **0.431** · [See why the editor does what it does](docs/developer-tools.md): tokens, shortcuts, context keys and the start.
- [x] **0.430** · [Choose a version of TypeScript, and build or watch a project](docs/typescript.md) without a tasks.json.
- [x] **0.429** · [Windows that stay on top](docs/window.md), and a question before a group of folders is lost.
- [x] **0.428** · [Jupyter notebooks open and save as in VS Code](docs/notebooks.md), with links, colors and web pages in their outputs.
- [x] **0.427** · One Undo takes back a rename, a refactoring or Replace All [in all files](docs/refactoring.md).
- [x] **0.426** · [Open as many editor windows as you like](docs/editor-windows.md), with tabs, copies and a compact mode.
- [x] **0.425** · [Language features in new files](docs/languages.md) and in files that extensions fetch from elsewhere.
- [x] **0.424** · [The Markdown preview of VS Code](docs/markdown.md), which scrolls together with the editor and can be searched.
- [x] **0.423** · [JavaScript and TypeScript use VS Code's own extension](docs/typescript.md), with all of its settings.
- [x] **0.422** · [Commit in Git as in VS Code](docs/commits.md), with staging by folder, group and selected lines.
- [x] **0.421** · [See what a refactoring will change](docs/refactoring.md) before any file changes.
- [x] **0.420** · [See each color theme before you choose it](docs/themes.md), and choose which extension formats a file.
- [x] **0.419** · [Wrap long lines](docs/line-display.md#long-lines) in every file or only in one language, and see colors in every language.
- [x] **0.418** · [Long lines keep the colors of a file](docs/line-display.md#long-lines) in the languages of extensions.
- [x] **0.417** · [Views of extensions in the panel](docs/window.md#use-the-views-of-extensions) with tabs of their own, side by side.
- [x] **0.416** · [Go through comments](docs/comments.md) by file, with a filter and the keys of every other list.
- [x] **0.415** · [Keep profiles of settings and shortcuts](docs/profiles.md), and give each window its own.
- [x] **0.414** · [Write snippets of your own](docs/snippets.md), and put them around selected text.
- [x] **0.413** · [Choose terminals from a list](docs/terminal.md#use-the-list-of-terminals) with icons, colors and names of your own.
- [x] **0.412** · [Filter, search and copy lines in the Debug Console](docs/debugging.md#debug-console), which groups and counts them.
- [x] **0.411** · [See test coverage](docs/testing.md#see-what-the-tests-ran) by folder and function, in Explorer and beside the line numbers.
- [x] **0.410** · [Create every kind of file](docs/opening.md#create-a-file) from one list, and choose files inside the window.
- [x] **0.409** · [Close a merge](docs/merging.md#close-and-go-on-later) with conflicts left, and go on with it later.
- [x] **0.408** · [Get the editors of a branch back](docs/branch-editors.md) when you switch to it.
- [x] **0.407** · [Follow branches and commits in a graph](docs/graph.md) below the changes.
- [x] **0.406** · [Restart a program](docs/debugging.md#start-restart-and-leave-a-program) with one shortcut, and disconnect from an attached one.
- [x] **0.405** · [Take a break from inline suggestions](docs/suggestions.md#take-a-break-from-inline-suggestions), and choose how dropped files are inserted.
- [x] **0.404** · [Keep tasks of your own](docs/tasks.md#your-own-tasks) for every folder, and read in a log what tasks did.
- [x] **0.403** · [Go through folders and symbols](docs/breadcrumbs.md) from the row above the text.
- [x] **0.402** · [Choose where terminals start](docs/terminal.md#choose-where-terminals-start), and close them by leaving the shell.
- [x] **0.401** · [Set up Search Editors](docs/search.md#set-up-search-editors): how they open results, and what a new one starts with.
- [x] **0.400** · [Read test results](docs/testing.md#read-the-results) in a view of their own or below the line of a test, with expected and actual values side by side.
- [x] **0.399** · [Go through settings by category](docs/settings.md), and open the default settings and shortcuts as documents.
- [x] **0.398** · [Resolve conflicts in a merge editor](docs/merging.md) that shows both sides, the base and the result with the same lines at the same height.
- [x] **0.397** · [Filter Output](docs/output.md), read several logs as one, and open logs as files.
- [x] **0.396** · [See why a file can't be opened](docs/opening.md#files-that-cant-be-shown) in its tab, with buttons to create it, open it another way or show it in Explorer.
- [x] **0.395** · Look for updates of extensions every 12 hours, if you turn it on.
- [x] **0.394** · See the names of regions in the minimap, and get a question about line ends that other programs read in another way.
- [x] **0.393** · [Work with several repositories](docs/repositories.md) in one window: a list of them in Source Control that follows the editor.
- [x] **0.392** · Install the extensions that a folder recommends after one question, and change these lists from the Extensions view.
- [x] **0.391** · [Change how terminals look](docs/terminal.md#change-how-it-looks): the cursor, the contrast, the space between letters and the bell.
- [x] **0.390** · [Read problems in a table or a tree](docs/problems.md) with all their lines and related places, copy several of them, and go to the next one from the cursor.
- [x] **0.389** · [See the local history of a file](docs/local-history.md) in the Timeline, and compare, name, restore or delete its entries.
- [x] **0.388** · Use every list and tree with the same keys and commands, and decide what a click does in them.
- [x] **0.387** · [Use the keys of your shell](docs/terminal.md#keys-for-the-shell-and-keys-for-the-window) in terminals, select words, lines and rectangles, and decide what the mouse buttons do.
- [x] **0.386** · [Move and copy folders](docs/explorer.md) on Windows even if another program reads one of their files for a moment.
- [x] **0.385** · [Walk through variables with the keys](docs/debugging.md), change and copy them, and evaluate or watch what you select in the editor.
- [x] **0.384** · [Look at changes as a tree](docs/changes.md) or sorted list, use them with the keys, and write the commit message with its history.
- [x] **0.383** · [See control characters](docs/line-display.md#characters-that-look-like-others) as red labels, and read code in the order that a compiler sees even if a character turns the text around.
- [x] **0.382** · [Choose what a window starts with](docs/window.md#choose-what-a-window-starts-with), where messages appear and whether things move.
- [x] **0.381** · [Change many extensions at once](docs/extensions.md#install-enable-and-disable), install several VSIX files after one review, or choose a version.
- [x] **0.380** · [Use the terminal like in VS Code](docs/terminal.md): move by command, run a recent one again, and send text from an editor.
- [x] **0.379** · [Use every kind of breakpoint](docs/debugging.md): inside a line, waiting for another one, or with a condition from one input.
- [x] **0.378** · [Work in notebooks with the keyboard](docs/notebooks.md#work-with-the-keyboard): move, copy, split and join cells, fold sections, and undo each step.
- [x] **0.377** · [Look at several definitions or references](docs/definitions.md) below the line, and go from one to the next.
- [x] **0.376** · [See characters that look like others](docs/line-display.md#characters-that-look-like-others), or that nobody can see, in a box that says which they are.
- [x] **0.375** · [Compare a changed line](docs/changed-lines.md) with its old text right below it, go from change to change, and stage or undo just this one.
- [x] **0.374** · [Filter extensions](docs/extensions.md#filters) with the words and menus of VS Code, and see which ones have an update.
- [x] **0.373** · [Arrange the window](docs/window.md#arrange-the-window) from one list: move the side bars, the activity bar and the panel, or give the panel all the room.
- [x] **0.372** · [Find and replace](docs/find.md) in an editor with regular expressions, whole words, a selection, preserved case and the settings of VS Code.
- [x] **0.371** · [Read hovers](docs/hovers.md) with the mouse or the keyboard, open fixes from them or from the lightbulb, and apply one kind of code action.
- [x] **0.370** · [Compare two texts](docs/comparisons.md) like in VS Code: with its way to find changes, hidden unchanged lines, word wrap, moved code and an arrow that takes a change back.
- [x] **0.369** · [Start from an empty view](docs/window.md#use-the-views-of-extensions) with the text, buttons and links that extensions add to it.
- [x] **0.368** · [Use an extension's views](docs/window.md#use-the-views-of-extensions) inside Explorer, Source Control, Run and Debug and Testing.
- [x] **0.367** · [Type with an input method](docs/line-commands.md#cursors-and-selections) at every cursor and in the fields of a snippet.
- [x] **0.366** · [Change both names of a tag](docs/line-commands.md#names-that-change-together) while typing in one of them. Suggestions stay open while you type a word.
- [x] **0.365** · [Use the views of extensions](docs/window.md#use-the-views-of-extensions) from their own icons in the activity bar, which are there from the start. Views that belong together stand one above the other in either side bar.
- [x] **0.364** · [Let Tab move the focus](docs/window.md#let-tab-move-the-focus) out of editors and terminals, and complete file names in the terminal with Tab.
- [x] **0.363** · [Move between the parts of the window](docs/window.md#move-between-the-parts-of-the-window) with F6 or by direction, and use the activity bar and status bar by keyboard.
- [x] **0.362** · [Sticky tab stops](docs/line-commands.md#indentation-and-brackets): treat the spaces at the start of a line as tabs for Left, Right and the mouse.
- [x] **0.361** · [Tab stops and unused indentation](docs/line-commands.md#indentation-and-brackets): empty lines that got indentation but no text, take both back with one Undo, and move lines to the next tab stop with Tab and Shift+Tab.
- [x] **0.360** · [Brackets and quotes at every cursor](docs/line-commands.md#indentation-and-brackets): add the other half, type over it or delete both in files, separate windows and notebook cells, by the rules of each language.
- [x] **0.359** · [Cursors that stay with their text](docs/line-commands.md#when-something-else-changes-the-file): keep every selection, fold and decoration in place when an extension or a formatter edits the file, and put all cursors back with Undo.
- [x] **0.358** · [Copy lines and paste columns](docs/copying.md): take a line without selecting it, give each cursor its own text back, keep columns together, and indent or format code when you paste it.
- [x] **0.357** · [Select, move and copy text with the mouse](docs/selecting.md): drag selected text, click line numbers, select columns with the middle button or in a mode of their own, choose the key that adds cursors, and see other places with the selected text.
- [x] **0.356** · [Choose what editors show beside your code](docs/line-display.md): marks for the current line, line numbers, fold controls, the look of the cursor, and faded or struck out code that is unused or outdated.
- [x] **0.355** · [Choose how editors, lists and terminals scroll](docs/scrolling.md): the speed and direction of the wheel, smooth scrolling, the size of scroll bars, and the space around your text and cursor.
- [x] **0.354** · [Choose the font of your code](docs/fonts.md), its weight and ligatures, also for one language. Give terminals, the Debug Console, notebook output, code lenses and commit messages their own, and zoom with the mouse wheel.
- [x] **0.353** · [See which brackets belong together](docs/brackets.md) by their color, with the pair at each cursor marked and lines between them. Wrong brackets are red, and an existing closing bracket is not added twice.
- [x] **0.352** · [Choose from suggestions](docs/suggestions.md) that narrow as you type, with their documentation beside the list. Complete with Tab or grey text, resize the list, and decide what it contains.
- [x] **0.351** · [Go to files, commands and text](docs/quick-open.md) from one list, with recent ones first and a preview of each match, line and symbol.
- [x] **0.350** · [Read search results as a tree](docs/search.md), choose several, copy or remove them, and replace a match, file, folder or everything with the files saved. Sort, limit and filter results, and see matches in open editors.
- [x] **0.349** · [Search for a name](docs/explorer.md#search-for-a-name) in the file tree, and [undo changes to files](docs/explorer.md#undo-changes-to-files), including moves, renames, copies and deletions.
- [x] **0.348** · [List open editors and an outline](docs/explorer.md#show-other-views) beside the files. Follow the cursor, sort and search symbols, see which have problems, and choose, resize or hide the views in Explorer.
- [x] **0.347** · [Sort, join and nest files in Explorer](docs/explorer.md), see files that other programs add, and paste or drop them. Copy paths, compare two files, open a terminal in a folder and delete permanently.
- [x] **0.346** · [Work without a folder](docs/window.md#open-and-close-windows), open a folder in the same window, and reload, switch or close windows. Every window returns at the next start with its size, position, tabs and unsaved text.
- [x] **0.345** · [Go back to earlier positions](docs/window.md#go-back-to-where-you-were) in the same file, [use a menu bar](docs/window.md#use-the-menu-bar) on Windows and Linux, and [zoom the window](docs/window.md#zoom-the-window) on Windows. Fill the screen and choose the window title.
- [x] **0.344** · [Close, switch, lock and join tabs and groups](docs/tabs.md) with VS Code's commands. Name and size tabs, wrap or hide the tab bar, limit how many stay open, and split a group by dragging a tab to its edge.
- [x] **0.343** · [Clean up text when saving](docs/saving.md), format only modified lines, and compare or overwrite when another program changed the file. Keep files read-only by pattern, permission or session, and let Auto Save wait until errors are fixed.
- [x] **0.342** · [Let extensions read what you type](docs/line-commands.md#extensions-that-read-what-you-type) and change the cursor's shape, as Vim extensions do. [Type over existing text](README.md#type-over-existing-text) and choose the cursor's shape, width and blinking.
- [x] **0.341** · [Indent while typing](README.md#indent-while-typing) by each language's own rules, surround a selection with a bracket or quote and reindent existing lines. Extensions can replace the rules while the editor is open.
- [x] **0.340** · [Edit with more VS Code commands](README.md#edit-lines-and-selections), from word deletion and Cursor Undo to a selection anchor. Extensions can type, paste and scroll, and can run [built-in workbench commands](host/README.md#compatibility) that used to fail as not found.
- [x] **0.339** · [Inspect the page in a browser tab](README.md#open-an-integrated-browser) from an extension’s debugging session. Read and search its HTML on the approved site without running scripts in the page or trusting functions it replaced.
- [x] **0.338** · [Transfer keyboard shortcuts](README.md#transfer-keyboard-shortcuts) with a profile after reviewing key conflicts. Fix paths, shortcuts and stack use found by the [first native Windows run](#windows-verification).
- [x] **0.337** · [Check every native workflow](README.md#run-desktop-checks) and see results by area. The test inventory checks every desktop flag in the source tree. A selection or a run with skipped checks cannot report complete coverage.
- [x] **0.336** · [Show inline webviews in comparisons](README.md#inline-extension-webviews). Follow the modified line while scrolling or switching layouts and discard old replies after a refresh.
- [x] **0.335** · [Use a dedicated worker in a native webview](README.md#webview-workers). Keep it through tab switches and reject replies from a replaced document or a closed panel.
- [x] **0.334** · [Find previous file versions](docs/local-history.md) after an extension moves a folder, renames a file or exchanges two names. Preserve existing drafts and recover eligible deleted or replaced text.
- [x] **0.333** · [Reuse a window from the Windows command line](README.md#choose-a-window-from-the-shell) with local named pipes. Keep each waiting caller tied to its own editors.
- [x] **0.332** · [Style nested language scopes](README.md#use-a-language-grammar) with TextMate rules from a theme or Settings. Update open documents on a theme change and preserve semantic highlighting.
- [x] **0.331** · [Restore a separate editor window](README.md#move-a-file-into-another-window) on the saved display. Preserve the selected split, cursor and unsaved changes. Return the editor to stop it reopening separately.
- [x] **0.330** · [Move a split into a separate window](README.md#move-a-file-into-another-window) and keep editing from both windows. Preserve independent cursors and one recovery draft.
- [x] **0.329** · [Follow a diagnostic through a Quick Fix](README.md#follow-a-diagnostic-through-a-quick-fix) in wrapped, folded source. Remove stale underlines, popovers and minimap markers as the document changes.
- [x] **0.328** · [Edit lists and maps](README.md#edit-lists-and-maps) in Settings. Review inherited and local values, preserve unsupported properties and check for competing edits before saving.
- [x] **0.327** · [Run native desktop checks](README.md#run-desktop-checks) across ten workbench areas with clean profiles, a per-run binary hash and a report of completed, failed, skipped and unrun workflows.
- [x] **0.326** · [Review related rename conflicts](README.md#resolve-a-rename-conflict) together. Keep both destinations or approve removal of one after checking the index and working files.
- [x] **0.325** · [Use extension syntax rules in built-in languages](README.md#use-a-language-grammar). Highlight injected patterns while keeping native colors elsewhere and giving semantic providers priority.
- [x] **0.324** · [Move built-in views](README.md#move-a-built-in-view) to either side bar. Keep the current search text, keyboard focus, view state and saved layout alongside extension views.
- [x] **0.323** · [Route local text files to an existing window](README.md#choose-a-window-from-the-shell) on macOS and Linux. Keep independent wait targets and reject stale workspace trust or profile selections.
- [x] **0.322** · [Exercise the remaining workbench methods over RPC](host/test/protocol-client.test.mjs). Check blocker state, account removal, individual test updates and the candidate port picker. Report the direct client and ordinary integration suite separately.
- [x] **0.321** · [Stage a portable Windows build](scripts/README.md#windows) with its own Node runtime and verify its files before replacing an existing bundle. Building the package on Windows remains [open](#windows-verification).
- [x] **0.320** · [Move an editor into its own window](README.md#move-a-file-into-another-window) with unsaved changes. Keep one recovery draft and preserve both versions if edits conflict.
- [x] **0.319** · [Follow file history](README.md#restore-local-file-history) across Explorer renames and moves, search by previous names and restore earlier versions at the new location.
- [x] **0.318** · [Restore a cached extension version](README.md#restore-an-extension-offline) without a registry request. Check installed dependencies, signature evidence, checksums and the active profile before switching.
- [x] **0.317** · [Switch extension profiles](README.md#share-an-extension-profile) across trusted workspaces. Check the exact packages again when a shared profile changes.
- [x] **0.316** · [Update multiple extensions](README.md#update-all-extensions) after a single package review. Verify the complete selection before switching versions and recover if a replacement fails.
- [x] **0.315** · [Edit shared language settings](README.md#share-a-setting-between-languages) and check the effective value and source for each language before saving or resetting a group.
- [x] **0.314** · [Dock the panel on any edge](README.md#move-the-panel) without interrupting a terminal or discarding a console draft. Save the position, height and width with the workspace.
- [x] **0.313** · [Install another extension version](README.md#install-another-extension-version) from Open VSX, review a downgrade and keep the existing package if verification or registration fails.
- [x] **0.312** · [Resolve Git deletions and file modes](README.md#resolve-a-deletion-or-file-mode-change) independently of text conflicts. Confirm the result for one path and keep unrelated index entries intact.
- [x] **0.311** · [Highlight extension languages](README.md#use-a-language-grammar) with TextMate rules, embedded scopes and injections. Apply semantic tokens over the syntax colors and use the active editor palette.
- [x] **0.310** · [Move extension trees and webviews](README.md#move-an-extension-view) between side bars, retain the live view and restore the workspace layout on reopen.
- [x] **0.309** · [Filter coverage by test](README.md#filter-coverage-by-test) for a run or the active file. Show the selected test’s statement hits and restore aggregate coverage with **All Tests**.
- [x] **0.308** · [Merge three local files](README.md#merge-files-from-the-shell) into a reviewed result. Return success to `--wait` only after writing the result and leave the Git index alone.
- [x] **0.307** · [Move a live terminal](README.md#use-a-terminal-in-an-editor) between the editor and panel, open a shell beside the current group and preserve input and scrollback.
- [x] **0.306** · [Break in generated code](README.md#break-in-generated-code) from the active debug session. Retain conditions and logpoints across tab closes, follow adapter relocations and remove bindings on unload or stop.
- [x] **0.305** · [Review folder-open tasks](docs/tasks.md#review-folder-open-tasks) in trusted workspaces. Skip or suppress the prompts and discard approvals when the task configuration changes.
- [x] **0.304** · [Configure tasks](docs/tasks.md#configure-tasks) for a folder or saved workspace, jump to an existing definition and choose a default build or test task without running it.
- [x] **0.303** · [Review a debugger’s terminal request](README.md#review-a-debug-terminal) and run its program in an integrated terminal. Declining cancels the request. Stopping the session closes its private terminal.
- [x] **0.302** · [Choose local terminal profiles](README.md#choose-a-terminal-profile) and a default shell. Keep existing sessions open and check the selected workspace folder and environment before restarting.
- [x] **0.301** · [Inspect test coverage in the editor](README.md#inspect-test-coverage) with statement highlights, hit counts and navigation to uncovered lines. Discard stale reports on rerun, edits and provider disposal.
- [x] **0.300** · [Wait for requested editors to close](README.md#wait-for-an-editor-from-the-shell) using `--wait` or `-w`. Keep unrelated tabs open and report startup failures to the caller.
- [x] **0.299** · [Edit extension settings](README.md#preferences-and-keyboard-shortcuts) by user, workspace, folder or language. Inspect the effective source and remove an override without editing another scope.
- [x] **0.298** · [Resolve a three-way Git conflict](README.md#resolve-a-merge-conflict) with a base comparison and editable result. Stage only the reviewed file or discard its draft.
- [x] **0.297** · [Review replacements by file](docs/search.md) and check exactly which matches to apply. Keep edits unsaved and cancel stale reviews.
- [x] **0.296** · [Stage, unstage or revert one hunk or line](README.md#stage-part-of-a-file) from a Git comparison. Check the reviewed file and index again before applying.
- [x] **0.295** · [Record keyboard shortcuts](README.md#record-a-keyboard-shortcut), review exact and prefix conflicts, then save, remove or reset a profile binding.
- [x] **0.294** · [Filter files by workspace folder](README.md#exclude-files-from-explorer-and-search) in Explorer, Quick Open, Search and Search Editors. Override patterns or bypass configured excludes for a search.
- [x] **0.293** · [Fetch, pull, push and manage stashes](README.md#sync-a-branch-or-save-work-in-a-stash) for the selected Git repository. Review the branch, destination and operation before approving.
- [x] **0.292** · [Navigate with the minimap](README.md#navigate-with-the-minimap) in each source pane. Drag or click to scroll and inspect diagnostic and Git markers.
- [x] **0.291** · [Select and transfer multiple files](README.md#copy-or-move-a-selection) across workspace folders. Review conflicts, skip items or keep both copies. Open text buffers follow moved files.
- [x] **0.290** · [Keep enclosing declarations visible](README.md#sticky-scroll) while scrolling. Navigate by mouse or keyboard and fold a block from its pinned header.
- [x] **0.289** · [Group Problems by file](README.md#filter-problems), collapse and expand file groups with the keyboard, and step through visible matches without losing the selected diagnostic on refresh.
- [x] **0.288** · [Restore local file history](README.md#restore-local-file-history) from a read-only comparison, recover a deleted file and clear the workspace history after confirmation.
- [x] **0.287** · [Approve Kerberos proxy access](README.md#use-a-kerberos-proxy-on-macos) for one eligible macOS request. All 469 in-scope workbench methods now have handlers. Native and cross-platform verification continues.
- [x] **0.286** · [Review enterprise MCP access](README.md#use-enterprise-device-sign-in) with separate identity and resource clients, explicit scopes and one-time consent.
- [x] **0.285** · [Verify a browser connection](README.md#verify-a-browser-connection) through a live local HTTP forward. Review the port, check the status code and release the temporary proxy.
- [x] **0.284** · [Save and reopen Search Editors](README.md#open-a-search-editor) with context lines, match options and a snapshot of the results. Rerun to navigate live matches.
- [x] **0.283** · [Review proxy sign-in](README.md#review-proxy-sign-in) for one connection. Verify the destination, enter masked credentials and cancel if the request changes.
- [x] **0.282** · [Authorize an MCP inspection](README.md#authorize-an-mcp-inspection) with a public device client. Confirm the provider, renew an expired code and review token sharing for a single server.
- [x] **0.281** · Track the [original baseline](host/protocol/coverage.md#original-workbench-baseline) alongside project scope and record actual integration test calls separately from registration. No new handlers were added by this reporting change.
- [x] **0.280** · [Filter Problems](README.md#filter-problems) by message, source, path, severity or active file. Navigate matches, copy diagnostics and request a Quick Fix for the selected range.
- [x] **0.279** · [Open a Search Editor](README.md#open-a-search-editor) from the Search sidebar, rerun filtered queries in separate tabs and navigate grouped matches across workspace folders.
- [x] **0.278** · [Inspect MCP servers](README.md#inspect-an-mcp-server) contributed by extensions. Review a launch, list available tools, prompts and resources, then stop the server without invoking tools.
- [x] **0.277** · [Check a managed connection](README.md#check-a-managed-connection) through an extension, verify the server response and release the transport on completion or cancellation.
- [x] **0.276** · Use [speech extensions](README.md#use-a-speech-extension) to read selected text, review dictation before inserting it or listen for a keyword once.
- [x] **0.275** · [Forward a local development port](README.md#forward-a-local-port) with approval, apply extension suggestions and stop forwarding manually or when the workspace changes.
- [x] **0.274** · Open [integrated browser tabs](README.md#open-an-integrated-browser) with an address bar, navigation history and extension events. Review extension requests to open and inspect tabs.
- [x] **0.273** · Use [--goto and --diff](README.md#open-files-from-the-command-line) to navigate to a source position or compare two local files in a read-only tab.
- [x] **0.272** · [Find settings and commands](README.md#find-settings-and-commands-with-an-extension) with a selected extension. Review suggestions in the native workbench before acting on them.
- [x] **0.271** · [Search a trusted folder with an extension](README.md#search-with-an-extension) and open a selected match at the reported source range.
- [x] **0.270** · Add [account sign-out for extension providers](README.md#extension-accounts), show session and access details, and recheck approvals after provider changes.
- [x] **0.269** · Suppress duplicate extension errors and stop stale token counters. Verify diagnostic clearing, failed pickers and inline completion updates.
- [x] **0.268** · Preserve editor focus when revealing extension views, reconnect virtual file watchers on provider replacement and support chunked provider reads and writes.
- [x] **0.267** · Render [editor insets](README.md#inline-extension-webviews) as native webviews between lines of code, with editor-specific scrolling, messages and cleanup.
- [x] **0.266** · Publish [read-only Git state](README.md#review-changes-in-git) and change events for trusted workspace repositories and linked worktrees.
- [x] **0.265** · Support two [embedding provider APIs](README.md#compare-text-embeddings) with text preview, explicit approval, progress cancellation and result validation.
- [x] **0.264** · Approve extension downloads, cancel in-progress transfers and clean up unchanged temporary files on normal exit.
- [x] **0.263** · Choose and configure [test profiles](README.md#run-tests), run several defaults together and preserve test history. Verify debug session renames and terminal provider disposal.
- [x] **0.262** · Report local idle and battery status, notify extensions of power changes and clean up extension-owned sleep blockers on host exit.
- [x] **0.261** · [Copy a canonical URI or compare edit session identities](README.md#workspace-identity) for trusted local resources through extension providers.
- [x] **0.260** · Resolve local extension proxies and bypass rules, load system certificates and translate wildcard web addresses to loopback.
- [x] **0.259** · [Review and transfer selected preferences](README.md#transfer-profile-preferences) through a local profile file or an extension provider.
- [x] **0.258** · Add, remove, rename and reorder workspace roots in place with trust review, recovery handoff and live extension events.
- [x] **0.257** · Show extension-defined titles and paths in virtual editor tabs. Refresh open tabs when a formatter changes or is removed.
- [x] **0.256** · Create an untitled notebook from the command palette or an extension, edit cells and save through the notebook serializer.
- [x] **0.255** · Publish this roadmap. Check its version and registration table automatically, and report test coverage for in-scope methods.
- [x] **0.253–0.254** · Report primary workspace folder locations. Ask before trusting an outside file or folder for the current session.
- [x] **0.252** · Let extensions share a selection or handle a link. Keep clipboard and browser approvals separate.
- [x] **0.250–0.251** · Browse source control history, compare revisions, open artifacts and show validation messages as the commit cursor moves.
- [x] **0.249** · Request terminal completions with Ctrl+Space and insert the selected suggestion with Tab at a marked extension prompt.
- [x] **0.247** · Pick a notebook kernel, interrupt execution and inspect variables.
- [x] **0.246 and 0.248** · Register debug adapters, cache sessions and inspect paused variables through editable visualization trees.

The [changelog](CHANGELOG.md) records earlier releases and individual fixes.

## What works today

| Area | Available now | Remaining limits |
| --- | --- | --- |
| [Native editor](README.md#architecture-and-limits) | GPUI tabs and split groups, [Search Editors](README.md#open-a-search-editor), search and replace, multi-root folders, settings, shortcuts, Git, a terminal and [command-line navigation and comparison](README.md#open-files-from-the-command-line) | Menu coverage, layout details and language features vary by extension. |
| [Extension installation](README.md#load-or-install-an-extension) | Search Open VSX, preview details, install dependencies and packs, or load a VSIX. Marketplace links resolve by ID. | Direct Microsoft Marketplace downloads are outside scope. An installed extension can still fail to activate. |
| [Speech](README.md#use-a-speech-extension) | Ask a provider to read a selection, review dictation, listen for a keyword or check live voice availability. | Tests use simulated providers. Real audio capture and playback remain unverified. |
| [Integrated browser](README.md#open-an-integrated-browser) | Browse HTTP and HTTPS in separate native tabs. Move between groups, reload, duplicate and navigate back and forward. | The debugging interface supports a subset of CDP. Downloads and pop-up windows are disabled. |
| [Extension views](README.md#open-the-secondary-side-bar) | A Node extension host, native webviews, both side bars, tree views, custom editors and [inline webviews](README.md#inline-extension-webviews) | Claude Code startup reached sign-in. Authenticated conversations and full browser-worker compatibility remain unverified. |
| [Profiles](README.md#transfer-profile-preferences) | Review selected settings, extension preferences and [keyboard shortcuts](README.md#transfer-keyboard-shortcuts) before importing or exporting through a local file or provider. | Transfers cover a subset of preferences. Installing extensions for separate profiles remains open. |
| [MCP servers](README.md#inspect-an-mcp-server) | Review and inspect an extension server in a trusted folder. Approve an existing provider account or a [device grant](README.md#authorize-an-mcp-inspection) for HTTPS. | Discovery only. [Enterprise device sign-in](README.md#use-enterprise-device-sign-in) uses a configured issuer. Workspace server files remain open. |
| [Managed connections](README.md#check-a-managed-connection) | Verify a transport once, with approval, through a resolver extension. | Tested with an in-memory transport. Opening and authenticating a remote workspace remain open. |
| [Ports](README.md#forward-a-local-port) | Forward, list, copy and stop temporary local ports. Review provider recommendations and [verify the HTTP status](README.md#verify-a-browser-connection). | Local loopback only. Automatic discovery and remote sessions remain open. |
| [Workspace services](README.md#workspace-identity) | Live folder changes, edit session comparisons, canonical URI lookup, local and virtual file watchers and read-only Git events | Git events cover workspace roots. Cloud session transfer remains open. |
| [Editing tools](host/README.md#compatibility) | Completions, [grouped and filtered Problems](README.md#filter-problems), navigation, rename, formatting, code actions, snippets and semantic highlighting | Provider combinations and cancellation during rapid editing need broader testing. |
| [Run and debug](examples/counter-debug) | Launch configurations, breakpoints, stepping, watches, variable visualizers, [test profile selection](README.md#run-tests) and [tasks](docs/tasks.md) | [Individual test coverage](README.md#filter-coverage-by-test) depends on the extension supplying per-test details. |
| [Notebooks](docs/notebooks.md) | Create, open, edit, execute and save notebooks with extension serializers and controllers | Save As requires a new destination and a filesystem that supports hard links. |

## Remaining protocol work

**All 469 in-scope workbench methods have handlers and recorded calls.** The [coverage report](host/protocol/coverage.md#main-thread) describes the pinned protocol. The [original baseline](host/protocol/coverage.md#original-workbench-baseline) retains the four excluded methods. The protocol test fails if a workbench method loses coverage.

### Behavior still to verify

- [ ] **Documents and UI** — Broaden browser debugging beyond navigation and read-only DOM inspection. Try the inspector in WKWebView on a Mac. Expose the original side of a comparison as a text editor for extensions.
- [ ] **Workspace and profiles** — Broaden profile transfers beyond the current subset of preferences.
- [ ] **Keyboard layouts** — Try shortcuts that combine Shift with a symbol on a physical macOS or Linux keyboard and on layouts other than US. The translation there assumes a US layout.
- [ ] **Network and remote development** — Automatic proxy discovery, remote forwarding, authenticated remote workspaces, full remote browser sessions, remote hosts and live Kerberos proxy interoperability. The current proxy broker is limited to macOS and a subset of HTTPS requests.
- [ ] **Third-party providers** — Check enterprise sign-in with real providers and device session renewal beyond one inspection.
- [ ] **Behavior checks** — Exercise cancellation, disposal and user-visible effects across provider combinations. Direct service tests are separate from the recorded RPC calls.

## Native workbench checklist

**185/185 macOS workflows passed across 10 areas at 0.337.0. 241/243 passed on Windows at 0.395.0 and two were skipped.** Counts show the [workflows tested](scripts/desktop-probes.mjs) on the packaged macOS smoke build and an unpackaged Windows smoke build. Each area can have other gaps even when every listed test passes.

| Area | macOS 0.337.0 | Windows 0.395.0 | Open work or limitation | How to verify |
| --- | ---: | ---: | --- | --- |
| [Layout and windows](src/workbench/view.rs) | 20/20 | 30/30 | One editor cannot be split within its own tab. One separate text view per workbench. Copies of the app that were started separately do not share a window list. The menu bar, navigation and window list workflows have not run on macOS, and zoom works on Windows only. | Move a dirty split and an extension view. Check focus, terminal state and restored positions. |
| [Editor and navigation](src/workbench) | 27/27 | 53/53 | Check IME input by hand on Windows. Selected text cannot be dragged to another editor. A click on the last letter of a line puts the cursor behind it. The editing command, indentation, typing, saving, tab, font, scrolling, line display, selection, copying, cursor tracking, closing bracket and tab stop workflows have not run on macOS. Extensions cannot read what is typed in a separate window. | Edit folded and wrapped code. Jump to a match and apply a fix for the selected diagnostic. |
| [Explorer and search](src/workbench/explorer.rs) | 13/13 | 18/18 | External renames do not carry local history. A deletion can be undone only while the app stays open. A replacement cannot be undone in all files at once. The Explorer, Search and Quick Open workflows added since 0.337.0 have not run on macOS. | Resolve name collisions across roots. Cancel a search and replace only the reviewed matches. |
| [Git](src/workbench/source_control.rs) | 13/13 | 16/16 | Verify SSH and HTTPS transfers. Ambiguous renames and edited rename pairs still require manual review. | Use two local clones. Resolve or abort a merge without losing unrelated edits. |
| [Debugging and testing](host/src/debug) | 22/22 | 24/24 | Windows checks terminal state but not whether the debugged process exited. | Check process exit and cancellation, pause in generated code and clear stale line coverage after a rerun. |
| [Settings](src/workbench/settings.rs) | 9/9 | 9/9 | Nested objects and unsupported constraints still use JSON. | Show which scope supplied a value. Reset it and resolve a conflicting chord. |
| [Languages](src/workbench/syntax_tokens.rs) | 13/13 | 16/16 | Add per-token backgrounds and language-specific semantic color rules. Untitled files have no suggestions. Comparisons show no syntax or bracket colors. The Suggestions and Brackets workflows have not run on macOS. | Install a grammar-only extension and check embedded scopes, theme changes and removal. |
| [Tasks and terminals](docs/tasks.md) | 13/13 | 14/16 | Terminal sessions end on application exit. Two Bash checks require Unix. | Verify the selected folder, environment and shell. A declined task must never start. |
| [Extensions and webviews](src/webview.rs) | 46/46 | 51/51 | Verify module workers and nested imports. | Test two profiles, a failed dependency update, webview focus, IME, restored state and disposal. |
| [Launch and recovery](src/main.rs) | 9/9 | 10/10 | Track history across external renames. Undo for a workspace edit currently applies to text only. | Check exit timing and [local history](README.md#restore-local-file-history) across workspace changes. |

Run the [desktop verifier](README.md#run-desktop-checks) to repeat the checks in a fresh profile. Check keyboard-only operation and accessible labels separately.

### Windows verification

**All 241 workflows compiled for Windows passed in one run at 0.395.0 on Windows 11 x64.** The run used an unpackaged debug build with synthetic input. Use the [Windows smoke build and test commands](scripts/README.md#windows-desktop-checks) to repeat it.

- [ ] Build and launch the [portable Windows package](scripts/README.md#windows). Verify the bundled host and WebView2 with no external Node installation on PATH.
- [x] Run the [desktop verifier](README.md#run-desktop-checks) in a Windows desktop session. The host suite, including its Windows WebView2 and task termination tests, also passed.
- [ ] Survive a display change while a web page is being created. GPUI ends the app when Windows reports one at that moment. This was seen once in a desktop check and needs a fix in GPUI.
- [ ] Check focus, IME, split editors and restored windows by hand with a physical keyboard. Check that a stopped debug session or task leaves no process behind.
- [ ] Test `--reuse-window --goto` with two simultaneous `--wait` calls in the same workspace. Close the second file first and check that only its caller exits. Check that mismatched extension modes fail and unsaved edits survive.

The verifier includes window routing on Windows. Two Bash checks for shell integration and terminal fixes require Unix. Terminal process, thermal state and some mouse checks have narrower assertions on Windows. Keep the skipped checks separate when recording a Windows result. The protocol check names five methods that Windows does not reach because their tests need a Unix shell.

### Latest verification

**0.395.0 on Windows 11 x64**

- 241 of 243 desktop workflows passed in one run with no failures. The other two are for Unix.
- This run covers the thirteen releases from 0.383.0 on. New workflows show characters that you cannot see, read changed files as a tree, walk through variables with the keys, send keys to a shell, use the same keys in every list, restore a file from its local history, sort problems in a table, change the look of terminals, recommend extensions, follow several repositories, read names of regions in the minimap and ask about unusual line ends.
- The check for extension updates got made-up answers and never reached Open VSX. A real extension was not updated.
- 1,280 Rust tests passed, and Clippy passed with warnings denied. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,463 of 1,473 tests with no failures. The same ten were skipped as at 0.338.0.
- Nothing here was type-checked or run on macOS or Linux.

**0.382.0 on Windows 11 x64**

- 228 of 230 desktop workflows passed in one run that ran six at a time. VIEW_CONTAINERS and SUGGESTIONS first failed next to the others and then passed alone. The other two are for Unix.
- This run covers the nine releases from 0.374.0 on. New workflows search extensions with every kind of filter and change many of them at once, open changed lines and definitions below a line, mark characters that look like others, use notebook cells with the keyboard, set breakpoints inside of lines and let one wait for another, run the terminal commands, and start windows in each way.
- Native menus were not opened. That includes the filter button of the Extensions view and the menus of breakpoints.
- 1,190 Rust tests passed, and Clippy passed with warnings denied. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1443 of 1453 tests with no failures. The same ten were skipped as at 0.338.0.
- Nothing here was type-checked or run on macOS or Linux.

**0.373.0 on Windows 11 x64**

- 219 of 221 desktop workflows passed in one run that ran six at a time. EXPLORER_FILES and BRACKET_COLORS first failed next to the others and then passed alone. The other two are for Unix.
- The workflow for comparisons compares files with one and two columns, wraps and hides lines, shows moved code, takes a change back and undoes that, and swaps the sides. The way to find changes was compared with VS Code on all 58 of its examples outside of this repository, with the same results.
- New workflows read hovers with the mouse and the keyboard and open fixes from the lightbulb, find and replace with every option in two windows, and move each part of the window to every place.
- 1,076 Rust tests passed, and Clippy passed with warnings denied. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1419 of 1429 tests with no failures. The same ten were skipped as at 0.338.0.
- Nothing here was type-checked or run on macOS or Linux.

**0.369.0 on Windows 11 x64**

- 215 of 217 desktop workflows passed in one run that ran six at a time. SUGGESTIONS first failed next to the others and then passed alone. The other two are for Unix.
- The new workflow clicks buttons and links of a test extension in its own empty views, in Explorer without a folder, Source Control, Run and Debug and Testing. It also checks that content comes and goes with its condition, and that a disabled button does nothing.
- 1,017 Rust tests passed, and Clippy passed with warnings denied. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,403 of 1,413 tests with no failures. The same ten were skipped as at 0.338.0.
- Nothing here was type-checked or run on macOS or Linux.

**0.368.0 on Windows 11 x64**

- 214 of 216 desktop workflows passed in one run that ran six at a time. LINES and BRACKET_COLORS and SUGGESTIONS first failed next to the others and then passed alone. The other two are for Unix.
- The new workflow opens and closes views of a test extension in all four containers by mouse and keyboard, drags the edge between two of them, hides and moves them and finds them in Quick Open. It moves Explorer with its views to the other side bar, and restarts the extension host to check that everything comes back.
- 1,014 Rust tests passed, and Clippy passed with warnings denied. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,400 of 1,410 tests with no failures. The same ten were skipped as at 0.338.0.
- Nothing here was type-checked or run on macOS or Linux.

**0.367.0 on Windows 11 x64**

- 213 of 215 desktop workflows passed in one run with no failures. The other two are for Unix.
- The new workflow composes words at several cursors, over selections, in pairs, in linked snippet fields, in overtype mode, in a separate window and in a notebook cell. It ends them with a word and without one, stops in the middle and undoes them. The events are synthetic. No real input method was used.
- The desktop workflows now run six at a time, each with its own profile.
- 1,011 Rust tests passed, and Clippy passed with warnings denied. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,398 of 1,408 tests with no failures. The same ten were skipped as at 0.338.0.
- Nothing here was type-checked or run on macOS or Linux.

**0.366.0 on Windows 11 x64**

- 212 of 214 desktop workflows passed in one run with no failures. The other two are for Unix.
- The new workflow types and deletes in an opening and a closing tag of an HTML file, undoes and redoes it, empties a name and fills it again, accepts a suggestion and composes a letter. It links names with the command while the setting is off, and ends with a space, Escape and a cursor that moves away. It uses the built-in HTML service and synthetic events. JSX tags were only checked in the host.
- The suggestion workflow now also checks that a second letter doesn't ask the extension again.
- 1,011 Rust tests passed, and Clippy passed with warnings denied. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,398 of 1,408 tests with no failures. The same ten were skipped as at 0.338.0.
- Nothing here was type-checked or run on macOS or Linux.

**0.365.0 on Windows 11 x64**

- 211 of 213 desktop workflows passed in one run with no failures. The other two are for Unix.
- The new workflow looks for the icons before any extension runs. It opens a container, opens and closes its views by keyboard and drags the edge between two of them. It hides a view, moves one away, finds a hidden one in Quick Open and shows several views in both side bars. After a restart everything is back. It uses a small test extension and synthetic events.
- 1,008 Rust tests passed, and Clippy passed with warnings denied. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,395 of 1,405 tests with no failures. The same ten were skipped as at 0.338.0.
- Nothing here was type-checked or run on macOS or Linux.

**0.364.0 on Windows 11 x64**

- 210 of 212 desktop workflows passed in one run with no failures. The other two are for Unix.
- The new workflow turns the mode on with its keys. It then goes around the window with Tab from an editor, a read-only editor, a notebook cell, a separate window and a terminal. It checks that the mode wins over an extension’s own Tab key, and that the setting starts it. It also sends Tab and Shift+Tab to a shell. Without the fix that last check fails. It uses synthetic events.
- 1,003 Rust tests passed, and Clippy passed with warnings denied. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,391 of 1,401 tests with no failures. The same ten were skipped as at 0.338.0.
- Nothing here was type-checked or run on macOS or Linux.

**0.363.0 on Windows 11 x64**

- 209 of 211 desktop workflows passed in one run with no failures. The other two are for Unix.
- The new workflow goes around the window in both directions, with parts closed and in Zen Mode. It uses every item of the status bar and the activity bar by key, moves by direction through two groups, and returns from lists. It also covers views of side bars and the panel, an extension that runs a command, and the user’s own keys. It uses synthetic events. F6 for a running program is checked in the list of shortcuts, not in a live session.
- 1,002 Rust tests passed, and Clippy passed with warnings denied. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,391 of 1,401 tests with no failures. The same ten were skipped as at 0.338.0.
- Nothing here was type-checked or run on macOS or Linux.

**0.362.0 on Windows 11 x64**

- The full desktop run passed 208 of 210 workflows with no failures. The other two need Unix.
- The new workflow moves and selects with keys, cursor commands, clicks and drags in spaces, tabs and mixed indentation. It uses synthetic events. It also covers several cursors, the setting turned off, an untitled file, a separate window and a notebook cell.
- 998 Rust tests passed, among them the atomic tab move cases of VS Code. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,391 of 1,401 tests with no failures. The same ten were skipped as at 0.338.0. Clippy passed with warnings denied.
- Nothing here was type-checked or run on macOS or Linux.

**0.361.0 on Windows 11 x64**

- The full desktop run passed 207 of 209 workflows with no failures. The other two need Unix.
- The new workflow leaves indented lines without typing there and edits elsewhere with keys, a bracket, a paste, line commands and an input method with synthetic events. It undoes and repeats each step. It also covers Tab, Shift+Tab, the indent commands, Delete at the end of a line, the settings, an untitled file, a separate window and a notebook cell.
- 996 Rust tests passed, among them the shift command cases of VS Code. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,391 of 1,401 tests with no failures. The same ten were skipped as at 0.338.0. Clippy passed with warnings denied.
- Nothing here was type-checked or run on macOS or Linux.

**0.360.0 on Windows 11 x64**

- The full desktop run passed 206 of 208 workflows with no failures. The other two need Unix.
- The new workflow types brackets, quotes and comments at several cursors, moves over them, deletes them and undoes it. It covers the settings, overtype mode, input methods with synthetic events, an extension that types, an untitled file, a separate window and a notebook cell.
- 987 Rust tests passed. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,391 of 1,401 tests with no failures. The same ten were skipped as at 0.338.0. Clippy passed with warnings denied.
- Nothing here was type-checked or run on macOS or Linux.

**0.359.0 on Windows 11 x64**

- An unpackaged debug smoke build passed 205 of 207 desktop checks in one full run. None failed, and the two Bash workflows were skipped.
- The new workflow edits a file with several cursors through an extension, a formatter, a suggestion with an import, a second pane and a program outside the app. It checks selections, folds, decorations, the lines on screen, and Undo and Redo.
- An earlier run failed the Sticky Scroll workflow. The editor opened folds again whenever a setting or an extension's hints changed. The fix has a check of its own, which fails without it.
- 979 Rust tests passed. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,390 of 1,400 tests with no failures. The same ten were skipped as at 0.338.0. Clippy passed with warnings denied.
- Nothing here was type-checked or run on macOS or Linux.

**0.358.0 on Windows 11 x64**

- An unpackaged debug smoke build passed 204 of 206 desktop checks in one full run. None failed, and the two Bash workflows were skipped.
- The new workflow copies and cuts lines, pastes with several cursors, and pastes columns made with keys, the mouse and an extension's command. It also checks indentation, formatting by an extension, an extension that handles the paste itself, a separate window and a notebook cell.
- The workflows use a pretend clipboard. Text from another program was not pasted.
- 974 Rust tests passed. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,388 of 1,398 tests with no failures. The same ten were skipped as at 0.338.0. Clippy passed with warnings denied.
- Nothing here was type-checked or run on macOS or Linux.

**0.357.0 on Windows 11 x64**

- An unpackaged debug smoke build passed 202 of 205 desktop checks in one full run. One failed and the two Bash workflows were skipped. The typing workflow ended the app: an input method replaced a letter, and the new code that keeps bracket colors compared the text from the middle of a character. With the fix, this workflow and the other 51 for the editor and languages passed. The rest did not run with the fix.
- The new workflow uses mouse events in a real window. It checks the look of selections, repeated text and found text, dragged text, line numbers, double and middle clicks, column selection, both keys for cursors, links, the cursor limit and Expand Selection. It also covers a separate window and a notebook cell.
- Colors for high contrast themes, a physical mouse and the default middle click on Linux were not checked.
- 969 Rust tests passed. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,386 of 1,396 tests with no failures. The same ten were skipped as at 0.338.0. Clippy passed with warnings denied.
- Nothing here was type-checked or run on macOS or Linux.

**0.356.0 on Windows 11 x64**

- An unpackaged debug smoke build passed 200 of 204 desktop checks in one full run. Two failed and the two Bash workflows were skipped. The font workflow stopped because Windows refused to replace a settings file for a moment. Saving now tries again for up to a second. The suggestion workflow expected at least 5 pixels between the list and the edge of the window. The wider column for line numbers leaves 4. With the fix and a corrected check, both passed. The 18 recovery and settings workflows and the ones for saving, scrolling and line display then passed again. The others did not run with the fix.
- The new workflow checks marks for the current line, line numbers, the column for breakpoints, fold controls and folded lines, imports that fold on opening, the size, color and movement of the cursor, and faded and struck out code. It also covers split editors, a separate window and a notebook cell.
- The program that held the settings file was not identified. A test keeps a file open while it is replaced.
- 958 Rust tests passed. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,384 of 1,394 tests with no failures, and the same ten were skipped as at 0.338.0. Clippy passed with warnings denied.
- Nothing here was type-checked or run on macOS or Linux.

**0.355.0 on Windows 11 x64**

- An unpackaged debug smoke build passed 200 of 203 desktop checks in one full run. One failed and the two Bash workflows were skipped. The typing workflow counts pixels in the color of the cursor, and the ruler now has a mark in that color. With the mark hidden in that workflow, it passed three times in a row. The app itself did not change after the full run.
- The new workflow checks the end of a file, space above and below the text, the speed, direction and animation of the wheel, the lines kept around the cursor, and scroll bars that are wide, hidden or scroll by a page. It also turns the wheel over a list, a terminal and a separate window.
- The wheel was synthetic. No physical wheel or trackpad was used.
- 952 Rust tests passed. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,383 of 1,393 tests with no failures, and the same ten were skipped as at 0.338.0. Clippy passed with warnings denied.
- Nothing here was type-checked or run on macOS or Linux.

**0.354.0 on Windows 11 x64**

- An unpackaged debug smoke build passed 200 of 202 desktop checks in one full run with no failures. The two Bash workflows were skipped.
- The new workflow sets fonts for the editor and for one language, weights, ligatures and sizes. It checks code lenses, terminals, notebook output, commit messages and the variables of web pages, and zooms editors and terminals with the wheel.
- The font of the Debug Console was checked through its settings only.
- 946 Rust tests passed. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,383 of 1,393 tests with no failures, and the same ten were skipped as at 0.338.0. Clippy passed with warnings denied.
- Nothing here was type-checked or run on macOS or Linux.

**0.353.0 on Windows 11 x64**

- An unpackaged debug smoke build passed 197 of 201 desktop checks in one full run. Two failed and the two Bash workflows were skipped. The new workflow had the name of an older one for bracket jumps, so that one never ran. The new one also compared drawn brackets with found ones between two frames. After a new name and a corrected check, both passed. The new one passed nine times in a row, eight of them with every processor core busy. The app itself did not change after the full run.
- The new workflow checks depth, wrong brackets, strings and comments, the pair at each cursor, the three kinds of lines, own colors for each kind of bracket, keys that add and delete brackets, a script in a web page, rules from an extension, a notebook cell and a separate window.
- 940 Rust tests passed. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,383 of 1,393 tests with no failures, and the same ten were skipped as at 0.338.0. Clippy passed with warnings denied.
- Nothing here was type-checked or run on macOS or Linux.

**0.352.0 on Windows 11 x64**

- An unpackaged debug smoke build passed 198 of 200 desktop checks in one full run with no failures. The two Bash workflows were skipped.
- The new workflow uses a test extension. It narrows the list by typing, reads and resizes the details, and checks the keys, commit characters, Tab completion, grey text, remembered choices and settings of one language.
- It found that dragging the edge of the details stopped at the edge of the window, and that colors had no sample in the list. Both were fixed.
- 924 Rust tests passed. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,383 of 1,393 tests with no failures, and the same ten were skipped as at 0.338.0. Clippy passed with warnings denied.
- Copying text from the details was not checked. Nothing here was type-checked or run on macOS or Linux.

**0.351.0 on Windows 11 x64**

- An unpackaged debug smoke build passed 194 of 199 desktop checks in one full run. Three failed and the two Bash workflows were skipped. Two failures expected command IDs in the Command Palette, which no longer shows them. They passed after their checks were adapted, and the app itself did not change.
- The third failure was a crash in the notebook renderer workflow. Windows reported a display change while GPUI was updating a window, and GPUI does not allow that. The same workflow passed seven more times without a change.
- The new workflow finds files by letters and by path, opens them at a line and to the side, and walks through recent ones with a held key. It runs recent commands, searches text, goes to lines, characters and symbols with a preview, lists views and help, changes a shortcut from the list, and clears both histories.
- 889 Rust tests passed. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,371 of 1,381 tests with no failures, and the same ten were skipped as at 0.338.0. Clippy passed with warnings denied.
- Nothing here was type-checked or run on macOS or Linux.

**0.350.0 on Windows 11 x64**

- An unpackaged debug smoke build passed 194 of 198 desktop checks in one full run. Two failed and the two Bash workflows were skipped. Both failures expected replaced files to stay unsaved, as they did before. The two passed after their checks were adapted, and so did three other Search workflows that were repeated. The app itself did not change after the full run.
- The new workflow reads results as a list and as a tree, and moves, folds, chooses, copies, removes and replaces them by keyboard and mouse. It covers menus, filters, changed files, earlier searches, settings, and an extension that takes its time before a replaced file is saved. A second one replaces 92 matches in 47 files.
- 866 Rust tests passed. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,371 of 1,381 tests with no failures, and the same ten were skipped as at 0.338.0. Clippy passed with warnings denied.
- Nothing here was type-checked or run on macOS or Linux. The setting for the find clipboard of macOS is untested.

**0.349.0 on Windows 11 x64**

- An unpackaged debug smoke build passed 195/197 desktop checks with no failures or unrun checks. The two Bash workflows were skipped. The new workflow searches the tree by letters and by glob, and undoes and redoes a rename, a move, a copy and a permanent deletion, from the keyboard and from an extension.
- 839 Rust tests passed. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,371 of 1,381 tests with no failures, and the same ten were skipped as at 0.338.0. Clippy passed with warnings denied.
- The new workflow found three mistakes, and all were fixed. Deleting an open file moved the keyboard out of Explorer, so Undo went elsewhere. Undo run by an extension reached the text editor even with Explorer in use. A failed restore threw away the only copy of a permanently deleted file. It now stays available for another try.
- The checks never use the real Recycle Bin. Restoring a file from it was not checked. Nothing here was type-checked or run on macOS or Linux.

**0.348.0 on Windows 11 x64**

- An unpackaged debug smoke build passed 191 of 196 desktop checks in one full run. Three failed and the two Bash workflows were skipped. The three passed after the fixes below. The other 191 were not repeated after them.
- One failure was a real mistake: F3 in the Outline did nothing, because a late change sent the search commands to another part of the app. The other two were checks that click or compare fixed places in the Explorer header, where the new "…" button moved the older buttons.
- The new workflow reads symbols and their problems, sorts, searches and folds them, moves, closes and drags editors in the Open Editors list, and shows, hides, resizes and restores the views of Explorer.
- 827 Rust tests passed. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,371 of 1,381 tests with no failures, and the same ten were skipped as at 0.338.0. Clippy passed with warnings denied.
- Outlines of notebooks, comparison editors and untitled files do not exist yet, and symbols cannot be dragged out of the Outline. Nothing here was type-checked or run on macOS or Linux.

**0.347.0 on Windows 11 x64**

- An unpackaged debug smoke build passed 193/195 desktop checks with no failures or unrun checks. The two Bash workflows were skipped. The new workflow checks joined and nested rows, names files, notices changes by another program, deletes permanently, pastes and drops outside files, and runs the menu commands by hand and from an extension.
- 814 Rust tests passed. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,369 of 1,379 tests with no failures, and the same ten were skipped as at 0.338.0. Clippy passed with warnings denied.
- The new workflow found that F2 did nothing while a name was being typed, and that commands run by an extension for a file did not receive its path. Both were fixed.
- The checks record which file or folder would be shown in File Explorer or an external terminal. They do not open those programs. Files were dropped by calling the drop handler, not by dragging from another program.
- Nothing here was type-checked or run on macOS or Linux.

**0.346.0 on Windows 11 x64**

- An unpackaged debug smoke build passed 192/194 desktop checks with no failures or unrun checks. The two Bash workflows were skipped. The new workflow opens and closes folders in place, reloads a window, cancels and confirms Exit, and reads the window list again to restore two windows with their text and size. It also runs an extension and a terminal without a folder.
- 785 Rust tests passed. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,369 of 1,379 tests with no failures, and the same ten were skipped as at 0.338.0. Clippy passed with warnings denied.
- The new workflow found that no window came back, because the app took its own lock on the earlier list for another running copy. The ordinary executable was also started twice and ended by force. The next start restored both windows.
- Terminals opened by an extension would have crashed a window without a folder. They now start in the home folder.
- Full screen, windows on a second display and the native folder dialog were not checked. Nothing here was type-checked or run on macOS or Linux.

**0.345.0 on Windows 11 x64**

- An unpackaged debug smoke build passed 191/193 desktop checks with no failures or unrun checks. The two Bash workflows were skipped. Two new workflows return to earlier places, open menus by pointer and key, change the title, zoom a real window with an extension page in it and fill the screen. The tour through the whole workbench is now part of the catalog.
- 780 Rust tests passed. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,367 of 1,377 tests with no failures, and the same ten were skipped as at 0.338.0. Clippy passed with warnings denied.
- The first full run found that files no longer moved into a separate window after the zoom change. That was fixed, and the check now zooms both windows. Another check clicked where the new window buttons are.
- The whole-workbench tour had not run on Windows for some time. It pressed an old shortcut for Save All, which was corrected.
- The checks send Alt as a synthetic event. Nobody has pressed Alt on a physical keyboard yet. Nothing here was type-checked or run on macOS or Linux.

**0.344.0 on Windows 11 x64**

- An unpackaged debug smoke build passed 188/190 desktop checks with no failures or unrun checks. The two Bash workflows were skipped. The new workflow closes several tabs with one question, keeps pinned ones, locks and joins groups, drops tabs on the edges of an editor, limits open tabs and draws each style of the tab bar.
- 768 Rust tests passed. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,367 of 1,377 tests with no failures, and the same ten were skipped as at 0.338.0. Clippy passed with warnings denied.
- The first full run failed one check, which closed a pinned tab with Ctrl+W. That shortcut now leaves pinned tabs open, as in VS Code. The check uses Close Pinned Editor instead.
- Screenshots of the tab bar showed long folder names hiding the file name and uneven rows of wrapped tabs. Both were fixed before the final run.
- Nothing here was type-checked or run on macOS or Linux.

**0.343.0 on Windows 11 x64**

- An unpackaged debug smoke build passed 187/189 desktop checks with no failures or unrun checks. The two Bash workflows were skipped. The new workflow cleans up text while saving, formats modified lines, resolves conflicts, unlocks a file and checks read-only files and Auto Save conditions.
- 755 Rust tests passed. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,367 of 1,377 tests with no failures, and the same ten were skipped as at 0.338.0. Clippy passed with warnings denied.
- The first full run found that Save All from an extension failed while another save was still running. It now waits. The run also found three checks that expected older behavior or messages.
- Nothing here was type-checked or run on macOS or Linux.

**0.342.0 on Windows 11 x64**

- An unpackaged debug smoke build passed 186/188 desktop checks with no failures or unrun checks. The two Bash workflows were skipped. The new workflow types, composes, pastes and cuts through a small modal editing extension, measures its block cursor, and checks overtype mode and the cursor settings.
- 749 Rust tests passed. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,355 of 1,365 tests with no failures, and the same ten were skipped as at 0.338.0. Clippy passed with warnings denied.
- The test extension found two bugs that affected other extensions too. `TextEditorEdit.delete` was refused, and the fourth of several commands sent at once could be dropped. Both were fixed before this run.
- Input method text was sent by the test, not typed. No published Vim extension was tried. Nothing here was type-checked or run on macOS or Linux.

**0.341.0 on Windows 11 x64**

- An unpackaged debug smoke build passed 185/187 desktop checks with no failures or unrun checks. The two Bash workflows were skipped. The new workflow opens blocks, continues comments, surrounds a selection, moves lines between blocks, reindents a file and lets an extension replace the rules. The separate window check covers the same keys.
- 744 Rust tests passed. They include Code OSS’s own indentation patterns run through the native pattern engine. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,350 of 1,360 tests with no failures, and the same ten were skipped as at 0.338.0. Clippy passed with warnings denied.
- The first full run failed the Emmet check. It relied on the editor keeping an old column after Tab and Undo. VS Code forgets that column, and now so does this editor. The check presses End instead.
- Nothing here was type-checked or run on macOS or Linux.

**0.340.0 on Windows 11 x64**

- An unpackaged debug smoke build passed 184/186 desktop checks with no failures or unrun checks. The two Bash workflows were skipped. The new workflow deletes words, undoes cursor movement, selects from an anchor and lets an extension type, scroll and run workbench commands.
- 723 Rust tests passed, including word deletion stops taken from Code OSS’s own tests. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,347 of 1,357 tests with no failures, and the same ten were skipped as at 0.338.0. Clippy passed with warnings denied.
- The desktop workflow found a crash when a command ran Undo during a workbench update. The host suite found that the new route had taken over 12 commands the host already answered. Both were fixed before this run.
- Column selection, moving a selection between matches and the scroll shortcuts have unit tests but no desktop check. Nothing here was run on macOS or Linux.

**0.339.0 on Windows 11 x64**

- An unpackaged debug smoke build passed 183/185 desktop checks with no failures or unrun checks. The two Bash workflows were skipped. The browser workflow inspects a page that replaces built-in functions and shadows DOM properties.
- 702 Rust tests passed. Four tests that use the live registry or the Recycle Bin were not repeated. The host passed 1,344 of 1,354 tests with no failures, and the same ten were skipped as at 0.338.0. Clippy passed with warnings denied.
- DOM replies were compared with Edge’s own `DOM` methods on one test page. Attributes, HTML and node descriptions matched apart from the [listed omissions](host/README.md#compatibility) and three details: scroll state, frame IDs and whitespace-only text at the depth limit.
- The macOS build passed type checks and Clippy on Windows without its native libraries or shaders. It was not linked or run, so the inspector is untested in WKWebView.

**0.338.0 on Windows 11 x64**

- An unpackaged debug smoke build passed 183/185 desktop checks at 150% display scaling, with no failures or unrun checks. The two Bash workflows were skipped. The verifier matched the executable hash before and after the run.
- All 703 Rust tests passed, including three live registry checks and the Recycle Bin check. Clippy passed with warnings denied.
- The host passed 1,341 of 1,351 tests with no failures. Nine skipped tests need a Unix shell and one needs permission to create symlinks. The protocol check reached 464/469 methods and named the five that need a Unix shell.
- This release was not run on macOS or Linux. The [protocol totals](#where-we-stand) and macOS counts are from 0.337.0.

**0.337.0 on macOS arm64**

- The packaged smoke build passed 185/185 desktop checks across all ten areas, with no failures, skips or unrun checks. The verifier matched the executable hash before and after the run.
- The ad hoc signed release passed signature verification, 18 command-line checks and [bundled runtime checks](scripts/smoke-package.mjs) with an empty PATH.
- The integrated workbench run passed 55 checks, including the live Open VSX search and clangd README preview. It overlaps the individual desktop checks.
- All 726 Rust tests passed, including three live registry checks. Clippy passed with warnings denied. The host passed 1,343 tests in both the recording run and the independent protocol check. The Windows WebView2 and task termination tests were skipped.
- The standalone native webview, upstream extension samples, ten desktop verifier tests and five Windows packaging tests passed on macOS. The packaging tests use a staged layout with macOS Node. The Windows package was not run natively.
- The packaged proxy test initially used the checkout’s Node modules. The fixture now resolves the running host’s modules. The offline proxy workflow and 16 focused proxy tests passed after that change.

**0.331.0 on macOS arm64** passed the [separate window restart check](src/workbench/detached/probe.rs) along with window moves, panel placement, webview restoration and command-line wait checks. The restart check recovers a dirty split, joins groups and verifies the returned editor stays in the main window. That brought the desktop verifier to 36 workflows.

**0.329.0 on macOS arm64**

- The packaged smoke build passed all 35 workflows, including [folded search and Quick Fixes](src/workbench/smoke/editor_navigation.rs), [structured settings](src/workbench/settings/probe.rs) and [rename conflicts](src/workbench/smoke/git_merge.rs). A separate integrated run passed 55 desktop checks. These suites overlap.
- All 708 Rust tests passed, including three live Open VSX checks for an extension pack, a theme and a previous clangd release. The host passed 1,335 tests. The Windows WebView2 and task termination tests were skipped. The standalone native webview and pinned extension samples also passed.
- The ad hoc signed macOS release passed signature verification, 18 command-line checks and [bundled runtime checks](scripts/smoke-package.mjs) with an empty PATH. The nine verifier tests and five [Windows packaging tests](scripts/package-windows.test.mjs) passed on macOS. The staged Windows layout used macOS Node. Windows binaries and desktop behavior were unverified at that release.

Git tests used local repositories. Browser and port tests used local services. Sign-in and Kerberos checks used simulated providers or challenges. Speech checks used no audio devices. Live accounts, remote workspaces and SSH and HTTPS Git transfers remain unverified.

## Scope

Built-in Chat, Copilot, Microsoft-only integrations, built-in GitHub or Microsoft sign-in, OAuth callbacks and telemetry are excluded. For continuity, the 473-method baseline still counts four excluded methods in the missing total. Two record search and MCP authentication telemetry. The other two register and unregister remote agent hosts through the pinned [Chat API](https://github.com/microsoft/vscode/blob/1.150.0/src/vscode-dts/vscode.proposed.remoteAgentHost.d.ts#L36-L54). They are separate from remote workspace connections. Independently installed extensions can use their own side bars, authentication providers, models and tools.

## Keeping this page current

Each milestone updates the relevant rows and priorities here and adds a [changelog entry](CHANGELOG.md). The version script updates the release link. Run `npm run record:protocol --prefix host` to regenerate both registration counts, the method report and the test summary. The test summary changes only after the suite passes. For the desktop table, run the [full desktop verifier](README.md#run-desktop-checks) on the staged smoke build. Use its release, per-area counts and skipped checks together. A partial run cannot replace a previous complete run. Use `npm run test:protocol --prefix host` for a read-only check of the tracked files.

Every milestone gets a version bump, a separate commit and a push to the private repository.
