# Code GPUI roadmap

**Current release** [0.888.0](CHANGELOG.md) · [User guide](README.md) · [Extension compatibility](host/README.md#compatibility)

This page says [what works and what is missing](#what-works-today), and [what nobody has seen working yet](#behavior-still-to-verify).

**Next up** · Trying the app on macOS and Linux, trying its installers, and working on a real other computer.

## Where we stand

VS Code and its extensions talk to each other with a fixed set of calls. Code GPUI answers every call that an extension can make, as far as it is [in scope](#scope), and the tests have made each of them. The last row of the tables counts the calls in the other direction.

<!-- protocol:start -->
| Code OSS 1.150.0 | Registered | Missing | Flagged for review |
| --- | ---: | ---: | ---: |
| Workbench | 469/469 (100.0%) | 0 | 0 |
| Workbench (original baseline) | 469/473 (99.2%) | 4 | 0 |
| Extension host | 428/428 (100.0%) | 0 | Upstream |
<!-- protocol:end -->

Registered means that a call has an answer. The answer can still do less than in VS Code. The [tests that VS Code has for its extension API](scripts/README.md#tests-of-the-extension-api) run in this app, too. All pass but the few that need something the test run leaves out, such as the clipboard. The [coverage report](host/protocol/coverage.md) lists the calls, and says which ones the [original baseline](host/protocol/coverage.md#original-workbench-baseline) counts although they are out of scope.

<!-- trace:start -->
At **0.883.0**, both suites together called **469/469 workbench methods** and 387/428 extension-host methods. That leaves 0 missing handlers and 0 registered workbench methods without a recorded test call.

| RPC receiver | Integration suite | Additional methods via direct client | Total methods reached |
| --- | ---: | ---: | ---: |
| Workbench | 458 | 11 | 469/469 (100.0%) |
| Extension host | 386 | 1 | 387/428 (90.4%) |
<!-- trace:end -->

An ordinary extension on this computer never makes some of these calls. They are about power, test runs, accounts and ports. A [small client](host/test/protocol-client.test.mjs) makes them in the tests instead.

**[Desktop checks](#native-workbench-checklist)** use the app in its real window, with the mouse and the keyboard. 185/185 passed on macOS at 0.337.0. 590 of 592 passed on Windows at 0.887.0, and the other two need Unix.

### Commands and settings

The calls above are for extensions. A [second list](host/protocol/parity.md) compares the commands and settings that VS Code has, without [what is out of scope](#scope). Names that make no sense in this app stand at its end, each with a reason.

<!-- parity:start -->
| Code OSS 1.150.0 | Known by name | Missing |
| --- | ---: | ---: |
| Commands | 1947/1950 (99.8%) | 3 |
| Settings | 1044/1067 (97.8%) | 23 |
<!-- parity:end -->

Known means that the app has the command, or reads the setting. It can still behave differently. The guides in [docs](docs) say where. The list has a reason for most of the names that are missing.

## Next milestones

What comes first is at the top.

1. **macOS and Linux** — Everything since 0.337.0 was written and tested on Windows. Use the app on both systems and repeat the desktop checks. Linux then needs a package.
2. **Installers** — Try the disk image on a Mac and the setup program on a Windows computer that never had the app. Update both once.
3. **A real other computer** — [Everything there](docs/remote.md#what-works) has only been tried with a server on the same computer. Connect over SSH with a published extension, to a server on Linux and on a slow line.
4. **A published Vim extension** — Edit with one from the gallery. Only a small test extension has [read typed keys](docs/line-commands.md#extensions-that-read-what-you-type) so far.
5. **What the tables still name** — The last [commands and settings](host/protocol/parity.md) without a reason, and the gaps under [What works today](#what-works-today).

## Recent milestones

- [x] **0.888** · Lists of extensions with rows that have no label.
- [x] **0.887** · Terminal suggestions that always come, and titles only from own programs.
- [x] **0.886** · No lost keys and clicks while a web page opens on Windows.
- [x] **0.885** · No sudden end of the app while a web page opens on Windows.
- [x] **0.884** · [Changed settings](docs/settings.md) reach extensions at once.
- [x] **0.883** · Repairs after a full test, such as undo in the [Markdown Editor](docs/markdown.md#write-in-the-finished-page).
- [x] **0.882** · Git's texts in the [language of a pack](docs/display-language.md).
- [x] **0.881** · Debug the [pages of an extension](docs/extension-development.md#debug-its-pages) that you develop.
- [x] **0.880** · Debug tests of extensions that use the [test CLI](docs/extension-development.md#tests-with-the-test-cli).
- [x] **0.879** · Debug pages in [browser tabs](docs/debugging-pages.md#a-browser-tab).
- [x] **0.878** · Extensions get the whole [developer tools of a browser tab](docs/browser.md#developer-tools), after a question.
- [x] **0.877** · Saved pages and workspaces with several folders for [files in browser tabs](docs/browser.md#files) on macOS.
- [x] **0.876** · Location, clipboard and notifications for [sites in browser tabs](docs/browser.md#permissions) on macOS, and notifications on Linux.
- [x] **0.875** · The [Markdown Editor](docs/markdown.md#write-in-the-finished-page) of VS Code, to write in the finished page.
- [x] **0.874** · [Pages of extensions keep what they store](docs/extension-ui.md#what-pages-store), and pages of the same kind can talk to each other.
- [x] **0.873** · [Compared previews of Markdown](docs/markdown.md#compare-previews) mark what has changed, in one page or in two.
- [x] **0.872** · On macOS, [pages of extensions](docs/extension-ui.md) can show other pages inside of them, such as **Simple Browser** does.
- [x] **0.871** · [Hints, headings, states and notes in your language](docs/display-language.md#what-changes), so that hardly any text of VS Code is left in English.
- [x] **0.870** · [Descriptions of settings in your language](docs/display-language.md#what-changes), on the page and as hints in `settings.json`, `tasks.json` and similar files.
- [x] **0.869** · [More texts in your language](docs/display-language.md#what-changes): lists, boxes and messages from the extension host.
- [x] **0.868** · A sign shows that [an extension works on what you paste](docs/copying.md#paste-in-another-way), and a click on it pastes the plain text.
- [x] **0.867** · Small notes say [what Find leaves out](docs/find.md#limits), which files in Quick Open aren't saved, and when an update would delete your files.
- [x] **0.866** · The hover of an object shows [what is inside of it](docs/debugging.md#see-values-in-the-code) while debugging, and Alt shows the hover of the language.
- [x] **0.865** · Values that [a step has changed](docs/debugging.md#variables-watch-and-call-stack) stand out while debugging, and lead to files, pages and the code of functions.
- [x] **0.864** · A debugger can tell [how far it is](docs/debugging.md#long-work) with long work, and you can cancel it.
- [x] **0.863** · Long lists of values open [in parts](docs/debugging.md#variables-watch-and-call-stack) while debugging, without a limit.
- [x] **0.862** · A debugger can [start again by itself](docs/debugging.md#restart), and a restart can have tasks of its own.
- [x] **0.861** · **Stop** lets a debugged program [clean up](docs/debugging.md#stop), and the second time ends it at once.
- [x] **0.860** · A dialog says why [a program doesn't start](docs/debugging.md#when-a-program-doesnt-start), opens `launch.json` or looks for a debugger.
- [x] **0.859** · Tasks run in [the shell of new terminals](docs/tasks.md#choose-the-shell-for-tasks) with its startup files, unless they name another one.
- [x] **0.858** · The [list of terminal profiles](docs/terminal.md#choose-the-shell-and-its-environment) has those of extensions, icons, sections and a button for a profile of your own.
- [x] **0.857** · Terminals [find the shells of a computer](docs/terminal.md#choose-the-shell-and-its-environment) as VS Code does, and start PowerShell on Windows.
- [x] **0.856** · [Groups of tasks](docs/tasks.md#run-a-group-of-tasks) can start servers and watchers, which go on after a program and serve the next one.
- [x] **0.855** · F5 starts [what Run and Debug shows](docs/debugging.md#choose-what-starts), and extensions start their debuggers without a question.
- [x] **0.854** · [Tasks](docs/tasks.md) of a trusted folder start without a question.
- [x] **0.853** · [Programs of a debugger](docs/debugging.md#run-a-program-in-a-terminal) run in a shell that stays, and start without a question in a trusted folder.
- [x] **0.852** · [Extensions that need a missing one](docs/extensions.md#extensions-that-need-each-other), and outputs of notebooks that nothing can show, lead to what helps.
- [x] **0.851** · The Settings page says [where else a setting is changed](docs/settings.md#the-words-beside-a-name), which extension changed its default, and whether it is new.
- [x] **0.850** · [Recent commands of a terminal](docs/terminal.md#run-a-command-again) can be pinned, removed and seen in the terminal, with what they printed.
- [x] **0.849** · Lists, [Quick Open](docs/quick-open.md) and symbols find names, order them and mark letters as VS Code does.
- [x] **0.848** · On Linux, extensions stay signed in: their secrets are in [the keyring of the desktop](docs/accounts.md#where-secrets-are-on-linux).
- [x] **0.847** · [All shortcuts work in pages](docs/shortcuts.md#keys-in-pages), unless the page uses the key itself.
- [x] **0.846** · [Browser tabs on Linux](docs/browser.md#on-linux), drawn by a browser that is installed there.
- [x] **0.845** · [Pages of extensions on Linux](docs/extension-ui.md#pages-on-linux), drawn by a browser that is installed there.
- [x] **0.844** · [Less motion](docs/window.md#reduce-motion) on macOS and Linux, and high contrast on Linux, as the system asks.
- [x] **0.843** · [Proxy scripts](docs/network.md#use-a-proxy) on macOS and Linux.
- [x] **0.842** · [Find text in PDF files](docs/pdf.md#find-text) on macOS.
- [x] **0.841** · Browser tabs on macOS show pages [as a phone or tablet does](docs/browser.md#pages-on-a-phone).
- [x] **0.840** · On macOS, pages of extensions reach servers whose port the extension maps.
- [x] **0.839** · On macOS, text can be dragged between editors and other programs.
- [x] **0.838** · Images show the colors that their color profiles describe.
- [x] **0.837** · Extensions find files and text in your folder about three times as fast.
- [x] **0.836** · AVIF files open as [images](docs/images.md) on macOS.
- [x] **0.835** · On a Mac, a swipe with three fingers can [go to the editor you used before](docs/window.md#go-back-to-where-you-were).
- [x] **0.834** · Editors can have [more or less space between their letters](docs/fonts.md#put-space-between-letters).
- [x] **0.833** · On macOS, extensions can measure the elements of a page in a [browser tab](docs/browser.md).
- [x] **0.832** · On macOS, [Find in a browser tab](docs/browser.md#find-in-a-page) shows how many matches there are.
- [x] **0.831** · On macOS, windows can be [tabs of one window](docs/window.md#windows-as-tabs).
- [x] **0.830** · On macOS and Linux, you can [zoom the whole window](docs/window.md#zoom-the-window), as on Windows.
- [x] **0.829** · On macOS, you can [keep a window on top](docs/window.md#keep-a-window-on-top) of those of other apps.
- [x] **0.828** · On macOS, [HTML files open in browser tabs](docs/browser.md#files), and pages have [developer tools](docs/browser.md#developer-tools).
- [x] **0.827** · Extensions that follow the elements of a page in a [browser tab](docs/browser.md) hear of every change.
- [x] **0.826** · On macOS, pages in [browser tabs](docs/browser.md#downloads) can save files, ask for camera and microphone, show messages, and ask for a name and password.
- [x] **0.825** · On macOS, [browser tabs say why a page can't be loaded](docs/browser.md#pages-that-dont-load), and show certificates that are not valid.
- [x] **0.824** · On macOS, [browser tabs keep what sites store](docs/browser.md#cookies-and-other-data), so you stay signed in.
- [x] **0.823** · [Dialogs for files](docs/opening.md#where-dialogs-start) on macOS and Linux start in the right folder, and show only the kinds of files that an extension asks for.
- [x] **0.822** · [Grey text of extensions](docs/suggestions.md#see-suggestions-as-grey-text) goes on after the suggestion that is selected in the list.
- [x] **0.821** · Shortcuts can [name a key by its place](docs/shortcuts.md#name-a-key-by-its-place), whatever the layout of the keyboard is.
- [x] **0.820** · Extensions that search with VS Code's `rg` find [a program like it](host/README.md#the-search-program).
- [x] **0.819** · Open source, under the [BSD 3-Clause License](LICENSE), with [a guide for contributors](CONTRIBUTING.md).
- [x] **0.818** · New extensions [start at once](docs/install-extensions.md#when-extensions-restart), while the others keep running.
- [x] **0.817** · Edit [what an extension proposes](docs/comparisons.md#edit-both-sides), such as a change by Claude Code, before you accept it.
- [x] **0.816** · **Restart** of a paused page in the [JavaScript debugger](docs/debugging-pages.md) always stops in the new page.
- [x] **0.815** · Extensions keep [their unpacked folder](docs/install-extensions.md#where-the-files-of-an-extension-are) between starts, so large ones start faster and find what they have loaded.
- [x] **0.814** · [Discussions](docs/comments.md) show icons for their actions, which leaves room for the heading.
- [x] **0.813** · [Pages of extensions](docs/extension-ui.md#use-the-pages-of-extensions) can change their own address. Claude Code no longer hangs after a message.
- [x] **0.812** · [The `code-gpui` command](docs/window.md#use-the-code-gpui-command-in-every-terminal) installs on macOS with the password of an administrator.
- [x] **0.811** · [Develop an extension](docs/extension-development.md) with the app itself: F5 opens a window for it, with breakpoints, and its tests run from the command line.
- [x] **0.810** · [Sign in to a proxy](docs/network.md#sign-in-to-a-proxy) once, with a password or your account, for extensions, Open VSX and new versions.
- [x] **0.809** · [The proxy of the system](docs/network.md#use-a-proxy), also with a script, for extensions, Open VSX and new versions.
- [x] **0.808** · [Drag files](docs/explorer.md#copy-move-and-drop) and [text](docs/selecting.md#move-and-copy-text) to other programs, and text from there into an editor.
- [x] **0.807** · [Suggested changes in other files](docs/suggestions.md#accept-changes-elsewhere), which **Tab** opens.
- [x] **0.806** · [A box near the cursor](docs/suggestions.md#accept-changes-elsewhere) for a suggested change outside of the screen.
- [x] **0.805** · [Stage parts of a file](docs/comparisons.md#edit-both-sides) that is not saved.
- [x] **0.804** · [A button to share a file](docs/extension-ui.md#share-a-file) in the title bar, and two more small parts of VS Code.
- [x] **0.803** · [Performance profiles](docs/debugging-javascript.md#performance-profiles) of JavaScript programs and pages, with tables, a flame chart and heap snapshots.
- [x] **0.802** · [Long notebooks](docs/notebooks.md#long-notebooks) are as quick as short ones.
- [x] **0.801** · [The Search view finds the cells of notebooks](docs/search.md#search-in-notebooks), with their formatted text and outputs.
- [x] **0.800** · [Type in both sides](docs/comparisons.md#edit-both-sides) of a comparison of two files.
- [x] **0.799** · [Debug pages in Chrome and Edge](docs/debugging-pages.md) without an extension.
- [x] **0.798** · [Diagrams in Markdown](docs/markdown.md#diagrams), in the preview and in notebooks.
- [x] **0.797** · [Formulas in Markdown](docs/markdown.md#formulas), in the preview and in notebooks.
- [x] **0.796** · [Debug JavaScript and TypeScript](docs/debugging-javascript.md) in Node.js without an extension.
- [x] **0.795** · [A roadmap that is true again](#where-we-stand): what works, what is missing, and what nobody has seen working yet.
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
- [x] **0.770** · Files on another computer can be [dragged into editors](docs/copying.md#drop-files-into-a-text), texts and views.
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
- [x] **0.621** · [Semantic colors of extensions](docs/themes.md), custom data for CSS and HTML, and a memory of extensions for each profile.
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

| Area | What you can do | What is missing |
| --- | --- | --- |
| [Editor](docs/tabs.md) | Edit in tabs, [groups](docs/layout.md), halves of a tab and [windows of their own](docs/editor-windows.md). Use several cursors, folding, the [minimap](docs/minimap.md), Sticky Scroll, breadcrumbs and [snippets](docs/snippets.md). [One Undo](docs/refactoring.md) takes back a change in many files. | On Linux, you can't [drag text](docs/selecting.md#limits) to another program or from there. All lines have the same height, and all letters the same size. |
| [Files](docs/explorer.md) | Create, rename, move and delete files, and take that back. Look at [pictures](docs/images.md), [PDF files](docs/pdf.md), [sound and videos](docs/sound-and-video.md). [Unsaved text](docs/recovery.md) and [older versions](docs/local-history.md) of a file don't get lost. | The Recycle Bin is only for files of this computer. Elsewhere, [Undo](docs/explorer.md#undo-changes-to-files) brings back smaller files. |
| [Search](docs/search.md) | Search and replace in all files, take a replacement back, and keep results in a [Search Editor](docs/search.md#use-a-search-editor). | A replacement leaves out files that are too large for an editor, and those that don't fit their encoding. |
| [Languages](docs/languages.md) | See all languages of VS Code with their colors. [JavaScript, TypeScript](docs/typescript.md), [JSON](docs/json.md), [HTML, CSS](docs/web-languages.md) and [Markdown](docs/markdown.md) have suggestions and find mistakes without an extension. Other languages get this from extensions. | [CSS, SCSS and Less](docs/web-languages.md#css-scss-and-less) only know the names in the same file. The **Markdown Editor** of VS Code 1.150, which shows Markdown with its layout while you type, is not there. |
| [Comparisons](docs/comparisons.md) | Edit both files, take changes back, find moved code, and compare many files or [notebooks](docs/notebooks.md) in one tab. | You [can't type](docs/comparisons.md#limits) in the original while the comparison has one column. |
| [Git](docs/git.md) | [Commit](docs/commits.md), [branch](docs/branches.md), stash and sync in [several repositories](docs/repositories.md). Look into the [graph](docs/graph.md), [stage single lines](docs/changed-lines.md) and [resolve conflicts](docs/merging.md). | During a rebase, each name of a file that [both sides renamed](docs/merging.md#files-that-both-sides-renamed) has an entry of its own. Pictures and other files without text have no merge editor. |
| [Terminal](docs/terminal.md) | Use several shells beside each other, as editors or in windows of their own. [Text and folder](docs/terminal.md#terminals-that-come-back) come back after a restart. | After a restart, a new shell starts. The programs of the old one have ended. |
| [Tasks](docs/tasks.md) | Run the tasks of a folder, a workspace or an extension, and find their problems in the code. | Tasks that should [start with the folder](docs/tasks.md#review-folder-open-tasks) wait until you start them. |
| [Run and debug](docs/debugging.md) | Set breakpoints, step, and read and change values, in several programs at once. | Only [JavaScript and TypeScript](docs/debugging-javascript.md) work without an extension, in Node.js and in [pages](docs/debugging-pages.md). |
| [Tests](docs/testing.md) | Run, debug and repeat tests, and see which lines they ran. | The tests come from extensions. [Coverage of a single test](docs/testing.md#see-what-the-tests-ran) needs one that reports it. |
| [Notebooks](docs/notebooks.md) | Edit and run cells, look at variables, and use a REPL. A notebook can be open in several editors. Unsaved changes come back after a restart. | The kernels come from extensions. |
| [Extensions](docs/extensions.md) | [Find](docs/install-extensions.md) them on Open VSX, install, update and go back to an older version. They can bring [views and pages](docs/extension-ui.md), editors and much more. Some also run in [folders that you don't trust](docs/extensions.md#extensions-in-restricted-mode). | Microsoft's Marketplace is only for its own products, so some extensions are missing. An extension that needs [something the app doesn't have](host/README.md#compatibility) can fail when it starts. |
| [Browser tabs](docs/browser.md) | Read pages and try your own beside the code, also in the size of a phone. The tabs come back after a restart. | macOS and [Linux](docs/browser.md#on-linux) can do less. |
| [Folders on other computers](docs/remote.md) | Open a folder through an extension that finds the computer. Extensions, terminals, search, Git, tasks, debugging and tests run over there, and [ports](docs/remote.md#ports) lead to this computer. An extension can also provide a folder [from anywhere else](docs/virtual-folders.md), beside your own ones. | Extensions over there can't use language models. Folders that an extension provides have [no Git, no ports and no shell](docs/virtual-folders.md#what-doesnt-work-yet). |
| [Settings](docs/settings.md) and [profiles](docs/profiles.md) | Change settings on a page or as a file, for all folders, one folder or one language. A profile has its own settings, [shortcuts](docs/shortcuts.md), snippets, tasks and extensions. You can take it to another computer as a file. | Some settings with nested values are only for the file. |
| [Look](docs/themes.md) | Use the color themes and icons of VS Code or of extensions, and choose the [language of the app](docs/display-language.md). | Texts that VS Code doesn't have stay in English. |
| [Accessibility](docs/accessibility.md) | Work with the keyboard, hear sounds, and read hovers, terminals and comparisons line by line. | See [what nobody has tried](#behavior-still-to-verify). |
| [Services of extensions](docs/extension-services.md) | Dictate and listen, look into MCP servers, [forward ports](docs/network.md#forward-a-port) of this computer, and use the [proxy](docs/network.md#use-a-proxy) of the system. | The file `mcp.json` of a folder isn't used. On this computer, the app finds no ports by itself. |

## Behavior still to verify

The tests pass for all of this, or there is no test. No person has seen it work.

- [ ] **macOS** — The first use on a Mac since 0.337.0 found two faults, which 0.812 and 0.813 correct. Nobody has tried the corrections there yet. Checks on Windows only show that the code compiles for that system. Try the menus at the top of the screen, files from Finder, the icon in the Dock, terminals, and pages of extensions.
- [ ] **Linux** — The app has only run there for less than a minute. Nobody has looked at its window or used an extension in it. Try GNOME and KDE, with Wayland and with X11, the [entry in the menu](scripts/README.md#linux), and [browser tabs](docs/browser.md#on-linux) and [pages of extensions](docs/extension-ui.md#pages-on-linux) with Chromium, Chrome and Edge. Also open are the [keyrings](docs/accounts.md#where-secrets-are-on-linux) of both desktops.
- [ ] **Installers** — The setup program and the disk image on a computer that never had the app, and an update from one version to the next. The recent folders in the menu of the app's icon also need an installed app.
- [ ] **Keyboards** — Input methods for Chinese, Japanese and Korean on Windows. Shortcuts of Shift and a symbol on layouts other than US, on macOS and Linux.
- [ ] **Screen readers** — The names and announcements are there, but no real screen reader has read them.
- [ ] **Servers** — Fetch and push over SSH and HTTPS, signing in to an MCP server or a company account, the [proxy of the system](docs/network.md#use-a-proxy) on macOS and Linux, and a [proxy of a company](docs/network.md#your-account) that wants to know your account. The tests use folders and servers on the same computer.
- [ ] **Sound** — Dictation and reading aloud with a real microphone and speaker.
- [ ] **Large extensions** — Claude Code answers messages in a test with a server of its own. Signing in, changing files and running commands with it are open.
- [ ] **Other computers** — In the tests, a server on the same computer stands for [another one](docs/remote.md). A server on Linux, a slow network, and a published extension that connects are open. So are the `code` command and Git with a released server, and published extensions that [provide a folder](docs/virtual-folders.md).

## Native workbench checklist

The [desktop checks](scripts/desktop-probes.mjs) in ten areas. **185/185 passed on macOS at 0.337.0. 590/592 passed on Windows at 0.887.0 and two were skipped.** An area can have mistakes even if all of its checks pass.

| Area | macOS 0.337.0 | Windows 0.887.0 | Not covered by the checks | Try it by hand |
| --- | ---: | ---: | --- | --- |
| [Layout and windows](src/workbench/view.rs) | 20/20 | 68/68 | Copies of the app that were started by themselves don't know the windows of each other. | Move an unsaved half of a split editor and a view of an extension. Look at the cursor, the terminal, and the places after a restart. |
| [Editor and navigation](src/workbench) | 27/27 | 171/171 | Input methods. A click on the last letter of a line always puts the cursor behind it. | Edit folded and wrapped code. Go to a match and repair the problem there. |
| [Explorer and search](src/workbench/explorer.rs) | 13/13 | 24/24 | Undo in Explorer after the window was closed. It forgets its steps then. | Give two files in different folders the same name. Stop a search, and replace only some of the matches. |
| [Git](src/workbench/source_control.rs) | 13/13 | 36/36 | Servers, over SSH and HTTPS. | Use two copies of a repository. Resolve or stop a merge, and look whether your other changes are still there. |
| [Debugging and testing](host/src/debug) | 22/22 | 42/42 | On Windows, whether a stopped program has really ended. | Stop a program while it waits. Pause in code that has no file. Run tests again and see whether the old marks go. |
| [Settings](src/workbench/settings.rs) | 9/9 | 30/30 | Settings that are only for the file. | See where a value comes from and reset it. Give two commands the same keys. |
| [Languages](src/workbench/syntax_tokens.rs) | 13/13 | 24/24 | Several extensions for one language, and fast typing while they answer. | Install an extension that only has a grammar. Look at code inside other code, change the theme, and remove the extension. |
| [Tasks and terminals](docs/tasks.md) | 13/13 | 34/36 | Two checks with Bash need Unix. | See whether the folder, the variables and the shell are right. A task that you decline must never start. |
| [Extensions and webviews](src/webview.rs) | 46/46 | 149/149 | Input methods in pages. | Use two profiles. Interrupt an update. Type in a page of an extension, also with an input method, and restart. |
| [Launch and recovery](src/main.rs) | 9/9 | 12/12 | A power cut while files are written. | Change files in other programs while the app is closed. Look at your unsaved text and the [local history](docs/local-history.md) after the start. |

Run the [desktop checks](CONTRIBUTING.md#run-desktop-checks) to repeat them.

### Windows verification

**All 590 workflows compiled for Windows passed in one run at 0.887.0 on Windows 11 x64.** The run used a debug build that was not installed, and made-up clicks and keys. The [packaging notes](scripts/README.md#windows-desktop-checks) say how to repeat it.

- [ ] Install the app with its setup program, and use it with no other Node.js on PATH.
- [ ] Type with an input method. Work with split editors and restored windows for a while, with a real keyboard.
- [ ] End a debugged program and a task, and check in the Task Manager that nothing of them is left.
- [ ] Open two files of one folder from two terminals with `--wait --reuse-window --goto`. Close the second one first. Only its terminal must go on.
- [ ] Change the displays while a web page opens. A workflow checks this only with made-up reports of Windows.

Two checks with Bash need Unix. The checks for ended programs and for some mouse actions look less closely on Windows.

### Latest verification

The last complete run on each system:

**0.887.0 on Windows 11 x64**

- 590 of 592 desktop workflows passed in one run, several at a time. The other two are for Unix. Four of them needed a second try.
- All 590 also passed with the tree for screen readers turned on, where every element that can be clicked needs a role and a name.
- They passed with the pages drawn by Microsoft Edge, too, as an installed browser does it on Linux.
- Of VS Code's own API tests, 313 passed and 7 failed. Of the tests of its built-in extensions, 1,080 passed and 24 failed. The [lists of the failing ones](scripts/api-tests) give a reason for each.
- 3,218 Rust tests passed, and Clippy passed with warnings denied. Four tests that use the live registry or the Recycle Bin were not repeated.
- The host passed 2,458 of 2,461 tests. Of the three that were skipped, two need Unix and one needs the right to make symbolic links.
- The app and its tests also compile for macOS and Linux. That was checked on Windows. The tests did not run on the two other systems.

**0.337.0 on macOS arm64**

- The packaged smoke build passed 185/185 desktop checks across all ten areas, with no failures, skips or unrun checks.
- The release passed 18 command-line checks and the [checks of its own Node.js and host](scripts/smoke-package.mjs) with an empty PATH. Its signature was made on the same computer and has no developer behind it.
- All 726 Rust tests passed, including three with the live registry. Clippy passed with warnings denied. The host passed 1,343 tests, without those for WebView2 and for ending tasks on Windows.

The checks use repositories, servers and accounts that belong to the tests, and no microphone or speaker.

## Scope

These parts of VS Code are left out on purpose: the built-in chat, Copilot and agents, MCP servers for the chat, services that only work with Microsoft's products, the built-in sign-in for GitHub and Microsoft, and telemetry. Extensions that you install can bring their own side bars, accounts, models and tools.

The original baseline of the protocol still counts four calls of these parts as missing. Two record telemetry, and two are for remote agents of the [Chat API](https://github.com/microsoft/vscode/blob/1.150.0/src/vscode-dts/vscode.proposed.remoteAgentHost.d.ts#L36-L54).

## Keeping this page current

- Each release adds its milestone here and an entry to the [changelog](CHANGELOG.md), and changes what is no longer true under [What works today](#what-works-today) and [Behavior still to verify](#behavior-still-to-verify).
- `node scripts/version.mjs` updates the link to the release.
- `npm run record:protocol --prefix host` counts the calls and writes the summary of the tests, once all tests have passed. `npm run test:protocol --prefix host` only checks the files.
- `npm run parity --prefix host` updates the table of commands and settings and the list of missing names.
- The numbers of the desktop checks come from one [complete run](CONTRIBUTING.md#run-desktop-checks). A part of a run can't replace them.
