# Milestones

## 0.888.0

- A list of an extension opens also if one of its rows has no label. Before, the list never came, and the extension waited forever. VS Code shows an empty row, too.
- A message of an extension without a text shows nothing, as in VS Code, instead of a line about a "Host protocol error" in the output.

## 0.887.0

- Suggestions in a terminal come also if a setting changes while the list says "Loading...". Before, it stayed like that until the next key.
- On Windows, the title of a terminal could name a program that has nothing to do with it, such as a service of OneDrive, and closing the terminal could ask because of that program. Windows gives the number of an ended program to a new one. Now only programs that started after the shell count.
- An extension that opens an editor of its own finds the tab right afterwards also on a very busy computer.
- A key or a button for a command of an extension that is just starting waits for it, as in VS Code, instead of saying that there is no such command.
- An undo takes back a whole step also if another window of the app comes to the front in the same moment.

## 0.886.0

- Keys and clicks are no longer lost if they come while a web page opens on Windows. The app takes them up as soon as the page has started.

## 0.885.0

- On Windows, the app could end by itself when a web page opened after a click or a key: a browser tab, a Markdown preview or a page of an extension. Now everything else waits for the short moment in which the page starts.

## 0.884.0

- Extensions hear of a [changed setting](docs/settings.md) at once, so the next command already works with it. Before, it took them up to half a second.

## 0.883.0

Repairs after a full test of everything, for which we also ran VS Code's own tests of the Markdown Editor.

- Undo and redo in the [Markdown Editor](docs/markdown.md#write-in-the-finished-page), and in other pages that show a text, take back a whole step such as a word. Before, it was one letter at a time.
- A file that is open when the app starts also gets the Markdown Editor, if you made it the default for such files.
- Extensions know which files are read-only, and the Markdown Editor doesn't let you type in them.
- If extensions change a text several times in a row, the changes happen in that order. Before, a later one could replace an earlier one.
- An extension that opens a file in an editor of its own can work with the new tab right away.
- Extensions that can only read a [browser tab](docs/browser.md#developer-tools) no longer wait forever for the page. They can also open an empty tab.
- On Windows, settings of extensions are saved even if another program, such as a virus scanner, looks at the file at that moment.

## 0.882.0

Source Control speaks the [language of your pack](docs/display-language.md), too.

- Git's commands, questions, messages, the states of files and the groups of changes appear in the language of a pack. Before, only its settings did.
- Buttons in messages of Code GPUI change with the language as well.
- So do the texts that Code GPUI shares with other extensions of VS Code, such as those for merge conflicts.

## 0.881.0

Debug the [pages of your extension](docs/extension-development.md#debug-its-pages), too.

- With `"debugWebviews": true` in `launch.json`, the debugger also stops in the scripts of webviews, views and custom editors. The call stack lists each page.
- Breakpoints work in files that a page loads and in the sources of a bundle. The page waits until they are set, so it also stops at its start.
- This works on Windows and Linux, but not on macOS.

## 0.880.0

Debug the tests of an extension that uses the [test CLI](docs/extension-development.md#tests-with-the-test-cli).

- `testConfiguration` in `launch.json` names the file of `@vscode/test-cli`, such as `.vscode-test.mjs`. The debugger reads from it which tests there are and how their window starts.
- If there are several, choose one from a list, or name it in `testConfigurationLabel`.

## 0.879.0

The debugger also stops in pages that are in a [browser tab](docs/debugging-pages.md#a-browser-tab).

- **Integrated Browser: Launch** in `launch.json` opens the page in a tab and debugs it there. It doesn't need Chrome or Edge on Windows.
- **Integrated Browser: Attach** connects to a tab that is open. You choose it from a list, or `urlFilter` finds it.
- Configurations with the type `editor-browser` that you wrote for VS Code work, too.
- This works on Windows and Linux. The browser tabs of macOS can't do it.

## 0.878.0

Extensions that you allow to look into a [browser tab](docs/browser.md#developer-tools) get the same developer tools as in VS Code.

- They can run scripts in the page, stop at breakpoints and watch the network. This also counts for frames of other sites and for workers.
- They can open more tabs and connect to each of them.
- Each extension has a connection of its own, so two of them don't get in each other's way.
- The question before it says what an extension can do then.
- This works on Windows and Linux. On macOS extensions can still only read a page.

## 0.877.0

[Files in browser tabs](docs/browser.md#files) can do the same on macOS as on Windows and Linux.

- Pages that a browser saved as one file, with the ending `.mht` or `.mhtml`, open in a tab.
- In a workspace with several folders, a page can use the files of all of them, not only of its own.
- We could not try this on a Mac yet.

## 0.876.0

Sites in browser tabs can use more, if you allow it.

- On macOS a page can ask for [your location and the clipboard](docs/browser.md#permissions), and show notifications. Until now WebKit refused all three without a word.
- On Linux a page can show notifications, too.
- A notification says which site it comes from, and a click on it shows the tab again.
- We could not try this on a Mac yet.

## 0.875.0

Write Markdown in its finished form, with the [Markdown Editor](docs/markdown.md#write-in-the-finished-page) of VS Code.

- Run **Reopen Editor With…** on a Markdown or text file and choose **Markdown Editor**. Headings, tables, lists, formulas, pictures and [diagrams](docs/markdown.md#diagrams) look as in the preview, and you type right there. The marks of Markdown show only where the cursor is.
- Undo, saving, links, suggestions, **F2** and pasted pictures work as in the text. A bar at the side shows what changed since the last commit.
- The app is about 2 MB larger for it.
- On macOS, WebKit lacks a part that this editor writes with, so the app brings its own. We could not try that on a Mac yet.

## 0.874.0

[Pages of extensions](docs/extension-ui.md#what-pages-store) keep what they store.

- Until now each page began with nothing. What it kept in the browser's storage, for example your choice of colors in a drawing program, was gone when you closed it.
- Pages of the same editor or view can talk to each other now. So both sides of [compared previews of Markdown](docs/markdown.md#compare-previews) scroll together.
- All of them share one browser, so a second page needs less memory and opens sooner.

## 0.873.0

[Previews of Markdown](docs/markdown.md#compare-previews) mark what has changed when you compare two versions of a file.

- Until now both versions stood next to each other as if they had nothing to do with each other. Now each one knows the other: new, changed and removed parts have a color.
- Set `diffEditor.renderSideBySide` to `false` to have one page with the changes in place of two. The open comparison changes with the setting.
- Other extensions can do the same with their own editors.

## 0.872.0

On macOS, pages of extensions can show other pages inside of them.

- **Simple Browser** showed an empty page there, and so did extensions that preview your site, such as Live Preview. The app refused every address that was not its own, also in the frames of a page.
- A frame can still not show a file of your computer by its address. Extensions have to allow their folders for that.
- We could not try this on a Mac yet.

## 0.871.0

With a [language pack](docs/display-language.md), hardly any text of VS Code is left in English.

- Hints in text fields, headings of pages, names of tabs, notes about lines and files, states of tests, tasks and cells, and buttons in all views are translated now.
- So are short sentences with a name or a number in them, such as **Showing 3 of 12** or **Last reply from Ada**.
- The names of columns, of groups in lists, and what a list says when it is empty follow your language too.
- Titles of the dialogs for files are translated. The rest of these dialogs is in the language of your system.
- The hint in the field of **Settings** is **Search settings** now, as in VS Code.

## 0.870.0

With a [language pack](docs/display-language.md), **Settings** explains itself in your language.

- The descriptions of settings and of their values are translated, also those of Git. The names of settings stay in English, as in VS Code.
- So are the hints in `settings.json`, `tasks.json`, `launch.json`, `keybindings.json` and the files of themes and extensions.
- The buttons of **Settings** and **Keyboard Shortcuts** are translated too. Some have the names now that VS Code gives them, such as **Open Settings (JSON)** instead of **Open JSON**.
- A description stays in English if the one of VS Code would be wrong here, for example because it names a service of Microsoft that Code GPUI never asks.

## 0.869.0

With a [language pack](docs/display-language.md), more of the app is in your language.

- Lists and boxes ask in your language, for example when you run a task, choose a debugger, a formatter or a kernel, insert a snippet or forward a port. So do the questions about accounts and extensions, and most messages of debugging, tests and tasks. Until now everything that comes from the extension host was in English.
- Commands of the host have translated names in the Command Palette. You can still find them by their English names.
- Texts with the name of the app are translated too, such as **About Code GPUI** and **Quit Code GPUI**.

## 0.868.0

You see when [an extension works on what you paste](docs/copying.md#paste-in-another-way), and don't have to wait for it.

- If an extension needs more than half a second for a paste, a sign turns at the cursor. Click it to paste the plain text at once. Until now the editor gave up after two seconds without a word, so slow extensions never had a chance.
- The same sign appears when you drop a file into a text. A click on it stops the drop.
- If you type or move the cursor, the paste ends and your text stays as it is.
- **Paste As...** shows in the status bar that it works. The last row of its list lets you choose which way comes first.
- If an extension can't prepare what you chose, a message has the reason.

## 0.867.0

Small notes tell you [what is left out](docs/find.md#limits), and what you could lose.

- Rest the mouse on the number of matches in Find when there are more than 19,999. It says that only the first ones are highlighted, and that Replace All still works on the whole text.
- [Quick Open](docs/quick-open.md#go-to-a-file) marks a file with changes that you haven't saved, and tells a screen reader about them.
- The button that opens a file to the side in Quick Open shows if that is to the right or below.
- The note about a very long line without colors names the setting that you can change, if a setting is the reason.
- A review comment that you begin has the heading **Start discussion**. Until now it had the name of the extension.
- A message warns you when you open a folder inside of the installed app, because [an update deletes it](docs/updates.md#keep-your-files-elsewhere). On macOS and Linux another one warns you when the app runs as root. We could not try these two on macOS or Linux yet.

## 0.866.0

The hover of a value [shows what is inside of it](docs/debugging.md#see-values-in-the-code) while you debug.

- Rest the mouse on the name of an object and open the values in it, as in **Variables**. A right click copies a value or adds it to **Watch**. Until now the hover had one line of text.
- Hold Alt, or Option on macOS, to see the hover of the language instead. Until now you couldn't see it in the file where the program waits.
- The value has its color, and its links work.
- The hover waits a little longer before it opens, as in VS Code, so it is less often in your way.

## 0.865.0

You see [what a step has changed](docs/debugging.md#variables-watch-and-call-stack) in the debugger.

- Values in **Variables** and **Watch** that are not the same as before the last step have a colored background, as in VS Code. Until now you had to remember them.
- Ctrl and a click on a value, or ⌘ and a click on macOS, opens the page or the file that it names. A function opens at its code if the debugger knows where it is, in the Debug Console too.
- Names that a debugger adds, such as `[[Prototype]]`, are paler than the names of your program.
- Values can have colors if the debugger sends them. Until now you saw the characters for the colors.
- A row shows the first 1,024 characters of a very long value, so the lists stay fast. **Copy Value** still has all of it.

## 0.864.0

A debugger can [tell how far it is](docs/debugging.md#long-work).

- While a debugger works on something long, such as reading symbols, a line moves at the top of Run and Debug, and a message shows how far it is. You can cancel work that the debugger can stop. Until now nothing told you why a program didn't start yet.
- Debuggers hear which language you use, so their own messages can be in it.

## 0.863.0

Long lists in the debugger [open in parts](docs/debugging.md#variables-watch-and-call-stack).

- A list with more than 100 values shows parts such as `[0..99]`, in **Variables**, **Watch** and the Debug Console. This is fast for lists with millions of values too. Until now you saw the first 500 values, and nothing said that there were more.
- **Variables**, **Watch** and the Debug Console have no limit of 500 rows and 8 levels anymore.
- An object that is inside of itself opens one level at a time. Until now all eight levels opened at once with some debuggers.
- If a debugger can't read what is inside of a value, the reason is in its place in the list.

## 0.862.0

A debugger can [start again by itself](docs/debugging.md#restart).

- When a debugger loses its program and asks for a new session, it gets one with what it wants to keep, for example after `nodemon` has started the program anew. Until now the session ended.
- A configuration can have `preRestartTask` and `postRestartTask` for **Restart**.
- If you write a debugger, set `debugServer` to the port where its adapter waits. Until now such a configuration didn't start.

## 0.861.0

A debugged program can [clean up before it ends](docs/debugging.md#stop).

- **Stop** asks the program to end if the debugger can do that. The program can close its connections or save its work, and stays in the toolbar until it is done. **Stop** once more ends it at once. Until now every program ended at once.
- **Restart** gives the program a moment for that too.
- With `stopAll` in a compound, only **Stop** ends all of its programs, as in VS Code. If one program ends by itself, the others go on.
- A debugger has two seconds for its own end, not half a second.

## 0.860.0

A dialog says why [a program doesn't start](docs/debugging.md#when-a-program-doesnt-start), with buttons that help.

- **Open 'launch.json'** shows the configuration, and **Install … Extension** looks for a debugger if you have none for this kind of program. Until now there was only a message.
- The text of a debugger can have a button for its help page. Until now you saw only a short text without the details.
- If the debugger wrote something before it gave up, the Debug Console opens.
- A debugger can ask to look at `launch.json` first. Then the file opens, and it is written if there is none. Until now nothing happened.
- Extensions that start a program hear `false` if it can't start, as in VS Code.

## 0.859.0

Tasks run in your usual shell.

- A shell task that doesn't name a shell runs in [the shell of new terminals](docs/tasks.md#choose-the-shell-for-tasks), with the arguments and variables of its profile. On Windows, tasks always used the old Windows PowerShell until now. On a Mac, the shell reads `.zprofile` first, so it finds tools that are only in the `PATH` from there. We could not try this on a Mac yet.
- `terminal.integrated.automationProfile.windows`, `.osx` and `.linux` still choose another shell for tasks.
- A task with `options.shell.args` but without `executable` gets the flag that runs a command. Until now it didn't start.
- A shell of a Linux system (WSL) can run tasks too.

## 0.858.0

The list of terminal profiles works as in VS Code.

- **Terminal: Create New Terminal (With Profile)** shows [the profiles of extensions beside your own](docs/terminal.md#choose-the-shell-and-its-environment). Until now they were in a second list. Each has its icon and color, and the other shells of your computer have a section of their own.
- A terminal of an extension can be the one that new terminals use. Choose it with **Terminal: Select Default Profile**.
- The gear beside a shell makes a profile of your own from it. You give it a name, and it goes into your user settings.
- The menu beside the plus lists the terminals of extensions too, also for a split.
- If your usual profile no longer exists, new terminals start the shell of the system. Until now they didn't start.
- On Windows, the text that an extension shows at the top of its terminal stays there when the shell starts.

## 0.857.0

Terminals find your shells, as in VS Code.

- On Windows, [a new terminal](docs/terminal.md#choose-the-shell-and-its-environment) starts the newest PowerShell instead of the Command Prompt. If you prefer the Command Prompt, choose it with **Terminal: Select Default Profile**.
- On macOS and Linux, the list of profiles has all shells of `/etc/shells`, such as a newer Bash of Homebrew, and tmux. We could not try this on a Mac yet.
- On Windows it has Cygwin, MSYS2 and Cmder too. Because other people can often change their folders, Code GPUI asks before it uses them. It also finds PowerShell and Git Bash from the Microsoft Store, from Scoop and in other folders.
- The list shows the path of each shell and how it starts.
- On Linux, a new terminal no longer starts a login shell. Bash reads `.bashrc` then.

## 0.856.0

Groups of tasks work as in VS Code.

- A task can [start several servers or watchers at once](docs/tasks.md#start-several-servers-at-once), also ones without a problem matcher.
- A watcher that runs before a program, like `tsc --watch`, [goes on after the program](docs/tasks.md#wait-for-a-background-build). The next start uses it again instead of failing because the task already runs. A watcher that you started yourself counts too.
- If one task of a group fails, the ones beside it come to their end. A dependency that doesn't exist gives a message, and the others run.
- If the task before a program is missing, or doesn't say when it is ready, you can start the program anyway. **Always Debug Anyway** keeps the answer.
- A step that ends all tasks after a program works, for example with `workbench.action.tasks.terminate` and `terminateAll` in the `inputs`.

## 0.855.0

Debugging starts at once.

- F5 starts [the configuration in the title of Run and Debug](docs/debugging.md#choose-what-starts), as in VS Code. Until now it showed a list first. **Debug: Select and Start Debugging…** still has the list.
- If an extension starts a program with its debugger, for example a test or the open file, it starts without a list too. You still have to trust the folder.

## 0.854.0

Tasks start at once.

- In a folder that you trust, [a task starts without a question](docs/tasks.md), as in VS Code. Until now the Tasks panel showed its command and waited for **Run**.
- This goes for the tasks of a project and of extensions, for the ones before and after a program that you debug, and for folders on another computer. A command that only gives a task a value needs no question either.
- A task that wants to start when you open a folder [still waits for you](docs/tasks.md#review-folder-open-tasks).

## 0.853.0

Programs of a debugger start in a terminal at once.

- With `"console": "integratedTerminal"`, [a program runs in your shell](docs/debugging.md#run-a-program-in-a-terminal), as in VS Code. Code GPUI no longer asks **Run Once** before each start. It is enough that you trust the folder.
- The shell stays when the program ends. The next start uses it again.
- On Windows, programs such as `npm` start too, not only `.exe` files. The folder of a program can be outside of the workspace.
- All of this also works with a folder on another computer.
- A terminal outside of the app, with `"externalTerminal"`, opens without the question too.
- Set `debug.terminal.clearBeforeReusing` to clear the shell before each start.

## 0.852.0

Help when an extension is missing.

- If an extension can't start because it needs another one, a message says which one is missing. **Install and Reload** gets it from Open VSX, after the usual questions, and loads the window again. If the other one is there but did not load, the message offers **Reload Window**.
- [An output of a notebook](docs/notebooks.md#outputs) that nothing here can show says so. **Search Marketplace** looks for extensions that can.
- **Change Presentation** offers **Install additional renderers from the marketplace** for charts, maps and other outputs that the extensions for Jupyter can show.

## 0.851.0

The Settings page says more about each setting.

- [Words beside a name](docs/settings.md#the-words-beside-a-name) say if you, the workspace or a language changes the setting somewhere else. Click a link to go there. The menu of the setting has the same links.
- They also say if the setting is new, for experts, the same in all profiles, or waits until you trust the folder.
- If an extension brings another default, the page shows this one and names the extension. The same goes for the defaults that a language has in VS Code: with `@lang:python`, the page showed the general ones until now.
- `@tag:` finds the same settings as in VS Code. That makes three more [settings for experts](docs/settings.md#use-the-page-with-the-keyboard), which are only in the list if you search for them: `extensions.requestTimeout`, `terminal.integrated.enableKittyKeyboardProtocol` and `terminal.integrated.enableWin32InputMode`.

## 0.850.0

Find a command of the terminal again.

- While you move through [the list of recent commands](docs/terminal.md#run-a-command-again), the terminal scrolls to each of them and draws a frame around it. Escape brings you back to where you were.
- Pin commands and folders. They stay on top of the list in this folder, also after a restart.
- See what a command printed as a text of its own, or open the history file of the shell.
- Remove single commands and folders of earlier sessions from the list.
- A command has to contain what you type, as in VS Code. With **Fuzzy search**, the first letters of its words are enough.
- **Run Recent Command** opens a terminal if there is none.

## 0.849.0

Lists find names as VS Code does.

- **Go to Symbol in Editor** and **Go to Symbol in Workspace** find the same names as VS Code, in the same order and with the same letters marked. Matches are best first. With `@:` each kind is a group with its number, such as **functions (2)**.
- After a space, [type a part of the class or the path](docs/quick-open.md#go-to-a-line-character-or-symbol). For a symbol of the workspace, the path counts from its folder on.
- With `search.quickOpen.includeSymbols`, Quick Open mixes files and symbols, so the best match is on top.
- The lists of open editors also find the folder of a file. Each group of editors has a heading.
- While you type, lists of themes, browser tabs, new files and many others show the best name first. A list no longer shows a row only because letters of the text are scattered over it. Lists of commands, views and issues still take letters with gaps.
- Quotes in Quick Open can be around several words.
- Thousands of made-up names, files and texts gave the same result as the code of VS Code.

## 0.848.0

On Linux, extensions stay signed in.

- Extensions can keep secrets on Linux, such as the token of a sign-in. They go into [the keyring of your desktop](docs/accounts.md#where-secrets-are-on-linux), for example GNOME Keyring or KWallet. Until now, storing a secret failed there.
- Passwords for [proxies](docs/network.md#sign-in-to-a-proxy) can be in the keyring, too.
- Without a keyring, secrets last until you quit. A message says so, and you can choose to keep them in a file that only your user can read. The choice is `"password-store": "basic"` in `argv.json`, as in VS Code.
- We could not try this on Linux yet. What happens without a keyring was tested on Windows.

## 0.847.0

All shortcuts work in pages.

- On Windows and Linux, [every shortcut works](docs/shortcuts.md#keys-in-pages) while you are in a browser tab, a Markdown preview or another page of an extension: those of Code GPUI, your own and those of extensions, also with two keys such as Ctrl+K Ctrl+S. Until now a page left only some of them to Code GPUI. On macOS they worked before.
- The page sees a key first, as in VS Code. It can use the key for itself, and then no shortcut runs.
- Some keys always work, so no page can hold you: Ctrl+W, Ctrl+Tab, Ctrl+Shift+P, F1 and a few more.
- We could not try this on Linux yet. The same code was tested on Windows with Edge.

## 0.846.0

Browser tabs on Linux.

- [Browser tabs](docs/browser.md#on-linux) work on Linux too, if Chromium, Chrome, Edge or a similar browser is installed. It draws them without a window. Until now links opened in your browser.
- They have the address bar with its history and favorites, find, sizes, permissions, downloads, certificates, private tabs, and pages as on a phone. HTML files of your folder open in them as well.
- Pages can show messages and ask for a name and a password. You answer in the window.
- There are no developer tools and no notifications of pages yet.
- With them, extensions can open and read browser tabs on Linux, as they can on the other systems.
- We could not try this on Linux yet. The same code was tested on Windows with Edge.

## 0.845.0

Pages of extensions on Linux.

- A [browser on your computer](docs/extension-ui.md#pages-on-linux), such as Chromium, Chrome or Edge, draws the pages of extensions. Until now Linux had none.
- With them come the preview of Markdown, web pages in the outputs of notebooks, [PDF files](docs/pdf.md), sound and videos, and editors of extensions, also in comparisons.
- The browser has no window and knows nothing of your own profile. Your clipboard, your shortcuts and input methods work in the pages.
- If a page of an extension has the keyboard and the extension changes what the page may do, the page keeps the keyboard. This counts for all systems.
- We could not try this on Linux yet. The same code was tested on Windows with Edge.

## 0.844.0

Less motion and more contrast, as your system wants it.

- **Reduce motion** of macOS now also stops the [animations of the window](docs/window.md#reduce-motion), not only those of web pages. On Linux the switch for animations of the desktop does the same.
- If you change this setting while Code GPUI runs, it counts as soon as you come back to the window. On Windows it took a restart.
- On Linux, Code GPUI takes a [high contrast theme](docs/themes.md) if the desktop asks for more contrast.
- We could not try this on a Mac or on Linux yet.

## 0.843.0

Proxy scripts on macOS and Linux.

- If the settings of macOS or GNOME name a [script for the proxy](docs/network.md#use-a-proxy) (PAC), Code GPUI asks it for the search for extensions, for new versions and for extensions themselves. Until now this worked on Windows only.
- It also uses the script of a network (WPAD) if the system is set to look for one.
- We could not try this on a Mac or on GNOME yet. Only the parts that read the settings and the answers were tested.

## 0.842.0

Find text in PDF files on macOS.

- **PDF: Find** (`⌘F`) looks for a text in a [PDF file](docs/pdf.md#find-text). `⌘G` and `⇧⌘G` go to the next and the previous match. Until now this worked on Windows only.
- WebKit marks only the current match and doesn't tell how many there are.
- A click on a link in a PDF file on macOS shows the address and asks before it opens the browser.
- Files that are PDF files inside, like many `.ai` files, [can open in the viewer](docs/pdf.md) too.
- We could not try this on a Mac yet. Only its types were checked.

## 0.841.0

Browser tabs on macOS can show a page as a phone or tablet does.

- **Device Emulation** in the menu at the end of the bar opens the second bar with the size, the dots of the screen, the scale, presets, the name of the browser and **Mobile Emulation**. Until now this worked on Windows only.
- With **Mobile Emulation**, the mouse is a finger: a click is a touch, and dragging moves the page.
- [Some things](docs/browser.md#pages-on-a-phone) differ from Windows, as WebKit can't pretend to be another device.
- We could not try this on a Mac yet. The part that runs in the page was tested in browser tabs on Windows.

## 0.840.0

On macOS, pages of extensions reach the servers of their extensions by the port that they know.

- Some extensions run a small server on a free port and give their page a fixed one, with `portMapping`. Such pages stayed empty on macOS, or showed that there is no connection.
- While such a page is open, the app listens on that port for programs of this computer only, and passes everything on to the server.
- We could not try this on a Mac yet. The part that passes the data on was tested on Windows.

## 0.839.0

On macOS, text can be dragged between editors and other programs.

- Drag selected text out of the window to leave a copy in another program, for example in Notes. It stays in the file. If you come back with it, it moves inside the app as before.
- Drag text or a link from a browser or another program into an editor. A line shows where it goes.
- Text that you drag no longer lands in an editor that is behind the window of another program.
- On Windows, an editor no longer scrolls while its text is on the way to another program.
- We could not try this on a Mac yet. Only its types were checked.

## 0.838.0

Images show their true colors.

- Photos and screenshots often have a color profile. Until now it was ignored, so their colors looked too pale, most of all in screenshots from a Mac and in photos from an iPhone.
- On a Mac, images are fitted to the colors of the main screen. We could not try this on a Mac yet. Only its types were checked.
- This is also true for animations, SVG files, comparisons of images, the images of a folder, and images in notebooks.

## 0.837.0

Extensions find files and text in your folder about three times as fast.

- Many extensions look for files when they start, such as those for tests and linters. In a folder with 12,000 files this took 0.4 seconds, and now 0.1.
- A search for text in as many files took 2.6 seconds, and now one.

## 0.836.0

AVIF files open as [images](docs/images.md) on macOS, as on Windows. This needs macOS 13 or later.

We could not try this on a Mac yet. Only its types were checked.

## 0.835.0

On a Mac, a swipe with three fingers can [go to the editor you used before](docs/window.md#go-back-to-where-you-were).

- Set `workbench.editor.swipeToNavigate` to `true`. A swipe to the left goes to the editor before, and one to the right to the next one.
- Without the setting, a swipe goes back and forward between places, as until now.

We could not try this on a Mac yet. Only its types were checked.

## 0.834.0

Editors can have [more or less space between their letters](docs/fonts.md#put-space-between-letters).

- Set `editor.letterSpacing` to a number of pixels from `-5` to `20`, such as `0.5`. A language can have its own.
- The cursor, selections, rulers, marks for spaces and guide lines move along.

## 0.833.0

On macOS, extensions can measure the elements of a page in a [browser tab](docs/browser.md), as on Windows.

- An extension that marks a part of the page gets its place, its size, and the space around it. Before, macOS answered that this is not possible.

We could not try this on a Mac yet. A check on Windows compares the answers with those of the browser there.

## 0.832.0

On macOS, [Find in a browser tab](docs/browser.md#find-in-a-page) shows how many matches there are.

- All matches have a color, and the input says which one is current, such as "3 of 11". So far, macOS only selected one match after another and gave no number.
- It also finds words that go over several elements, and text in the frames of the same site.
- Text that the page hides doesn't count.
- macOS 13 and the first versions of 14 go from one match to the next as before.

We could not try this on a Mac yet. A check on Windows searches with the same script.

## 0.831.0

On macOS, windows can be [tabs of one window](docs/window.md#windows-as-tabs).

- Set `window.nativeTabs` to `true` and start Code GPUI again. The windows then have the title bar of macOS with its tabs.
- **New Window Tab** opens an empty window beside this one. There are commands to go through the tabs, to make a window of a tab, and to merge all windows.
- The settings of macOS decide if every new window becomes a tab.

We could not try this on a Mac yet. Only its types were checked.

## 0.830.0

On macOS and Linux, you can [zoom the whole window](docs/window.md#zoom-the-window), as on Windows.

- **View: Zoom In** (Cmd+= or Ctrl+=) and **View: Zoom Out** (Cmd+- or Ctrl+-) resize everything in the window by 20% per step. **View: Reset Zoom** goes back.
- `window.zoomLevel` sets the zoom of all windows. With `window.zoomPerWindow`, each window keeps its own.
- On macOS, the title bar keeps room for the buttons of the window, so that nothing slides below them.

We could not try this on a Mac or on Linux yet. A check on Windows uses the same zoom.

## 0.829.0

On macOS, you can [keep a window on top](docs/window.md#keep-a-window-on-top) of those of other apps.

- Choose **Always on Top** in the **Window** menu, or run **View: Toggle Window Always on Top**. A pin in the title bar shows that this is on.
- Windows with editors have the pin at the right end of their tabs, as on Windows.
- **Bring All to Front** in the same menu shows all windows of Code GPUI before those of other apps.

We could not try this on a Mac yet. Only its types were checked.

## 0.828.0

On macOS, [HTML files open in browser tabs](docs/browser.md#files) too, and pages have [developer tools](docs/browser.md#developer-tools).

- Right-click an HTML file and choose **Open in Integrated Browser**, or click the globe above the editor. The page can use the other files of its folder in your workspace, and nothing else on your disk.
- The page loads again when a program changes the file.
- **F12** opens the Web Inspector in a window of its own. **Developer: Open Webview Developer Tools** does so for the pages of extensions.

We could not try this on a Mac yet. Only its types were checked.

## 0.827.0

Extensions that follow the elements of a page in a [browser tab](docs/browser.md) hear of every change.

- An extension could miss changes if it asked for the elements of the page a second time. Changes right after that were lost now and then.
- On Windows, the app asked such a page for changes more than a hundred times a second. Now the page answers when something changes.
- After about 10,000 new elements in total, an extension had to read the whole page again. The limit is now for the elements that come at once.

## 0.826.0

On macOS, pages in [browser tabs](docs/browser.md) can do what they already can on Windows.

- A page can [save files](docs/browser.md#downloads), and links to files that a browser can't show do so too. Code GPUI asks first, and then you choose the place.
- A page can ask for your [camera and microphone](docs/browser.md#permissions). **Browser: Site Permissions** shows and changes your answers.
- A page can show messages and ask for a text. They say which site they are from.
- Sites that ask for a [name and a password](docs/browser.md#messages-and-sign-ins) before they show anything get a dialog.
- **Cmd+click** or the middle button of the mouse opens a link behind the page.
- A page that closes itself closes its tab.

We could not try this on a Mac yet. Only its types were checked. The names of saved files have tests on Windows.

## 0.825.0

On macOS, browser tabs [say why a page can't be loaded](docs/browser.md#pages-that-dont-load), as on Windows. Until now, the tab stayed as it was.

- The tab shows the reason, such as `ERR_CONNECTION_REFUSED (-102)`.
- If the certificate of a site is not valid, you see it. You can accept it for a week, and take that back.
- If the first page of a new tab can't be loaded, the app no longer ends.
- The tab says when macOS ended its page. Load it again to go on.
- **Back** and **Forward** also follow pages that change their address themselves.

We could not try this on a Mac yet. Only its types were checked. The part that reads certificates has tests on Windows.

## 0.824.0

On macOS, [browser tabs keep what sites store](docs/browser.md#cookies-and-other-data), such as cookies. You stay signed in after a restart. Until now, each tab forgot everything when it closed.

- `workbench.browser.dataStorage` now works as on Windows: one place for all folders, one for each folder, or none.
- Tabs with the same place share their data, also a tab that opens from a page.
- **Clear Storage** removes the data, whether a tab is open or not.
- Sites see the version of Safari in the name of the browser. Some turn away a browser that doesn't say it.
- This needs macOS 14. On macOS 13 the data lasts until you quit the app.

We could not try this on a Mac yet. Only its types were checked.

## 0.823.0

On macOS and Linux, [dialogs for files](docs/opening.md#where-dialogs-start) know more about what you look for.

- They start in the folder of the last file or in the workspace. Until now, those for opening started wherever the last one was.
- If an extension asks for certain kinds of files, only those can be chosen. With several kinds, a list switches between them.
- On Linux, the title says what the dialog is for. If the desktop has no dialog for files, the list in the window opens. Until now, nothing happened.
- Dialogs for logs, profiles, pictures and downloads also use the list in the window if you turned it on.

We could not try the dialogs of macOS and Linux yet. Only their types were checked.

## 0.822.0

While the list of suggestions is open, [grey text of extensions](docs/suggestions.md#see-suggestions-as-grey-text) goes on after the selected suggestion.

- **Tab** inserts the suggestion, and the rest stays as grey text. Another **Tab** inserts that.
- A list that opens over grey text starts with the suggestion that fits it.
- If you close the list with **Esc**, the grey text comes back. After you insert a suggestion, extensions can suggest what comes next. Until now you had to type a letter first.
- Extensions get the selected suggestion as `selectedCompletionInfo`.

## 0.821.0

Shortcuts can [name a key by its place](docs/shortcuts.md#name-a-key-by-its-place), such as `ctrl+alt+[KeyQ]`. The key stays the same with every layout of the keyboard.

- This works in `keybindings.json` and for shortcuts of extensions. Until now, the app left such shortcuts out.
- Menus, the Command Palette and Keyboard Shortcuts show what is on the key.
- If you change the layout while the app runs, the shortcuts follow.
- On Linux, the names stand for the keys of the United States.

On a Mac, shortcuts with Shift and a digit or a symbol, such as `cmd+shift+2` in your own file, now also work with keyboards of other countries. Until now, the app took the symbols for those of the United States. We could not try this on a Mac.

## 0.820.0

Extensions that search with the `rg` of VS Code find one here, too.

- VS Code brings the program [ripgrep](https://github.com/BurntSushi/ripgrep) along, and extensions that list notes in the code or search for an assistant start it from there. Until now, they found nothing and failed.
- Code GPUI has a program of its own [in the same places](host/README.md#the-search-program). It takes the options of ripgrep 15 and writes the same output, and it is about as fast.
- Installers bring it along. It is not on your `PATH`.
- With `-P`, patterns can look around and refer to groups. The rest of PCRE2 is missing.

We compared the output of both programs in 5,811 searches, and 61 differ. The differences are in rare mixtures of options, most of them for matches that go over several lines.

## 0.819.0

Code GPUI is open source, under the [BSD 3-Clause License](LICENSE).

- The code of VS Code and the other parts that this project uses keep [their own licenses](README.md#license).
- **Help: View License** starts with the license of the app. Installers bring it along with all others.
- The [README](README.md) says at its top what the app is, and lists the installer for each system.
- [A guide for contributors](CONTRIBUTING.md) says how to report a problem, what belongs into the project, and how to run its checks.
- The pictures in the guide show the app as it looks now.

## 0.818.0

A new extension [starts at once](docs/install-extensions.md#when-extensions-restart), and the others keep running. Until now, each installation restarted all extensions and closed their pages and terminals.

- The same goes for an extension that you turn on again, and for those that need it.
- You can install and enable extensions while a task, a test or a debugger runs.
- Its commands, views, settings, languages, themes, snippets, tasks, debuggers and notebooks are there right away. If it waits for something that has already happened, such as an open file of a language, it starts.
- Other extensions hear about it with `vscode.extensions.onDidChange`, which never fired before.
- A few kinds of extensions still need the restart, and so do updates and extensions that you disable or uninstall. The question before an installation says so.

## 0.817.0

You can edit what an extension proposes [in the comparison](docs/comparisons.md#edit-both-sides) before you accept it. Claude Code, for example, shows a change of a file this way and asks what to do.

- Type on the right, use Undo, or take back a single change with the arrow beside it. The tab has a dot until you save or accept.
- Accept the proposal, and Claude Code writes your version of it. Until now, that side could only be read.
- The buttons to accept and reject stay in the title while you type.
- It works for every extension that puts a file of its own, writable file system on the right.
- Conditions of extensions like `!editorReadonly` are true in a comparison that you can edit.

A test with the real Claude Code extension on Windows edited a proposal and accepted it, and the file had the edited text. A small server on the same computer stood in for Claude.

## 0.816.0

**Restart** works every time while a page that you [debug](docs/debugging-pages.md) is paused.

- The old page could run on for a moment and stop at its next breakpoint. The debugger then showed a place in a page that was gone, or the new page didn't stop where it should. This happened on a busy computer only, about once in ten times.
- If the page has the address of the configuration, the browser loads it again instead of opening the address once more.

## 0.815.0

Extensions keep [their unpacked folder](docs/install-extensions.md#where-the-files-of-an-extension-are) between starts. Until now, Code GPUI unpacked every installed extension again into a temporary folder each time it started, and in each window.

- Windows with large extensions start faster. Claude Code, for example, has more than 200 MB of files.
- An extension finds what it downloaded into its own folder, such as a language server.
- All windows share the folder of a package. It goes away when nobody has used it for 30 days.
- An extension that you uninstall and install again starts with fresh files.

## 0.814.0

[Discussions](docs/comments.md) have a heading that you can read again. This showed up while testing the notes of Claude Code beside a change.

- The actions in the heading of a discussion and of each comment are icons if the extension brings some, as in VS Code. Until now their names took all the room, and the heading was cut to its first letter. Point at an icon to read its name.
- The arrow at the end closes the discussion. A discussion without comments has a trash can there.
- Files of extensions whose address starts with a name like `_my_files:` have their plain name in lists and tabs, without the technical part behind it.

## 0.813.0

Pages of extensions keep talking to their extension when they change their own address. This was the reason why **Claude Code** hung: after a message it said "Claude is working" for ever, and **Stop** did nothing.

- The page of Claude Code writes the current conversation into its address. From then on, Code GPUI dropped everything that the page said: messages, **Stop**, all other buttons.
- The same happened to every page that shows several views under addresses of its own.
- Such a page can also load itself again now.

The real Claude Code extension answered two messages in a test on Windows, and **Stop** ended an answer that would have taken for ever. A small server on the same computer stood in for Claude. A folder with 450,000 files works too.

## 0.812.0

On macOS, **Shell Command: Install 'code-gpui' command in PATH** now [asks for the password of an administrator](docs/window.md#use-the-code-gpui-command-in-every-terminal) if it needs one. Until now it stopped with "Permission denied" on most Macs, because `/usr/local/bin` belongs to the system.

- Uninstalling the command asks too. If you cancel the question of macOS, nothing stays behind.
- If it still can't make the link, the message ends with a command for the terminal that you can copy as it is.
- An app that still runs from its disk image can't install the command. The message says to move it to **Applications** first.
- Another program with the name `code-gpui` is never replaced, and the message now names it.

This was written on Windows after a report from a Mac. Nobody has seen the question of macOS yet.

## 0.811.0

You can [develop an extension](docs/extension-development.md) with Code GPUI itself.

- Open the folder of your extension and press **F5**. A second window opens and runs it, and your breakpoints stop there, also in TypeScript. You need no configuration, and those that you wrote for VS Code work.
- **Ctrl+Shift+F5** loads the second window again after a change, and so does **Ctrl+R** in that window.
- `--extensionTestsPath` runs the tests of an extension from a terminal or a script. The window closes after them, and the exit code says how they went.
- In such a window `context.extensionMode` is `Development` or `Test`. An installed copy of the extension stays out of the way.
- An extension that calls `process.exit()` no longer ends all others. The log says which one it was.
- What extensions write to their console is easier to read in **Output**: `hello 42` instead of `["hello",42]`.
- `--disable-updates` turns off updates of the app until you close it.
- The [box in the title bar](docs/window.md#change-the-title) shows your own `window.title`, or the file if tabs are hidden. Rest the mouse on it to see its shortcut. Windows of an app that runs as administrator say so.

Pages of an extension have no debugger yet. The checks debug and test small extensions on Windows. Nobody has tried this on macOS or Linux.

## 0.810.0

Code GPUI [signs in to a proxy](docs/network.md#sign-in-to-a-proxy) once, for extensions, for the search on Open VSX and for new versions of the app. Until now only extensions could sign in, and the question came again for each connection.

- Windows and macOS can remember the password for the next start.
- On Windows, your account can answer without a password. This was only for some requests of extensions on macOS before.
- It works for proxies of the system and for all proxies that start with `http`. Extensions that run in a process of their own can sign in as well.
- Extensions on another computer have a question of their own. They never get a password that you typed for this computer.

The checks sign in to a proxy on the same computer with a password, and on Windows also with the account. Nobody has tried the proxy of a company, or an account on macOS or Linux yet.

## 0.809.0

Code GPUI uses the [proxy of your system](docs/network.md#use-a-proxy), as VS Code does. Until now you had to write it into the settings or into an environment variable.

- This is for extensions, for the search on Open VSX and for new versions of the app. The last two didn't even look at `http.proxy` before.
- On Windows, the proxy can come from a script (PAC), also from one that Windows finds in the network (WPAD).
- If a proxy signs encrypted connections with a certificate that your system trusts, Open VSX and new versions work as well.

A search on Open VSX went through the proxy of a real Windows computer. The checks run a script on Windows. Nobody has tried a script of a company or a proxy on macOS or Linux yet, where scripts don't work.

## 0.808.0

You can drag files and text between Code GPUI and other programs on Windows.

- Drag [files out of the window](docs/explorer.md#copy-move-and-drop), from Explorer, search results and other lists. Other programs get a copy or a link, and can't move your files.
- A tab gives its file to another program [while no new window would open](docs/tabs.md), for example with Alt.
- [Selected text](docs/selecting.md#move-and-copy-text) leaves a copy in another program and stays where it is. VS Code can't do this.
- [Text and links](docs/copying.md#drop-text-of-another-program) of other programs go into an editor where you let go. As in VS Code, extensions can make something else of them. The Markdown extension keeps links.

The checks play the other program themselves. They never move the real mouse, so please try a drag with a program that you use. On macOS and on Linux with Wayland, files should leave the window as well, but nobody has tried that. Text stays in the app there.

## 0.807.0

An extension can [suggest a change in another file](docs/suggestions.md#accept-changes-elsewhere), as in VS Code. Such suggestions were ignored until now.

- A box near the cursor shows the changed line and the name of the file. **Tab** opens the file, and the next **Tab** accepts the change there.
- A suggestion for the file that you are in also works if the extension names that file.
- An extension that opens a file and shows a place in it right away gets that place into the middle of the editor. The place could be hidden at the top before.

## 0.806.0

If an extension [suggests a change](docs/suggestions.md#accept-changes-elsewhere) outside of the screen, a box near the cursor shows it, as in VS Code. Until now there was only an arrow at the edge.

- The box has the new line in the colors of its language, and the function or class around it. **Tab** or a click goes there.
- `editor.inlineSuggest.edits.longDistanceHintContextLineCount` adds lines around the change. `editor.inlineSuggest.edits.showLongDistanceHint` turns the box off.

## 0.805.0

You can stage a part of a file that is not saved, as in VS Code. Until now you had to save it first.

- In a [comparison with Git](docs/comparisons.md#edit-both-sides), **Stage Hunk** and **Stage Line** take the text from the editor. The file on the disk stays as it is.
- **Revert Hunk** and **Revert Line** work with such text as well. They save the file, and Undo brings the text back.
- **Stage Change** below a [changed line](docs/changed-lines.md) does not need a saved file either.

## 0.804.0

Three small parts of VS Code that were missing:

- If an extension can share files, there is a button for it beside the search field in the title bar. See [Share a file](docs/extension-ui.md#share-a-file).
- `scm.showInputActionButton` hides the button that extensions add to the field for the [message](docs/changes.md).
- In Restricted Mode and in virtual folders, `@workspaceUnsupported` starts with a list of all [extensions that do less in this window](docs/extensions.md#extensions-in-restricted-mode). In a virtual folder it also shows those that need files on a disk.

## 0.803.0

The debugger for JavaScript takes [performance profiles](docs/debugging-javascript.md#performance-profiles) of programs in Node.js and of pages in Chrome and Edge. Until now you needed other tools for that.

- **Debug: Take Performance Profile** records how long each function runs or which functions take memory, or saves all that is in the memory. It ends when you say so, after some seconds or at a breakpoint.
- The profile opens in a tab, with tables, a flame chart and links to your files. The functions in your files get their times above them.
- You can also open profiles of `node --cpu-prof` and of the developer tools of browsers.
- Heap snapshots show which objects take memory and what holds them.
- With `"profileStartup": true` a configuration records the start of a program.

Two more things changed for all extensions:

- Code lenses without a command show up, such as **0 references** above a function that nobody calls. They were left out before.
- If an extension shows files of more than 10 MB in a page of its own, the app doesn't load their text first.

## 0.802.0

[Long notebooks](docs/notebooks.md#long-notebooks) are quick now. The app only lays out the cells near the page. Before that, a notebook with 2,000 cells took more than two seconds for each step of the mouse wheel in a debug build, and now it takes about 40 ms.

- The arrow keys, the outline, breadcrumbs, problems and both searches find cells that you have not seen yet.
- What you see stays in its place when cells above it change, come or go.

## 0.801.0

The Search view [looks into the cells of open notebooks](docs/search.md#search-in-notebooks). Until now it searched the text of their files and opened that.

- It finds the source of cells, formatted Markdown and outputs, and marks all matches in the notebook. A button in the search field turns each of them off.
- A click on a match goes to its cell. A match in a closed notebook opens the notebook, too.
- **Replace** changes the source of the cells and saves the notebook.
- A Search Editor and Quick Search find the same cells.
- With `search.experimental.closedNotebookRichContentResults` you also see the cells of closed notebooks.

The review of replacements said that changed files stay unsaved. They are saved, and it says so now.

## 0.800.0

When you compare two files, you can [type in the original](docs/comparisons.md#edit-both-sides), too. Until now only the modified side was an editor.

- Click the side where you want to type. Suggestions, quick fixes, Find, several cursors and the other tools for text work there.
- Each side has its own Undo. **Ctrl+S** saves the file of the side with the cursor, and closing the tab asks about both.
- Lines stay beside each other while you type, also with wrapped or hidden lines, and with code lenses.
- If the original is open in another tab, the comparison follows what you type there.

The original can still only be read if it comes from Git or the timeline, or while the comparison has one column.

The setup program for Windows could not be made if another program, such as a virus scanner, was still reading the new files. Making it waits for them now.

## 0.799.0

You can [debug pages in Chrome and Edge](docs/debugging-pages.md) without an extension. Open an HTML file and press F5, or choose **Debug: Open Link** for an address. The [debugger for JavaScript](docs/debugging-javascript.md) from 0.796.0 now does this as well:

- Breakpoints work in your own files, also in TypeScript and in bundles. The debugger finds them with `webRoot`, `pathMapping` and source maps.
- Frames of other sites, new pages, workers and service workers are in the call stack, too.
- A configuration can start the server first. The page waits until it answers.
- It connects to a browser that runs already, if that one has a port for it.
- A server that is ready can open its page with the debugger. See [Open the page of a server](docs/debugging.md#open-the-page-of-a-server).

The browser has a profile of its own for each folder, so it doesn't touch yours.

If several programs run and one of them stops, Run and Debug switches to it. Until now it stayed with the one that started last. A program that is paused already keeps its place.

If several debuggers know the language of the open file, F5 asks which one you mean.

## 0.798.0

[Diagrams](docs/markdown.md#diagrams) in Markdown are drawn, in the preview of a file and in notebooks. Write them as for Mermaid, in a block of code with the language `mermaid`. The app draws 22 kinds by itself: flowcharts, sequences, classes, states, plans, mind maps, charts and more. It needs no extension and no connection.

- The colors follow your theme. A diagram can also choose one of Mermaid's.
- In the preview, buttons at the corner move a diagram and make it larger. Right-click it to open it in a tab of its own, or to copy its text.
- In a notebook, point at a diagram to open it in a tab or to copy its text. Outputs of cells show diagrams, too.
- If a text has a mistake, the message says in which line.

The context menu of a page also comes if the extensions are busy. Until now it could stay away when a page has only entries of extensions.

## 0.797.0

[Formulas](docs/markdown.md#formulas) in Markdown look like formulas, in the preview of a file and in notebooks. Write them between dollars as in LaTeX, such as `$\frac{a}{b}$`. The app draws fractions, roots, sums, matrices, aligned equations with numbers and much more by itself. It needs no extension and no connection.

- Outputs of cells show formulas as well, also those that a program prints as LaTeX, such as the results of SymPy.
- Give something a short name with `\newcommand` or with the setting `markdown.math.macros`.
- A formula with a mistake shows its source in red. Point at it to see what is wrong.
- Amounts such as $5 and $10 stay as they are.

A terminal of another computer comes back after a restart even if its folder is gone. It starts in your home folder then. Until now it ended again right away.

## 0.796.0

You can [debug JavaScript and TypeScript](docs/debugging-javascript.md) without an extension. Open a file, press F9 for a breakpoint and F5 to start. The app has its own debugger for programs in Node.js:

- It shows your own files if the program has source maps, also for bundles and for tools that compile in memory.
- It follows workers and other programs that yours starts.
- In a **JavaScript Debug Terminal**, every program that you start gets the debugger. **Debug: Toggle Auto Attach** does this for all terminals.
- **Debug: Attach to Node Process** connects to a program that runs already.
- The scripts of a `package.json` have **Debug** above them.

If you install the debugger of VS Code, it takes the place of this one. Pages in Chrome and Edge still need an extension.

With any debugger, F5 starts the open file at once if the folder has no configurations and only one debugger knows its language.

## 0.795.0

The [roadmap](ROADMAP.md) says in plain words what works, what is missing, and what nobody has seen working yet. The README and the guides no longer name limits that are gone.

## 0.794.0

On Windows, the app always ends when you close its last window or choose **File → Exit**. If it was busy at that moment, it could miss this. Then it kept running, even without a window.

## 0.793.0

A screen reader says the place that wrote a line in the [Debug Console](docs/debugging.md#debug-console), such as `app.js:2`. Before, it only said that there was a link.

If an extension shows you one of its files without the folder around it, and you delete all of its text, that counts as a change again. Since 0.681.0 the app thought that there was nothing to save. Auto Save left such a file out, and it closed without a question.

## 0.792.0

[Share…](docs/extension-ui.md#share-a-file) has the key of VS Code, Ctrl+Alt+S or ⌥⌘S on macOS, while an extension can share a file.

Keyboard Shortcuts also lists the key that [takes the results of a file](docs/search.md#use-a-search-editor) out of a Search Editor, so you can give it to another command. It works in the fields above the results, too.

## 0.791.0

Press **F3** in the Explorer to find [files and folders by name](docs/explorer.md#search-for-a-name) in a folder on another computer. The other computer lists the files, so closed folders count as well.

This also works in [folders that an extension provides](docs/virtual-folders.md#search), if the extension can find files by name. If it can't, the search covers the folders that you had open before, and a line under the field says so.

Source Control shows the changes that an extension keeps track of in such a folder. You can compare a file, write a message and commit, if the extension offers that. Without a repository of Git, these changes show by themselves.

If an extension compares a file from one of these places while it is open, the comparison shows the text of the editor, also with changes that you haven't saved.

## 0.790.0

In a window that has only folders of extensions, tasks, debuggers and tests of extensions work now. This needs an extension that does the work itself, because programs of your computer don't know the files of such a folder.

**Tasks: Run Task** offers the tasks that extensions run, also with entries in the folder's `.vscode/tasks.json`. It leaves out tasks that need a shell or a program. As everywhere, you see what a task does before it runs, and its problems lead to the files.

Debuggers that are part of an extension start with the folder's `.vscode/launch.json` and stop at breakpoints. The breakpoints are still there at the next start.

The Testing view shows the tests of extensions, their failures appear in the text, and coverage colors the lines.

Extensions can also open terminals that they write themselves. They still can't start a shell in such a folder, and Git and port forwarding don't work there yet.

If the workspace also has a folder of your computer, tasks and debug configurations come only from that one.

## 0.789.0

[Local history](docs/local-history.md#files-on-other-computers) also keeps the text of files in folders that an extension provides. Compare an entry with the file, bring it back, or find the entries of a file that is gone. They follow a file or folder that gets another name in the window.

You see these entries in every window with a folder of the same kind.

## 0.788.0

Search looks through [folders that an extension provides](docs/virtual-folders.md#search), if that extension can search in them. The Search view, Search Editors, replacements and **%** in Quick Open show what it finds, and Quick Open lists the files by name. **Compare Active File With…** has that list as well. In a workspace that also has folders of your computer, one search goes through all of them.

If no extension can search there, the open files are searched, and a line under the fields says that the others are not.

`workspace.findFiles` and searches of other extensions find files in these folders, too. Extensions need the proposed API `fileSearchProvider` and `textSearchProvider` to search.

## 0.787.0

If an extension knows which tests belong to which code, the right click in an editor has **Go to Related Test** and **Peek Related Test**, and in a file with tests **Go to Related Code** and **Peek Related Code**. Several places show below the line. **Run Test at Cursor** in such code runs its tests. Extensions need the proposed API `testRelatedCode` for this.

The entries for tests in the menu of an editor are there as soon as the tests of the file are known, even if Testing was never open.

## 0.786.0

**Refactor Preview** reads closed files on another computer. It shows what a refactoring changes in them, with their folder in the workspace, and makes the changes there. Files that were not open are closed again afterwards.

If you choose a default formatter in a notebook on another computer, the setting stays with its folder when the folder has one for the language.

## 0.785.0

In a window for a folder on another computer, **Load Extension Directory…** takes a folder of that computer. The extension runs from there, also after a restart, until you uninstall it. The folder stays as it is.

Because the extension runs as your user on that computer, a question comes first. **Show Local** in the dialog brings the folders of your own computer.

## 0.784.0

A notebook now counts as a file like any other. While it is in front, **Copy Path of Active File** and the other commands for a file work with it, a new terminal starts in its folder, and variables such as `${file}` name it in tasks, launch configurations and settings. The title of the window and your own patterns for names of tabs use it as well.

Buttons that extensions add above an editor show for notebooks, pictures, sounds, videos and PDFs too, and so do their entries in the menu of a tab.

**Git: Close All Unmodified Editors** keeps notebooks that Git knows as changed. A commit asks about notebooks with unsaved changes.

In a comparison, variables such as `${file}` mean the newer file.

## 0.783.0

Where edges meet, you can drag them together: at the corner between the side bar and the panel, or in the middle of four groups of editors. Four groups in two rows and two columns keep their borders in one line. A double click on a corner gives all of its edges their usual size.

A click on a line that stays in view at the top of the editor goes to the letter under the mouse. Hold Shift to see where its block ends, and click to go there. With ⌘ on macOS or Ctrl elsewhere, a click on an underlined name goes to its definition. A right click has a menu that can turn these lines off.

On macOS, right-click the title in the title bar to see all folders above the file. Choose one to see it in Finder.

While you are in the menu bar, Escape leaves it, also when a notification shows.

The text stays in place while an extension renews the lenses above its lines.

## 0.782.0

Click **…** at the right of a cell, or right-click its heading, for a menu with what you can do with the cell: cut, copy and paste it, insert one above or below, join it with the next ones, make it Markdown or code, collapse its text or output, show its line numbers, or delete it. In the text of a cell the same menu is under **Notebook Cell**. Commands of extensions are in it too.

The toolbar of a notebook has **Clear All Outputs** and **Go To**, which goes to the cell that runs or to the one that failed last. While cells run it has **Stop**. Buttons that don't fit are in the **…** menu at its end.

A Markdown cell with a heading has the button **Run Cells In Section**.

A cell no longer counts as the one that failed last after another cell has run without an error.

## 0.781.0

**Alt+F1** opens a help for more places: the filter of Problems, the filter of Output, and Find in terminals and in web pages. It says what you can type there and which keys work. On Linux the key is **Shift+Alt+F1**.

While you type in the filter of Problems or Output, a screen reader says how many problems or lines are left.

Views and editors of extensions can bring a help of their own. It opens with the same key and has your keys in it. A screen reader says that it is there until you have opened it once.

## 0.780.0

A folder that an extension provides and folders of your computer can be in one workspace. An extension can add such a folder to an open window, and **Remove Folder from Workspace** takes it out again. The window goes on as it is and asks nothing when only folders of extensions come, go or change places.

Terminals, tasks, Git and debugging use the folders of your computer. Search looks through these folders and through open files of the others. Files can be copied and moved between both kinds in Explorer, and **Undo** takes that back.

After a restart, the editors of both kinds come back. If the extension is missing, its folder stays in the workspace and the other editors open after ten seconds.

The names that an extension gives to folders stay after a restart.

## 0.779.0

Snippets in the `.vscode` folder of a folder on another computer appear in the suggestions, in **Insert Snippet** and in **Quick Fix**. The same goes for folders that an extension provides. **Snippets: Configure Snippets** lists their files, creates new ones over there and says when a name is taken. A saved snippet works right away.

Variables such as `$TM_FILEPATH` and `$WORKSPACE_FOLDER` give paths as they are written on the other computer. In Search Editors, `${userHome}` means the home folder over there.

If several windows are open, the message about a new port appears only in the one that you used last.

## 0.778.0

The `code` command in a terminal of another computer works with the window that shows the terminal. It opens files, also at a line, compares two files, merges, opens or adds folders, and opens an empty window. With `--wait` it goes on once you close the files, so it can be the editor of Git over there.

It also installs, lists and removes extensions on that computer, also from a `.vsix` file there. As in VS Code, that happens without a question. An extension that can only run on your own computer is refused.

The list of extensions on the other computer stays visible while extensions start again.

## 0.777.0

Extensions on another computer get updates like those on your own. One check looks at both computers, **Update All** asks about all of them in one step, and extensions that you let update themselves do that over there too. **Install Another Version…** and pre-releases work there as well.

You can turn an extension over there off for one folder. It stays installed, and other folders of that computer can go on with it.

## 0.776.0

Terminals on another computer have suggestions. They come from the extensions over there, with the names of files and folders of that computer. The extension of VS Code that knows commands, their options and arguments is part of the server.

**Run Recent Command** also lists what the shell keeps in its history file on the other computer. **Go to Recent Directory** lists the folders of the computer that the terminal runs on, and keeps them apart from those of your own.

## 0.775.0

Local history keeps the text of files that you save on another computer. The Timeline lists the entries, and you can compare them with the file, give them names and bring one back. **Local History: Find Entry to Restore...** also finds files that were deleted over there.

Entries follow files and folders that you rename in the window. If a save replaces what somebody else wrote, that text becomes an entry as well.

The entries are on your own computer, in the same folder as those of your other files, and show in windows of the computer they belong to. If the file changed since you compared it, restoring an entry writes nothing and says so.

## 0.774.0

Workspace files can be on the other computer. **File → Open Workspace from File…** opens them there, **Save Workspace As…** saves them there, and `--file-uri` takes their address at the start. The file names its folders by the way that leads to them, as VS Code does. Its settings, tasks and debug configurations count for all folders, and extensions can read and change them.

**Show Local** in the dialog keeps the file on your own computer.

If the list of folders in an open workspace file changes, on either computer, Code GPUI asks whether to show the new list.

A folder on another computer that has a workspace file offers to open it.

## 0.773.0

A window for another computer can show several of its folders. **Add Folder to Workspace…** and **Open Folder…** take them, and so do several `--folder-uri` on the command line. Each folder has its own settings, tasks, debug configurations and repository, and searches follow the rules of each.

**Save Workspace As…** keeps the list in a `.code-workspace` file on your own computer, which VS Code reads too. The file can have settings, tasks and debug configurations for all folders. Terminals go on while you save it.

The lists that ask for a folder, for example for a new terminal, show its path as people write it.

Extensions read the same name of a workspace as in VS Code, such as "Far (Workspace)".

## 0.772.0

Files that you copy in Explorer can now go into texts and other windows:

- Paste them into a text, or into a cell of a notebook, to insert their paths. In the folder of the window you get the short path first, and the button below the text has the full one. In Markdown you get links and pictures.
- Files copied in another program do the same in every text, not only in Markdown.
- Paste them in the Explorer of another window to copy them into its folder. There is no question before, because they come from Code GPUI. Files that you cut in one window are copied by the others.
- A search field, a terminal or another program gets the full paths.

The [guide for copying](docs/copying.md#paste-files-into-a-text) has more.

## 0.771.0

What a folder on another computer asks for now works there as it does on your own computer:

- Tasks that run when a folder opens wait for you in the **Tasks** panel. Each of them starts only after you have seen its command.
- **Tasks: Configure Task** and the dialogs for the default build and test task change the file over there, or create it.
- The extensions that the folder recommends show in the Extensions view, with a question in the corner. Adding and removing recommendations changes the file over there. This also works in folders that extensions provide.
- **File → New File…** makes new notebooks, which you save over there.

If another program changes files right after a window has connected, the window notices that too.

The [guide for other computers](docs/remote.md#tasks) has more about tasks.

## 0.770.0

Files on another computer, and in folders that extensions provide, can be dragged from the Explorer into an editor, a group or the row of tabs. Several files open together once they are here. Rows of extension views that stand for files can be dragged as well.

Hold **Shift** to insert the files into the text. In Markdown you get links and pictures, and a picture from your own computer is copied next to the document over there. Pasting links, files and pictures works in the same way.

With Shift, a file in the workspace now gives its path counted from its folder first, as in VS Code. The button below the text has the full path.

If you select some files in the Explorer and then use the keyboard to go elsewhere, dragging one of them takes all of them along.

## 0.769.0

Extensions that draw outputs of notebooks, such as charts, also do so when they run on another computer. Their scripts stay over there. The page of an output asks for each file when it needs it, and it only gets files from the folders of the extensions that may draw the output.

Scripts that a kernel over there brings along run before the first output, and messages between an output and its extension arrive on the other computer.

The [notebooks guide](docs/notebooks.md#extension-renderers) explains how extensions draw outputs.

## 0.768.0

**File: Compare Active File with Saved** works in notebooks. It shows the cells that you changed since the last save beside those in the file, and an arrow takes back what you changed in a cell.

**File: Compare Active File with Clipboard** works too. It compares the text of the notebook's file with the text that you copied.

Both also work for notebooks on another computer.

## 0.767.0

An open notebook follows its file. When another program writes the file, such as a script that runs the notebook, its cells and outputs show what is new. This also works for notebooks on another computer.

Cells whose text is the same stay as they are and only get the new outputs. The page stays where you look, and every editor of the notebook follows.

While you have unsaved changes or a cell runs, the cells wait. They follow once you undo your changes. If you save instead, the app asks whether to overwrite the file. A file that is only half written or gone changes nothing.

## 0.766.0

Links in the Markdown cells of a notebook lead to more than web pages. A link with `#` goes to a heading in the same notebook, or to a place that has a name. Other links open a file beside the notebook, at a line or with a part of it selected. A folder shows in Explorer.

Markdown and HTML in the outputs of cells have the same links. In a notebook of another computer, they lead to the files over there.

If a heading is missing, the app says so. Links to other programs and to most commands stay plain text, because a notebook can come from anybody.

## 0.765.0

Files that belong to a notebook type of an extension open as notebooks by themselves, from Explorer as well as from the command line, and also if they hold bytes instead of text.

You decide what opens. `workbench.editorAssociations` can name a notebook type, another editor or `default` for the text, also for `*.ipynb`. **Reopen Editor With…** lists every notebook type that fits a file. A type that an extension offers as an option opens only when you ask for it.

A file from the command line shows its text until the extensions are known, and then changes into the notebook in its place. The keyboard and the tab in front stay where they are. The type that you chose stays with the tab when the app starts again.

## 0.764.0

Notebooks of another computer open as notebooks once you trust the folder, also in folders that extensions provide. An extension that runs over there reads them, runs their cells and saves them, and the app reads Jupyter notebooks itself.

Pictures beside a notebook show in its Markdown cells, and paths in the stack of an error lead to files over there. Save As offers the folders of the other computer, and two notebooks can be compared cell by cell. If somebody else changed the file, saving asks first. Explorer can rename the file while its cells have changes.

What you did not save is there again after a restart of the app or of the extensions.

## 0.763.0

Searches can be saved on another computer now. Save in a Search Editor asks for a name over there, and the file opens as a search again, not only as text.

What you change goes to the file with Save or with Auto Save. If somebody else changed it in the meantime, saving says so and keeps your text, and Revert File reads the file again. Text that isn't saved comes back at the next start. All of this also works in folders that extensions provide.

## 0.762.0

Places in files of another computer open now as they do in your own files, even if the file has no tab yet and has to come from there first.

A definition or a reference selects the right text. The list below the line goes along into the next file, and F12 leads through several results. Going back and forward opens files that you have closed, at the place where you were. A file that is no longer there is left out.

The next problem in the folder shows its message, and a breakpoint in the list selects its line, or lets you change its condition. The message of a failed test appears below the line that it names.

If you go on to something else while a file is still on its way, it stays closed.

## 0.761.0

A closed file that opens at a certain line shows this line now, however far down it is. The cursor stood there already, but the editor still showed the top of the file.

This matters wherever something leads into a file that has no tab yet: a definition, a reference, a problem, a breakpoint, a stack frame, a test or a link with a line number. The line is in the middle of the editor. If it is visible anyway, the text stays where it is.

The message of a failed test opens with its line and comes into view as a whole if there is room.

## 0.760.0

Editors that extensions have for some kinds of files, such as a table of bytes or a list of tasks, stay open over a restart. Open the folder again, and every tab is where it was, with its page as the extension remembers it.

They also stay when only the extensions restart, for example after an update. A tab asks its extension for the page when you first look at it. Bytes that you haven't saved go back into their tab, and the keyboard stays where it is, for example in the Explorer.

If an extension is missing, its tabs show the text of the file, or say why there is none. They get their pages as soon as the extension runs again. After a crash, Try Again in such a tab starts the extensions.

Open to the Side in the Explorer also works for files that only an extension can show.

## 0.759.0

Editors that extensions have for some kinds of files, such as a table of bytes or a list of tasks, show files of another computer now, and files in folders that extensions provide.

They edit, save and undo there as they do for your own files. Bytes that you haven't saved come back at the next start. Save As makes a copy over there, a renamed file keeps its editor and its changes, and saving tells you if somebody else changed the file in the meantime. Reopen Editor With… and Open With… in the Explorer list these editors, and comparisons can show both files in such an editor.

An extension can open and show any file of the other computer, also one that has no tab yet. Open to the Side in the Explorer works for these files too.

With files.autoGuessEncoding the app guesses the encoding of files over there. If you close a new text in such a window and choose Save, the file goes to the other computer.

## 0.758.0

Sounds, videos and PDF files of another computer play and open in a window for one of its folders. So do those in folders that extensions provide.

A player reads only the parts that it needs, so a long video starts before all of it is here, and you can go to any place in it. Players and pages follow the file when somebody changes it.

Pictures there have the gallery with the other pictures of their folder. Save As in a picture, a sound or a video makes a copy, on the other computer or, with Show Local, on your own.

Large files download in parts, so files of more than 100 MB can come from another computer. A file that goes there can still have up to 100 MB.

## 0.757.0

Terminals can show what you type before a slow program prints it. That helps on a slow line to another computer. Letters, Backspace and the keys that move the cursor in a line show at once, and are dimmed until the program prints them.

This is off at first, as in VS Code. `terminal.integrated.localEchoEnabled` turns it on for terminals of other computers with `auto`, and for all with `on`. It starts when the answers to your keys usually take 30 milliseconds or more, which `terminal.integrated.localEchoLatencyThreshold` changes.

The first letter of each line always waits for the program. So a password that a program hides is hidden here, too. `terminal.integrated.localEchoExcludePrograms` names programs that are left alone, such as `vim`, and `terminal.integrated.localEchoStyle` says how the letters look.

The question before a link opens something on another computer has a row in Settings now.

## 0.756.0

A link such as `code-gpui://vscode-remote/ssh-remote+box/home/me/project` now opens a folder of another computer. With a line, as in `…/main.rs:12:5`, it opens a file there, in a window that is connected to that computer if there is one. `?windowId=_blank` asks for a new window.

A link from another program asks first and shows the whole address. **Yes, and Don't Ask Again** turns the question off for links to other computers only. The setting is `security.promptForRemoteFileProtocolHandling`.

As with every folder of another computer, the window needs an extension that knows the way there. This was only tested with a small test extension.

## 0.755.0

In a window for another computer you can now reach your own computer by command. **Open Local File…**, **Open Local Folder…** and **Save Local File…** show its files. While a dialog for the other computer is open, `Ctrl+O`, `Ctrl+K Ctrl+O` and `Ctrl+Shift+S` (`Cmd+O` and `Cmd+Shift+S` on macOS) switch to them.

**Terminal: Create New Integrated Terminal (Local)** opens a shell of your own computer there, and also in a window with a virtual folder. Its first line and the list of terminals say that it is local. Extensions can't see it or type into it.

**Remote: Install Local Extensions in** with the name of the computer lists the extensions that are missing there, and you choose some of them. **Remote: Install Remote Extensions Locally…** goes the other way. If `remote.defaultExtensionsIfInstalledLocally` names an extension that is missing there, the window offers to install it.

**Remote: Close Unused Forwarded Ports** closes the ports that no program listens on. It needs a Linux computer on the other side. With `http.useLocalProxyConfiguration` off, the other computer can have a proxy of its own.

**Open File…** starts in the folder of the last file from the computer that the window is for.

This was tested with a server on the same computer. Closing unused ports was only tested with a stand-in for such a server.

## 0.754.0

A window for another computer has the settings that you keep on that computer. They win over your own settings, and those of the workspace win over both. They count without trust, because they are yours.

**Preferences: Open Remote Settings** shows them in the Settings page, on a tab with the name of the computer. **Preferences: Open Remote Settings (JSON)** opens the file, with suggestions and descriptions like your own `settings.json`. Changes are saved over there, and changes by other programs count at once.

Settings about the programs and files of a computer, such as `git.path`, only come from there in such a window. The tab **User** leaves them out. If a command of the app changes a setting that has a value on the other computer, it changes that value.

The path above a file outside of the folder starts with its drive or first folder, without a separator in front.

This was tested with a server on the same computer.

## 0.753.0

**Remote Explorer** has an icon in the activity bar when an installed extension has views for other computers. The list at its top chooses between the kinds of computers, such as SSH hosts and containers, and only the views of that kind are shown. The choice comes back at the next start. A window for another computer starts with its own kind.

**Help and feedback** in Remote Explorer leads to the guides, the documentation and the issues of these extensions.

`selectedRemoteInExplorer` works in the conditions of menus and shortcuts.

This was tested with a small extension made for it, not with a published one.

## 0.752.0

A folder that an extension provides is now called what the extension calls it. If it has a name for the place, the status bar shows that name, and so do the window title, Explorer and the list of recent folders, such as `photos [Photo Archive]`. The pointer on the name in the status bar shows more about it. Copied paths and tooltips are written the way the extension wants.

A click on the name opens a menu that starts with the extension's own commands for the folder. **Close Remote Workspace** in it leaves the folder and shows a window without one.

Extensions can use the conditions `virtualWorkspace` and `workspaceHasVirtualContent` for their menus and shortcuts, as in VS Code.

**Explorer: Download…** is now in the command palette too. It copies the chosen files of such a folder to this computer.

## 0.751.0

Extensions with modes, such as Vim emulation, work in cells of notebooks as they do in files. They read the keys that you type, move the cursor, change text and run commands of the editor. Cut goes through them as well. This is tested with a small extension of our own, not with a published one.

An extension can choose another cursor and other line numbers for a cell, for example a block cursor and numbers that count from the cursor. A second editor of the same notebook follows. When you change the language of a cell, it takes over the indentation and the cursor of the new language.

Escape is for the extension first if it wants the key. The next one goes back to the list of cells.

Line numbers in cells follow `editor.lineNumbers`: with `relative` they count from the cursor. Whether cells show numbers at all is still up to `notebook.lineNumbers`.

## 0.750.0

Escape ends a selection now, in files and in cells of notebooks. The cursor stays where it is. In a cell, press Escape once more to go back to the list of cells.

Lists, boxes and several cursors still close first, and a drag of selected text ends without moving it.

## 0.749.0

Pasting in cells of notebooks works as in files now. Extensions can offer several ways to paste, with the button to choose another one. An address that you paste over words in a Markdown cell makes a link of them.

Paste a picture into a Markdown cell of a Jupyter notebook, and it is kept in the notebook as an attachment. The formatted cell shows it at once. Hold Shift to drop a file into a cell: its path goes to the pointer, and Markdown cells get a link or the image. The button can keep a dropped image as an attachment, too.

While you drag files from another program, that program has the keyboard. The app now asks the system whether Shift is down.

## 0.748.0

Colors in cells of notebooks have a small box in front of them now, as in files. Rest the mouse on the box or click it, and pick another color. The picker at the cursor works in cells too.

If a notebook or a file is open in two groups, the picker works in both of them, also right after a click in the other group.

## 0.747.0

Cells of notebooks can have breakpoints now, if an extension brings a debugger for their language: click to the left of a line or press F9. Conditions, messages and breakpoints inside a line work as in files.

When a program stops in a cell, the page scrolls to the line. The cell shows values at the ends of its lines, says what is under the mouse, and shows an exception below its line. **Run and Debug** names a cell by its notebook and its place, such as "plan.ipynb • Cell 3", and **Go to Next Breakpoint** goes through cells and files.

Breakpoints go along when you move a cell and go away with a deleted one. They are there again when you open the notebook the next time.

## 0.746.0

A notebook can have cells in several languages, such as Python with a few cells for the shell, even if its kernel knows only one of them. **Run All** then runs the cells that the kernel knows and leaves out the others.

If there are several kernels for a notebook, the only one that knows all languages of the cells is taken without a question.

## 0.745.0

Definitions, references, implementations and type definitions of a name in a cell now open in a view below its line, as in files: with the text around each place, the list, F4 to go on to the next place, and Escape to go back. The cell gets taller for the view, and the page scrolls until you see all of it.

A place can be in the same cell, in another cell of the notebook, or in a file. If the notebook is open twice, the view is only in the editor that you use. It closes when you delete the cell or hide its text.

In the box of an interactive window or a REPL, you still choose from a list.

## 0.744.0

Code in the cells of notebooks folds like code in a file: with the arrows beside the lines, with keys such as Ctrl+Shift+[ and with all commands that fold. The cell gets as small as what is left of its text, and searches, links and symbols open the lines that they lead to. A notebook remembers what was folded, and a second editor of it has folds of its own.

Python, YAML and other languages where nothing closes a block fold by their indentation, as in VS Code. The arrow beside a loop folds only the loop and no longer the lines after it.

An editor that you split off starts with the same folds as the one beside it.

## 0.743.0

Editors in the cells of notebooks follow all `editor.*` settings, also those for one language and those of the folder that the notebook is in.

`notebook.editorOptionsCustomizations` takes every `editor.*` setting, for example `"editor.fontSize": 14` or `"editor.wordWrap": "on"`. These count only in cells and come before all other settings.

## 0.742.0

Cells of notebooks are as tall as their text. Before the cursor leaves the page, the notebook scrolls to it, also while you select text with the mouse. Searching, **Go to Symbol**, breadcrumbs and links show the line itself, in the middle of the page. Only texts with more than 1,000 rows still scroll in their cell.

Long lines in code cells can continue in the next row: `editor.wordWrap` and `editor.wordWrapColumn` count in cells, and **View: Toggle Word Wrap** (Alt+Z) changes the cell with the cursor. The cell grows with its rows.

As in VS Code, cells have no strip for marks at their right edge, and a search in a notebook marks only the match and not its whole line.

## 0.741.0

**Undo** in a notebook takes back metadata that an extension changed, as a step of its own. What an extension notes in a cell right after you made it or changed its language belongs to that change, such as the ID that a Jupyter notebook gives to each cell. So one **Undo** takes back a new cell, and the notebook has no unsaved changes any more.

Extensions can also run `undo` and `redo` in a notebook.

## 0.740.0

A new text without a name has boxes for its colors, and a click on one opens the color picker.

## 0.739.0

Extensions see both halves of an editor that is split in its tab. They can mark text in each of them, for example with colors for errors or notes behind a line, and they know what is selected and in sight there. Hovers work in both halves too.

The default settings beside your own `settings.json` are an editor for them as well.

## 0.738.0

Comparisons of images, sounds and videos open again after a restart, and so do comparisons in the editor of an extension. Both sides are read when you go to the tab. An image that only an extension has doesn't come back.

## 0.737.0

A file in a view for definitions or references shows which lines the tests ran, with the same colors as an editor.

## 0.736.0

Debuggers only show where they are of use. If the extension says that a debugger doesn't fit this folder or this computer, the lists leave it out, and a configuration for it says so instead of starting. A debugger can also hide only from the list for a new configuration.

## 0.735.0

A light bulb appears beside the language of a notebook cell when its text looks like another language. Click it to accept that language. It offers Markdown and what the kernel can run, and only after you have changed the cell.

`workbench.editor.languageDetectionHints` turns it off with `"notebookEditors": false`.

## 0.734.0

Each window shows what language extensions say about its own editor, such as a language server that still starts. The entries, their commands and the pinned ones work in every window, whether you use it or not.

## 0.733.0

New browser tabs can open in a window of their own. Set `workbench.browser.newTabPlacement` to `window`. The first page makes the window, and the next ones join it. The window is locked, so files stay in the window where you work.

## 0.732.0

[Shortcuts can tell more commands what to do](docs/shortcuts.md#tell-a-command-what-to-do). `args` in `keybindings.json` reach every command that takes them from extensions: a text for Quick Open, Settings and Keyboard Shortcuts, the language of a new file, the profile and the place of a terminal, the number of rows in a list, the editor to reopen a file with, and the search in files and in Search Editors.

`workbench.action.files.newUntitledFile` takes `languageId` and `viewType`, `workbench.action.editor.changeLanguageMode` takes the name of a language, and `workbench.action.terminal.newWithProfile` takes `profileName` and `location`, also for profiles of extensions. Extensions can use them too.

With `"preserveFocus": true`, the command of a view shows it and leaves the keyboard in the editor.

`workbench.action.debug.start` takes `config` and `noDebug`. The values change the configuration that Run and Debug shows. From your own shortcut the program starts at once, and from an extension after your choice.

Editors of extensions can show a new text that has no name yet. **Reopen Editor With…** lists all of them for it. After **Save As**, the usual editor for the new name opens. The notes of 0.727.0 already said so, but it works since this version.

## 0.731.0

A click on a file, suite or test in the Testing view opens and closes its row again. Since 0.719.0 only the keyboard and the menus did. With Alt, the rows inside follow.

## 0.730.0

A new worktree can get more than the files that Git knows. List ignored files such as `.env` in `git.worktreeIncludeFiles` and it gets copies of them. List ignored folders such as `node_modules/` in `git.worktreeSymlinkFolders` and it shares them with the repository instead of having its own. Both take the patterns of a `.gitignore` file, and both are empty until you set them.

A task with `"runOn": "worktreeCreated"` prepares a new worktree, for example with `npm ci`. It is offered after the files are there, shows its command and folder and waits for your answer, as other tasks that start by themselves do.

All of this works for **Create Worktree…**, for worktrees that extensions make, and for folders on another computer, where everything stays on that computer.

Deleting a worktree removes its links to shared folders. The shared folders stay.

## 0.729.0

A changed submodule is in the list of changes of the repository around it: when another commit is checked out in it, and when it has changes that aren't in a commit yet. The row opens a comparison of the two commits.

**Stage Changes** takes the commit that is checked out. **Discard Changes** checks out the commit that the repository has, and leaves changes that aren't in a commit alone. **Open File** shows the folder in Explorer.

Commits in the graph and in the Timeline list the submodules that they move.

`git.ignoreSubmodules` leaves submodules out of the list.

## 0.728.0

Settings with names and values from earlier versions of VS Code count, such as `"editor.wordWrap": true`, `"editor.renderIndentGuides": false` or `"zenMode.hideTabs": true`. About 90 of them are known, in the files of the user, the workspace, folders and other computers, and for each language. A new name wins over its old one.

When a window starts, the `settings.json` of the user also gets the new names and values. Its comments stay as they are. The files of workspaces and folders don't change.

`editor.cursorBlinking` knows `smooth` and `phase`, which let the cursor fade, and `expand`, which changes its size. A language can have its own value. In a file that can't be changed, the cursor stays visible. A cursor that glides to its new place has the usual width if no other one is set.

`terminal.integrated.focusAfterRun` knows `accessible-buffer`. After a command ran the selected text, the text of the terminal opens for a screen reader.

A workspace or a folder can turn on local history and set its own limit for the size of files, whatever the user's settings say.

With `timeline.pageSize` set to `null`, the Timeline loads as many entries as fit into the view.

`editor.stablePeek` and `editor.folding` can have a value for one language.

## 0.727.0

Terminals can be dragged from the list of the panel into the editors of another window. Near an edge they get a group of their own there. On the desktop, a terminal stays where it was.

The button for the full screen of a video works in every window. In a window of its own, the video fills the window. It no longer depends on `workbench.editor.useModal`.

Brackets in strings and comments are left out for every language that has a grammar, also for languages of extensions. Extensions can say more about their languages with `tokenTypes`, `balancedBracketScopes` and `unbalancedBracketScopes`.

Editors of extensions for texts can show a new text that has no name yet. After **Save As**, the usual editor for the new name opens.

In comparisons, commands that move by words know the languages in `editor.wordSegmenterLocales`, such as Japanese and Thai.

Extensions and profiles are also found when the data folder of the app lies behind a link.

The tips, names and ages in the terminal are in the language of the app.

## 0.726.0

**Terminals on another computer come back.** Your shells and their programs go on while the window reloads, and what they print meanwhile is there afterwards. When you close the last window or quit the app, they end, and the next start shows their text again with new shells below it.

- The server of the other computer keeps the programs. If the app stops without a word, for example after a crash, the next window of the folder finds the shells again with their programs, names and places.
- If you close a terminal while the connection is lost, its program ends as soon as there is a connection again.
- **Terminal: Detach Session** leaves a shell to the server. **Terminal: Attach to Session** in any window for the same computer lists such shells, also after a restart of the app.

## 0.725.0

**You can copy, move and drop files in folders of extensions.** Copy, cut, paste and drag files in Explorer, also between two such folders. Drop files from your computer into them, or take files the other way with **Download…**. Undo takes all of this back. A deleted file of up to 5 MB comes back as well. Before something is replaced or deleted for good, a question says so.

- **Save As…** and **Open File…** show the folders of the extension. **Show Local** switches to the files of your computer.
- If an extension only lets you read its files, the editor is read-only, and commands that would change something say why.
- Each folder of a workspace with several folders of extensions can have its own settings.

## 0.724.0

**You can use notebooks without a mouse.** The toolbar of a notebook is one stop for Tab, and the arrow keys go from button to button. The next Tab goes to the list of cells, and from there to what belongs to the chosen cell: its buttons, its text, the labels below it, the buttons and links of its outputs, and **+ Code** and **+ Markdown** below it. What gets the keyboard scrolls into sight.

- In a comparison of notebooks, Tab goes through the headings of the cells and sections and the lines for hidden cells. Enter opens or closes one.
- While the window serves a screen reader, outputs are shown in a form that can be read if they have one. Markdown and formatted JSON come before web pages, and plain text before pictures.

## 0.723.0

**Pictures and editors of extensions follow their file.** When you rename or move a file or its folder, the tabs of pictures, sounds, PDF files and editors of extensions go along, with what is not saved in them. If the new name belongs to another editor, that one opens in the tab. For example, `plan.svg` becomes a text when you name it `plan.txt`.

**Files can move to another disk in Explorer.** They are copied first, and the originals are deleted when all copies are there. Meanwhile, a row above the files says **Moving files…**. **Cancel** or Escape stops it, and everything stays as it was. Undo moves the files back. An editor of an extension with changes has to be saved before.

- You can copy and move up to 10,000 files and folders at a time.
- Lists where you choose several rows have a box that checks all of them. The number of chosen rows and **OK** are beside the field, as in VS Code.

## 0.722.0

**Settings takes its limits, scopes and usual values from what VS Code registers.** All 1,135 settings that both know were compared, one by one.

- Numbers have a field, so you can set any value, such as a tab size of 3. The page used to offer only a few for 41 settings. A number that is too small or too large is refused with a reason.
- About 60 more settings can have their own value for a language, such as `outline.show*`, `breadcrumbs.*` and several of `files.*`, and about 90 for a folder, such as `scm.*`.
- What VS Code only takes from you is ignored in the files of a folder or a workspace now, such as `window.*`. In a workspace with several folders, the file of one folder can't change settings of the whole window.
- `workbench.colorCustomizations`, `editor.codeActionsOnSave`, `launch`, `task.allowAutomaticTasks`, the templates of `git.blame.*` and the terminal profiles of other systems have a row in Settings. Enter opens the file at the right place.
- `workbench.editorAssociations` and `extensions.experimental.affinity` are tables of texts and numbers, and there is a table of patterns for the name of the browser.
- `editor.linkedEditing`, `editor.stickyTabStops`, `editor.tabFocusMode`, `terminal.integrated.allowMnemonics` and six others are shown as off. They always were, but the page said that they are on.
- The title of a window can have `${folderLocation}`. It is only there for folders of other computers.

## 0.721.0

**Extensions on another computer can use Git there.** They get the API of VS Code's Git extension (`vscode.git`) and `vscode.git-base`. What only reads runs directly beside the folder. Commits, pushes and everything else that changes something goes through Source Control, so its questions, passwords and hooks work as usual.

Without trust in the folder, no extension gets this. Extensions that run on your own computer don't get the API for a folder over there.

## 0.720.0

**Source Control works in a folder on another computer.** Git runs there, next to the folder: changes, staging, commits, branches, the graph, stashes, worktrees, blame, the Timeline, changed lines beside the text, comparisons, conflicts, and Clone and Init. If Git needs a name, a password or a message over there, this window asks.

- `git.path` and `git.defaultCloneDirectory` for such a folder come from the settings of its computer.
- Files of another computer can be compared.
- Timeline and changed lines of extensions work for files of another computer.
- The question before **Discard** says that a new file over there is deleted for good, because there is no Trash.
- Extensions over there answer at once after a window has asked its extension for the way to the computer again.

The Git API for extensions still only knows repositories on this computer. This was tried with a server on the same computer, not with a second one.

## 0.719.0

**Edges close and open what is beside them.** Drag the edge of a side bar or the panel far enough and it closes. Drag it back to open it again, also later. A double click gives a side bar or the panel its usual size, and makes two views in a side bar equally high.

**The middle button and Alt do more.** A middle click on a file in Explorer, Search, Problems or the tree of an extension opens it in a tab that stays. In Quick Open the list stays open. Alt and a click close a folder with all folders in it, and open them again as they were.

- Click the arrow of folded code with Shift or the middle button to fold what is inside, or with Alt to fold what is beside it.
- Drag expressions in Watch and entries of a list in Settings to change their order.
- A message offers to open the workspace file of a new folder. **Don't Show Again** counts for this folder.
- Rows of extension trees that stand for files can be dragged to editors, tabs and terminals. Trees that take files get them from Explorer and from tabs, too.
- A closed side bar or panel opens if you hold a view near the edge where it belongs.

## 0.718.0

**The menu of an extension has the entries, order and names of VS Code.** Entries that other extensions add stand between them. **Enable (Workspace)** and **Disable (Workspace)** say what they count for, and the one that does nothing now is gray.

**The page of an extension has a box for Auto Update and buttons that switch between releases and pre-releases.** The gear on the page has a shorter menu, because the page has buttons for the rest.

- The **…** menu above the extensions is that of VS Code, with **Show Running Extensions** and **Start Extension Bisect**. **Refresh** is a button beside it, and a right click hides it.
- The filter menu has the categories and orders of VS Code, with **Chat** as a new category.
- Themes, settings and shortcuts of built-in extensions are in their menus and on their pages.
- The menu of a running extension can report an issue, and it starts, saves or opens a profile.
- Conditions in `keybindings.json` and in extensions can negate a bracket, as in `!(a && b)`.

## 0.717.0

**Tabs work with the keyboard.** Tab and Shift+Tab stop at the active tab of each group. The arrow keys, Home and End go from tab to tab, Enter or Space goes to the editor, and Shift+F10 or the menu key opens the menu of the tab. Another Tab goes on to the button that closes or unpins the tab, and to the buttons at the right end.

**You can lock the only group of a window.** The next file then opens in the window that you used last and that has room for it, or in a new group beside the locked one. Separate windows always show the padlock.

- **Reopen Editor With…** works for several chosen tabs. It asks about one file after another and then opens all of them.
- Empty groups can be reached with Tab, and Shift+F10 opens their menu. Of several empty groups, those that you don't use are pale.
- Files that open beside a locked group no longer close an empty group that they pass over.

## 0.716.0

**A window can show a folder that an extension provides**, such as `memfs:/`, an archive or a server. Extensions open it with `vscode.openFolder`, and `code-gpui --folder-uri memfs:/` works, too. You can open, edit, save, create, rename and delete files there, and the window follows the changes that the extension reports.

- Several of these folders can be in one window, added by an extension or by a `.code-workspace` file with their addresses (`uri`).
- The settings in `.vscode/settings.json` of such a folder count. Nobody has to trust it, except for addresses with `http:`, `https:` and `vscode-vfs:`, as in VS Code.
- The folder is in **Open Recent…**, and the window comes back at the next start, with unsaved text.
- If no extension provides the folder, Explorer says so. The files appear as soon as the extension is there.
- Extensions that don't work with virtual folders are off in such a window, and the Extensions view says why. `extensions.supportVirtualWorkspaces` turns them on or off there.

Search, tasks, terminals, debugging and Git don't work in these folders yet. The window says so.

## 0.715.0

**Search works in a folder on another computer**, in the Search view and in Search Editors. It runs over there, so only the lines with matches come to your computer. Replacing works too, with the preview and for all files. If a file has changed since the search, nothing is replaced.

**Quick Open finds files of the other computer** by name, and text in them with `%`.

- A name in a terminal that is no whole path leads to the file over there that has it.
- The window writes the way to a file with the separator of the other computer, such as `docs/guide.md`.
- Extensions on both sides can search the folder with `findFiles` and `findTextInFiles`.

## 0.714.0

**Each file in a list of changed files shows its discussions**, on both sides, between the lines. Icons beside the lines open and close them, and a **+** begins a new one. You can type into the text field of a discussion right away.

- A click in the list of comments goes to the side with the discussion if its file has the cursor in the list of changed files.
- The wheel scrolls a list of changed files also while the mouse is over a discussion.

## 0.713.0

**Reopen Editor With… works in a comparison**: as text, as images, or as pages of an extension, in the same tab. **Configure default editor (diff only)** at the end of its list keeps the choice for comparisons, in `workbench.diffEditorAssociations`.

**Reopen Closed Editor** brings back a comparison, in its place and in the editor that it had.

**Reading a side of a comparison that you can't change:** the other places of the name at the cursor are marked, and the scroll bar shows them and those of the same text. Inlay hints have their hovers and links. The middle mouse button selects columns, opens links or scrolls, as `editor.mouseMiddleClickAction` and `editor.scrollOnMiddleClick` say.

- `editor.cursorSurroundingLines` counts in comparisons, too.
- An open message of a test stays with its line when you add lines above it.

## 0.712.0

**The title bar works without a mouse.** **View: Focus Title Bar** goes to the menus, or to the first button if there are none. **Tab** goes on to the arrows, the search field in the middle and the layout buttons. Each separate window has the same in its own title bar.

**Find works without a mouse.** **Tab** goes from the fields to all options and buttons of the find box, in VS Code's order, and from the last one to the text. **Enter** and **Space** press a button and leave the keyboard there. So **Tab** in the lower field no longer jumps back to the upper one, use **Shift+Tab** for that. The find box of a notebook does the same.

- **Comparisons and merges**: the buttons at the top are a toolbar with one stop for **Tab**. In a list of several files, **Tab** goes to the buttons in the header of the chosen file. **Stage Hunk** and the other buttons for a change of Git have a stop, too.
- **Notifications**: **Tab** reaches the links in a message, and **Shift+Tab** goes from the messages to the buttons at the top of the list.
- **Tab** also reaches the buttons about too many unusual characters, **Close** in the Accessible Diff Viewer, and the bar of a version from the local history.
- If a key presses one of these buttons or **More Actions…** above an editor, its menu opens below the button.

## 0.711.0

**The title of Source Control has VS Code's buttons**: one that goes from list to tree and back, **Commit**, and **Refresh**. With several repositories, each one has its own buttons and its own **…** menu in the row with its name.

**The menus of Source Control have the entries, order and names of VS Code**: for repositories, groups, folders, files, branches, stashes, tags, worktrees, and for commits and their files in the graph. Entries of extensions stand between them. The menu of a commit in Timeline follows VS Code, too.

- The graph can fetch from all remotes with one more button. Its buttons that can't do anything right now are gray and stay in their place.
- Right-click a button in the graph or in the row of a repository to hide it. It waits in the **…** menu then.
- **Stash** has a menu at its button in the list of repositories: stash all, only what is staged, or untracked files too.
- **Copy Commit ID** in the graph is called **Copy Commit Hash** now. **Open Changes** of a group is only a button.
- The graph pulls and pushes for its own repository, also when another one is active.

## 0.710.0

**Drag whole groups.** Take the empty end of a tab bar to move all of its tabs: into another group, between its tabs, to a side of it, or out of the window, where the group gets a window of its own. Hold **Ctrl** (**Option** on macOS) to leave the group where it is and put copies there.

**Drop files anywhere**: between tabs, on empty groups, on the start page and in other editor windows. A folder or a workspace file from another program opens as a project. A hint above a text says that **Shift** puts dropped files into it. If you drop several files, the first one shows.

**Drag matches of Search, problems, changed files and parts of the breadcrumbs** to editors, tabs and terminals. A match or a problem is selected in its file then.

- What is closed opens if you wait above it with something: the editor of a tab, a folder in Explorer, a row in the tree of an extension, and the views behind an icon. Lists and tab bars scroll near their ends.
- The folders of a workspace change places when you drag them in Explorer.
- Double-click beside the texts of the start page or in an empty group to create a file. A middle click closes an empty group.

## 0.709.0

**Run and Debug works in a folder on another computer.** The debugger, your program and the tasks before and after it run there, with the `launch.json` and the variables of that computer. Breakpoints, the call stack, loaded scripts, instructions and links in the Debug Console open the files over there.

**Tests of such a folder run there, too.** You can debug them, and coverage colors the files over there.

- With `"console": "integratedTerminal"`, the program runs in a terminal of the other computer. The review before that names the computer.
- A link to `localhost` in the Debug Console forwards its port first, and so does `serverReadyAction`.
- If the connection is lost for good, the sessions end. A start then says that the window isn't connected.
- If the debugger names a file without its folder, the call stack shows the name of the file.

## 0.708.0

**Tasks run on the other computer** in a window for a folder over there: those of its `tasks.json`, your own tasks and those of extensions. The review before a task names the computer, and errors in the output open the files over there.

**The Ports view lists the ports of the other computer** that you can reach from yours. **Forward a Port** takes a number or an address. If a program over there prints an address such as `http://localhost:3000`, its port is forwarded and a message offers to open it. A link in a terminal does the same.

- New settings: `remote.autoForwardPorts`, `remote.autoForwardPortsSource`, `remote.autoForwardPortsFallback`, `remote.forwardOnOpen`, `remote.localPortHost` and `remote.restoreForwardedPorts`. `remote.portsAttributes` counts for these ports, too.
- The status bar counts the forwarded ports in such a window, and the **Ports** tab has a number.
- Extensions on both sides can start tasks and forward ports there once you trust the folder.
- If an extension carries the connection itself, the extensions over there and forwarded ports keep working when the window connects anew.
- A command of an extension on your computer runs at once, also while the other computer is out of reach.

## 0.707.0

**Choose several tabs at once.** **Ctrl** (⌘ on macOS) and a click adds a tab or takes it out, and **Shift** and a click chooses all tabs up to that one. Closing, pinning, keeping open, saving, splitting, copying and moving then act on all of them, also in other groups and windows.

**Drag them together** along the tab bar, to a group or an edge, onto another window, or out of the window.

**Compare Selected** in the menu of a tab compares two chosen files. **Copy Path** and **Copy Relative Path** copy the paths of all of them.

- A tab opens as soon as you press the mouse button, as in VS Code.
- **Alt** and a click on the close button of a tab closes all others.
- Themes can color chosen tabs with `tab.selectedBackground`, `tab.selectedForeground` and `tab.selectedBorderTop`. Themes that name no color for the line above the active tab, such as Dark+, now show that line.

## 0.706.0

**Both sides of a comparison have discussions.** They stand between the lines, and the lines of both sides stay beside each other. An icon beside a line opens and closes its discussion, and a **+** begins a new one. The right side has these icons, too, also where you can type.

**A discussion about a cell of a notebook** is below the output of the cell. It is always open.

- A click in the list of comments goes to the side with the discussion if the comparison is in front. Nothing else opens.
- The list of comments names a cell by its notebook and number, and a version from Git by its file.

## 0.705.0

**The side bars work without a mouse.** The header of a view that shares its side bar with others is a stop for **Tab**: Open Editors, Outline, Timeline, Graph, Test Coverage and all lists of Run and Debug. **Enter**, **Space**, **←** and **→** open and close the view, **↑** and **↓** go to the next header, and **Shift+F10** opens its menu.

**Tab goes from the chosen row to its buttons** in Extensions, in call and type hierarchies and in the graph of commits, and to **Apply** and **Discard** in Refactor Preview. In the graph, the buttons of the chosen commit stay visible while the list has the keyboard.

- **Tab** reaches the buttons above a covered file, those of an exception, **Load more** in Timeline, and all buttons at the commit message.
- **Tab** goes through Explorer, Source Control and a call hierarchy in the order that you see.
- A screen reader hears what each change of a refactoring does, such as "line 4, replacing start with begin", and whether the change is included.

## 0.704.0

**Tests have the buttons of VS Code in their rows.** Run, debug or cover the test under the mouse, or let it run again after each change. **Refresh Tests** in the row of an extension looks only for its tests.

**One test can run while others are still running**, from its row, its menu or the call stack of a message.

**The list of comments has a menu.** Right-click a discussion, or press **Shift+F10**, for **Reply** and for what extensions add.

**The menus of Search, Problems, Testing, Timeline, Ports and of terminals** have the entries, order and names of VS Code, with those of extensions between them. A terminal in the editor area has **New Terminal** and **Split Terminal** in its menu.

**Timeline can show the history of the whole workspace** if an extension has one: choose **Pin Workspace Timeline** in the menu **…** of its title.

- The window with a test message has a button for **Clear All Results**.
- Right-click a problem for **Quick Fix…**. On a file, **Copy** takes all of its problems.

## 0.703.0

**Interactive windows and REPLs can be split.** All editors show the same cells and the same text in the box, and each has its own cursor, selection and place in the list.

**Change Presentation** changes an output only in the editor where you use it, so a table can stay beside its plain text. Later outputs take the form that was chosen last.

**Snippets of extensions can be hidden.** The lists of **Insert Snippet** and **Surround with Snippet** have the buttons **Hide from IntelliSense** and **Show in IntelliSense**. Suggestions, Tab and Quick Fix leave a hidden snippet out. Snippets that you used last come first, and each profile remembers its own.

- Tips, lists and questions name files as VS Code does: with `~` for the home folder on macOS and Linux, and with the name of the folder if a workspace has several.
- All editors of a notebook come back when extensions start again.

## 0.702.0

**Extensions can use terminals in a folder of another computer** once you trust the folder. The programs run on that computer, also for extensions that run on yours. An extension that asks for a terminal on your own computer in such a window gets an error.

- Extensions on both sides hear about the terminals of the window, their commands and their ends.
- What extensions add to the variables of your shells reaches the shells of the other computer, too.

## 0.701.0

**Lists have scroll bars like VS Code.** The long lists show a bar while the mouse is over them and for a moment after scrolling. With `workbench.list.scrollByPage`, a click beside the slider goes one page on.

**A report opens in a window of its own.** `issueReporter.wizard.openLocation` can be set to `editor` to get a tab.

- `editor.inlineSuggest.fontFamily` gives the gray text of extensions at the cursor its own font.
- Every command and setting of VS Code that Code GPUI doesn't have now has a reason in the list for contributors.

## 0.700.0

**Terminals work in a folder of another computer.** They run the shells of that computer, in the folder there, and never one of your own computer.

- The list of profiles shows the shells that the other computer has. Your settings for its system count, such as `terminal.integrated.profiles.linux`.
- Names of files in the output of such a terminal open the files over there.
- If the connection is lost, programs in the terminals go on, and what they print meanwhile appears later. That is also so with a new connection after **Retry**.
- If the server was started again, a terminal keeps its text and says that its program ended. Enter or **Relaunch Terminal** starts a new shell.

So far this was only tried with a server on the same computer, whose programs have no real console.

## 0.699.0

**What a test says is behind the lines in every comparison.** This includes each file in a list of changed files, also those that nobody types in. A click on an error in such a file opens the file with the message below its line.

**The mouse over a text that an extension drew between the letters shows its hover** in lists of changed files too, and in the right side of a comparison that nobody can change.

## 0.698.0

**Threads and programs have the buttons of VS Code.** Hold the mouse over a thread in **Call Stack** to pause it, let it continue or take a step. With several programs, each one has **Restart** and **Stop** or **Disconnect**, and the steps too if it has one thread.

**The menus of the debugger have the entries, order and names of VS Code**: threads, programs, frames, values in Variables and Watch, breakpoints, lines of the console, instructions and variables of a notebook. Entries of extensions stand between them.

**The menu of a value only offers what the debugger can do.** It asks the debugger first how it can stop at this value.

- The toolbar has the buttons of VS Code. Steps are gray while the program runs. If a program can also be left or ended in the other way, a small arrow beside **Stop** or **Disconnect** opens a menu for it.
- Every breakpoint has **Edit Condition…** and **Remove Breakpoint** under the mouse. For a function, the pencil offers the condition or the hit count.
- **Continue** on a thread continues the program, as F5 does. To continue only this thread, choose **Continue This Thread** in its menu, if the debugger can do that.

## 0.697.0

**Comparisons follow the settings of editors:** the space above and below the text, `editor.scrollBeyondLastLine`, the scroll bars with their sizes, and `editor.smoothScrolling`. In lists of several files, each file has the space above and below it.

**Every editor of a file shows its test coverage**, not only the active one: splits, other groups and windows, both sides of comparisons, and lists of changes. The colors go away everywhere when the file changes.

- The last line of a comparison can move up to the top. In two columns each side has a scroll bar at the bottom, and a side with longer lines scrolls on alone.
- Selections in a side that you can only read look like those in an editor, with `editor.roundedSelection`. Other places with the same text follow `editor.selectionHighlight` and its other settings. A double click beside a bracket or a quote selects what is inside.
- A comparison in pages of an extension can be moved to a window of its own.

## 0.696.0

**Find a name in every tree.** F3 or Ctrl+Alt+F opens a field above Source Control, the graph of commits, Timeline, breadcrumbs, references, Refactor Preview, Test Coverage, the changed files of a comparison, all lists of Run and Debug, and the trees of extensions, as in Explorer and Outline. The letters that match have a color, ↑ and ↓ go from match to match, and **Filter** hides the rest.

**Type to go to a row** works in the same trees. `workbench.list.typeNavigationMode` counts for all of them.

- **Outline beside a comparison** shows the symbols of the changed text and goes to them there.
- Drag a symbol from Outline to an editor to open its file there with the symbol selected. With Shift, the text gets the path of the file.
- **List: Toggle Find Mode** and **List: Toggle Find Match Type** change the search of the tree that has the keyboard.
- With a file in two editors, a click on a symbol in Outline goes there in the editor used last, and dropped files open in each of them.

## 0.695.0

**Both sides of a merge and its base are editors for extensions.** Extensions see them among the visible editors, can mark words there, select text and read their documents.

- Hovers, color boxes and inlay hints work in both sides and in the base, if the language or the extension knows their text.
- While the keyboard is in one of them, it is the active editor for extensions.

## 0.694.0

**Each editor of a file shows its breakpoints**, side by side, in both halves of a split tab and in other windows: beside the lines, inside of them and beside the scroll bar. A click works in the editor under the mouse.

- Tips beside the line numbers say what a breakpoint does: its condition, its message, how often it must be hit, or why the debugger can't stop there. The arrows that fold lines have tips, too.
- A faint icon shows where a click adds a breakpoint. It is only in files that a debugger knows.
- Code lenses and hints of extensions work in each editor of a file.
- The button for shortcuts in `keybindings.json` and the hint in empty files are in each editor of the file.

## 0.693.0

**Marks of files are the same in every list.** The colors, letters and tips for changes, problems and what extensions say stand in Explorer, in **Open Editors**, on tabs, in breadcrumbs, in the results of a search, in Source Control, in **Refactor Preview**, in the Timeline and in the views of extensions.

- A folder shows a dot if something in it stands out. Its tip says "Contains emphasized items".
- Names that Git ignores are gray.
- Extensions can mark things that are no files, for example the rows of their own views. A comparison has the marks of its new side on its tab.
- Letters of several extensions are joined with commas, and their tips with a dot.
- A screen reader hears what the marks of a tab mean.

## 0.692.0

**You can install extensions on the other computer.** In a window with a folder of another computer, **Install** puts an extension where it runs, and what it needs goes along. The question before that names the computer. Language packs go to both.

- The Extensions view has a list for each computer in such a window.
- An extension that is missing on one side has a button to install it there: **Install in** with the name of the computer, or **Install Locally**.
- Extensions on the other computer can be updated on their page, changed to another version, and removed. A package file can be installed there, too.
- Your own computer downloads and checks the packages, as always. The other one only gets the file.

Extensions over there don't update by themselves yet, and can't be turned off one by one.

## 0.691.0

**Buttons on rows can hide.** Right-click a button on a row of Source Control, of its graph or of the results of a search, and choose **Hide**. In Source Control, three dots on the row then have what is hidden. In a search, **Reset Menu** brings the buttons back.

- Buttons and shortcuts of extensions also work beside the changes of many files and beside a merge. The commands get the address of the list or the file with the result.
- **View: Switch to Main Window** is in the Command Palette of a window for editors.
- **Open Settings (UI)** and **Open Keyboard Shortcuts** are buttons beside the tabs while you are in one of these JSON files.
- In a notebook, the arrow keys go from the text of one cell through a formatted Markdown cell into the next text. Without the toolbar (`notebook.globalToolbar`), its actions are in the **…** menu beside the tabs.
- A right click on a sign in the terminal has **Toggle Visibility**, a list with the two places for signs.
- Conditions of shortcuts and menus know all names of VS Code that the app can answer, such as `listScrollAtBoundary`, `terminalShellIntegrationEnabled` or `testing.isInPeek`.

## 0.690.0

**Extensions run on the other computer.** Those that are installed there run there, and their commands, hovers, suggestions, status bar items and web pages are in this window. This needs a server with the same version of the API as Code GPUI, 1.150. With another one you can still work with the files, and a message names both versions.

- Extensions that only change the window, such as themes, run on your own computer. `remote.extensionKind` moves an extension to the other side.
- The Extensions view says why an extension is off in such a window, for example because it isn't installed where the folder is.
- Settings that belong to a machine come from the other computer.
- If an extension over there moves a file, its editor goes along.
- Without trust, only the extension that finds the computer runs, and those that say that they can.

Installing extensions over there, terminals, tasks and Git are not possible yet.

## 0.689.0

**Search Editors without a file come back** at the next start of the window. If you changed their results, these come back too, with the marks of the matches. So the window closes without a question about them.

**A click can peek.** With `search.searchEditor.singleClickBehaviour` set to `peekDefinition`, a click on a result shows its file below the line. A click on the name of a file shows all of its results.

- Ctrl+↓ and Ctrl+↑ lead through the fields of a Search Editor to the results and back.
- Splitting a search without a file gives the other group a copy with a text of its own.
- Auto Save writes a search that has a file. If another program has changed the file, it waits until you save.
- The path of a saved search is above it, as with other files.
- Long results have the colors of their code. The lines on the screen get them first.

## 0.688.0

**The side bars, the panel and the editors can be cards** with round corners and gaps between them, as in the new look of VS Code. Set `workbench.experimental.modernUI` to `true`. Drag a gap to change the sizes beside it.

- **Layout Density** in the menu of the gear and in Customize Layout chooses the room between the cards. **Compact** leaves only lines.
- `workbench.experimental.modernUIEditorTabStyle` joins the active tab with its editor, or draws tabs as pills.
- `workbench.sizeCustomizations` sets corners and gaps.

VS Code starts with this look. Code GPUI keeps the usual one until you turn the setting on.

## 0.687.0

**Editors of extensions compare files.** If an extension has an editor for comparisons, both versions open in it side by side: changes in Git, versions in the Timeline, two files, and comparisons of extensions. A file that is no text opens in such an editor whenever there is one. `workbench.diffEditorAssociations` chooses another editor or the text. Ctrl+S on either side saves the file.

**Lists of several files** show code lenses with `diffEditor.codeLens`, and a click on one runs its command.

**Sides that you can only read** show inlay hints, alone and in lists of several files. Ctrl+Shift+Alt with an arrow key, Page Up or Page Down selects columns there. In Column Selection Mode, Shift is enough.

## 0.686.0

**A folder on another computer stays up to date.** The Explorer and open editors follow changes that other programs make there. `files.watcherExclude` and `files.watcherInclude` count for such a folder as well.

**Its editors come back** at the next start, also those in windows of their own, and with their unsaved text. While the other computer has not answered yet, the window keeps that text safe. **Reopen Closed Editor** works there too.

**Its settings count.** `.vscode/settings.json` of the folder applies if you trust the folder, and **Open Workspace Settings** changes the file.

Pictures of the folder open in the viewer. If the folder isn't there anymore, a message says so and offers to open another one.

These windows were tested with a server on the same computer so far. What does not work yet is in [Other computers](docs/remote.md).

## 0.685.0

**If several extensions answer for the same file, they come in the order of VS Code.** For hovers, definitions, suggestions, formatting, symbols and all other language features, the extension that came last is asked first and stands first. What the app brings for a language comes after the extensions. An extension that names the file more exactly still comes before the others.

## 0.684.0

**Local history belongs to the whole app**, as in VS Code. A file shows its entries in every window and workspace, also in a folder that you don't trust and without a folder. Files outside of the workspace get entries, too. Entries of earlier versions are taken over when you open their workspace again. An older version of the app doesn't find them after that.

**A deleted folder can be brought back text by text.** Each text in it gets an entry, up to 1,000, as far as **Undo** in Explorer keeps the files. **Local History: Find Entry to Restore…** lists them.

**Timeline** can compare an entry or a commit with a row of an extension, and it shows local history in folders that you don't trust.

**Local History: Delete All** deletes the entries of all workspaces, and says so before.

## 0.683.0

**Outline names its providers.** If several extensions give symbols for a file, Outline and the breadcrumbs have a row with the name of each one, and its symbols are inside.

**Stop while a test is debugged** cancels the run of the test, so that its extension can clean up. A second Stop ends the program. When the run ends, its program ends as well, and Restart runs the test again.

**Colors for large files arrive faster**: extensions that can tell what has changed since their last semantic tokens are asked only for that.

Extensions decide where a cell of a notebook stands when they show it. Tasks that name their own shell can say how it quotes (`shellQuoting`). Languages that set the closing part of a comment in the old way (`docComment`) get it. `workspace.fs.isWritableFileSystem('file')` has an answer from the start.

A key that came while Outline got shorter could end the app. It doesn't any more.

## 0.682.0

**Auto Save** also saves notebooks and the editors of extensions: after a delay, when you go to another editor or when you leave the window. A notebook that could not be saved waits until you save it yourself. While Auto Save works after a delay, the lines with your cursor keep their trailing whitespace, and formatters and code actions don't run, as in VS Code. A change of another setting no longer stops the delay of a file that waits to be saved.

**Save without Formatting** works for notebooks and the editors of extensions.

**Editors of extensions** can have a condition (`when`) and a limit for the size of files (`maxFileSize`). A larger file opens as text, and the list of notifications says why. **Reopen Editor With…** still offers the editor.

**Add Comment** works for a selection that begins before the lines that take comments. A message says when a line or a file takes none.

## 0.681.0

**New tabs open where VS Code opens them**: to the right of the active one, also a preview that replaces another one and several files that open at once in the background. **Close Editors to the Right**, the lists of editors and the editor limit follow the same order. A lower `workbench.editor.limit.value` closes tabs at once. This was compared with VS Code's own code in 3,000 random runs without a difference, and 80 cases stay in the tests.

**All 49 encodings of VS Code**, with its names in the status bar. `files.autoGuessEncoding` and `files.candidateGuessEncodings` guess the encoding of a file, and the picker shows the guess first with **Guessed from content**.

**File → Auto Save** changes the setting `files.autoSave`, so your choice stays. Files that already have changes follow a new setting at once.

**Reopen Closed Editor** also brings back the second view of a file that is still open in another group. **Go Back** and **Go Forward** know when a tab has moved to another group, and they skip groups that are closed.

New files get their name from the first line by the rules of VS Code: whole words, up to 40 letters, and no name from a line of only punctuation. A new file that is empty again is no longer unsaved.

The hints in an empty editor area show your own keys, and the ways to open a folder while there is none.

## 0.680.0

**Choose how many commands the terminal remembers** with `terminal.integrated.shellIntegration.history`. It counts for the folders of **Go to Recent Directory…** as well. The usual number is 100, and `0` keeps none.

## 0.679.0

**The results of a Search Editor are a text**, in the same form as in VS Code: the number of results, each file with its path, and its lines with their numbers. You can put cursors into it, copy, search, fold and change it. A new search is one step for Undo.

**Go to a result** with a double-click, F12 or Ctrl+click, also on the name of a file. Alt+F12 shows it in place. F4 and Shift+F4 walk through the matches, and Ctrl+Shift+L selects all of them (`selectAllSearchEditorMatches`). Enter is a line break in the results now, as in VS Code.

**Save what you changed.** A `.code-search` file has exactly the text that you see. If you changed the results of a search without a file, closing its tab asks whether to save them, and **Save As** suggests a name made from the query. Files that somebody changed by hand open as far as they can be read.

Extensions see a Search Editor as a document of the language `search-result`. Long lines show the part around each match and say how much is left out. A Search Editor finds up to `search.maxResults` matches (20,000).

## 0.678.0

**Text pasted into a cell of a notebook is indented and formatted like in a file**, with `editor.autoIndentOnPaste` and `editor.formatOnPaste`.

**Output has the find box of the editors**, with its options, regular expressions, the number of matches and marks in the scroll bar. Ctrl+F, F3 and Shift+F3 work there.

With `editor.smoothScrolling`, the text also glides when the cursor leaves the visible part, for example with Page Down, Go to Definition or the next match. The wheel and Alt over a comparison follow the settings of the editor, for example `editor.mouseWheelScrollSensitivity`.

## 0.677.0

**One mistake in `settings.json` no longer turns off the whole file.** The mistake only touches what is around it, the other settings still apply, and a message names the file and the mistake. The app and extensions don't write to such a file until you have corrected it.

**Settings can stand in groups**, as in `"editor": {"tabSize": 2}`. Settings that are objects, such as `editor.quickSuggestions` or `workbench.colorCustomizations`, are joined from the user, workspace, folder and language settings, as in VS Code.

**The search in Settings finds the same settings as VS Code, in the same order**: first the exact name, then names with all words, then the beginnings of words (`ed fo si` finds `editor.fontSize`), then descriptions and values.

Color customizations keep the font style of the theme when they only have a color, and they can change the style alone. `textMateRules` of a workspace take the place of your own. What extensions write to `settings.json` has the indentation of the file, and removing a setting keeps the comments around it.

These rules were compared with VS Code's own functions: about 320,000 joined values are the same, and 19,903 of 19,986 searches give the same rows in the same order.

## 0.676.0

**`terminal.integrated.env.windows`, `.osx` and `.linux` count in every terminal.** A terminal of an extension that names its own shell and the terminals of tasks now get the variables from your settings, as in VS Code. If the extension or the task sets the same variable, its value counts. An extension can also ask for a terminal with nothing but its own variables, and then your settings stay out of it.

## 0.675.0

Test results are kept when you close the window. The next time, each test shows how it ended last, in paler colors because the code can be different by now. A test keeps its last result while it waits to run again.

A group shows the worst state and the time of its tests. If only one extension has tests, they are at the top of the tree, without a row for the extension.

Type a letter in the tree of tests to start a filter. **Run Tests** for a file or folder waits for extensions that are still looking for its tests, and names of tests can have icons.

## 0.674.0

Extensions can open links of other programs. `env.openExternal` takes every scheme that the system knows, such as `slack:`. Code GPUI first asks, with the name of the program on Windows and with the scheme on macOS and Linux. Mail addresses open at once, as before.

An address that an extension gets from `env.asExternalUri` for a file opens this file, also in a window that is open already.

## 0.673.0

A screen reader hears what changes away from the keyboard: the number of matches while you search, how a search in all files ended, the line, symbol or problem you go to, new cursors, the parameter that comes next in a call, and that there are no suggestions.

Debugging can be followed by ear. A screen reader hears that a program starts, where and why it stops, with the text of the line, that it ends, which breakpoints come and go, and what the Debug Console answers.

What a command has done is said too: how many places a rename changed, that a suggestion added an import, that an extension is installed, and the new state of side bars, of Tab and of the zoom of a page.

Every row and button has a name. The loaded scripts of the debugger can be read with the arrow keys, and buttons that an extension leaves without a text are named after their icon.

## 0.672.0

Extensions can add entries to 22 more places. 77 of the 98 menus that VS Code opens to extensions work now, and commands get the same arguments there. Most of the others belong to the chat and to agents.

In Source Control, the field for the message of a commit can have a button of an extension. The graph, its commits, branches and tags, and the rows below a repository show entries of extensions too. So do changes and selected lines in comparisons, the title of the result of a merge, ports, the run button of a cell, the title bar, and the title of Run and Debug.

A command of an extension in Explorer gets all files that are selected, not only the one that was clicked. If an extension takes reports itself, **Help: Report Issue…** hands over to it. The Menu key and `Shift+F10` open the menu of the selected port.

## 0.671.0

After a run, a line that failed has a red box at its end with the reason, such as `5 != 4`. A click opens the whole message below the line.

What tests write for a line is shown in grey behind it. **Test: Toggle Inline Test Output** (`Ctrl+; Ctrl+I`) hides it and shows it again. The messages move with their lines while you type, and go away when you change the test that they are about.

With `testing.showAllMessages`, the messages of all runs are shown and not only those of the last one.

## 0.670.0

A mistake in `keybindings.json` only touches what is around it. Everything else in the file applies, and a message names the file and the mistake. The app doesn't write to such a file until you have corrected it.

What the app writes to `settings.json` and `keybindings.json` looks as if VS Code had written it: the indentation of the file, line breaks, commas and comments. A shortcut that you change is edited where its rule is.

The search in **Keyboard Shortcuts** follows VS Code. First letters such as `fsa` are enough for a command, words can name keys, as in `ctrl shift f`, and accents don't matter.

Keys have VS Code's names and order everywhere, such as `Ctrl+Shift+Alt+F8` and `Ctrl+LeftArrow`. `keybindings.json` takes all names that VS Code writes, and `"command": "-id"` without a key removes every key of a command.

## 0.669.0

The buttons of a notebook cell change only that cell. Other selected cells stay selected, and the cursor stays in the text that you edit. **Split Cell** on the toolbar of a cell splits at the cursor, and a new, pasted or copied cell below a folded heading is shown. Folded sections stay folded when you drag them.

Undo in a notebook no longer puts the cursor into the text of another cell. Markdown cells that Find opened for a match stay open until you close Find.

Source Control sorts files, folders and repositories as VS Code does, and the graph shows **Incoming Changes** and **Outgoing Changes** only if it has the names of these branches. **Accept All Combination** in the merge editor also takes places that only one side has changed.

The filter of Comments finds the same as the one of Problems, for example letters of a file name that aren't next to each other. `${name}` in a snippet is a field with this text, if no variable has the name.

## 0.668.0

Marks of extensions have their hovers everywhere: in the output, in peeks, in lists of changed files and in Search Editors. The mouse and **Show or Focus Hover** open them.

The text of a peek explains names with the hovers of its language, as the editor does.

Selections and hovers in comparisons let the colors of extensions and of changes shine through.

## 0.667.0

A window can show a folder of another computer if one of your extensions finds the computer: with `code-gpui --remote NAME /path`, with `--folder-uri vscode-remote://…`, or with a command of the extension. Such windows are in **Open Recent…** and come back at the next start. Code GPUI asks once whether you trust the folder.

The status bar and the title of the window show the name of the computer. A click on it opens a menu with what your extensions offer for other computers. **Close Remote Connection** turns the window into an empty one for your own computer.

If the connection is lost, the window keeps your text and tries again by itself. **Reconnect Now** doesn't wait for the next try. **Retry** opens a new connection without closing the window.

**Open File…**, **Open Folder…** and **Save As…** show the folders of the other computer. **Show Local** switches to your own. New files get the line ending of the other system, unless `files.eol` says otherwise.

## 0.666.0

**Run Task** has the list of VS Code. The tasks that ran last are at the top, then come those of `tasks.json`. Below them is a row for each kind of task that extensions know. Only the kind that you choose starts its extension, so the list is there at once. Buttons in its rows pin a task to the top, open it in its `tasks.json`, or remove it from the last ones.

The app asks how to find problems in the output of a task that doesn't say it. The answer goes into `tasks.json`, and comments stay.

Unsaved files are saved before a task runs. `task.saveBeforeRun` can turn that off or let the app ask.

A notification of the system tells that a long task is done while you use another program.

These settings are new: `task.autoDetect`, `task.saveBeforeRun`, `task.quickOpen.detail`, `task.quickOpen.history`, `task.quickOpen.skip`, `task.quickOpen.showAll`, `task.problemMatchers.neverPrompt`, `task.notifyWindowOnTaskCompletion` and `task.verboseLogging`.

## 0.665.0

The Debug Console shows the colors and styles that programs send: 256 and 24-bit colors, bold, italic, underlined, crossed out, dimmed and inverted. Addresses and file names are links, and the file and line that wrote something are at the right.

Values in the Debug Console open and close like in **Variables**, also those that a program writes with `console.log`. Lines that a program repeats are counted, and groups open and close. The filter finds the same lines as VS Code's.

The call stack folds frames that a debugger marks as unimportant into one row, such as **Show 5 More**. Frames of files with the same name show their folders.

`launch.json` fills in the same defaults as VS Code, and mistakes in it have the same messages.

## 0.664.0

Windows of their own have the title bar of the main window, in the colors of the theme: with the field for Quick Open, the buttons to go back and forward, and those for compact mode and for staying on top.

They also have a status bar about their active editor: position, indentation, encoding, line endings, language, and the zoom of a picture. F6 goes from the editors to the status bar and back.

Settings such as `window.title`, `window.commandCenter`, `window.titleBarStyle`, `window.controlsStyle` and `workbench.statusBar.visible` work in these windows, too.

## 0.663.0

A save that waits for a slow extension says so. A message names the formatter or the code action, and **Skip** saves without it. After a few seconds the status bar shows the save, and × cancels it without writing the file.

You can go on typing while a file is being saved. An extension that fails doesn't keep a file from being saved, and a slow formatter has the time it needs. Files of an extension, for example on a server, go through the same steps.

Extensions get 60 seconds before a file is created, renamed or deleted, as in VS Code. After three seconds, **Cancel** goes on without them. `files.participants.timeout` changes the limit.

A binary file that you open as text can be changed and saved. As long as nothing is changed, the file keeps its bytes.

Tabs with a page about a problem come back after a restart: binary files, large files, folders and files that are gone.

## 0.662.0

Every kind of editor can go to a window of its own now: comparisons, merges, notebooks, search editors, pages of extensions and web pages. Use **Move into New Window**, drag the tab out of the window, or move its whole group.

They keep what is in them, such as a form that you filled in, the outputs of a notebook or a song that plays. Web pages aren't loaded again.

A command of an extension opens its page in the window you use. Windows with pages of extensions come back after a restart. A notebook can be open in two windows, with an editor in each.

## 0.661.0

Two versions of a sound or a video are compared side by side, each with a player of its own: changes in Git, commits, versions in the Timeline, two files, and comparisons of extensions. The player on the right follows the file.

## 0.660.0

Testing can sort tests by location, status or duration, and show them as a list instead of a tree. Tests can be hidden: they don't run with the others, and the filter menu shows them again.

The icon of Testing has a number for the failed tests of the last run, a circle while tests run, and an eye during a continuous run. `testing.countBadge` chooses what is counted.

Menus and commands run, debug and cover the selected tests, run them with another profile, start a continuous run for one test, stop looking for tests, and search the Marketplace for test extensions.

These settings are new: `testing.countBadge`, `testing.followRunningTest`, `testing.alwaysRevealTestOnStateChange` and `testing.saveBeforeTest`. Files with changes are saved before a run.

## 0.659.0

Both sides of a comparison have the font, the letter size, the line height, the tab size and the colors of brackets that the settings of the language ask for, in tabs, in lists of several files and in notebooks.

A side that you can only read takes several cursors, to copy text from many places: `Alt` and a click, `Ctrl+Alt+Up` and `Ctrl+Alt+Down`, `Ctrl+D`, `Ctrl+Shift+L` and a drag with `Shift+Alt` work there.

The first lines can be scrolled out from under **Find**. In a list of several files, `Ctrl+F` searches in the side of the file that you clicked, also when you can only read it.

Files up to 50 MB and 1,000,000 lines can be compared. A double click at the end of a word selects that word.

## 0.658.0

Breakpoints stay with their line when you add or delete lines above it, also with Undo and when another program changes the file. They are there again when you open the folder the next time, with their conditions and messages.

While a program runs, a breakpoint is on the line where the debugger has set it. If the file has changed since the program started, the breakpoint says so, and saving the file sends the new places to the debugger.

**Breakpoints** in Run and Debug shows the folder of a file beside its name.

## 0.657.0

Links, words and suggestions of the terminal were compared with VS Code's own code, with more than 150,000 examples.

More ways to write a line and a column are links now, and ranges such as `a.ts:3:1-5:2` get selected. A click on a word without a link looks for the same text as in VS Code. Suggestions whose names only differ in signs or case come in VS Code's order.

**Run Recent Command** and **Go to Recent Directory** show folders below your home folder with `~`. A shell can also tell its folder with `OSC 7` and `OSC 1337`. If that folder is on another computer, new terminals start in the folder where the shell itself is.

`LANG` gets the language of the app. What extensions put in front of the `PATH` stays in front in fish, and on macOS in login shells. PowerShell and fish get shell integration with more arguments.

## 0.656.0

When an extension changes texts, cells of notebooks and whole folders in one edit, a single Undo takes back all of it, in Explorer and in every editor that it changed. Redo does it again. If a text has changed since then, Undo says so and leaves that text as it is.

## 0.655.0

Names, patterns and replacements were compared with VS Code's own code, with hundreds of thousands of examples, and give the same results now.

Lists sort names as VS Code does: numbers count by their value, and upper and lower case, accents, dots and extensions have the same place everywhere. Tabs with the same name show the shortest part of their folders that tells them apart. With several folders open, a label starts with the name of the folder.

Patterns in settings such as `files.exclude` and `files.associations` mean exactly what they mean in VS Code.

Replace in Search has all rules of VS Code: `$0`, `$1` to `$99`, `\u`, `\l`, `\U` and `\L` before a group, and **Preserve Case** with names such as `foo-bar` and `foo_bar`. `${name}` is plain text there.

In the fields for files to include and exclude, `src` counts at any depth, `./src` is the folder at the top, and `.js` means `*.js`. `../lib`, `~/notes` and full paths search outside of the folder.

## 0.654.0

`tasks.fetchTasks` gives extensions all of a task, also of tasks of other extensions and of `tasks.json`: its group, its source, its place in a folder, the options of its terminal and the patterns for its problems. Lists leave out tasks with `hide`, but extensions still get them.

Extensions know merge editors. The tab of one has the input `TabInputTextMerge` with its four files.

## 0.653.0

Tasks, Problems and the Timeline were compared with VS Code's own code and tests, and follow it now.

Problem matchers follow all rules of VS Code: `base`, `applyTo`, `fileLocation` with `autoDetect` and `search`, `severity`, lists of patterns that repeat, and `background` with `activeOnStart`. `$msCompile`, `$lessCompile`, `$gulp-tsc`, `$jshint`, `$jshint-stylish` and `$go` are new. A message says what is wrong with a matcher, and the task runs without it.

The problems of a task stay in the list until its next run is done. An extension that needs long to list its tasks holds up no other one. `windows`, `osx` and `linux` in `tasks.json` change what runs and how its terminal looks, but not the label or the group of a task.

The filter of Problems finds letters that aren't next to each other, and names of files and folders without wildcards. Outline gives a problem to the symbol that it reaches into.

**Filter Timeline** chooses the sources of the Timeline. Its rows come in the order of time, and older ones come by themselves at the end of the list. Ages are written in the same way everywhere, such as `3 hrs`.

## 0.652.0

The app can read and write the files of a folder on another computer. It speaks to the server that VS Code runs there, and an extension finds the computer. Explorer, editors and saving work with such files, and a file that somebody else has changed is never replaced without a question.

Windows for such folders can't be opened yet. They come with the next steps, as do search, terminals, source control and extensions on the other computer.

## 0.651.0

Discussions of extensions are in every editor that you see. All editors beside each other have the button for a new comment and the icons of open discussions. The icon in another editor of the same file brings the discussion there.

Comments show the picture that an extension gives for their author, and reactions show theirs. A picture that is missing gets a sign, or the name of the reaction.

The icon that an extension gives a row in Source Control shows at its end, one for light and one for dark themes.

## 0.650.0

A window of its own can have several text files in tabs and groups, beside terminals, pictures and settings. Tabs, splits, sizes and the list of `Ctrl+Tab` work as in the main window.

Suggestions, parameter hints, hovers, quick fixes, code lenses, rename, comments, peeks and Find with all its options work there. The Command Palette and Quick Open open there, too, and a command about a view shows it in the main window. Links and definitions open in the window that you are in.

If such a window has several groups, a padlock beside the tabs keeps other files out of one.

Both editors of a file that is open twice underline its problems, also in a split.

Comparisons, merges, notebooks and web pages stay in the main window. Closing a window closes its files, and unsaved ones go to the main window.

## 0.649.0

An administrator can fix settings for everybody on a computer: `extensions.allowed`, `extensions.autoUpdate`, `extensions.autoUpdateDelay` and `update.mode`. Windows has group policies for that, macOS configuration profiles, and Linux the file `/etc/code-gpui/policy.json`. The names and values are those of VS Code, and `docs/policies` has templates and samples.

Settings says **Managed by your organization** at such a setting, and `@hasPolicy` finds all of them. In a `settings.json`, a setting that a policy overrides is gray. **Developer: Policy Diagnostics** lists what is fixed, where it comes from and what is ignored.

## 0.648.0

The merge editor finds text in every version. `Ctrl+F` looks through the text with the cursor: the result, a side or the base.

`Ctrl+Z` works through what you accepted, ignored, removed and typed in the right order, also while the cursor is in a side.

You can drag the edges between the editors of a merge, and a double click makes them equal. The sizes stay for other merges and after a restart. Long lines that wrap stay beside each other in every layout, and the sides and the base have the colors of brackets.

A merge comes back after a restart, with your result and the conflicts that you have handled. Merges work with files of up to 16 MiB and 300,000 lines.

**Resolve in Merge Editor** is a button in the lower right corner of a file with conflicts. With `git.mergeEditor` off, a click in Source Control opens the file instead of the merge editor.

## 0.647.0

You can drag selected text to another editor: to another group, to the other half of a split editor, into a cell of a notebook and out of it, and to an editor in a window of its own and back. Ctrl, or Option on macOS, leaves a copy behind.

A dotted mark shows where the text goes. The editor scrolls while the mouse is near its upper or lower edge, and the mouse shows it if a file can't be changed.

Dragging text to another file is one step. **Undo** asks whether to take it back in both files. Text that you let go beside the editors stays where it was. `editor.dragAndDrop` turns all of this off.

## 0.646.0

Tests are beside the line numbers of their file. The button of a line shows how its tests ended, runs them with a click and debugs them with Alt+click. A right click opens a menu: run, debug, run with coverage or another profile, look at the error of a failed test, and find the test in **Testing**. For a line with several tests, the menu can run all of them or one of them, and extensions can add entries.

The buttons are also in the second editor of a file and beside the changed file in a comparison. They move with the text and make room if the line has a breakpoint.

A failed test has a mark beside the scroll bar, and the text at the start of a test says how it ended, with a link to its message. `testing.gutterEnabled` turns the buttons off, and `testing.defaultGutterClickAction` chooses what a click does.

The menu of the title bar can hide the bell and the button of the browser.

## 0.645.0

`diffEditor.diffAlgorithm: "legacy"` finds the same changes as VS Code's older comparison, also inside of lines, and follows the time limit and the setting for whitespace at the ends of lines.

A file with mixed line endings opens with the one that most of its lines have. A single carriage return is a line break too.

`editor.detectIndentation` finds the same indentation as VS Code, also in files with lists or with Windows line endings.

Colors of brackets with letters, such as `begin` and `end`, count levels without regard to case. Unusual characters right after a number are judged on their own.

## 0.644.0

Snippets follow VS Code. Fields can be inside of other fields, a snippet inserted in a field becomes a part of the outer one, and several cursors each get a copy with the same fields. Edits outside of the current field don't end the snippet, and Tab skips a field that you have emptied.

`editor.fold` and `editor.unfold` take `levels`, `direction` and `selectionLines` from `keybindings.json` and extensions. **Fold All Except Selected**, **Fold Level** 1 to 7 and the commands for a selection of several lines fold exactly what VS Code folds. **Fold All Block Comments** and **Fold All Regions** also work without a language extension.

Suggestions: with `editor.suggestSelection`, a suggestion that the language prefers goes before an earlier choice of yours. Words close to the cursor only count for the text where they were measured.

Quick Open sorts names with accents and emoji as VS Code does, and finds a path with other letters than A to Z in any case. The Command Palette finds `é` when you type `e`. In Find, **Match Whole Word** treats line breaks as VS Code does. A key that inserts a snippet also works as the first thing in a new window.

An installed app knows what belongs into `tsconfig.json`, `jsconfig.json` and `package.json` of a project without the internet.

## 0.643.0

A `when` in `keybindings.json`, or in the menus and shortcuts of an extension, can ask for about 200 more names of VS Code. **Developer: Inspect Context Keys** shows all of them.

- Lists and views: what is selected in **Open Editors**, the results and fields of Search, the filters of the Extensions view, the settings of Outline, Timeline and Comments, and the row in the list of breakpoints.
- Texts: whether the cursor is in the indentation, which features extensions offer for a file, such as `editorHasCompletionItemProvider`, and how far a suggestion while typing goes in.
- Notebooks: whether the cursor is at the edge of a cell, whether the last cell failed, and where the buttons of a cell are.
- Tests: whether extensions with tests are there, whether they can look for tests again, and whether they do so now.

## 0.642.0

Tab takes an edit that an extension suggests also when a setting changes or the extension has news at that moment. The text gets the change, or the editor asks again.

Dictation can end by itself. `accessibility.voice.speechTimeout` says how long after your last word. `accessibility.voice.speechLanguage` has a row in the settings with the names of the languages, and `accessibility.voice.ignoreCodeBlocks` leaves out code when a selection is read aloud.

In the Accessible View, **Ctrl+Alt+Page Down** and **Page Up** (⌘⌥ on macOS) go from one piece of code to the next, in a hover, a comment or the release notes.

**Alt+F1** in the release notes tells what the page can do, and **Alt+F2** shows it as a text. In the help for the editor and for terminals, **Alt+H** opens a page with more.

## 0.641.0

F2 or **Rename...** in the list of terminals opens a field in the row itself. Enter or a click elsewhere takes the name, Escape keeps the old one, and an empty name brings back the usual one.

**Rerun Command** asks first when the shell didn't sign the command line, because the output of a program can invent one.

The command that stays at the top of a terminal covers the lines below it.

## 0.640.0

A notebook can be open in several editors. **Split Editor**, **Open to the Side** and dragging a tab with **Ctrl** (⌥ on macOS) add one. All show the same cells, outputs, kernel, runs and unsaved changes, and **Undo** works in each. Only the last one that closes asks about unsaved changes.

Each editor of a notebook has its own selected cells, cursors, place in the list, folded sections, collapsed inputs and outputs, and **Find**. Outputs that are web pages have a page of their own in each editor.

An editor of a notebook is where it was when you open the notebook again in the same group, or start the app again. `workbench.editor.sharedViewState` counts for notebooks too.

For extensions, `window.visibleNotebookEditors` has every editor of a notebook on the screen, with its own selection and visible cells. `window.showNotebookDocument` with another column opens an editor there. `window.activeTextEditor` is the editor of the selected cell as soon as the cell is selected.

## 0.639.0

**Backspace** takes one part from a letter that has several, such as a vowel in Thai, and the last person from an emoji of a family. With several cursors in an indentation, each one goes back to a tab stop by itself.

**Undo** takes back typed text word by word.

`$` typed over a selection in JavaScript and TypeScript goes in front of it.

An opening word such as `begin` can change the indentation of its line and get its closing word at the same time.

Languages of extensions can close a pair only after certain text on the line (`beforeText`), close documentation comments (`docComment`), and surround a selection with text that is only in front of it. Automatic closing uses the characters that the language lists in `autoCloseBefore`.

The check with VS Code's own unit tests knows 335 more cases, for typing, deleting, moving the cursor and Undo. Where Code GPUI differs, a list says why.

## 0.638.0

**The menus have the entries of VS Code.** A program compared every entry of the menu bar and of the context menus of Explorer, Open Editors, tabs, editor groups and texts with VS Code: its place, its title, when it shows, when it works and its check mark. The app takes these menus from one table now.

**The menu bar is that of VS Code.** **File**, **Edit**, **Selection**, **View**, **Go**, **Run**, **Terminal** and **Help** have the same groups and submenus, such as **View → Appearance**, **View → Editor Layout** and **Go → Switch Editor**. Entries have check marks, for example **Auto Save**, **Word Wrap** and the parts of the window. They are gray when they have nothing to do.

**File → Open Recent** lists ten folders and ten files. **File → New Window with Profile** and the menu **Profiles** list your profiles, and **File → Share** has **Export Profile**.

**The text menu shows what works here.** **Go to Definition**, **Rename Symbol**, **Format Document** and others only appear when an extension offers them for this file. **Peek** has a submenu, and files with tests have **Run Test at Cursor** and its relatives.

**Run Tests**, **Debug Tests** and **Run Tests with Coverage** are in the menu of files and folders in Explorer.

**The button beside the tabs** has **Show Opened Editors**, **Enable Preview Editors**, **Maximize Group**, **Lock Group** and **Configure Editors**, as well as the entries for comparisons, merges, notebooks and Keyboard Shortcuts. For the changes of many files it has **Files View & Position**.

**Menus show Ctrl+X, Ctrl+C, Ctrl+V and Ctrl+Y** and not the second keys of these commands.

## 0.637.0

An edit of an extension that changes cells between operations with whole folders is one step for **Undo** in Explorer. What another extension does during such an edit is a step of its own.

Tasks of extensions that run in a custom terminal ask for `${input:…}` and `${command:…}` in their definition.

An open notebook in the file system of an extension goes along when an edit renames its file, and closes when the edit deletes the file and nothing is unsaved.

## 0.636.0

The commands for lines, words, comments, brackets and several cursors do the same as in VS Code in more than 2,100 steps from its own unit tests. A new check compares them.

**Ctrl+D** goes on after the newest selection and selects the words first if the cursors are in different ones. **Move Last Selection to Next Match** moves only the newest one. **Esc** goes back to the first cursor.

**Add Cursor Above** and **Add Cursor Below** add a cursor for each one there is, and keep selections and the column.

**Expand Selection** goes from one pair of brackets to the next in every language, and works with several cursors.

**Toggle Block Comment** finds the comment around the cursor and selects the text that is left. Several cursors in one line comment it once. Between the tags of JSX, the commands use `{/* */}`.

**Move Line Up** and **Move Line Down** move neighbouring lines of several cursors together. **Copy Line** copies a line once if several cursors are in it, and **Insert Line Above** and **Insert Line Below** insert one for each cursor.

**Sort Lines** puts `a` before `B` and `é` next to `e`. Explorer uses the same order for files.

**Transform to** changes words according to `editor.wordSeparators`. **Convert Indentation to Spaces** and **… to Tabs** turn each tab into the same number of spaces and back.

**Go to Bracket** skips a closing bracket without a partner, and the languages of `editor.wordSegmenterLocales` also work in a window without extensions.

After a command that changes many lines, cursors, folds and marks stay with their text.

## 0.635.0

- Extensions can color and annotate text wherever it is on the screen, as in VS Code: in the output, in the small editor of a peek, on both sides of comparisons, in comparisons of several files, in staged and committed versions from Git, and in the results of a Search Editor.
- They also know what is selected and visible there, and can select something or scroll to it.
- `window.visibleTextEditors` lists these editors, and `window.activeTextEditor` is the one with the keyboard, for example the output.
- Extensions can edit the changed file in a comparison of several files. The output, Git versions and search results stay read-only for them.

## 0.634.0

With **Auto Save** on, a window saves its files before it closes or loads again.

In the list of terminal profiles, press **Alt+Enter** or click with Alt to open a profile beside the terminal in use.

Extensions have 5 seconds to end when a window closes or the extension host restarts, as in VS Code. An extension that never returns ends with the app.

## 0.633.0

Pages, stylesheets and extensions now do what 937 tests ask for that VS Code has for its built-in extensions. 25 more fail, each with a known reason.

**Pages.** Control+Space lists files and folders in paths, for example in `<img src="">`. Scripts have the colors of functions, variables and types, and know the names of jQuery. **Format Document** also formats styles and scripts, with the settings of `javascript.format`. `html.format.contentUnformatted` and `html.format.unformatted` leave them alone. **Expand Selection** goes through the parts of a script or a style before it takes the tag.

**Git for extensions.** Extensions can read and open files of a commit or of the index by their Git address (`toGitUri`), open repositories outside of the open folder, and see the result of their own Git commands at once.

**Documents for extensions.** A document that an extension has opened stays open for it while editors show and close it. Extensions can change the language of a document that no editor shows, and go to the line in a link such as `file.ts#L12`.

## 0.632.0

- On macOS, files that you open from Finder or the Dock get a new window, as in VS Code. Several at once share one. `window.openFilesInNewWindow` changes that.
- On macOS, Code GPUI comes in front of other apps when another start, a link or a stopped program needs it.
- On macOS and Linux, terminals of extensions keep the variables that the extension asks for, such as its own `PATH`.
- On Linux with Wayland, a window can come to the front, and the task bar knows which app it belongs to.
- On Linux, `node scripts/linux-desktop.mjs` adds a build to the menu of the desktop, together with `code-gpui:` links and `.code-workspace` files.
- On macOS and Linux, others can read an exported profile if your settings allow it, as any other file.
- An exported profile never replaces a file without a question, if the dialog leaves out the ending `.code-profile`.
- On macOS, programs that a debugger starts in Ghostty get their variables.

## 0.631.0

The arrow beside **New Terminal** opens a menu with all your profiles, for a new terminal or for one beside the active one. Alt+click on the plus splits.

More buttons for terminals: scroll to the previous or next command, clear, run the active file or the selected text. They wait behind the three dots until you check them in the menu of a right click.

The menus of a terminal, of its row and of its tab in the editor area have the entries of VS Code in the same order. New are **Copy as HTML**, **Toggle Size to Content Width** and **Rerun Task**, and for editors the name, the icon and the color.

Click the name of a single terminal in the header for the menu of its row.

Right-click below the rows to move the list to the other side or to hide it.

Terminals of a group are below each other when the panel is at the left or right side. Double-click the line between two of them to give all the same room.

The row of a task has a button that runs it again.

With **Terminal: Tabs: Enabled** off, the header has one field with all terminals in its menu. **Show Tabs** in the menu brings the list back.

## 0.630.0

**Read a line with its inlay hints.** **Read Line with Inlay Hints** gives a screen reader the line of the cursor with the hints that are drawn between its letters. Escape goes back to the text. The signal `accessibility.signals.noInlayHints` tells about a line without hints.

**Show CodeLens Commands for Current Line** lists the links that an extension shows above the line, to use them without a mouse.

When a screen reader starts, a message asks whether to keep the editor in the mode for it. A click on **Screen Reader Optimized** in the status bar asks again, instead of switching the mode off at once.

The signal `accessibility.signals.nextEditSuggestion` tells when an extension suggests a change elsewhere in the file, with a sound of its own.

## 0.629.0

**Files open faster.** A TypeScript file with 500 lines opens in about 70 instead of 140 milliseconds, and each of 200 files in about 65 instead of 180. The colors of TypeScript, JavaScript, C++, Rust and Python need less than half the time to get ready, and the app reads and writes its own small files in larger pieces.

**Many tabs.** A strip with 24 or more tabs builds only those near the window. With 200 open tabs, a frame takes less than half the time.

## 0.628.0

**Files that both sides renamed and changed** can be resolved in the app. The question now has **Open Files** too. Solve the conflicts in the file that you want to keep, save it and choose. This also works for binary files, links and files that you have edited.

**Every other name in such a conflict is a row of its own.** Click it to open the file, and stage it to keep it, as in VS Code.

**Conflicts have the letter and the words of VS Code**: `!`, and "Conflict: Both Modified" or "Conflict: Deleted By Them" for screen readers.

**Stage Changes** in the menu of a renamed file stages all of its names.

## 0.627.0

**Browser tabs come back after a restart**, with their titles and icons. Only the pages in front load. Each of the others loads when you go to its tab. A page that can't load any more, such as a deleted file, says so.

**View: Reopen Closed Editor** brings back a browser tab that you closed. Working sets keep theirs.

## 0.626.0

**Search finds text in files of any size**, also in logs that are too large for an editor, and in files with letters that don't fit their encoding.

A replacement leaves such files as they are and names them in a message.

## 0.625.0

**JSON files get their schemas from the web**, in a trusted folder and only from places that you trust. `json.schemaDownload.trustedDomains` lists them. For any other place the file gets a problem, and **Configure Trusted Domains...** in its quick fixes trusts the site or only this address. The `{}` in the status bar tells which schemas a file has and why one is missing.

A schema can also be a file anywhere on the computer, part of `json.schemas`, or come from an extension with `contributes.jsonValidation` or `jsonValidationRegistry`. `package.json` and other well-known files have theirs without a setting, mostly from `schemastore.org`.

**Paths in CSS, SCSS and Less are links**: `@import`, `@use`, `@forward` and `url()`. **Control+Space** in one suggests files and folders. The same works in `<style>` of HTML.

**JSON: Sort Document** sorts the names in all objects of a file. `json.maxItemsComputed` limits the outline of large files, and the status bar says when it does.

## 0.624.0

The changes of several files have a list of the files beside them. Click a file to go to its changes. The list marks the file that you see.

Choose a list or a tree of folders, at the left or at the right, in the menu beside **Toggle Files**. Drag the edge to change the width.

**Multi Diff Editor: Focus File List** goes to the list with the keyboard. Space shows the changes of a file, and Enter goes to them. Alt+F1 opens the help of the list.

The changes stand in the order of the list now.

Extensions and the app can change 82 more settings of VS Code, such as the name of a forwarded port (`remote.portsAttributes`). **Share** is offered when `workbench.experimental.share.enabled` is on, as in VS Code.

A comparison with one column keeps it while you drag an edge to make it wider. The menu shows **Inline (Temporary)** then, and **Automatic** ends it.

## 0.623.0

**Menus of extensions in the Extensions view**: extensions can add commands to the menu of an extension, in the list and on its page (`extension/context`).

**Menus of extensions in terminals**: extensions can add commands to the context menu of a terminal and to that of its tab (`terminal/context`, `terminal/title/context`). With several chosen tabs, a command gets all of them.

## 0.622.0

**Notebooks in the file system of an extension**: an extension that has files of its own, for example on a server, can open notebooks from there. They run and save like files on your disk, and changes that aren't saved come back after a restart. If somebody else changed the notebook in the meantime, saving asks first.

**New notebooks with a name**: `vscode.open` with an `untitled:` address of a notebook type starts a notebook with that name.

**Converting notebooks**: the commands `vscode.executeDataToNotebook` and `vscode.executeNotebookToData`.

**Extensions run cells as in VS Code**: `notebook.cell.execute`, `notebook.execute` and the like answer when the cells have run. `notebook.execute` with an address runs that notebook. Extensions can add and remove cells while others run, and a removed cell stops.

**Changed notebooks show themselves**: if an extension changes a notebook that is open nowhere, it opens in the background, so that you can save it.

**Cells in a language that the kernel doesn't know are left out** when all cells run.

**Close Editor from an extension** leaves the window alone when no editor is open.

## 0.621.0

**Semantic colors as in VS Code**: colors of a theme for semantic tokens can name a modifier or a language, and extensions can declare types, modifiers and their colors (`semanticTokenTypes`, `semanticTokenModifiers`, `semanticTokenScopes`). Your own ones go into `editor.semanticTokenColorCustomizations`.

**Custom data for CSS and HTML**: extensions and the settings `css.customData` and `html.customData` add properties, tags and attributes to the completions and hovers.

**Icons of languages**: a file whose icon theme has no icon for it shows the one that the extension of its language brings.

**Tasks follow their definition**: an entry in `tasks.json` that means a task of an extension changes this task, and unknown properties are left out.

**Short titles**: buttons of extensions show the `shortTitle` of a command, context menus the full title.

**Each profile has its own memory for extensions**: what extensions store with `globalState` belongs to the profile, as in VS Code. A profile that you already have starts with a copy.

**Extensions see news from other windows and from tasks**: values that another window stores arrive at once, and `getDiagnostics` has the problems that tasks find.

**Sign-in with a challenge**: `getSession` takes the `WWW-Authenticate` header of a server if the provider supports that.

## 0.620.0

**Settings follow their scope**: a setting for the app or the computer does nothing in the settings of a folder or in a workspace file, as in VS Code. Before, a folder from somebody else could change, for example, the path of a program. The editor itself follows the same rule, for example with `window.menuBarVisibility` or `update.mode`. Settings only offers the scopes that a setting can have.

**Defaults and types of settings from extensions**: the first extension that declares a setting keeps it. Limits, patterns, several types, several lines, the order and keywords of a declaration count in Settings.

**`tasks` and `launch` in the API**: `getConfiguration('launch')` and the like read the files `launch.json` and `tasks.json`, and `update` writes them.

**A number for the installation**: `env.machineId` is a random number that is made when an extension asks for the first time. It says nothing about the computer. `docs/extensions.md` says how to get a new one.

**One Undo for a whole edit of an extension**: an edit that creates, renames and deletes files, also whole folders, is one step in the Explorer.

**Custom tasks that wait for others**: a task with `CustomExecution` still runs if its extension removes the task provider while the tasks before it run.

## 0.619.0

**Menus of extensions in Source Control**: `scm/title`, `scm/sourceControl`, `scm/repository`, `scm/resourceGroup/context`, `scm/resourceFolder/context`, `scm/resourceState/context` and `scm/change/title`. They also work for the rows of Git, which come from the window.

**Menus of extensions in the debugger**: the rows of Call Stack, Variables and Watch, and buttons in the debug toolbar.

**Menus of extensions in Testing**: tests, an arrow beside **Run All Tests**, results and messages, with a button over a message.

## 0.618.0

**Tasks can ask for a password**: an input with `"password": true` hides what you type. The review, the log and the terminal show its name instead, and nobody keeps it. Other inputs begin with your last answer.

**Terminals of tasks look and behave as in VS Code.** They begin with the command, say how the task ended, and close with a key. The next task reuses the terminal. `presentation` decides about `echo`, `showReuseMessage`, `clear`, `close`, `focus`, `revealProblems` and `preserveTerminalName`, tasks with the same `group` run side by side, and `icon` gives a terminal its icon and color.

**Quotes in arguments**: `quoting` can be `escape`, `strong` or `weak` for each argument, with the quotes of Bash, PowerShell, the Command Prompt or your own shell. Without it, only an argument with a blank gets quotes, as in VS Code. Until now, this app also quoted signs such as `**Tasks can ask for a password**: an input with `"password": true` hides what you type. The review, the log and the terminal show its name instead, and nobody keeps it. Other inputs begin with your last answer.

**Terminals of tasks look and behave as in VS Code.** They begin with the command, say how the task ended, and close with a key. The next task reuses the terminal. `presentation` decides about `echo`, `showReuseMessage`, `clear`, `close`, `focus`, `revealProblems` and `preserveTerminalName`, tasks with the same `group` run side by side, and `icon` gives a terminal its icon and color.

**Quotes in arguments**: `quoting` can be `escape`, `strong` or `weak` for each argument, with the quotes of Bash, PowerShell, the Command Prompt or your own shell. Without it, only an argument with a blank  and `;`, which now mean something to the shell.

**A task that already runs** can start again. Choose which run to end, or decide in advance with `instancePolicy`. With `"reevaluateOnRerun": false` a second run asks nothing again.

The default build or test task can depend on the file in front, with a pattern in `isDefault`. Sections for `windows`, `osx` and `linux` count for `command`, `args`, `options` and `presentation`.

Tasks and launch configurations know all variables of VS Code, and say the same as VS Code if one has no value.

## 0.617.0

**Take a whole profile to another computer.** Export a profile to a `.code-profile` file with its settings, keyboard shortcuts, tasks, snippets, UI state and the names of its extensions, and uncheck what you want to leave out. The file has the format of VS Code.

**Import a profile** from such a file. See what is in it, choose its parts, or let it replace the profile with the same name. The page of the new profile lists the extensions that are missing, and asks before it looks them up.

**Export…** and **Import Profile…** are on the Profiles page. The two commands that move only some settings are now called **Profiles: Export Single Preferences...** and **Profiles: Import Single Preferences...**.

## 0.616.0

A file that is open in two groups keeps its colors, inlay hints, links, color boxes and folding ranges in both of them, also after an edit. Before, the group without the focus lost them. The same goes for the halves of **Split Editor in Group**.

Each editor of a file folds its own lines, also in another window.

## 0.615.0

Pictures, sounds, videos, PDF files, comparisons of pictures, the settings, keyboard shortcuts, profiles, pages about extensions and tools for developers can go to a window of their own: **Move into New Window**, **Copy into New Window**, or drag the tab out.

These windows can have several tabs and groups, and share them with terminals. Nothing stays behind in the main window.

Quick Open and the Command Palette open in the window that you type in.

These windows come back after a restart.

**View: Open Modal Editor in New Window** takes all editors of the box over the editors along, not only a text file.

The list of tabs (Ctrl+Tab) and other lists without a text field show their rows from the start, without "No matching results" before.

## 0.614.0

Code that you copy brings its colors along, for programs that show formatted text, such as a mail or a document. This works in editors, comparisons, separate windows and notebook cells. `editor.copyWithSyntaxHighlighting` turns it off.

**Copy with Syntax Highlighting** in the Command Palette copies the colors in any case, also of long texts.

On Linux, the text that you select is ready for the middle mouse button in every program, and in an editor that button pastes. `editor.selectionClipboard` turns this off, and **Paste Selection Clipboard** does it without a mouse.

`editor.inlineSuggest.experimental.showOnSuggestConflict` keeps the grey text of an extension while the list of suggestions is open, `always` or only if the list can still get more.

## 0.613.0

Programs in a terminal can show messages with a title and buttons (OSC 99). They come as notifications, and a program hears which button you clicked. Turn them off with `terminal.integrated.enableNotifications`.

The terminal of a task has a sign beside its name: one that turns while the task runs, then a check mark, or a sign for errors, warnings or infos.

**Terminal: Focus Hover** (Ctrl+K Ctrl+I) shows the process and the command line of a terminal without the mouse.

`terminal.integrated.shellIntegration.environmentReporting` lets shells tell variables such as `PATH`, so that suggestions and extensions know them (`shellIntegration.env`).

`terminal.integrated.shellIntegration.timeout` sets how long a command waits for a new shell.

Paste a copied file into a terminal to get its path.

On macOS and Linux, `terminal.integrated.inheritEnv` decides which variables a shell gets.

More for the terminal: `showLinkHover`, `tabs.enableAnimation`, **Developer: Write Data to Terminal**, and an explanation of each suggestion (`terminalSuggestToggleExplainMode`).

## 0.612.0

One edit of an extension is one step for Undo, also when it changes cells, texts and files together. Undo in one of the places takes back all of them, and asks first if other texts change too, as after a refactoring. New cells in several notebooks are one step as well.

Notebooks follow their file. Rename the file of an open notebook, or a folder above it, in Explorer or with an extension. The notebook stays open with its cells, outputs, kernel, unsaved changes and undo steps. Before, it had to be closed first.

Extensions can also delete or replace the file of an open notebook. The tab closes, or shows what the file has now. Notebooks with unsaved changes are safe from this.

An edit that changes cells before texts keeps the order that the extension gave it.

## 0.611.0

**Many more shortcuts of VS Code work.** All default keys were compared with VS Code by a program, for Windows, macOS and Linux. These are the ones that people notice:

**Ctrl+; C** runs the test at the cursor and **Ctrl+; F** the tests of the open file. With Ctrl held for the second key they debug, and with Ctrl+Shift they measure coverage.

**Alt+F10** goes to the next lines with a comment, **Shift+Alt+F10** to the previous ones, and **Ctrl+K Ctrl+Alt+C** adds a comment at the cursor.

**Shift+Alt+0** (⌥⌘0 on macOS) swaps rows and columns of editors, and **Ctrl+K Ctrl+\\** splits up. **Ctrl+9** opens the last tab of a group, no longer the last group.

**Shift+Alt+H** shows the calls of a function on all systems. In the list of calls it changes the direction, and **Shift+Enter** starts from the selected one.

In fields on Windows, **Ctrl+Insert**, **Shift+Insert** and **Shift+Delete** copy, paste and cut. **Ctrl+Shift+Z** repeats on Windows and Linux.

**Ctrl+F4** also closes an empty group on Windows. **Ctrl+Page Up** and **Ctrl+Page Down** go through the cells of a notebook and the debug consoles.

**Keys of views and lists can be changed.** Keyboard Shortcuts lists the keys that Problems, Comments, Search, the explorer, terminals, parameter hints, suggestions and other parts read themselves. In `keybindings.json` you can give such a key to another command, or take it away.

**New commands:** the tests at the cursor and of the open file, the next and the previous lines with a comment or that can have one, **Enable Breadcrumbs**, and the ones for suggestions while typing and for parameter hints.

## 0.610.0

Extensions can show buttons over both sides of a comparison, also for each file in a comparison of several.

**Share** in the File menu and **Copy As** in the Edit menu appear when an extension has something for them.

The lightbulb also leaves the column beside the line numbers when an extension has a picture in that line. It then stands in the text, as it already does for a breakpoint.

## 0.609.0

Debuggers can run your program in the terminal of your system, with `"console": "externalTerminal"`. As with the integrated terminal, you review the program first.

**Open in External Terminal** opens a terminal for each selected folder, and asks for the folder in a workspace with several. With `terminal.external.windowsExec` set to `wt.exe`, it is called **Open in Windows Terminal** and starts in the folder.

## 0.608.0

The menu bar no longer takes the keyboard when the window comes to the front. That happened after a command in a separate window led to the main window, for example Go to Definition: the next letters went to the menus instead of the text.

A scroll command goes the whole way right after the mouse wheel. It could stop early while the wheel was still moving the text.

A link in the terminal stays one while more output comes. When the shell wrote the line under the mouse again, its link did not work until the mouse moved.

## 0.607.0

Lines can wrap at a column: set `editor.wordWrap` to `wordWrapColumn` or `bounded`, and `editor.wordWrapColumn` to the column, 80 without a choice. The scroll bar stays at the edge of the editor, and a click beside the text puts the cursor at the end of the row.

The app knows words of Japanese, Chinese, Thai and other languages without spaces. Name yours in `editor.wordSegmenterLocales`, such as `["ja"]`. Commands that move the cursor by words or delete words then stop at each word.

## 0.606.0

Code has more colors. The window now tells about 40 parts of a text apart instead of 31, and each part has the color that your theme gives it in VS Code: words that control the flow, types and storage words, parameters, built-in functions, keys of an object, the marks around a tag, elements in JSX, selectors and properties in CSS, headings, quotes and lists in Markdown and more.

Event handlers in HTML, such as `onclick`, and what a macro in C and C++ stands for have the colors of code.

`editor.tokenColorCustomizations` with `keywords`, `types`, `functions`, `strings` or `variables` changes all parts that belong to the group.

Names of variables have a color in JavaScript, too.

A star, an underscore or a quote mark in one paragraph of Markdown no longer changes the colors of the paragraphs after it.

Text that a theme gives no color no longer looks like a constant in Clojure, Java, Perl and Pug, and like CSS in Less and SCSS.

A large file or a busy computer no longer leaves a file without any colors. A line that takes too long now stays plain, and the others have their colors.

## 0.605.0

Sticky scroll works in comparisons. The class, function or block around the text stays at the top of the modified side, with line numbers beside it. A click goes there. The settings of `editor.stickyScroll` count, as in other editors.

Drag over the line numbers of the modified side to select lines. A click selects one line. The view scrolls when the mouse leaves it.

## 0.604.0

What you did not save in a notebook is there again after a restart or a crash, with the cells, their order, metadata and outputs, also in a notebook without a file. `files.hotExit` counts for notebooks as for texts. Notebooks whose outputs have more than 10 MB together are too large for this, as in VS Code, and the app tells you before the window closes.

Loading, removing or turning off an extension brings open notebooks back with their unsaved changes. Their cells have to finish first.

**Revert File** works in notebooks. It asks about unsaved changes and leaves the cells alone that are the same in the file.

When another program changed the file of a notebook, saving asks whether to overwrite it. Before, such a notebook could not be saved at all. If the file is gone, saving makes it again.

If the extension for a notebook is missing, its page tells that the unsaved changes are still kept, and **Discard Changes** forgets them.

## 0.603.0

The buttons at the top of a view, of the panel and of a group of editors are one stop for Tab, and so are those in the debug toolbar and for the layout in the title bar. ← and → go from one to the next, Home and End to the first and the last one, and Tab comes back to the button that you used last. The name of the button with the keyboard is below it. Shift+F10 on every one of them that can be hidden opens its menu, and a hidden button is no stop.

The row that the keyboard is on shows its buttons without the mouse, such as **Stage Changes** in Source Control. Press Tab to go to them, and Escape to go back to the list. If a button takes its row away, or the list goes to another row by itself, the list has the keyboard again. This works in Open Editors, Search, Source Control, Testing, Test Results, Problems, Timeline, the lists of Run and Debug, the trees of extensions and the list of terminals.

A screen reader finds each row of buttons as a toolbar with a name, such as "Explorer actions".

## 0.602.0

Extensions that run files, such as those for Python or Go, now have a button beside the tabs. It has the command that you chose last in this folder, and an arrow lists them all. Alt can give it another command, and a right click hides it.

Right-click a line number for breakpoints and for what extensions can do with that line. If nothing in the line is selected, the line gets selected.

Extensions can show buttons over the lower right corner of a text, and in the header of each file in a comparison of several. A right click hides a button in a header.

**Copy As** and **Share** appear in the menus of the editor, its tabs and the Explorer when an extension has something for them.

## 0.601.0

You can edit files in a list of changes. In **View Changes** of the working tree, and in every other list whose modified side is a file on the disk, a click into the modified side puts an editor there, with typing, Undo, suggestions and several cursors. The comparison follows while you type. Stashes, commits and the staged side stay read-only.

Unsaved changes of a list never get lost. After a moment the file also opens as a tab beside the list, as in VS Code, so the list closes without a question. A dot on the tab of the list says that one of its files is not saved. **Save** and **Revert File** in the list act on all of its files.

Unsaved changes in a comparison are there again after a restart, in the comparison. Until now they came back in a tab of the file, and the comparison showed the text on the disk.

## 0.600.0

`extensions.allowed` says which extensions can be installed and run, by publisher, by extension, by version and platform, or only without pre-releases. Installed extensions that aren't allowed stop, and the Extensions view says why.

`extensions.verifySignature` turns the check of signatures off, and `extensions.requestTimeout` says how long Open VSX may take.

With `extensions.autoRestart`, updates that are ready start when you go to another window.

Type `issue ` in Quick Open to report a problem of Code GPUI or of one of your extensions. `extensions.experimental.issueQuickAccess` turns this off.

The page and the menu of a language pack have **Set Display Language** and **Clear Display Language**.

The views that a search in the Extensions view shows have commands that focus them, while they are there.

## 0.599.0

Editors of extensions can be split and copied to other groups, as texts can. All pages show the same document.

The page and the text of a file can stand beside each other. A change in one is in the other at once, and undo and saving are shared.

Before, a file in two groups could not change to an editor of an extension. Now each tab has its own editor.

Extensions that allow one page for a file keep it: opening the file again shows or moves this page.

Editors of extensions open new documents that have no file yet. **Save** asks for the place, and the document stays open.

They also open files of the file system of an extension, and save them there.

## 0.598.0

Extensions can open links with every scheme that the system knows, such as `mailto:`. Web pages still need your permission, unless you trust them.

`env.asExternalUri` makes addresses that bring somebody back to Code GPUI, also for a file of your folder.

Extensions hear when you choose another usual shell.

## 0.597.0

Pages of extensions can show files that only the extension has, for example on a server. Before, they stayed empty.

On Windows, a page reaches the server of its extension also if that server listens on another port than the page expects.

Extensions can turn forms in their pages off or on, apart from scripts.

The page of a view has its state again after the next start.

The picture of a page's tab can be any image on this computer, not only one of the extension.

## 0.596.0

Drag terminals within their list to put them in another order. Several chosen rows go together, and terminals beside each other
  stay together.

Drop a terminal on the left or right half of another one to put it beside it.

Drag terminals from the panel into the editor area, between tabs or to an edge for a group of their own, and drag the tab of a
  terminal back into the panel.

Drop a file on a terminal or on its row to type its path, with quotes where the shell needs them. This works from the Explorer,
  from tabs and from other programs.

On a terminal in the editor area, hold Shift while you drop a file to type its path. Without Shift the file opens.

Hold what you drag over a row for half a second to see its terminal.

## 0.595.0

A mistake in the settings of a folder or workspace no longer turns off your own settings. Only the file with the mistake is ignored, and the message names it.

## 0.594.0

Point at an inlay hint to read more about it. Hold Ctrl (Cmd on macOS) and click a part of one to go to its definition or to start its command, and right-click it for more.

Double-click a hint to insert it into the file, if its extension allows that.

Hints for types and for parameters have their own colors from the theme.

`editor.inlayHints.fontSize` and `editor.inlayHints.fontFamily` change the letters of hints. With `onUnlessPressed` and `offUnlessPressed`, `editor.inlayHints.enabled` hides or shows hints while you hold Ctrl+Alt.

## 0.593.0

Extensions can mark words and lines in comparisons (in the right side) and in the cells of notebooks, with the same looks as in files. In a comparison their marks stay when the file changes.

## 0.592.0

Point at something that an extension has marked to read what it says about it. The card can have headings, links, icons and pictures, and links can start commands of the extension.

The texts and pictures of extensions next to your words have hovers too.

The hover card has the order of VS Code: problems first, then colors, languages, and what extensions say about their marks.

## 0.591.0

While an extension looks for a definition, references or the like, **Esc** stops it. `editor.cancelOperation` does the same, with `cancellableOperation` in `when`.

Select a result and press **Ctrl+Shift+Backspace** (macOS: **⇧⌘Backspace**) to remove all results of its file. They come back when you search again.

The arrow beside a discussion opens it and goes to the field for your answer.

`createCursor`, `lastCursorWordSelect` and `columnSelect` put cursors where an extension says. `search.action.getSearchResults` gives the results of the Search view as text. `focusNextRenameSuggestion` and `focusPreviousRenameSuggestion` choose a name while you rename.

## 0.590.0

A program that goes on right after you changed a breakpoint knows about the change. Before, it could still stop at a breakpoint that you had just removed, or run past a new one.

A program can start as soon as the window is open, also while the extensions still register their debuggers. Tasks that still run end before their extension host does, so their folder is free again.

## 0.589.0

The text editor opens files up to 50 MB; before, it was 16 MB. A file with more than 300,000 lines or 20 million characters opens without colors, folding, Sticky Scroll, code lenses, marks for the word at the cursor and wrapped lines, as in VS Code. A message says so. **Forcefully Enable Features** turns them on again with `editor.largeFileOptimizations`, for all files or for one language.

Typing and scrolling in files with several hundred thousand lines takes about a quarter less time.

Files up to 50 MB are searched, not only those up to 16 MB. A search editor holds results up to 50 MB.

## 0.588.0

Extensions see all terminals of the window, also those that you open yourself, with their name, shell, size and folder.

Extensions hear which commands you run in PowerShell, Bash, Zsh and Fish, where, what they print and their exit code. They can run commands in your shell and wait for their end.

Extensions know the selected text of a terminal and whether somebody typed into it.

A terminal of an extension can have its own picture or icon and color, stand beside another one, start hidden, or have a size of its own.

Extensions can start as soon as you open a terminal, or only for some shells.

The variables that extensions add to shells are there in the first terminal of the next start.

Extensions can find any number of links in a line, also in very long lines.

Keys that a shell knows go to the shell again when an extension has them, too.

## 0.587.0

Turn on `workbench.editor.newTabButton` for a **+** button after the last tab. It offers an untitled text file, a Markdown document and a page of the browser. What you picked last comes first.

`code-gpui notes.txt` opens the file in a window that is already open: the one whose folder has the file, or the one you used last. The same goes for `--goto` and `--diff`. `--new-window` still opens a window of its own.

`window.openFilesInNewWindow` decides whether files from dialogs, **Open Recent…** and the command line get a new window.

Extensions and shortcuts can replace all folders of a window (`setRootFolder`), remove one (`removeRootFolder`), and take an entry off the list of recent folders (`vscode.removeFromRecentlyOpened`).

More commands of VS Code work for shortcuts and extensions: `addRootFolder`, `workbench.action.files.openFolderViaWorkspace`, `workbench.action.showEditorsInGroup`, `openEditors.closeAll` and `openEditors.newUntitledFile`.

A new file from a double click on the empty part of the tab bar now follows `files.encoding`.

## 0.586.0

`@contribute:themes` in the Extensions view finds installed and built-in extensions that add themes. It works for commands, settings, languages, views and everything else that the page of an extension lists.

**Installed** has the order of VS Code: deprecated extensions first, then those with an update, those that wait for a restart, those that run, and those that are off.

The number at the Extensions icon counts updates and restarts that need you, and its tooltip says how many of each. Extensions that are off, and updates that come by themselves later, don't count.

A screen reader hears how many extensions each section has after a search.

Click the time of an extension host profile in the status bar to stop it. The page with the results opens, also if you closed it.

## 0.585.0

Conditions of extensions know the window: shortcuts and menu entries of extensions can ask for everything that conditions know in Code GPUI, for example `suggestWidgetVisible`, `inSnippetMode`, `findWidgetVisible`, `inQuickOpen`, `editorHasRenameProvider`, `groupEditorsCount`, `currentProfile` or `testing.isRunning`. Before, these names had no value, so a shortcut worked at the wrong time or never.

Conditions of your shortcuts are those of VS Code: `when` in `keybindings.json` also takes settings (`config.editor.wordWrap == 'off'`), names that extensions set, `=~`, `in`, `not in` and comparisons of numbers.

Extensions can take keys away: an entry in `contributes.keybindings` with a minus before the command removes the key from a default shortcut or from another extension. It never changes your own shortcuts.

A second command for buttons: hold Alt (⌥ on macOS) or Shift and click a button of an extension above an editor, in a view, in a row or in Source Control. The tooltip names both commands. The built-in Git and Markdown use it.

Shortcuts of extensions in lists: they work while suggestions, parameter hints or a quick pick are open if their condition asks for that. When several extensions use the same keys, the one that VS Code would choose runs.

Your own shortcuts in menus: buttons and menu entries of extensions show the keys from your `keybindings.json`. Before, they only showed those that an extension brings, also if you had taken them away.

## 0.584.0

Discussions of extensions can be in windows over the text instead of between the lines, with `comments.thread.experimental.style`. Drag them by the title and resize them at the edges.

Programs for the console of Windows, such as PowerShell, can see every key with all that is held, for example Shift+Enter. Turn on `terminal.integrated.enableWin32InputMode`.

**Developer: Start TextMate Syntax Grammar Logging** writes down which patterns of a grammar were tried for each line, and where they matched.

The Command Palette can list commands that many people need, with `workbench.commandPalette.experimental.suggestCommands`. In every list, Ctrl+Space shows the whole text of a long row, or what an extension says about it.

The keys for the fields of a snippet are commands now, so you can change them. A shortcut can switch Output to a certain channel.

On macOS, full screen can stay in the same space (`window.nativeFullScreen`), the first click can only bring a window to the front (`window.clickThroughInactive`), and the find box can share its text with other apps (`editor.find.globalFindClipboard`).

The Settings editor has the category **Issue Reporter** under Features, as in VS Code.

On Linux, scrolling can go on for a moment after the trackpad (`editor.inertialScroll`).

Files that `.gitignore` names can stay hidden from extensions that look for files by name (`search.experimental.useIgnoreFilesInFindFiles`).

## 0.583.0

A right click on the icon of the app in the taskbar or in the Start menu shows **New Window** and up to seven recent folders and workspaces. A folder that you remove there also leaves the recent list.

On macOS the icon in the Dock has **New Window** and the recent folders.

## 0.582.0

The setup program for Windows can put the command `code-gpui` on PATH, add "Open with Code GPUI" to the menus of files, folders and drives in Explorer, and offer the app in "Open with" for about 140 file types. It never changes what opens a file now, and the uninstaller removes all of it.

Browsers and other programs can open links that start with `code-gpui:`, on Windows and macOS.

Finder lists Code GPUI under **Open With** for files and folders.

A drive that Explorer hands over opens (its path arrives with a quote at the end).

## 0.581.0

Links such as `code-gpui://file/C:/work/app.js:12:5` open a file on a line, or a folder. Code GPUI shows the path and asks before it looks at the file. The link goes to the window that has the folder of the file.

Links to an extension, such as `code-gpui://publisher.name/path`, now work from other programs too. If the app isn't running yet, they start it. The question and the list of the extensions that may always open their links stay as they were.

`code-gpui://settings/editor.fontSize` shows a setting, and `code-gpui:extension/publisher.name` the page of an extension. Neither asks, because they change nothing.

`code-gpui --open-url -- LINK` hands over a link.

A link that an extension makes with `env.asExternalUri` comes back to the window that made it.

If a link names an extension that isn't installed, a message offers to show it.

## 0.580.0

**You can edit a comparison that hides unchanged lines.** With `diffEditor.hideUnchangedRegions.enabled` the modified side is the same editor as without it: typing, Undo, suggestions, several cursors and Find work there. Before, this setting made both sides read-only.

**Hidden lines are hidden on both sides, also while you type.** The bars in their place work as before: a click or a drag on an edge shows more lines, a double-click shows all of them. Lines that you change come into sight and stay there.

**The cursor never disappears.** Arrow keys go over the hidden lines, as in VS Code. **Go to Line**, **Ctrl+Home**, **F3** and Undo show the hidden lines that they lead to.

**A new comparison of the same file keeps what you have opened.** Only lines that were hidden before are hidden again after you type, save or stage.

## 0.579.0

**The Ports view.** The panel has a tab **Ports** with a row for every forwarded port: its name, its local address, and who asked for it. Forward another one from the last row. The buttons of a row name it, stop it, copy its address, open it in your browser or show it in an editor. Right-click a row to change its local port, or to use `https` for its links. F2 names the chosen port, Delete stops it and Ctrl+C copies its address.

**Ports: Open Port in Browser** asks which port to open. **Ports: Forward a Port...** opens the view behind its question.

**Problems on files.** Files with errors or warnings have their color and number in Explorer, in Open Editors, on tabs and in search results. The folders around them have the color and a dot. Turn it off with `problems.decorations.enabled`.

Extensions can use the commands of the Ports view (`remote.tunnel.label`, `open`, `openPreview`, `changeLocalPort`, `closeInline`, `copyAddressInline`, `forwardInline`, `setProtocolHttp` and `setProtocolHttps`) for a port that they name.

**Repair:** the lightbulb no longer covers the breakpoint on its own line. It avoided the breakpoint of the line above instead.

## 0.578.0

**New Terminal Window** (Ctrl+Shift+Alt+`) opens a window with nothing but a new terminal. **Move Terminal into New Window** does
  it for one that you have, with everything that runs in it.

Drag the tab of a terminal out of the window for a window of its own, and from there into any other window.

A window with terminals can have several tabs and editor groups. Tabs, splits, sizes, focus and the list of Ctrl+Tab work as in
  the main window.

Closing such a window stops its idle shells. A terminal in which a program runs goes to the main window.

These windows come back after a reload and a restart, with their groups and with the text of their terminals.

## 0.577.0

**One key can run several commands.** Use `runCommands` in `keybindings.json` with a list of commands and their arguments. Each one starts when the one before it is done, also for commands of extensions. If one fails, the rest doesn't run and a message says why. Extensions can run `runCommands` too.

**All fields with a history have the same keys.** Up and Down bring back earlier texts in the search of files, editors and notebooks, in the debug console, and now also in the filters of Problems, Output, Comments, Testing and the debug console. Alt+Up and Alt+Down do the same. The commands are `history.showPrevious` and `history.showNext`, for keys of your own.

Ctrl+Down goes from the filter of a view to its list, and Ctrl+Up back (⌘ on macOS).

With `keyboard.mapAltGrToCtrlAlt`, AltGr runs shortcuts with Ctrl+Alt on Windows. A key without a shortcut still types its character.

`keybindings.json` offers the commands in `runCommands`, and explains a list in `command`.

## 0.576.0

**About 40 more settings are on the Settings page**, which you had to write into `settings.json` before. Among them are `files.associations`, `http.proxy`, `editor.folding`, `editor.occurrencesHighlight` and `workbench.editor.customLabels.patterns`.

Lists and objects such as `files.associations`, `http.noProxy`, `workbench.editor.autoLockGroups` and `workbench.externalUriOpeners` open as a table. Each choice says what it does.

`files.defaultLanguage` gives new files a language, also `${activeEditorLanguage}`, the one of the editor in front. Files that extensions create follow it too.

Extensions now get the defaults of these settings when they ask for them.

## 0.575.0

**Suggested changes elsewhere in the file.** An extension can suggest a change in another place, for example the other uses of a name that you just changed. **Tab** goes there, **Tab** again accepts it, and the next one comes by itself. **Esc** rejects it. A sign at the left edge tells where the change is, also when that is outside of the screen. Old words have a color, and the new text is in the line, below it or beside it.

**Toggle Inline Suggestions Show Collapsed** shows only the sign until you go to the change. `editor.inlineSuggest.edits.renderSideBySide` and `allowCodeShifting` choose where the new text goes.

**Suggested text has the colors of its language.** `editor.inlineSuggest.syntaxHighlightingEnabled` turns this off.

If an extension offers to rename the symbol instead, **Shift+Tab** does this in all files.

## 0.574.0

Tooltips of trees, of the status bar and of lists can have links, commands, icons and other Markdown. You can go into them with the mouse.

Boxes in trees follow each other: the rows inside, and the row around them. The extension hears of all changes at once.

Trees ask their extension only for rows that are new or changed. A hidden tree is asked when you open it again.

The text above a tree can have links, icons and buttons.

Extensions can bring a row into view with the rows inside of it, up to three levels, and rows show the path of their file beside the name.

A line moves at the top of a view or of Source Control while its extension works, and its icon shows a clock.

Extensions can have entries in the status bar before they run. Entries have icons between their words.

An error of an extension that can't fill its view is a message.

## 0.573.0

Turn `notebook.undoRedoPerCell` off to have one list of steps for a whole notebook. **Undo** then takes back the last change, in any cell. It is on by default, so that each cell has its own steps.

**Undo** also takes back the metadata of a whole notebook that you brought back in a comparison.

## 0.572.0

With `notebook.multiCursor.enabled`, **Ctrl+D** in a notebook goes on in the next cells, and **Ctrl+Shift+L** selects the word in all cells. What you type, delete or paste then changes all of them.

**Ctrl+Shift+L** in the find box of a notebook selects everything that was found in the source of its cells.

**Undo** takes back the edits in all these cells at once.

## 0.571.0

**Ctrl+A** in the outputs of a cell selects all of them, and **Ctrl+C** copies their texts together.

If the kernel tells where a cell failed, the place is underlined and the error is in **Problems**, until the cell runs again, changes or loses its outputs. **Ctrl+.** on the selected cell, or **Notebook: Show Cell Failure Actions**, goes there and shows the fixes that extensions have. `notebook.cellFailureDiagnostics` turns this off.

Outputs with nothing to see take no place, except for the first one of a cell. **Show Empty Outputs** in the menu of an output shows them.

**Open in Output Preview** shows an output in a tab of its own beside the notebook. As in VS Code, it is only there with `"notebook.output.openInPreviewEditor.enabled": true` in `settings.json`.

`notebook.backup.sizeLimit` limits how much of the outputs of interactive windows and REPLs is kept for the next start.

## 0.570.0

Extensions that say that they support Restricted Mode run in folders that you don't trust. All others stay off until you trust the folder, and so do extensions that need one of those and extensions that come with the folder itself.

The Extensions view shows how many extensions are off in Restricted Mode, with a link that lists them. The card and the page of an extension say why it is off, or what it can't do there.

The user setting `extensions.supportUntrustedWorkspaces` decides for one extension, or for one version of it, whether it runs in Restricted Mode.

Extensions see in `workspace.isTrusted` whether you trust the folder, hear from `onDidGrantWorkspaceTrust` when you do, and can ask you for it with `requestWorkspaceTrust`.

JSON, CSS, HTML and Markdown support, Emmet, the snippets of languages and your own snippets work in Restricted Mode, and languages that the window doesn't color itself have colors there.

Tasks, tests, debugging, terminals, notebooks, browser tabs and forwarded ports of extensions stay closed in Restricted Mode, and a message says so when an extension asks for one.

You can turn an extension off or on and uninstall it in Restricted Mode. Installing and updating still waits for trust.

## 0.569.0

Extensions can now give words and lines all looks of VS Code: colors, bold and italic letters, lines below and through them, boxes with round corners, dashed frames, more room between letters, and faded text.

Texts and pictures of extensions next to your words have their own colors, borders, fonts, margins and sizes, and each one can differ.

Extensions can put their own pictures beside the line numbers, SVG files too, and choose their size. If a line has a breakpoint as well, the pictures get a column of their own.

What extensions draw follows your text while you type, and also after Undo. An extension decides whether typing at the edge of a word belongs to it.

The marks of extensions in the overview ruler have the part of its width that the extension wants.

Dark, light and high contrast themes each get the colors that an extension has for them.

The words **Original** and **Modified** above a narrow comparison no longer lie on top of each other.

## 0.568.0

A message of an extension now answers when somebody closes it, as in VS Code. Until now, the extension went on at once.

Lists of extensions show icons, pictures and the icons of files, also between the words, and keep their buttons in the title, in the field or behind it. Prompts have links.

Lists tell their extension about active and chosen rows as often and in the same order as VS Code. Several rows can be active, and an extension can check, activate or replace rows while the list is open.

Typing in these lists finds the same rows as VS Code, in its order: the text itself, `*` for anything, or the first letters of words.

A list whose rows come later opens at once and shows a moving line.

Text fields show errors, warnings and hints of an extension. Only an error keeps them open, and the first text is checked before Enter.

On Windows, dialogs for files have the title and all kinds of files that an extension asks for, and open files in the right folder.

Extensions can ask for files of their own file systems, for example on a server. A list in the window shows the folders.

## 0.567.0

**The Settings page works without a mouse.** Down or Enter goes from the search to the list, Left to the categories, Enter to the value, and Escape back one step at a time. The keys are those of VS Code and belong to commands, so you can change them.

Type `@` in the search, or press Ctrl+Space, to choose a filter from a list: features, tags, languages and extensions. New are `@feature:`, `@stable`, `@tag:requireTrustedWorkspace`, `@tag:usesOnlineServices`, `@tag:workspaceTrust`, `@tag:preview`, `@tag:experimental`, and `@id:` with a star at the end.

Earlier searches come back with Up, and all windows share them.

Every setting has a menu behind its gear, on a right click and with Shift+F9: reset it, copy its ID, copy it as JSON, or apply it to all profiles.

**Open JSON** goes to the setting that you searched for.

**File > Preferences > Online Services Settings** shows the settings that make the window ask a server.

## 0.566.0

Code GPUI can use the title bar of your system. Set `window.titleBarStyle` to `native` and start the app again. The bar with the menus and the command box then stands below it.

**Hide Custom Title Bar**, **Show Custom Title Bar** and **View > Appearance > Custom Title Bar** hide that second bar and bring it back. While it is hidden, one button at the top of the activity bar has all menus.

On Windows and Linux, the app now draws the menus of a right click itself, in the colors of the theme and with the shortcuts beside the commands. `window.menuStyle` chooses between them and those of the system.

With `window.dialogStyle` set to `custom`, questions look like the rest of the app too.

`window.controlsStyle` removes the buttons to minimize, enlarge and close a window, or draws them without the layouts of Windows 11.

A long menu has a scroll bar, and a submenu opens to the left if there is no room to the right. Both also count for the menu bar.

Extensions can add names to `window.title` with the command `registerWindowTitleVariable`.


On Windows, the keyboard stays in the text when the app brings one of its windows to the front. Before, it could end up on **File** in the menu bar.

## 0.565.0

Right-click a button in the header of a view, above the editors, in the debug toolbar or among the layout buttons of the title bar to hide it. The same menu lists all buttons of that place and brings them back.

Hidden buttons stay within reach at the top of the **…** menu beside the others.

**View: Reset All Menus** shows every button again, and **Reset Menu** those of one place. The choice belongs to your profile, so all its windows follow at once.

**Configure Keybinding** in that menu shows the shortcuts of the command behind the button.

The Menu key and Shift+F10 open the menu of the button that has the keyboard.

The buttons of extensions can be hidden too.

## 0.564.0

**A faster start.** The first picture of the window comes about 80 ms sooner on Windows, because the app no longer looks for fonts that don't exist. Extensions run after about two thirds of the time: Node.js keeps the compiled code of the extension host and of extensions, and the network client only loads when an extension sends something.

**Typing in long files.** A letter in a file with 200,000 lines takes 11 ms instead of 46. Extensions hear only what has changed, not the whole text for each letter.

**Folders with many files.** The window no longer waits while Explorer reads folders that another program has changed.

## 0.563.0

`code-gpui -` shows what comes in on standard input in an editor, also while more of it comes. In a Windows console, text in its code page becomes UTF-8.

`--add` and `--remove` change the folders of the window that you used last, and `--reuse-window` also takes a folder, or a file that no window has the folder of.

A file that doesn't exist opens as a new editor with its name. The first save makes the file.

For a start that is different from the usual one, there are `--user-data-dir`, `--extensions-dir`, `--transient`, `--locale`, `--disable-extension`, `--disable-workspace-trust`, `--skip-welcome` and `--skip-add-to-recently-opened`. `--file-uri` and `--folder-uri` open addresses.

`--status` prints the version, the processes and the folders of the running app. `--log` sets the level of all logs or of one extension, `--verbose` prints the log in the terminal, and `--inspect-extensions` and `--inspect-brk-extensions` let a debugger connect to the extensions. `--locate-shell-integration-path` prints the script for a shell.

Options work as in VS Code. Values can stand after an equals sign, letters can stand together, an unknown option is a warning, and `--help` shows groups. `--diff` and `--merge` take a folder too, and `--diff` takes the `/dev/null` of Git.

The `code-gpui` command that the app installs in PATH shows its texts in the terminal and waits, also when the app was started from the Start menu.

## 0.562.0

The gear above a notebook has a menu for its look: line numbers, breadcrumbs, and the side of the buttons of a cell. **Customize Notebook Layout** opens the settings that change how notebooks look.

`notebook.setProfile` changes the look of notebooks at once, to `default`, `jupyter` or `colab`. Use it in a keyboard shortcut with `"args": { "profile": "jupyter" }`.

`notebook.globalToolbarShowLabel` decides whether the buttons above a notebook have names beside their icons: `always`, `never`, or with `dynamic` as many as there is room for.

With `notebook.experimental.insertToolbarAlignment` at `left`, the button for a new cell between two cells is at the left.

**Notebook: Reset Notebook Webview** starts the web pages among the outputs again.

With `notebook.experimental.openGettingStarted`, a walkthrough shows the three layouts. **Notebook: Select between Notebook Layouts** opens it again.

## 0.561.0

**Undo after closing works in notebooks too**: close a notebook and open it again, and every cell still knows its undo steps, as long as its text did not change on disk. Steps that add, move or delete cells are forgotten, as in VS Code. Set `files.restoreUndoStack` to `false` to forget all of them.

A very large file that you close no longer makes the app forget the undo steps of all other closed files.

## 0.560.0

**Walkthroughs and the welcome page for a screen reader.** A walkthrough is a list of steps with their state, such as "Choose your colors: not completed", and its links, boxes and pictures have names. The text of the open step can be read line by line in the Accessible View, with Alt+F2. Closing it chooses the step that you read last. When a step is done, a screen reader says so. `accessibility.verbosity.walkthrough` turns off the hint about this.

The cards, links and recent folders of the welcome page can be reached with Tab.

The editor playground, comparisons of notebooks, the bar that shows a page as another device, the list of ways to paste, the memory and the instructions of the debugger, running extensions, the Process Explorer and the lines at the top of a file or a notebook have names for a screen reader.

Suggestions of the debug console and of the address bar of a browser tab are said while you go through them.

The names and more texts of these pages follow the display language.

## 0.559.0

**Fold any lines.** Select some lines and press **Ctrl+K Ctrl+,** (macOS: **⌘K ⌘,**), and they fold into the first one. Such a part wins over the parts of the language that it overlaps. It moves with the text, and it is still there when you open the file again. **Ctrl+K Ctrl+.** (macOS: **⌘K ⌘.**) removes the one at the cursor, or all of them.

**From fold to fold.** **Go to Parent Fold**, **Go to Next Folding Range** and **Go to Previous Folding Range** move the cursor.

`editor.defaultFoldingRangeProvider` names the extension that says what can be folded, also for one language.

## 0.558.0

**Extensions can change all files, as in VS Code**: a `WorkspaceEdit` now creates, moves, replaces and deletes whole folders, files outside of the workspace and files in file systems of extensions, together with edits of texts and notebooks. The order, the events and the errors are those of VS Code. Editors go along with a moved file and keep unsaved text and undo steps.

**Change of behavior, fewer questions**: an edit of an extension that deletes or replaces files no longer asks if they go to the Recycle Bin or the Trash. You can undo it in the Explorer. Code GPUI still asks before anything gets lost: for files with unsaved changes, for a deletion without the Recycle Bin, for files in file systems of extensions, and if the extension wants a question. In Restricted Mode nothing changes.

**`workspace.fs` copies, moves and deletes folders** and works everywhere on the disk, for example from the folder of the extension. What it replaces, and what it deletes with `useTrash`, goes to the Recycle Bin or the Trash.

**Files in file systems of extensions** open in the encoding that the extension asks for, run code actions, formatting and `onWillSaveTextDocument` when you save, and follow the extension's own spelling of names.

**A new text with a path**, such as `untitled:/folder/a.txt`, is saved there without a question if nothing has this name.

**More like VS Code**: several content providers for one scheme are asked in turn, positions outside of a text move to its nearest end, `findFiles` searches folders outside of the workspace, and the command **Save** writes a file of an extension even without changes.

**The tests that VS Code has for its extension API** run in Code GPUI with `node scripts/api-tests.mjs`. 245 pass, 58 fail, and a list says why.

## 0.557.0

**Old versions follow a file that another program renames or moves**, such as Git, a terminal or a file manager. Its entries in the Timeline and in Local History go with it, as long as it is certain which file it is now: the same file for the system, or the only new file with exactly the text of the last entry. If two files could be the one, the entries stay where they are.

**Restore a deleted file with its folder**: if the folder is gone too, it is made again. Before, this was an error. **Local History: Find Entry to Restore…** lists deleted files, also after a restart.

The Timeline says "Loading…" while it reads the entries of a file. It said for a moment that there were none.

## 0.556.0

**A small editor for breakpoints.** **Debug: Edit Breakpoint** and the menus of a breakpoint now open it below its line. The list beside the input switches between expression, hit count, log message and **Wait for breakpoint**, and each kind keeps what you typed. Enter keeps the breakpoint, Escape leaves it as it was, and Shift+Enter starts a new line. If the debugger can stop in more than one way, another list has them.

**Run and Debug helps you start.** Without a launch configuration, the view **Run** at the top has the button **Run and Debug**, links to open a file or to create a `launch.json` file, and the buttons of extensions. Hide it with a right-click on a title.

**Call Stack** with more than one thread: click the arrow of a thread, or press Left and Right, to hide and show its frames. **Collapse All** in the title hides them.

`callStack.collapse`, `loadedScripts.collapse`, `breakpointWidget.action.acceptInput`, `closeBreakpointWidget` and `workbench.debug.viewlet.action.toggleBreakpoint` can have shortcuts of their own. `inBreakpointWidget` and `breakpointWidgetVisible` tell where a shortcut works.

Extensions can open a frame of a failed test in its file with `callStackWidget.goToFile`.

## 0.555.0

**Workspaces: Manage Workspace Trust** opens a page that shows what works in this window and what doesn't, with buttons to trust the folder, the folder around it, or not. Ctrl+Enter does the same.

The page lists all folders and workspace files that you trust. Everything in a trusted folder is trusted too, so one entry is enough for all your projects.

**Manage** in the bar of Restricted Mode and **Restricted Mode** in the status bar open this page. Other windows with the folder follow a change at once.

A trusted window asks before it opens files from folders that you don't trust, and can open them in a new window in Restricted Mode instead. `security.workspace.trust.untrustedFiles` answers once and for all.

On Windows, a question comes before something opens from another computer, such as `\\server\share`. `security.allowedUNCHosts` lists the computers that need none, and `security.restrictUNCAccess` turns the question off.

`security.workspace.trust.enabled` turns Restricted Mode off. Every folder is trusted then, and a warning says so.

## 0.554.0

`code-gpui` lists, installs, updates, removes and locates extensions without a window: `--list-extensions` with `--show-versions` and `--category`, `--install-extension` with an ID, `ID@version`, `ID@prerelease` or a `.vsix` file, `--pre-release`, `--force`, `--uninstall-extension`, `--update-extensions` and `--locate-extension`. The messages and the exit codes are those of VS Code.

These commands work with the extensions for all profiles, with `--profile NAME` on those of a profile, and with a folder on those of that folder.

An open window says so when a command or another window changed the extensions of its folder. Before, only profiles with their own extensions did.

An extension that needs one that is part of Code GPUI, such as `vscode.git-base`, no longer downloads a second copy of it.

Updating an extension that had arrived with those for all profiles no longer fails with "does not match its installation receipt".

An extension for all profiles keeps your choice of pre-releases or of one version in every folder.

## 0.553.0

**Take Screenshot** adds a picture of the window to an issue report, now or in five seconds. While the report is open, **Ctrl+Shift+S** does the same from any other tab. Copy or save each picture to put it on the page. This works on Windows and macOS.

`issueReporter.wizard.layout` has a `simple` form. It starts with a screenshot of the window, asks only for a description and makes the title from its first sentence.

`issueReporter.additionalRepositories` lists more repositories that can get a report about Code GPUI. You choose one in the form.

`issueReporter.wizard.fullWorkspaceScan` stops the count of your files at 20,000 when you turn it off.

## 0.552.0

Comparisons show where code has moved: an arrow leads from its old place to the new one, and a frame marks the block with the cursor. Turn it on with **Toggle Show Moved Code Blocks** or `diffEditor.experimental.showMoves`.

Choose **Compare** in the label of a moved block to see only what has changed inside it. **Escape** or **Exit Compare Move** goes back to all changes.

**Next Change**, **Previous Change** and the Accessible Diff Viewer stay in the moved block while you compare it.

## 0.551.0

**Every action on the Keyboard Shortcuts page is a command**, with the names, keys and conditions of VS Code. Give them other keys, take a key away, or run them from an extension.

Change the condition of a shortcut in its row with Ctrl+K Ctrl+E, or ⌘K ⌘E on macOS. The names that a condition can use are offered while you write. Ctrl+K Ctrl+A records one more key for a command.

Search for keys that you press with Alt+K, or ⌥⌘K. **Sort by Precedence** with Alt+P, or ⌥⌘P, shows which of several shortcuts with the same keys runs.

A right click on a shortcut, or Shift+F10, shows a menu: copy the shortcut, its command or its title, change or reset it, and show others with the same keys. The **…** button of the page shows the shortcuts of the system, of extensions, or your own.

The search understands `@command:`, `@keybinding:`, `@source:`, `@ext:` and `+when:`. Earlier searches come back with Up. The palette has **Preferences: Clear Keyboard Shortcuts Search History**.

`workbench.action.openGlobalKeybindings` takes a text to search for.

Fixed: recorded shortcuts were written as `ctrl+alt+shift+f8`. Now it is `ctrl+shift+alt+f8`, as VS Code does it.

## 0.550.0

On macOS, **Terminal: Copy Selection as HTML** and **Copy Output as HTML** keep the colors, and programs that can't show them get the plain text. Before, both copied the source of the page.

## 0.549.0

The pictures in the README show the present look of the app, with the new icon in the title bar.

`node scripts/docs-pictures.mjs` makes them again after the look has changed.

## 0.548.0

**Undo takes back files too**: if a refactoring or an extension creates, renames or deletes files along with its edits, **Undo in … Files** takes back all of it. New files go, renamed ones get their old names, and deleted ones return with their contents. Redo does it again.

If a name is taken by now, or a new file has other contents, a message says so and only the text in front of you goes back.

**Cells, texts of extensions and files in windows of their own** are part of the step as well. A new name for a symbol in a notebook and in files is one step.

**Undo in Explorer** also takes back what extensions changed along with a file, such as the imports of a renamed module. **Ctrl+Z** in such a text asks whether to take back both.

Files that an edit deletes are deleted permanently if `files.enableTrash` is off, like in Explorer.

## 0.547.0

On Windows, pages of extensions can no longer use the camera, the microphone, the location or devices, as in VS Code. Before, a question of WebView2 appeared.

Code GPUI compiles for Linux again. Commands, menus and settings for browser tabs are not offered there, and links open in your browser.

On macOS and Linux, extensions, Git, tasks and terminals get the variables that your shell sets, such as a longer `PATH`, also if you start Code GPUI from the desktop. The new setting `application.shellEnvironmentResolutionTimeout` limits how long extensions wait for the shell.

On macOS, the menu of the app has **Hide Code GPUI**, **Hide Others**, **Show All** and **Services**, and there is a **Window** menu.

On macOS, the terminal profiles for Bash, Zsh and Fish start a login shell, as in VS Code.

On macOS, Code GPUI no longer takes the placeholder of the system for Git if the developer tools are not installed.

On Linux, **Move to Trash** works. It needs `gio`, which comes with GLib.

On macOS and Linux, new files get the usual permissions, so other people of the computer can read them if your settings allow it.

Tooltips name the keys of your system. Some had those of macOS on Windows, and the other way round.

## 0.546.0

What waits for a file, a question or an extension now goes on in the window where it began.

## 0.545.0

**Code GPUI: Check for Updates…** looks for a new version among the releases on GitHub. The app goes online for this only when you ask it to, or when you set `update.mode` to `start` or `default`.

A new version shows an **Update** button in the title bar and a number on the gear. Rest the mouse on the button to see both versions, how far the download is, and what went wrong.

An app that the setup program installed on Windows downloads the new version, and **Restart to Update** installs it and opens your windows again. On macOS the app downloads the disk image and opens it. A build of your own opens the page of the release.

Each download is compared with the checksum of its release, to find files that are damaged. Older versions, drafts and pre-releases are never offered, and nothing is installed without your click, also when an extension asks for it.

If GitHub shows no public release, the check says so and offers to open the page of the releases. A check that starts by itself stays quiet then.

On a metered connection the app looks for new versions and downloads them only when you click.

**Code GPUI: Show Release Notes** opens the changes of your version and of the ones before it, also without a connection. The page opens by itself after an update, unless you turn that off.

An installed version that is more than two months old says so, at most once a month.

## 0.544.0

Rest the mouse on a commit in the graph to see its card: who made it and when, the whole message, how many files and lines it changed, and all of its branches and tags. You can move the mouse into the card, click links in the message, open the commit or copy its ID.

The card names other authors from `Co-authored-by:` lines. A click on a name starts a mail.

Commits in the Timeline have the same card, and so does the commit of the current line in the status bar.

Extensions that use Git can add a picture of the author, links in the message, and commands to the card.

## 0.543.0

The modified side of a comparison is an **editor** now, if it is a text file on your computer. Type there with suggestions, quick fixes, **Rename Symbol**, Find and all other commands of a file.

The comparison follows while you type, and the lines stay beside those of the original, also with wrapped lines and in one column.

It is the same text as in the tab of the file, with the same Undo. Ctrl+S saves it, and closing the comparison asks about unsaved changes if the file is open nowhere else.

In a comparison with Git, the buttons to stage or revert come back after you save. **Git: Stage Selected Ranges** and **Git: Revert Selected Ranges** work with the lines that you select there, and the index beside them follows.

Alt+F5 and Shift+Alt+F5 move the cursor to the next or previous change.

Inlay hints, highlights of the same name, bracket colors and color boxes appear in that side, too. **View: Toggle Locked Scrolling Across Editors** moves it together with other editors.

## 0.542.0

Three dots mark the edges beside the side bars and the panel, where you can drag. They fade away while the mouse rests. `workbench.sash.autoHideGrippers` and `workbench.sash.autoHideGrippersDelay` change that.

`workbench.fontAliasing` gives letters grey edges instead of thin colored ones on Windows and Linux, always or only on sharp displays.

`window.systemColorTheme` makes menus of Windows and macOS light or dark, or lets them follow the color theme. Without the setting they look like the rest of the system.

Themes now also color matches and replacements in Search, results in Testing, the state and buttons of debuggers, removed text in comparisons, times and stop buttons in notebooks, errors in tasks, resolved comments, and deleted files in the graph.

## 0.541.0

**A list of its own for fixes and refactorings.** Quick Fix, Refactor and the lightbulb open a list at the cursor. Actions are in groups with a title, such as **Quick Fix**, **Extract** and **Source Action**. Click a title, or press Left and Right, to close and open a group. Type a few letters to filter the list.

While an action is selected, the text that it is about is marked. An action with a shortcut of its own shows it on the right. The line below has links to pages of extensions about their actions, and **Show Disabled** adds the ones that can't run here. Rest the mouse on one of them to read why.

`editor.codeActionWidget.showHeaders` turns the groups off, and `editor.codeActionWidget.includeNearbyQuickFixes` leaves out fixes for a problem elsewhere on the line.

The commands of the list, such as `selectNextCodeAction` and `toggleSectionCodeAction`, can have shortcuts of their own. `codeActionMenuVisible` and `codeActionMenuFilterFocused` tell where a shortcut works.

## 0.540.0

**Show Unchanged Cells** and **Hide Unchanged Cells** in the toolbar of a comparison of notebooks open and close all hidden cells at once.

**Go To Cell** at the heading of a compared cell opens the notebook with this cell selected.

`notebook.diff.overviewRuler` shows a ruler beside the compared cells. It has a color for each change at the left and at the right, and scrolls when you click or drag it.

`notebook.diff.enablePreview` turns the comparison by cells off, so that the text of notebooks is compared. With a screen reader, the text is always compared.

## 0.539.0

Fixed: shortcuts and extensions could not use the commands that select a single repository or several, and those that collapse or expand all repositories. They worked only from the menu of the view.

## 0.538.0

- Drag the line between the two sides of a comparison to give one of them more space. A double-click puts it back in the middle.
- In a tab with the changes of several files, the line moves in all files together. Turn off **Resize All Diffs Together** in the **…** menu, or `multiDiffEditor.syncSplitView`, to move it in each file.

## 0.537.0

**An icon for the app**: two brackets around a yellow text cursor on a teal tile. Windows shows it for both programs, in the task bar and in the setup program, macOS for the app, and Linux with X11 in the task bar.

The title bar shows this icon in place of a plain symbol.

## 0.536.0

**One extension for all profiles**: choose **Apply Extension to all Profiles** in the menu of an installed extension. After you agree, every profile and every folder has it, with the extensions that it needs and those of its pack. Updates reach all of them. Choose the entry again to end this.

- Open windows show a message when such an extension arrives, changes or leaves, and restart their extensions when you say so.
- The page of a profile marks these extensions with **All Profiles**.
- Extensions still run only in folders that you trust.

**Extensions in exported profiles**: **Profiles: Export Profile...** can write the names of your extensions to the `.code-profile` file, in the format of VS Code. **Profiles: Import Profile...** offers those that you don't have. It asks before it looks them up on Open VSX, and again before it installs them.

## 0.535.0

**Extensions can work with single tests.** `vscode.runTestsById` runs, debugs or covers tests by their IDs, also those in groups that nobody has opened yet. `vscode.revealTest` shows a test in its file, if wanted beside the active editor. `vscode.revealTestInExplorer` selects it in **Testing**. `vscode.peekTestError` shows the last message of a test in the code, or that of the first failed test of a group.

`vscode.testing.getTestsInFile` and `vscode.testing.getControllersWithTests` tell an extension which tests there are.

`vscode.pickTestProfile` and `vscode.pickMultipleTestProfiles` ask you for a profile. The list has a group for each kind, and a gear for profiles that can be configured.

## 0.534.0

**A bar that tells you when a window is restricted.** A folder that you don't trust has a bar below the title, with **Manage** to trust it and **Learn More**. Close it once and it stays away for this folder. **View: Focus Banner** goes there by keyboard. `security.workspace.trust.banner` shows it each time or never, and `security.workspace.trust.startupPrompt` decides how often Code GPUI asks whether you trust a folder.

**Save data on a metered connection.** Run **Configure Metered Connection** and choose **On**, and Code GPUI stops looking for updates of extensions, updating them and fetching with Git by itself. A small tower in the status bar shows it. With **Auto**, the usual choice, Windows decides. Extensions can ask about this too.

**Preferences: Try New Default Themes** lists only the usual light theme and the usual dark one, and shows each before you choose.

**Run and Debug is tidier.** The button to start and its text disappear when the title has a configuration to start. The link to the Debug Console is gone, as its tab is in the panel. A script that comes from a debugger shows its path in a readable way.

**`editor.suggest.filteredTypes`**, an older setting of VS Code that leaves out kinds of suggestions, works too.

## 0.533.0

Select text in both sides of a comparison, also in a tab with several files: drag, double-click a word, or use Shift with the arrow keys. Ctrl+C copies it, or the line with the cursor if nothing is selected. Ctrl+A selects everything in that side.

The keys of an editor move the cursor in a comparison: arrows, words, Home, End, Page Up and Page Down.

Ctrl+F finds text in the side of a comparison that has the cursor.

Select several changed lines in a comparison of Git to stage, unstage or revert them together, also from more than one change.

The right-click menu in a comparison also has Copy, the commands of Git, the Command Palette and what extensions add. It works in a tab with several files, too.

The files in a tab with several files have the colors of their language.

**Changed:** a double-click on a line in a tab with several files selects a word and no longer opens the file. Click the name of the file or the button at the right end of its header instead.

## 0.532.0

**Extensions for each profile**: a profile can have its own extensions now. They go with it to every folder that you open with it. What you install, update, disable or remove in one of its windows counts for all of them.

- A new profile starts with no extensions, with a copy of those of another profile, or shares those of **Default**. Choose this beside **Extensions** in **Contents**.
- The page of a profile lists its extensions with their versions. Click one to open its page.
- If another window changes the extensions of the profile, a message offers to restart them.
- Deleting a profile deletes its extensions too.

Your existing profiles share the extensions of Default as before, until you change that on their page. Temporary profiles and those that `--profile` creates now start without extensions.

**Fixed**: a new profile could disappear from the page for a moment if you created it just after a window had opened.

## 0.531.0

With several repositories, Source Control shows the changes of all of them in one list. Each repository has its own field for a message and its own button.

Click a repository at the top to see only that one. Ctrl+click adds one or takes it away, and Shift+click chooses all in between. The window remembers the choice.

A click on the name of a repository closes its changes. A button in the title closes or opens all of them.

`scm.repositories.selectionMode` with `single` shows one repository at a time, as before.

The graph can stay with one repository: click its name above the graph to choose it.

**Open File** shows a file of a commit in the graph as it is in that commit.

Buttons in a comparison, such as **Stage Hunk**, work on the repository of that file, whichever repository is the active one.

## 0.530.0

Shells go on while a window **reloads**, with the programs that run in them and in the same places: in the panel, beside each other, or as editors. They also stay when you save the window as a workspace, and when an empty window gets its first folder.

After a restart, terminals **come back** with their text, colors, names, icons and splits. A new shell begins below the old text, in the folder where the last one was. The same happens when a window shows another folder and then this one again.

`terminal.integrated.persistentSessionReviveProcess` also brings back the terminals of a window that you closed, or none. `terminal.integrated.persistentSessionScrollback` has the number of lines, and `terminal.integrated.enablePersistentSessions` turns all of it off.

**Terminal: Detach Session** takes a shell out of its window without ending it. **Terminal: Attach to Session** gets it back in any window.

`terminal.integrated.hideOnStartup` with `whenEmpty` now only hides the panel if no terminals come back.

Suggestions and the other help at a prompt work again after the width of a terminal changed and the prompt takes other rows than before.

## 0.529.0

Code lenses in comparisons: set `diffEditor.codeLens` to `true`. Two columns show them for both files, one column for the modified file. A click does the same as in an editor.

With `diffEditor.experimental.useTrueInlineView`, a comparison with one column shows changed words in one line. The old words are struck through, in front of the new ones.

## 0.528.0

**F7** and **Shift+F7** open the Accessible Diff Viewer in a comparison. It shows one change after the other as plain lines with the line numbers of both texts, and three unchanged lines around them. **Up** and **Down** go from line to line, **Escape** goes back to the comparison with the cursor at the change, and **Enter** or **Space** goes to the chosen line.

The viewer also works in a tab with the changes of several files, and in comparisons of Git, where commands stage or revert the change or line at its cursor.

A screen reader reads each line with its numbers, and sounds tell added from removed lines.

**Open Accessible Diff Viewer** is in the **…** menu of a comparison.

F7 and Shift+F7 no longer go to the next and the previous change in a comparison. Use **Alt+F5** and **Shift+Alt+F5**, as in VS Code. While the viewer is open, they turn its pages.

## 0.527.0

**Extensions without a signature**: if Open VSX says that an extension has no signature, **Install** in its menu first asks "Are you sure you want to install?". Nothing is downloaded before you choose **Install Anyway**, and the usual question with the packages still follows.

**For extensions and keyboard shortcuts**: `workbench.extensions.action.showRecommendedExtension`, `installRecommendedExtension`, `installUnsigned` and `toggleIgnoreExtension` work with the ID of an extension. All that install something ask you first.

## 0.526.0

**Extensions that need a trusted workspace**: **Extensions: Show Extensions Unsupported By Workspace** has two lists now: extensions that don't work in Restricted Mode, and extensions that can do a part of their work there. Before, it listed all extensions. Themes and other extensions without code aren't in it any more.

`@workspaceUnsupported:virtual` and `:virtualPartial` list the extensions that need files on a disk. With `extensions.supportVirtualWorkspaces` you can correct what an extension says about itself.

**Other recommendations**: the Extensions view also recommends extensions that suit your files, for example one for Rust if the folder has a `Cargo.toml` or if you open a file that ends with `.rs`. A search for `@recommended` lists them below those of the workspace, and `@recommended:workspace` leaves them out. Code GPUI knows them without asking anyone, and installs nothing by itself. Rest the pointer on one to see which file it is for, or choose **Ignore Recommendation** in its menu.

## 0.525.0

Extensions that are made for browsers only run in a process of their own now. If one of them is busy or crashes, your other extensions go on. Set `extensions.webWorker` to `false` if you don't want them to run, or to `true` to start their process always.

You can also move an extension that slows down the others: `"extensions.experimental.affinity": { "publisher.name": 1 }` gives it another process. Extensions with the same number share one, and extensions that need each other stay together.

**Developer: Show Running Extensions** names the host beside each extension that runs apart, and the Process Explorer shows these processes as `extension-host-web`, `extension-host-2` and so on. If one of them ends by itself, a message lists its extensions, and **Restart Extension Host** starts all extensions again.

A web extension gets `navigator`, `self`, `fetch` and `vscode.env.uiKind` as in VS Code, and no modules of Node.js. `importScripts` is blocked in the extension itself, as in VS Code, but works in its workers.

## 0.524.0

The menu of a commit in the graph compares it with the remote branch, with the branch that the current one comes from, or with any other branch or tag. All files that differ stand in one tab.

The same menu checks out a commit or one of its branches and tags, creates and deletes branches and tags, and cherry-picks the commit.

**Compare with...** is also in the menu of a branch or a tag below a repository.

`git.timeline.viewCommit` opens the commit of a row in the Timeline, as **Open Commit** in its menu does.

The tab of a stash has buttons to apply or drop it, and the menu can pop it.

**Git: Migrate Worktree Changes…** moves the changes of a worktree into the current repository. If both have changed the same file, nothing happens and a message names the files.

Changes in Source Control can be shown in the Explorer or in the file manager.

A worktree can delete itself: its main repository does it.

## 0.523.0

Programs can show pictures in the terminal if you turn on `terminal.integrated.enableImages`: Sixel, the files of iTerm, and those of Kitty. On Windows, the console only lets the form of iTerm through. Terminals of extensions show all three.

Programs that ask for it can tell keys such as <kbd>Shift+Enter</kbd> and <kbd>Enter</kbd> apart, and learn when a key comes up (the keyboard protocol of Kitty). `terminal.integrated.enableKittyKeyboardProtocol` turns this off.

The terminal answers more questions of programs: what it can do, its size in pixels and the size of a cell.

On Windows, suggestions work again after the size of a terminal changed while its prompt was empty.

## 0.522.0

**Terminal: Toggle Size to Content Width** (<kbd>Alt+Z</kbd>) makes a terminal as wide as its longest line, so that long lines don't wrap. A bar below the rows, or <kbd>Shift</kbd> and the wheel, move the columns.

**Terminal: Set Fixed Dimensions** gives a terminal a number of columns and rows that doesn't follow the window.

**Terminal: Copy Selection as HTML** and **Copy Output as HTML** in the menu of a command keep the colors for other programs.

Choose several terminals in the list with <kbd>Ctrl+click</kbd> or <kbd>Shift+click</kbd>, or with <kbd>Shift</kbd> and the arrow keys. Stopping, splitting, icons and colors then go to all of them, and **Join Terminals** puts them beside each other.

**Developer: Record Terminal Session** records a new terminal as JSON, for reports about faults.

**Terminal: Send Signal** sends a signal to the shell on macOS and Linux.

A selection in a terminal no longer changes when the mouse moves without its button after the pointer left the terminal.

## 0.521.0

**Small commands for files, windows and settings.** The text of a workspace file has a button **Open Workspace** in its lower right corner, unless this workspace is open already. **View: Focus Window** brings the window you work in to the front, **File: Confirm Before Close** turns the question before a window closes on and off, and **Developer: Force Retokenize** colors the text again. **View: Configure Editors**, **View: Configure Tabs** and **Workspaces: Configure Workspace Trust Settings** open the settings with only those. The first two are also in the **…** menu and in the menu of the tab bar.

**Always apply the changes of extensions when you move files.** If an extension wants to change more files, for example imports, the question has **Always Apply Additional Edits**. It counts for this folder. **File: Reset choice for 'File operation needs preview'** brings the question back.

**The language of a cell from its text.** Press Shift+Alt+D in a notebook, or run **Notebook: Accept Detected Language for Cell**. Only languages that the kernel can run are picked.

**Source Control: Focus on Repositories View** goes to the list of repositories, and shows it even if there is only one.

## 0.520.0

**Help: Interactive Editor Playground** opens a page with pieces of code to practice on: several cursors, suggestions, whole lines, new names, formatting, folding, errors, Emmet and types in JavaScript. Each one says what to try, with your own keys. Languages work there as they do in files. Nothing on the page is saved.

Fixed: in texts that extensions open, such as those of a file system from an extension, moving lines and typing used the size of indentation from the settings, also when the text had another one.

Fixed: a step of a walkthrough that opened outside of the visible part came into view only with the next movement of the mouse.

## 0.519.0

Thin lines in trees show which rows belong to the same folder while the mouse is over the tree. `workbench.tree.renderIndentGuides` shows them always or never. A brighter line belongs to the folder of the selected row.

`workbench.tree.indent` sets how far each step goes in, from 4 to 40 pixels. The default is 8 as in VS Code, so trees are a little narrower than before.

Suites stay at the top of the **Testing** view while you scroll, like folders in other trees.

`list.resizeColumn` sets the width of a column in the table of problems. The window remembers the widths.

`workbench.action.showHover` shows the hover of the editor or the text of a row, whichever has the keyboard.

**Configure Preferred Paste Action...** and **Configure Preferred Drop Action...** open your settings file at the list of preferred kinds. The last entry of the list of ways to paste or drop does the same.

## 0.518.0

Two versions of a notebook are compared cell by cell, side by side: from Source Control, with **Compare Selected**, and wherever else two files are compared. This works for Jupyter notebooks and for those of extensions.

The input, metadata and outputs of a cell each have their own section. The ones that changed are open.

The code in the cells has its syntax colors, and metadata has those of JSON.

Cells that did not change share one line, such as "3 hidden cells".

A button brings back the input, metadata or outputs of a cell from the older version. The notebook is not saved by that and can undo it.

**Alt+F3** and **Shift+Alt+F3** go through the changes.

**Open Text Diff Editor** shows the text of the files, and **Show Cells** goes back.

## 0.517.0

**The list of commands and settings of VS Code** counts by what this app really has. The script asks the app and the extension host about every name, so names that are put together from parts are found, such as `accessibility.signals.save`, and buttons of messages, such as Overwrite in the message of a save conflict. It also finds more names in the sources of VS Code: views with their `.focus`, commands in tables and in enums. Names that make no sense here, such as those for remote machines or for the page of a browser, stand at the end of the [list](host/protocol/parity.md) with a reason and no longer in the tables.

## 0.516.0

A screen reader now reads the graph of source control: a commit with its author, branches and tags, and the files of a commit with what happened to them.

The merge editor tells which text is Incoming, Current, the Result or the Base, and names its buttons and the actions at conflicts.

Comments between the lines are a list with authors, labels and times. The window says a conversation or a comment when it is chosen.

When you replace in files, a screen reader hears each file and match with its line and whether it is selected.

A comparison is a list of lines such as `let a = 2;, line 4, added`. The window says the line that you reach with the keys or with **Go to Next Change**. The small comparison at a changed line has a name that says which change it shows.

## 0.515.0

The start page lists **walkthroughs** that show step by step what there is: Get Started with Code GPUI, Learn the Fundamentals and Get Started with Accessibility Features. Each step has a button for what it is about, and the commands with your own keys beside it. A step gets a check mark when you did it.

**Help: Welcome** opens the start page in a tab at any time. A box on the page decides whether windows start with it. In a narrow editor area, its lists are now below each other.

**Extensions** can bring walkthroughs with pictures, drawings, texts and videos. After you install an extension, its walkthrough opens. Turn that off with `workbench.welcomePage.walkthroughs.openOnInstall`.

If you open a folder from a walkthrough, it goes on in the window with that folder.

## 0.514.0

[Move single views](docs/window.md#move-views-to-another-place) out of Explorer, Source Control and Run and Debug: Open Editors, Outline, Timeline, Repositories, Graph, Variables, Watch, Call Stack and Breakpoints. Drag the header of a view to a side bar, to the panel or to another view, or choose **Move View…** in its menu.

A moved view keeps its buttons, menus, keys and commands. **Reset Location** and **View: Reset View Locations** bring it back.

You can hide each of these views in the menu of its header or in the **…** menu of its container.

Extensions can use `vscode.moveViews`, and for each built-in view and container the commands `.focus`, `.open`, `.toggleVisibility`, `.removeView`, `.resetViewLocation` and `.resetViewContainerLocation`.

A view that you put into another container goes to the end of it. Before, it could land between the others.

## 0.513.0

**Run and Debug** has a view with the variables of a notebook, below the breakpoints, if `notebook.variablesView` is on and the kernel tells them. A REPL shows its variables there without the setting.

The view follows the cells that run and keeps open what you opened. Lists with more than 100 items come in parts.

The menu of a variable copies its value and has the commands that extensions add for it (`notebook/variables/context`).

**Notebook: Show Variables** goes to this view when it is there. **Run and Debug: Focus on Notebook Variables View** goes to it from anywhere.

Cells can show the values of their variables at the ends of the lines after they have run (`notebook.inlineValues`). They come from an extension for the language, or from the kernel. **Notebook: Clear All Inline Values** takes them away.

## 0.512.0

An extension that you let inspect a browser tab now hears of changes to single elements, their attributes and text. It can also measure an element, on Windows. The question before that says so.

## 0.511.0

See a web page as a phone or tablet shows it. Choose **Device Emulation** in the menu of a browser tab, then a device or your own size, scale and number of dots. **Mobile Emulation** turns the mouse into a finger. This works on Windows.

`workbench.browser.userAgent` changes the name of the browser that sites get.

The history of the browser shows pages in the right order, also if you opened several in one second. It keeps the last title of a page that changes its title while the history is saved, and after a message about a certificate.

## 0.510.0

[Profiles](docs/profiles.md) can have their own snippets and tasks. A new profile starts with copies, with none, or shares those of Default, as you choose for each of them.

**Snippets: Configure Snippets** and **Tasks: Open User Tasks** open the files of the profile that the window uses. The **Profiles** page opens those of any profile.

A profile that you already have shares its snippets and tasks with Default until you change that, so nothing gets lost.

## 0.509.0

With `scm.repositories.explorer`, each repository in the list of Source Control opens like a folder. Below it stand its branches, stashes, tags and worktrees.

Slashes in the names of branches and tags make folders. A ring marks what is checked out, and each row shows its commit and its age.

Buttons and menus check out, merge, rebase, create and delete branches and tags, apply, pop and drop stashes, and open and delete worktrees.

The list notices branches that change outside of the editor. The window remembers which rows are open.

Long lists of repositories only draw the rows on screen.

## 0.508.0

**Colors of the window** follow the names of VS Code. Themes, extensions and `workbench.colorCustomizations` can now set about 170 more of them: tabs with and without the keyboard, breadcrumbs, side bars, the headers of views in every bar, the panel, the status bar, lists, the Command Palette, messages and their list, options of a search, hints below a field, Settings, Keyboard Shortcuts, Sticky Scroll, underlines of problems and more.

The selected row of a list has a stronger color while the list has the keyboard. The title bar and the status bar can have other colors while the window is in the background.

**Comparisons** use the colors `diffEditor` and `diffEditorGutter`, also in the editor for the changes of several files. Themes of high contrast show changed lines between dashed lines, and changed words with a line below them.

**Breakpoints**, the debug toolbar and the line where a program waits have the colors `debugIcon` of the theme. The line of a call that you selected further out is green instead of yellow. The yellow line fits light themes now.

Letters in Explorer and Source Control have the colors `gitDecoration` of the theme.

Items of the status bar look pressed while you hold the mouse button on them.

In themes of high contrast, results of a search and the places in a peek are marked in the text again. The selected row of the Process Explorer and of the running extensions, and the chosen kind of a report, have a line around them.

All fields to type in have the color `input.background`. Some had a tint of their border instead, such as the filter of the Debug Console and the message of a commit.

The guide to [themes](docs/themes.md) lists the names for each part of the window.

## 0.507.0

A screen reader now finds names for tabs, side bars, the panel, the menus, the status bar, buttons, links, notifications and terminals. In the views of the side bars and the panel, in views of extensions, settings, keyboard shortcuts, breadcrumbs, peeks and lists of terminals it follows the cursor and reads the row, with its place, its level and whether it is open. In a notebook it reads the chosen cell. Names that extensions give to rows and status bar items are read too.

In the menus at the top it reads the row that the keys have reached, with its keys and its check mark.

In the Command Palette, other lists of choices and suggestions, also those of a terminal, a screen reader hears the chosen row.

A new message is told as an alert, and the notification center is a list where a screen reader follows the messages and their buttons.

**Announce Cursor Position** (Ctrl+Alt+Shift+G while the window serves a screen reader) says the line and the column. The status bar shows **Screen Reader Optimized**, and a click there switches this off.

The debugger says watched expressions when their values change, and the title of the window ends with the state of the file, such as Modified. `accessibility.debugWatchVariableAnnouncements` and `accessibility.windowTitleOptimized` turn that off.

`accessibility.dimUnfocused.enabled` lets editors and terminals without the keyboard fade, and `accessibility.dimUnfocused.opacity` says how much.

`accessibility.underlineLinks` shows a line below links all the time, also in pages of extensions.

## 0.506.0

**View: Split Editor in Group** (Ctrl+K Ctrl+Shift+\) shows a file twice in the same tab. Both halves have their own cursor, selection and place in the file, and share the text and its undo history. Drag the line between them, or double-click it for equal halves. `workbench.editor.splitInGroupLayout` puts them beside or below each other.

The halves come back after a restart, and a tab keeps them when you move, copy or split it.

`workbench.settings.useSplitJSON` shows the **default settings beside your own** `settings.json` in one tab. Before, it opened two groups.

Files with several editors, such as pictures that are also text, show the **name of the editor** at the right above the file. Click it to choose another one, for this file or for all files like it. `breadcrumbs.showEditorType` hides the name.

`workbench.editor.hiddenEditorTypes` leaves editors out of such lists.

Fixed: breakpoints were missing in the second view of a file, and its text moved sideways when it got the keyboard. A second view of a file that you had never seen on the screen started at its first line.

## 0.505.0

Prefer files to pages? Set `workbench.settings.editor` to `json`, and **Ctrl+,** (⌘, on macOS) opens `settings.json`. The commands for user, workspace, folder and language settings follow. A search still opens the page, and so does **Preferences: Open Settings (UI)**.

`workbench.settings.openDefaultSettings` shows all defaults beside a file with settings, and `workbench.settings.openDefaultKeybindings` does it for shortcuts.

Settings for experts are no longer in the list. Search for `@tag:advanced` or turn on `workbench.settings.alwaysShowAdvancedSettings`.

**Developer: Inspect Key Mappings** writes down the layout of your keyboard, what each shortcut is on it, and what each key types.

## 0.504.0

**Folders stay in view** while you scroll down in a tree: in Explorer, Outline, Search, Source Control, Problems, Comments, Refactor Preview, the lists of breadcrumbs and the trees of extensions. Click such a row to go to its place, or on its arrow to close it. `workbench.tree.enableStickyScroll` turns this off, and `workbench.tree.stickyScrollMaxItemCount` limits the number of rows.

`workbench.list.horizontalScrolling` lets lists scroll to the side, so that you can read long names.

<kbd>⌘K ⌘I</kbd> or <kbd>Ctrl+K Ctrl+I</kbd> in a list shows the text that the mouse shows for a row. Explorer and Search have such a text now, too: the full path, or the whole line of a match.

The keys and commands for lists work in the changes of Source Control as well, for example <kbd>⌘←</kbd> or <kbd>Ctrl+←</kbd> to close everything.

When another program changes a file that you are editing, there is one message about it instead of two. It goes away once you save or revert the file.

## 0.503.0

Source Control shows up to `git.statusLimit` changes of a repository. If there are more, a message says so and offers to ignore a folder such as `node_modules`.

A renamed file is one row with the letter `R`, both names in its tooltip and the color of the theme. `git.similarityThreshold` says how much has to stay the same.

Staging, unstaging, discarding and committing change the list right after the command, before Git has read all files again (`git.optimisticUpdate`).

A moving line above the changes shows that Git works (`git.showProgress`). The picture in the status bar turns during a checkout, a pull, a push or a sync.

With `git.supportCancellation`, a button stops the part of a sync that brings commits.

The output has a line for every command that Git ran for you. `git.commandsToLog` adds what chosen commands write.

The Timeline shows staged and, if you want, uncommitted changes of a file. The menu of its rows compares any two versions and copies the hash or the message of a commit. Dates can be those of the author.

The graph has buttons to pull and to push or publish the current branch. **Compare with Workspace** shows a file of a worktree beside the one of the main folder.

## 0.502.0

**Configure Display Language** changes the language of the app with a language pack for VS Code. After a pack is installed, a message offers its language.

Menus, names of commands, headers of views, hints of buttons, questions and messages change if VS Code has the same words and the pack translates them. Everything else stays in English. The guide to [display languages](docs/display-language.md) lists what can change.

The texts change at once in all windows, and the extensions start again with the new language. You can still find commands by their English names.

Extensions show their names, commands and messages in the language of the pack, too.

**Clear Display Language Preference** goes back to the language of the system.

The question about unsaved files has the words of VS Code now.

## 0.501.0

**Shift+F10** and the Menu key open the menu in many more places: tests and their results, the lists of the debugger, the Debug Console, commits, extensions, the list of terminals, notebook cells and their text, comparisons and editors in windows of their own. In a terminal only the Menu key does this, because Shift+F10 belongs to the shell.

The [tree of tests](docs/testing.md) works with the keyboard: arrow keys, Enter to run, Space to look at a test, Alt+Enter to go to it. A right click opens a menu to run, debug, cover or watch a test.

**Tab** reaches the buttons at the top of views, such as **Refresh** in Explorer. A click on them leaves the keyboard where it was.

**Go** › **Peek** in the menu bar has definitions, declarations, type definitions, implementations, references and both hierarchies.

A notebook is no longer marked as changed after you undo everything. Renaming a symbol in several cells is one step to undo.

Peeks, test messages and quick differences close each other, so only one is open below a line.

Comments on ranges that end behind their line are shown up to the end of the line. Before, they did not appear.

## 0.500.0

Extensions can show a notebook as a **REPL** (`asRepl`), as the Python extension does for its native REPL: the cells above are what ran, and the last cell is the box for the code that runs next.

**REPL: Focus Input Editor** (Alt+Home twice) and **REPL: Focus Most Recent REPL Execution** (Alt+End twice) go to the REPL that ran last, from any editor.

A REPL without a file closes without a question and comes back after a restart with its cells and the text in the box. A REPL of a file is saved like other notebooks.

A screen reader says the output when code in a REPL or an interactive window has run, and the keyboard goes to the box or to the cell (`accessibility.replEditor.readLastExecutionOutput`, `accessibility.replEditor.autoFocusReplExecution`).

Alt+F1 has help for REPLs and interactive windows, and Alt+F2 shows the output of the last cell as a text.

Extensions can run cells by their places with `notebook.cell.execute` and `notebook.cell.cancelExecution`, also in a notebook that is not in front.

F3 opens the search in the debug console.

The file that brings an interactive window back is written again a moment later if another program has it open.

## 0.499.0

Zoom a page in a browser tab with Ctrl+= and Ctrl+-. Its site keeps the size. `workbench.browser.pageZoom` sets the size of all other pages.

Press Ctrl+F in a browser tab to find text in the page, and F12 for the developer tools.

Pages have to ask before they use your location, camera, microphone or clipboard, or show notifications. **Browser: Site Permissions** shows what a site may do and changes it. Before a page saves a file, Code GPUI asks you.

`workbench.browser.dataStorage` says where browser tabs keep cookies and other data: in one place for all folders, in one for each folder, or only until the tab closes. **Clear Storage** removes them, with the history and permissions.

The page of a file loads again when the file changes. Turn this off with `workbench.browser.autoReloadOnFileChange` or in the menu of the tab.

## 0.498.0

Adds a launcher to the title of Run and Debug: a green arrow that starts the configuration beside it at once, a list to choose another one, and a gear for `launch.json`. The choice stays for the next time.

**Select and Start Debugging…** and `debug ` in Quick Open also list what debuggers find by themselves and a row for a new configuration, with the last configuration first.

Uses `presentation` in `launch.json`: hidden configurations, groups and their order.

Adds **Debug: Add Configuration…**, which makes room in `launch.json` and shows suggestions there, and **Debug: Install Additional Debuggers…**.

Adds **Loaded Scripts** to Run and Debug, with the scripts of the running programs in folders. It replaces the button **Loaded Sources…**.

The debug toolbar shows a program once, without its sub-sessions. `debug.showSubSessionsInToolBar` lists and stops each of them.

A hover while the program is paused shows the value of a path such as `user.name`, also without help from an extension.

Values at the ends of lines no longer come from words in comments and texts. Debuggers can ask for new values while the program is paused.

## 0.497.0

New files **get their language from the text**. Paste a script into an untitled file, and it has its colors half a second later. The language follows the text until you choose one. Files without an ending work the same way if their name says nothing.

If you chose a language and the text looks like another one, a **light bulb** next to the language in the status bar offers it.

**Detect Language from Content** (Shift+Alt+D, ⇧⌥D on macOS) looks at any text, for example a `.txt` file with code.

This is a small table of words and signs, not the model of VS Code. It says nothing if it isn't sure, and it is wrong now and then, mostly with short texts. Settings can turn it off, also for one language, or let the languages that you use here decide.

## 0.496.0

An extension can ask to install, enable or uninstall another one. Code GPUI always asks you first, and shows the reason that the extension gives. Before you agree, nothing is sent, downloaded or changed. Then you confirm the complete list once more, as with every installation.

An extension can also open the page of another one, at a certain tab or table of features.

**Extensions: Support Node Global Navigator**: extensions don't see the global `navigator` of Node.js any more, because some take it for the sign of a browser. This is what VS Code does. The setting shows it to them again.

**Extensions: Deferred Startup Finished Activation** starts extensions that wait for the end of the startup in small groups.

## 0.495.0

Shells of the terminal panel now get the environment variables that extensions add to terminals.

When extensions change those variables later, a shell that you haven't used yet starts again by itself. All others get a warning sign, which tells what changed. Turn the new start off with `terminal.integrated.environmentChangesRelaunch`.

**Terminal: Show Environment Contributions** lists the variables of all extensions.

With `terminal.integrated.autoReplies`, terminals answer questions that programs ask again and again, such as `Terminate batch job (Y/N)`.

Linux systems of WSL have terminal profiles. `terminal.integrated.useWslProfiles` hides them.

Shell tasks can run in another shell, from `terminal.integrated.automationProfile.windows`, `.osx` or `.linux`.

Shells get a `LANG` with UTF-8 if they have none. `terminal.integrated.detectLocale` changes that.

With `terminal.integrated.allowInUntrustedWorkspace`, your own terminal profiles also work in Restricted Mode.

A terminal keeps its scrollback size and tab width after its shell started again.

## 0.494.0

**Refactor Preview** compares all files of a refactoring in one tab, as VS Code does. A row of the list goes to its file and line.

New and deleted files have a letter in their header. What you check or leave out shows at once in the tab.

## 0.493.0

Extensions can show a group of their source control in one tab, and the list follows the group (proposed API `scmMultiDiffEditor`).

A click with the middle mouse button on a file in the source control of an extension opens its group at that file, if the extension says what to compare.

`window.tabGroups` tells extensions which files such a tab compares (`TabInputTextMultiDiff`).

When an extension changes a document of its own, tabs that compare the document show the new text.

## 0.492.0

Before a link opens a website, Code GPUI shows the address and asks as VS Code does: open it, copy the address, or trust the site.

Trusted sites open at once. **Manage Trusted Domains** opens their list, with rules for domains, ports, paths and wildcards.

Links in files, notebooks and pages of extensions open without a question if you trust the folder. `workbench.trustedDomains.promptInTrustedWorkspace` brings the question back.

**Developer: Open URL** opens an address that you type and remembers the last one.

**Developer: Show Window Log** shows the log of the window in Output.

Extensions can open `http` pages, too. Before, only `https` pages and pages of this computer worked.

## 0.491.0

Text in a separate window now has the semantic colors and inlay hints of extensions, underlined links and marks beside changed lines.

Move the mouse over a name there to see what it is, or over a mistake to see what is wrong. Ctrl+K Ctrl+I shows the same at the cursor.

F12, or Ctrl and a click, goes to the definition, and Shift+F12 lists the references. A place in the same file stays in its window. Other files, links and lists of several places open in the main window.

A definition or reference in a file that was moved to another window now opens there. Before, only its tab in the main window came to the front.

## 0.490.0

After you paste or drop something, a **button offers the other ways** to insert it, such as code with its imports, a Markdown link or plain text. Press **Ctrl+.** (⌘. on macOS) to choose one. The last entry of the list opens the setting with your preferences.

A file that you drop with Shift no longer asks first. It is inserted in the preferred way, and the button has the others. Before, a list opened with every drop.

Hide the buttons with `editor.pasteAs.showPasteSelector` and `editor.dropIntoEditor.showDropSelector`. `editor.pasteAs.preferences` and `editor.dropIntoEditor.preferences` list kinds that you prefer.

`editor.inlineSuggest.experimental.suppressInlineSuggestions` names extensions that show no grey text.

## 0.489.0

The page of an extension has a **Features** tab. It lists what the extension adds, one kind at a time: commands with their shortcuts and menus, settings with their defaults, languages, themes, colors, views and more. **Runtime Status** says if it runs, what started it and how long that took. For extensions that aren't installed, the tab reads the list from Open VSX when you open it.

**Dependencies** and **Extension Pack** are tabs of their own. Below an installed extension they show what that one needs.

The page has buttons for the color themes, file icon themes and product icon themes of the extension. Each opens a list with only these themes.

The gear on the page has the same menu as a right click in the Extensions view. **Settings** and **Keyboard Shortcuts** open the lists with only those of the extension. Keyboard Shortcuts understands `@ext:publisher.name` now, as Settings did before.

**Show Pre-Release Version** and **Show Release Version** open the page of the other kind of version. They install nothing.

The page says if an extension is deprecated.

## 0.488.0

Extensions with a kernel can open an **interactive window**: the code that ran with its output above, and a box for the next code below. Enter runs it, Shift+Enter starts a line, and `interactiveWindow.executeWithShiftEnter` swaps the two.

Suggestions, colors and other language features work in the box as in a file. Up and Down go through the code that ran before.

More code can be started while a cell still runs. The window follows the newest output, or only when you see its end (`interactiveWindow.alwaysScrollOnNewCell`).

Cells that ran can be selected, copied, collapsed and deleted, but not changed. `interactiveWindow.collapseCellInputCode` collapses the code of new cells.

An interactive window closes without a question unless `interactiveWindow.promptToSaveOnClose` is on. **Save As…** makes a notebook of it, of the type that the file name asks for.

Interactive windows come back after a restart of the editor or the extension host, with their cells, output, kernel and the text in the box.

Extensions see the window and its box as in VS Code: `TabInputInteractiveWindow`, the document `vscode-interactive-input:`, and the events of both.

Up, Down, Tab and Enter work in the list of suggestions in notebook cells.

## 0.487.0

Extensions can work with Git as in VS Code. They see your repositories with branches, remotes, worktrees and changes, and can stage, commit, switch branches, fetch, pull, push, stash, clone and more.

What they do shows in Source Control at once, and they can write the message of a commit there.

Extensions can add logins for servers, places to clone from and to publish to, commands after a commit, protected branches, and help after a failed push.

The [guide to Git](docs/git.md#extensions-that-use-git) says what they can add.

## 0.486.0

**PDF files** now open in the viewer of the system, with its bar for the zoom, the pages, the outline and the rotation. It asks for the password of a protected file. When another program has written the file anew, the viewer shows the new one.

**PDF: Find** (`Ctrl+F`) looks for text in the whole document and shows the number of matches. `F3` and `Shift+F3` go on without the input. **PDF: Save As...** makes a copy. Finding text works on Windows only.

PDF files from others can't do much: **scripts in them don't run**, and the viewer has **no network** and reads no other file. A link opens with `Ctrl+Click`, after a question that shows its address.

The player for sound and videos now has no network either, not just a policy for its page.

`activeCustomEditorId` now works in conditions for keyboard shortcuts and menus.

## 0.485.0

Files whose path is longer than 260 letters work on Windows. Before, they could not be saved, and the Explorer could not create, rename or move them.

Extensions of a project in a deep folder can be updated. Before, this failed with "Cannot save prior VSIX".

## 0.484.0

Fixed: the editor closed by itself when a text got shorter just before the light bulb looked at the cursor, such as after **Undo** or **Format Document**.

**Refactor…** and **Source Action…** also work with extensions that don't say which kinds of actions they have. They stayed gray for these before.

**Auto Fix…** stays off until an extension says that it has quick fixes, as in VS Code.

## 0.483.0

Browser tabs have an address bar that knows more. While you type, it offers pages from the history, your favorites, open browser tabs and a search. Choose the search engine with `workbench.browser.searchEngine`.

The tab shows the title and the icon of its page. The reload button stops a page that loads, and Alt+click on it loads everything again from the server. Ctrl+T opens an empty browser tab, Ctrl+Shift+A lists the browser tabs, Ctrl+D adds a page to the favorites, and Ctrl+H shows the history.

A page that can't be loaded says why, with the code of the error. If the certificate of a site is not valid, the tab shows it and asks before it opens the page.

A link that wants a new window opens a tab next to its page. Right-click a page for its menu, with links, pictures and text.

**Open in Integrated Browser** in the menu of an HTML file shows it in a browser tab. The page can use the files of the workspace and no others.

With `workbench.browser.openLocalhostLinks`, links to servers on this computer open in a browser tab. This works in hovers, problems, notebooks and on pages of extensions.

The guide to [browser tabs](docs/browser.md) has the keys and settings.

## 0.482.0

**Paths in the output of a terminal are links.** Ctrl+click (⌘+click on macOS) opens the file at its line and column, for the forms of many compilers and tools, also below the file names of `rg` and `git diff`. A folder of the workspace is shown in the Explorer. Only paths that exist become links.

Web addresses in terminals open in the browser. Text that a program made a link has a dashed line, and resting on it shows the address. Code GPUI asks before it opens an unusual kind of address the first time.

With Ctrl held, every other word is a link too. It opens the file with that name, or searches for it.

**Terminal: Open Detected Link...** (<kbd>Ctrl+Shift+O</kbd> in a terminal) lists all links and shows each one in its place while you go through the list. **Open Last URL Link** and **Open Last Local File Link** need no list.

`terminal.integrated.enableFileLinks` leaves paths alone, for files on slow drives. `terminal.integrated.allowedLinkSchemes` has the kinds of addresses that need no question.

## 0.481.0

The **secondary side bar can take the whole window**: use the new button at its top, or **View: Maximize Secondary Side Bar**. Ctrl+W, a file that opens, the panel and the primary side bar bring the editors back. `workbench.secondarySideBar.defaultVisibility` says how it starts in a new folder, and `forceMaximized` keeps it large while no editor is open.

**Scroll editors together** with **View: Toggle Locked Scrolling Across Editors**. All visible editors move by the same distance.

**Edges between parts** light up when you point at them. `workbench.sash.size` makes them easier to grab, and `workbench.sash.hoverDelay` changes how long this takes.

`workbench.hover.delay` says how long the name of a button takes to show. `workbench.externalBrowser` chooses the browser for web pages.

## 0.480.0

**Open Changes**, **Open Staged Changes** and **Open Untracked Changes** show all files of a Git group in one tab. They are the first button of the group, in its menu and in the Command Palette. A click with the middle mouse button on a file opens its group at that file.

Stage, unstage or discard a file with the buttons in its header. The list follows the repository while you see it, also when another program changes something or the side bar shows another repository.

In the graph, a button at the end of a commit shows all of its files in one tab. The rows for incoming and outgoing changes have it too.

**Open Commit** in the Timeline shows the whole commit and starts at the file. The author in the status bar opens the commit in the same way, at the line.

**View Stash…** shows all files of a stash at once, new files included.

`git.closeDiffOnOperation` closes such a tab when the operation is done with all of its files.

Fixed: an extension that took long to provide the text of a file for such a tab held up all other extensions.


Fixed: **Ctrl+K Ctrl+R** in an editor reverts the selected lines again. In 0.475.0 it opened the reference of keyboard shortcuts.

## 0.479.0

Settings, Keyboard Shortcuts, their JSON files, Profiles and Running Extensions now open in a **box above the editors**. Your files stay as they are behind it. Escape or a click beside the box closes it, and the keyboard goes back to where it was.

Drag the header to move the box and an edge or a corner to resize it. Double-click the header to go back to the usual size, and once more to fill the window. The buttons in the header move the page into a tab or a text file into another window.

`workbench.editor.useModal` decides what opens there: `some` pages, `all` editors, or none with `off`. With `extensions.allowOpenInModalEditor`, the page of an extension opens there too, and Alt+Up and Alt+Down go through the list that it came from.

The **images of a folder** also open above the editors. The player of a video has its button for the full screen again. It shows the video in the box, without interrupting it.

If a file in the box has unsaved changes, Code GPUI asks before it closes.

Extensions see the box as one more tab group. They can add buttons to its header with the menu `modalEditor/editorTitle`.

Fixed: the keyboard did not reach Running Extensions and the Process Explorer.

## 0.478.0

The heading of a cell says how its last run went and how long it took. While it runs, the time goes on.

A notebook has the same kernel again when it opens the next time, and **Notebook: Select Kernel…** has those you used last at the top.

Drag the heading of a cell to move it, or several cells if they are selected. Hold **Ctrl** (⌥ on macOS) to copy.

**Page Up** and **Page Down** work in the list of cells and in their text.

Go into the outputs of a cell with **Ctrl+Shift+Down** (⌃⌘↓ on macOS, and on Windows also **Ctrl+Down**), scroll there with the keyboard, and go back with **Escape**.

A cell shows its buttons only when it is selected, as in VS Code. Set `notebook.cellToolbarVisibility` to `hover` to also see them under the mouse.

## 0.477.0

Adds the **Disassembly** view for debuggers that support it, from the call stack, the menu of the text and `Open Disassembly View`: instructions with their lines of code, the running line and the frame that you chose, and more instructions as you scroll.

Steps go from one instruction to the next while you look at that view.

Adds breakpoints on instructions, with a click or F9 in the view. **Breakpoints** lists them, and the view opens when one stops the program.

Adds **View Binary Data** for values in Variables and Watch: a tab with the bytes of the memory, as numbers and as text, that you can select, copy and change if the debugger can write memory.

Keys of the window, such as F5 and F10, now also work in the tabs Running Extensions and Process Explorer.

Changing a value no longer moves the editor back to the line where the program stopped.

After a stop the call stack selects the first frame that has something to show, by the rules of VS Code.

## 0.476.0

The activity bar has an **Accounts** button above the gear. Its menu lists the accounts of the sign-in providers that extensions bring. If the activity bar is at the top or bottom, the button is in the title bar.

An extension that needs an account without asking for it now waits in that menu, and a badge on the button counts such requests.

**Manage Trusted Extensions** lists the extensions that may use an account and when they last did. Take the access away or give it back there. The answer to an extension stays after a restart.

**Manage Extension Account Preferences** chooses which account an extension uses in a folder.

An extension asks for access to an account with the question of VS Code, and then which account to use if there are several.

The gear opens a menu with the Command Palette, profiles, Settings, Extensions, shortcuts, snippets, tasks and themes, as in VS Code.

Right-click the activity bar to hide the Accounts button.

## 0.475.0

**Named layouts**: arrange the window in one way to write and in another way to debug, and switch between both with **View: Switch Layout…**. Set `workbench.namedLayouts.enabled` to `true` first. A layout has the side bars, the panel, their sizes and views, and the grid of the editor groups. Your editors stay open.

Layouts belong to all windows and profiles. Each window remembers its own for the next start.

The Help menu and the Command Palette open the guide, tips, tutorials, feature requests and the licenses. **Help: Keyboard Shortcuts Reference** shows all default shortcuts.

## 0.474.0

The question before an installation now says if you install something of a publisher for the first time. Later installations of the same publisher only ask **Install**, as long as Open VSX signed the package. **Extensions: Manage Trusted Extension Publishers** takes the trust back.

**Extensions: Install Missing Dependencies** finds what your installed extensions need and don't have.

If you uninstall an extension that others need, or a pack, the question names all extensions that go along. A pack can also go alone.

Links such as `code-gpui://publisher.name/path` now reach the extension that they name, for example at the end of a sign-in. Code GPUI shows the link and asks first. **Extensions: Manage Authorized Extension URIs…** takes back an answer that you gave for all later links.

A package with a wrong signature now says so in plain words. It is not installed, as before.

## 0.473.0

Commit with an empty message to write it in an editor, with lines at 50 and 72 characters. Save and close the file, or use the **Commit** button in the title. **Cancel** leaves everything as it was.

`git.verboseCommit` shows the changes below the message. With `git.terminalGitEditor` a `git commit` in a terminal opens its message here too.

Git asks for names and passwords at the top of the window, for its own commands and for a `git` in a terminal. The question names the server, and nobody can read the password while you type it.

SSH asks there for the passphrase of a key, and whether a server is the right one.

Passwords go only to the Git process that asked. Code GPUI writes them nowhere.

## 0.472.0

Extensions can now update themselves, if you want that. Choose **Auto Update** in the menu of an extension, **Auto Update All (From Publisher)**, or run **Extensions: Enable Auto Update for Extensions** for all of them. Nothing is on at first.

These updates follow a check for updates, and only signed packages come this way. A message tells you when they are ready. They start to work when you click **Restart Extensions**, so that no terminal or panel closes by surprise.

A new version has to be on Open VSX for 12 hours before an extension updates itself to it. `extensions.autoUpdateDelay` changes that.

**Switch to Pre-Release Version** and **Switch to Release Version** choose what updates look for. An extension stays on a version that you picked with **Install Specific Version…**.

Save the package of an extension as a file with **Download VSIX…**, also for a pre-release or for a certain version.

`@restartRequired` lists the updates that wait for a restart.

## 0.471.0

A file that you open again shows the **place where you left it**: the cursor, the scroll position and what was folded. `workbench.editor.restoreViewState` turns this off, also for one language. With `workbench.editor.sharedViewState`, a place from another group counts too.

**Drag a tab out of the window** to open it in a window of its own. With Ctrl (⌥ on macOS), the tab also stays where it was. `workbench.editor.dragToOpenWindow` turns this off.

Splitting a group keeps groups equal that were equal. `workbench.editor.splitSizing` changes that: `distribute` always makes all groups equal, and `split` halves one of them.

Groups without the keyboard have just the button **…** beside their tabs, with the actions of their own editor. Set `workbench.editor.alwaysShowEditorActions` to `true` to see all buttons there.

Thin **scroll bars** below tabs and breadcrumbs appear while you point at them. `workbench.editor.titleScrollbarVisibility` and `titleScrollbarSizing` change them.

More settings for tabs: `workbench.editor.tabActionReserveSpace`, `decorations.badges`, `decorations.colors` and `restoreEditors`.

Fixed: an editor that was split started at its first line.

## 0.470.0

**Outline** lists the headings of a notebook. Its filter button adds Markdown cells without a heading, cells with code, and the symbols in them. Entries take the color of errors and warnings, and a cell that runs has another icon.

Notebooks have breadcrumbs: the headings above the selected cell, and the cell itself if it has code.

**Go to Symbol in Editor** (Ctrl+Shift+O) lists the cells of a notebook and the symbols in them.

**View: Toggle Notebook Sticky Scroll** keeps the headings of a section at the top while you scroll.

Run or fold a whole section from its heading in **Outline** or at the top.

## 0.469.0

In terminals with shell integration, a **sign beside each command** shows how it ended. Rest the mouse on it to see when it ran, how long it took and its exit code. Click it to run the command again, or to copy the command or its output.

The scroll bar of the terminal has a mark for every command, and a bar is beside the command under the mouse and its output.

**Sticky scroll** keeps a command at the top of the terminal while you read its output. Click it to go to the command. **Terminal: Toggle Sticky Scroll** turns it on and off.

After a command that failed, a **light bulb** can offer another one, such as `git status` for `git sttatus`, or `git push` with its upstream branch. <kbd>Ctrl+.</kbd> opens it too.

Lines, blocks, dots of Braille and the arrows of prompts are drawn without gaps, whatever the font. Letters of other fonts that are too wide get smaller.

A label tells the columns and rows while the size of a terminal changes.

`terminal.integrated.focusAfterRun` moves the keyboard to the terminal after an editor ran something there, and `terminal.integrated.tabStopWidth` sets the width of tabs.

A terminal with wide letters at its right edge, such as Chinese ones or emoji, can get narrower without a crash.

## 0.468.0

Adds **Break on Value Read**, **Break on Value Change** and **Break on Value Access** to the menu of a value in Variables and Watch, in place of one entry that asked. If the debugger can't do it for a value, a message says so.

Adds breakpoints for a part of the memory, for debuggers that support it: a button above Breakpoints and `Debug: Add Data Breakpoint at Address…` take a range such as `0x1234 - 0x1300` or `0x1234 + 0xff`, and name mistakes while you type.

**Edit Address…** moves such a breakpoint and keeps its condition and hit count. Each program gets the breakpoint again, also after a restart.

## 0.467.0

Shows the changes of several files in one tab, one below the other, when an extension opens them with `vscode.changes`, as VS Code does. Each file has a header with its icon, name and folder, the number of added and removed lines, and a sign for new, deleted and renamed files.

Reads a file only when it comes into sight, so a list can have thousands of files. Unchanged lines are hidden, and the header of the file at the top stays in sight.

**Alt+F5** and **Shift+Alt+F5** go through the changes of all files. **Collapse All Diffs** and **Expand All Diffs** close and open them all.

Double-click a line, or click the name in a header, to open the file there. The arrow between the columns takes a change back.

The list follows edits in other tabs and changes by other programs, saves its files with **Save**, and opens again after a restart.

Adds the setting `multiDiffEditor.experimental.variant`, which shows the files as cards or as one list from edge to edge.

Nothing in the window opens such a tab without an extension yet. Part 2 does that from Source Control, so both may fit into one release.

## 0.466.0

The window finds Git repositories by itself: in its folders, one level below them, and beside open files. Submodules open too and stand below their repository.

The list of repositories in Source Control shows the branch of each one and how far it is from its remote. Click a branch to check out another one, or the arrows to sync.

If you open a folder inside a repository, a note asks whether to open that repository. **Always** and **Never** remember your answer.

Close repositories that you don't need with a right click, and open them again with **Git: Reopen Closed Repositories…**. The window remembers them.

A repository from another place opens after you trust it. For a folder of another user, **Git: Manage Unsafe Repositories** adds it to the safe folders of Git.

Ten new settings say where to look and what to leave out. The [guide to repositories](docs/repositories.md) lists them.

## 0.465.0

The lists of the Extensions view are now views of their own, as in VS Code: **Installed**, **Popular**, **Recommended**, **Enabled** and **Disabled**, and one or more for each search. Close them, drag the line between two of them, or drag a header to change their order. Right-click a header to hide a view or to show another one.

**Popular** shows the most downloaded extensions of Open VSX while nothing is installed. It is closed at first, and nothing is sent before you open it.

Each extension now shows its icon, what it does, how long its start took and an **Update** button if there is a newer version. Rest the pointer on it for more: errors, why it doesn't run, its rating, and whether Open VSX knows the publisher. The gear button has all actions.

Use the keyboard: **↓** goes from the search field to the rows, **Enter** opens a page, **Space** opens it and stays in the list, and **Ctrl+↑** goes back.

`@deprecated` lists installed extensions that nobody maintains any more, after a check for updates. `@recommended:keymaps` and `@recommended:languages`, or **Preferences: Keymaps** and **Preferences: Language Extensions**, find popular ones on Open VSX.

Drop VSIX files on the view to install them. You review them first, as always.

## 0.464.0

When a file can't be saved, a message tells why and stays until you save, revert or close the file. You can go on editing. Before, a question stopped you.

If another program changed the file, the message offers **Compare** and **Overwrite**.

**Retry as Admin…** (**Retry as Sudo…** on macOS and Linux) saves a file that you may not change yourself. The system asks for permission, and only this one file is written.

**File > Duplicate Workspace** opens the same folders in a second window with its own tabs and layout. When you close it, Code GPUI asks whether to save it.

**Workspaces: Remove Folder from Workspace…** and **Workspaces: Open Workspace Configuration File** are new in the Command Palette.

New commands for your own shortcuts open files, folders and workspaces in a new window.

## 0.463.0

Shows a box below the line where an exception stopped the program, as in VS Code, with its name, message and stack trace. Files and pages in the trace are links. Escape or a button closes it, and another button copies its text.

Adds `Debug: Toggle Exception Breakpoints` to turn the exceptions of a debugger on and off in one list. They stay in Breakpoints after the program, so that you can choose before the next start.

Supports the modes of a debugger, such as breakpoints in hardware. **Edit Mode…** in the menu of a breakpoint or an exception and the row **Mode…** in the input for a breakpoint change it, and the list shows it.

Shows breakpoints as a tree with `debug.breakpointsView.presentation` or a button above the list. Each file has a row that turns its breakpoints on or off or removes them, and each breakpoint shows the text of its line.

## 0.462.0

With several bars that had the keyboard before, **Shift+F10** or the menu key could open a menu at the wrong one. Now only the bar with the keyboard counts.

## 0.461.0

**Format Notebook** (Shift+Alt+F, on Linux Ctrl+Shift+I) formats all code cells with the formatters of extensions, in one step to undo. In the text of a cell the same keys are **Format Cell**.

Before a save, a notebook can be formatted, get code actions, and lose spaces at the ends of lines.

The status bar shows the indentation of cells. It is found in the text, as for files. A click changes it or converts all cells.

**Comment Selected Cells** (Ctrl+/ in the list) puts whole cells into comments.

Fixed for files too: a formatter that names a line after the last one works.

## 0.460.0

**All languages of VS Code** are now part of the editor. SQL, Dockerfiles, Java, C#, Ruby, PHP, Lua, PowerShell, Swift, LaTeX, diffs and dozens more open with their name, comments, brackets, indentation and colors, without an extension. The colors are the same as in VS Code.

The **list of languages** shows all of them with their real names. Type a name or the ending of a file. **Configure File Association** gives all files with an ending a language, and **Auto Detect** goes back to the usual one. Files without an ending get their language from the first line, such as `#!/usr/bin/env python3`.

`files.associations` works right away in open files, and without the extension host.

17 languages have the **snippets** of VS Code, also under **Surround with Snippet** and **Fill File with Snippet**. Languages start with their usual settings: Go and makefiles use tabs, and Markdown wraps long lines.

Files in languages without a parser of the editor **fold** by their indentation, and between markers such as `#region` and `#endregion`. **Fold All Regions** and **Fold All Block Comments** work there too.

Files of snippets have a language of their own, so they can have comments.

The guide to [languages](docs/languages.md) lists them all.

## 0.459.0

Messages now look and work as in VS Code. Up to three are visible in the corner. A long one shows its first line and opens with a click. Buttons, links, the sender and a menu are part of it.

The bell in the status bar opens the **list of notifications**, which keeps every message until you clear it. A dot on the bell tells that something is new. <kbd>⌘K ⇧⌘N</kbd> or <kbd>Ctrl+K Ctrl+Shift+N</kbd> does the same.

The keyboard reaches everything in a message: arrows, <kbd>Home</kbd> and <kbd>End</kbd> go through the list, <kbd>Tab</kbd> goes to the buttons, <kbd>Delete</kbd> clears a message.

**Do Not Disturb** keeps messages in the list, for all or for single extensions. Errors still appear.

Questions of extensions that can wait are messages with buttons now, not a list at the top of the window. They stay in the list until you answer them.

Progress of extensions has a bar and a **Cancel** button in a message. Once you hide the message, the status bar shows how far the work is.

`workbench.notifications.position` moves the list and the bell as well. `workbench.notifications.showInTitleBar` hides the bell in the title bar.

## 0.458.0

<kbd>Ctrl+Space</kbd> at a prompt lists **what can follow**: commands, their subcommands and flags, files and folders. Type on to make the list shorter, <kbd>Tab</kbd> inserts a row, and <kbd>Ctrl+Space</kbd> again shows its details. It works in PowerShell, Bash, Zsh and Fish.

`terminal.integrated.suggest.quickSuggestions` opens the list while you type.

<kbd>Up</kbd> in the first row goes to the last command of the shell, as without the list.

The suggestions come from the extension `terminal-suggest` of VS Code, which now is built in. It knows `cd`, `code`, `git`, `gh`, `npm`, `pnpm`, `yarn` and some more, and all programs, aliases and functions of the shell. Other extensions can add suggestions to your own terminals too, and learn the command line and the folder for that, but never what is on the screen.

Drag an edge of the list to change its size, and use the buttons below it for the most important settings. The guide to the [terminal](docs/terminal.md) lists the keys and all settings.

`terminal.integrated.shellIntegration.enabled` turns off the scripts that tell Code GPUI where commands begin.

## 0.457.0

Comparisons now have the colors of their language on both sides, with the semantic colors of extensions.

Move the mouse over a name in a comparison to see what it is. Mistakes have their wavy lines, and the hover says what is wrong. Links are underlined.

A click puts a cursor into the text, on either side. F12 goes to the definition and Shift+F12 lists the references. Ctrl and a click follow a name or a link. These commands are also in a new right-click menu. A place in the modified file stays in the comparison.

The status bar shows the line and column in a comparison, and **Go to Line** works on its modified side.

Extensions see both texts of a comparison as documents. A text from Git has the address that the Git extension of VS Code gives it.

## 0.456.0

Shift+Tab in the panel or in the secondary side bar goes to the names at the top. The arrow keys, Home and End choose another name, and Enter opens it. **Additional Views** is the last item if some names have no room.

Tab reaches the buttons and links of empty views. Press Enter or Space to use one. When the button is gone because the view has content, the view keeps the keyboard.

Shift+F10, or the menu key, opens the menu of an icon, a name or the header of a view. The menu opens below that item, not at the mouse pointer.

Fixed: Enter or Space on the header of a view opened and closed it again at once.

## 0.455.0

MP3, WAV, OGG and OGA files now open with a **player for sound**, MP4 and WebM files with one **for videos**. The browser of the system plays them, and the status bar shows the size of the file.

The player gets nothing but its file: no network, no other files, no playlists. Code GPUI reads the file again when another program changes it.

If the browser can't play what is in a file, a message **names the codec** and offers to open the file with another program. A file that can't be played at all can be opened as text.

`mediaPreview.video.autoPlay` starts videos at once, without sound. `mediaPreview.video.loop` starts them again when they end.

The tab with all images of a folder now **shows videos** too.

Pages of extensions can now read parts of a local file. Sound and videos need that to go to another position.

## 0.454.0

**Help: Report Issue…** opens a form for a bug, a performance issue or a feature request, about Code GPUI or about one of your extensions.

The form collects versions, the system, active extensions and, for a slow app, processes and the number of files. The last lines of the log are there if you tick them. You can leave out each part.

The whole text is below the form while you write. Nothing leaves the computer until you copy the text or open the page in the browser, and you send it there yourself.

Reports about an extension go to the page that the extension names. If a page can't take the text from Code GPUI, it asks whether to copy the text for you to paste.

Extensions can open the form and fill in a part of it, as in VS Code. Code GPUI asks before that replaces a report that you have begun.

Running Extensions, Extension Bisect and Troubleshoot Issue lead to the form.

`docs/developer-tools.md` has a chapter about it.

## 0.453.0

Press Shift+F10 or the Menu key to open a context menu without the mouse. In an editor it opens at the cursor, and in a list at the selected row. **Show Editor Context Menu** does the same for the editor.

This works in Explorer, Open Editors, Search, Problems, Source Control and the trees of extensions, also when the row or the cursor is out of sight.

Search the page of an extension with Ctrl+F. It finds text in **Details** and **Changelog**, marks all matches and goes from one to the next with Enter and Shift+Enter.

**Developer: Reload Webviews** loads the pages of extensions again. They keep the state that they saved.

## 0.452.0

Drag an icon, a tab or the title of a side bar to another bar, or along its own bar to change the order. A line shows where it goes.

Drag the header of a view onto a bar to give the view a place of its own, or onto another view to put it before or after that one. An icon dropped on a view brings all its views along. Wait above an icon for a moment to open it while you drag.

Right-click an icon or a tab and choose **Hide** to take it out of its bar. A right-click on a bar lists everything that belongs there, so you can bring it back. **Hide Badge** hides the number.

**Ctrl+K** followed by an arrow key moves the view you work with before or after its neighbor. On macOS, press **⌘K** first.

An empty panel or side bar says that you can drag a view there.

## 0.451.0

PHP files have suggestions, parameters and descriptions for the functions of PHP. With PHP on your computer, a file is checked for mistakes when you save it or while you write.

Links to servers on this computer, such as `http://localhost:3000`, can open in a tab of the editor instead of your browser. Turn on `workbench.browser.openLocalhostLinks` for that. With `workbench.externalUriOpeners` you choose this for other addresses.

Extensions that open a page with the Simple Browser of VS Code get a browser tab.

## 0.450.0

**Developer: Open Process Explorer**, also in the Help menu, shows what Code GPUI has started as a tree: the extension host, terminals, tools of extensions and all below them, with CPU, memory and process number.

The names say what a process is: a terminal has its title, and the parts of a web view have the names that Code - OSS gives them. Point at a row for the whole command.

**Kill Process…** in the menu, or Alt+E, asks before it stops a process. It stops only what Code GPUI started, and never a different process that got the same number.

Copy one row or the whole tree, or attach a debugger to a Node.js process from its menu.

`docs/developer-tools.md` has a chapter about it.

## 0.449.0

Press **Alt+F2** (**Shift+Alt+F2** on Linux) to read what you are at as a plain text, line by line: a hover, an inline suggestion, a notification, a comment, the output of a terminal, the debug console, the changes of a comparison or the output of notebook cells. **Alt+]** and **Alt+[** go to the next and the previous one, and **Ctrl+Shift+O** lists the places in the text.

Press **Alt+F1** (**Shift+Alt+F1** on Linux) for help about the part of the window that has the keyboard, with your own keys. **Alt+K** lists the commands of the help that have no key yet, and **Alt+A** the others, to change them.

New output of a terminal appears while you read it, and **Alt+Up** and **Alt+Down** go from command to command. `terminal.integrated.accessibleViewPreserveCursorPosition` comes back to the line where you were, and `terminal.integrated.accessibleViewFocusOnCommandExecution` opens the output when a command runs.

A screen reader now hears notifications and inline suggestions, and how to get help or a text to read. The settings under `accessibility.verbosity` turn these hints off one by one, and **Alt+F6** in the view does it for what you read.

`accessibility.hideAccessibleView` keeps the view out of sight, for example while you share the screen, and `accessibility.accessibleView.closeOnKeyPress` keeps it open when you type.

## 0.448.0

Make a repository of an open folder with **Initialize Repository** in Source Control, or clone one with **Git: Clone**. The status bar shows how far a clone is, and the button beside it stops it.

Work on two branches at a time with worktrees: create, open and delete them from the Command Palette or from the menu of Source Control.

**Git: Open File (HEAD)** shows a file as it is in the last commit. **Git: Add to .gitignore**, **Git: Rename** and **Git: Delete** work with the file in the editor.

Open all changed files at once, close all comparisons, or close all files without changes.

If a branch is checked out in another worktree, a question offers to open that folder.

Choose the Git program with `git.path`, or turn Git off with `git.enabled`. `git.autorefresh` and `git.decorations.enabled` turn off only a part.

## 0.447.0

**Open in Images Preview** in the Explorer shows all images of a folder in one tab: one large, and all others as a row of small ones below.

The menu entry is there for images, folders and several selected files. The arrow keys, the small images and the arrows at the sides go to another image. Zoom and copying work like in the tab of one image, and **Download** saves a copy.

The small images are read only when they come into sight, so large folders open quickly.

The setting `imageCarousel.explorerContextMenu.enabled` removes the menu entry.

## 0.446.0

**Developer: Show Running Extensions** opens a page with every extension that has started: why it started, how long that took and which errors it did not catch.

Record a CPU profile of the extension host from that page or the Command Palette. Each extension then shows its share, and the profile can be saved as a file.

When an extension keeps the extension host from responding, Code GPUI records what it does and names it. The page shows a frozen host while it is frozen.

An error that an extension does not catch counts for that extension and no longer ends the extension host.

**Developer: Debug Extension Host** opens an address on this computer for a Node.js debugger, and **Developer: Measure Extension Host Latency** says how fast the host answers.

**Help: Start Extension Bisect** finds the extension that causes a problem by turning off a half of them again and again.

**Help: Troubleshoot Issue…** finds out if a problem comes from an extension, from your settings and shortcuts, or from Code GPUI.

The guide to [tools for extension authors](docs/developer-tools.md) has two new chapters.

## 0.445.0

**NPM Scripts** in the Explorer lists the scripts of every `package.json`, and runs them with a click on a button. The scripts are in **Tasks: Run Task** too, and a hover in the file has links to run them. Dependencies show what they do and their latest version. Gulp, Grunt and Jake tasks can be listed as well.

`settings.json`, `keybindings.json`, `launch.json`, `tasks.json`, `extensions.json`, `mcp.json`, snippets and `.code-workspace` files have suggestions, descriptions and checks. They know the settings, commands, debuggers and tasks of this editor and of your extensions.

A debugged server can open its page as soon as it is ready, in your browser or in a tab of the editor, or start another configuration. Use `serverReadyAction` in `launch.json`.

**Preferences: Import Profile** can read a profile from a gist on GitHub without an account.

Trees of extensions have a **Collapse All** button if they ask for it. Names in them keep their room when the side bar is narrow.

Extensions can open pages of servers on this computer that have no certificate, after you agree.

## 0.444.0

The cells of a notebook have the features of their language, like files: problems below the text, inlay hints, code lenses, links, semantic colors, bracket colors and guides. You see them in all cells on the page, before you click one.

In the text of a cell, suggestions, parameters, hovers, definitions, references, renaming, quick fixes, formatting, linked names, and the commands for lines, comments and several cursors work with the keys and the right-click menu that you know from files.

**Problems** lists each cell as its own file, such as **plan.ipynb • Cell 3**. A click or F8 goes to the cell.

Definitions and references lead from one cell to another, and a new name changes all cells that an extension names.

JavaScript, TypeScript, CSS, HTML and JSON work in cells without an extension. As in VS Code, a cell doesn't know the names of other cells for them, and **Problems** has only mistakes in the syntax of JavaScript and TypeScript.

Extensions see each code cell on the screen as a visible text editor, and the one with the cursor as the active one.

## 0.443.0

**File → New File…** starts a text file, a Jupyter notebook, or what else extensions offer. Type a name to make a file with that name.

**View: Reopen Editor With…** switches between a notebook and the text of its file. Notebooks open again after a restart.

**Find** and **Replace** work in notebooks. One box looks through the source of all cells, formatted Markdown, printed text and errors. It has case, whole word, regular expressions, preserve case, find in selection and filters for the kinds of text.

**Replace All** changes all cells in one step to undo.

`notebook.find.filters` sets where a search looks at first.

## 0.442.0

Each part of the window can show almost every view. Put the terminal in a side bar, Explorer in the panel, or Problems beside the terminal.

Right-click an icon or a tab and choose **Move To** to move it with everything in it. **View: Move View** and **View: Move Focused View** move a single view, to a place of its own or in with others.

**View: Move Panel Views To Secondary Side Bar** moves all tabs of the panel, and **View: Move Secondary Side Bar Views To Panel** moves them back.

**Reset Location** in the menus, **View: Reset Focused View Location** and **View: Reset View Locations** return views to where they belong.

Moved views keep their content and their shortcuts. The places belong to your profile, so all its windows and folders share them.

## 0.441.0

All **color themes and file icons of VS Code** are now part of the editor. The list has 19 themes from Dark 2026 to Tomorrow Night Blue, in groups for light, dark and high contrast. They need no extension and no extension host.

A new window starts with **Dark 2026** and the **Seti** file icons, as VS Code does. Minimal, Modern and Modern Color are in the list of file icons too. The lists of file icons and product icons now show each row in the window while you move through them.

While your system uses **high contrast**, the window does too. `window.autoDetectHighContrast` turns this off. `workbench.preferredHighContrastColorTheme` and `workbench.preferredHighContrastLightColorTheme` choose the themes for it.

**High contrast themes** now draw their lines in all parts of the window: around views, buttons, fields, menus, tabs and the selected row, and dashed around the row under the pointer.

`workbench.colorCustomizations` and `editor.tokenColorCustomizations` take the names of the new themes, earlier names such as `Default Dark Modern`, and font styles for the groups of code. A color that isn't set now gets the usual value of VS Code for this kind of theme, derived from the colors that you did set.

A theme file from **Developer: Generate Color Theme From Current Settings** now has all rules for code of the active theme.

The guide to [themes and icons](docs/themes.md) lists them all.

## 0.440.0

A box in front of a color in the text shows how it looks. It replaces the colored background behind the text.

Rest the mouse on a color or click its box to pick another one. The picker changes shade, opacity and hue, goes through the ways to write a color, and goes back to the color from before. Each change is one Undo.

**Show or Focus Standalone Color Picker** opens a picker at the cursor in any file. It replaces the color at the cursor, or writes a new one at every cursor.

Colors as in CSS have a box in any file whose colors no extension knows.

The settings `editor.colorDecoratorsActivatedOn`, `editor.colorDecoratorsLimit` and `editor.defaultColorDecorators` work and are in Settings.

The new guide to [colors](docs/colors.md) shows how to pick and add colors.

## 0.439.0

Right-click an image in a Markdown preview to copy or open it. On the front matter, the menu leads to the setting that shows or hides it.

Webviews and custom editors have a context menu with **Cut**, **Copy** and **Paste** instead of the menu of the browser. Extensions can add commands for the element under the pointer with `webview/context` and `data-vscode-context`.

Extensions can open files that aren't text. The editor says so and offers **Open Anyway**, where before there was only an error.

## 0.438.0

Changed **images are compared side by side**: in Source Control, for commits in the Timeline, with Compare Selected, with `code-gpui --diff`, and when an extension opens a comparison.

Each side has its own zoom. The commands and the status bar are about the side that was used last. Drag the line between the images, or double-click it to put it back in the middle.

New and deleted images show their only version. If Git LFS has not fetched an old version, its side says so.

The setting `workbench.diffEditorAssociations` chooses the editor for comparisons, for example to compare SVG files as text.

## 0.437.0

PNG, JPEG, GIF, BMP, ICO, WebP, AVIF and SVG files now **open as images**. Animations play. The image is shown whole at first, with squares behind transparent parts, and Code GPUI reads it again when another program changes the file.

**Zoom** with a click, with <kbd>Ctrl</kbd> and the mouse wheel, by command, or choose a size in the status bar, which also shows the dimensions and the size of the file. Pixels stay sharp from 300 % on. Large images scroll with the wheel, the scroll bars and the keys.

<kbd>Ctrl+C</kbd> **copies the image**, and Save As makes a copy of the file.

**SVG files** open as images too. A button in the title of the editor switches to their source text and back. Scripts in them never run, and nothing that they link to is loaded.

The setting `workbench.editorAssociations` chooses the editor for files by their names. **Reopen Editor With…** lists the image preview beside the editors of extensions.

Images can be split, duplicated into other groups, reopened after closing, and come back with their zoom when the window opens again.

The new guide to [images](docs/images.md) lists the keys and the limits.

## 0.436.0

Code GPUI now comes with some of the small extensions of VS Code. They are listed with `@builtin`, load when they are needed, and can be turned off one by one. The new [guide](docs/built-in-extensions.md) describes them.

Files with conflict markers show both sides in color, in any editor. Actions above each conflict accept the current change, the incoming one or both, or compare them. **Merge Conflict** in the Command Palette has more, such as **Next Conflict** and **Accept All Incoming**.

**Find All References** (Shift+Alt+F12) and **Show Call Hierarchy** (Shift+Alt+H) list their results in a view of the side bar. It has a history, and F4 goes to the next place. **Types: Show Type Hierarchy** does the same for classes. The lists below the line are still there, as **Peek References**, **Peek Call Hierarchy** and **Peek Type Hierarchy**.

The manifest of an extension has suggestions, descriptions and checks for everything that VS Code allows in it. Color themes, icon themes and language configurations have them too. Extensions can bring JSON schemas for their own files.

Commit messages, `git-rebase-todo`, `.gitignore` and saved searches have colors and links.

Extensions can change the default of a setting, also for one language, with `configurationDefaults`. Settings shows such values as "Default".

Trees of extensions show icons and highlighted text. Extensions can put text before or after a decorated range, and can read files without opening a tab for each of them.

Suggestions in JSON, CSS and HTML also appear when you type fast.

## 0.435.0

Paste an address over a selected word in a Markdown file to make a link of it. Pasted pictures become files next to the document and appear as images. Copied image, video and audio files work the same way, and other files become links. `markdown.copyFiles.destination` chooses the folder and the name.

Drop a file into Markdown text with Shift to insert it as a link or an image. **Insert Link to File in Workspace** and **Insert Image from Workspace** let you choose files in a dialog.

Set `markdown.updateLinksOnFileMove.enabled` to `prompt` or `always` to update links when you move or rename a file or a folder in the Explorer. Press F2 on the address of a link to move the file and change all links to it.

**Find File References** in the menu of a file lists the links to it.

**Extract to link definition** now asks for a name. **Organize link definitions** sorts the definitions and removes the ones that nothing uses.

Links that lead nowhere have a quick fix that leaves the address out of the check. The language status turns the check on and off.

Links to `http` sites and mail addresses in text now open after a question. A link to a folder shows it in the Explorer.

## 0.434.0

The status bar shows how far your branch and its remote are apart, such as `1↓ 2↑`. Click it to sync. If the branch is not on the remote yet, click the cloud to publish it.

The branch in the status bar has a `*` for changed files, a `+` for staged ones and a `!` while a merge or a rebase waits.

If there is nothing to commit, the button in Source Control says **Sync Changes** or **Publish Branch**. Choose the buttons with `git.showActionButton`.

With `git.autofetch` the editor looks for new commits on the remote by itself.

Protect branches with `git.branchProtection`. They have a lock, and a commit to one of them can go to a new branch instead.

Extensions that use the Git API see the remotes and how many commits a branch is ahead or behind.

## 0.433.0

Work with branches in Git as in VS Code. **Git: Checkout to…** lists branches, branches of the remotes and tags with their last commit. Type a new name to create a branch. If your changes are in the way, stash them, take them along or discard them.

Create a branch from anywhere, rename and delete branches, also on the remote. Merge, rebase and cherry-pick, and go back if there are conflicts.

**Git: Pull**, **Push** and **Sync** use the login, the hooks and the configuration of Git on your computer. There are commands for all remotes, for another branch or remote, with a rebase, and for tags. New branches are published after a question.

**Git: Push (Force)** needs `git.allowForcePush` and asks first. It refuses if somebody else has pushed since your last fetch.

Stash everything, only what is staged, or new files as well, with a message. View, apply, pop and drop stashes.

New branches can get a prefix, a pattern that names have to match, or a random name. 25 new settings are in the new [guide to branches](docs/branches.md).

Extensions can run all these commands with their usual IDs, and name the branch or commit.

## 0.432.0

Code GPUI can tell with a sound, or let a screen reader say, what is easy to miss without looking: errors, warnings, folded lines and breakpoints on the line of the cursor, inline suggestions, tasks, commands and bells in terminals, notebook cells, stops at breakpoints, changes in comparisons, code actions, long operations, and saved or formatted files.

By default this happens only while a screen reader is in use. On Windows the app notices Narrator and other readers. Press **Shift+Alt+F1** (**Shift+Alt+F4** on Linux) to switch it on or off yourself, or set `editor.accessibilitySupport`.

**Help: List Signal Sounds** plays every sound and lets you choose which ones you want. **Help: List Signal Announcements** does the same for the texts.

Set `accessibility.signalOptions.volume` for the volume, and `accessibility.signalOptions.debouncePositionChanges` to hear nothing about lines that you only pass.

**Preferences: Open Accessibility Settings** shows all of these settings. The new [guide to accessibility](docs/accessibility.md) explains them.

## 0.431.0

**Developer: Inspect Editor Tokens and Scopes** opens a card at the cursor. It has the language, colors and contrast of a token, what extensions say about it, its TextMate scopes with the rule of the theme, and its place in the syntax tree.

**Developer: Inspect Context Keys** lists what `when` conditions can ask for in the part of the window that you click.

**Developer: Toggle Keyboard Shortcuts Troubleshooting** logs which shortcut each key found, under which condition and from where.

**Developer: Toggle Screencast Mode** shows keys, commands and mouse clicks over the window. Six `screencastMode.*` settings change the text, its size and place, how long it stays and the circle around the mouse.

**Developer: Log Storage Database Contents** and **Developer: Log Working Copies** list what is stored for extensions and which files have changes. Stored values stay out of the log.

**Developer: Startup Performance** is now a document that covers the window and the extension host, with a table of what each extension took.

The guide to [tools for extension authors](docs/developer-tools.md) explains them.

## 0.430.0

The status bar shows the project of a JavaScript or TypeScript file and the version of TypeScript behind `{}`. Open the project's file or choose another version there.

**TypeScript: Select TypeScript Version...** can use the TypeScript of your workspace. It only runs in a trusted workspace after you chose or allowed it.

New commands restart the server, reload projects, open the server's log and go to `tsconfig.json`.

**Find File References** in Explorer lists the files that import a file. **Go to Source Definition** leads to the code behind a file with types.

The closing tag appears as you finish a tag in JSX and TSX files.

Each `tsconfig.json` has tasks to build and to watch the project, without a `tasks.json`. Their problems include files that aren't open.

Settings give the server more memory, turn on its log, and choose how it watches files. Types are only downloaded after you turn on `js/ts.tsserver.automaticTypeAcquisition.enabled`.

## 0.429.0

**View: Toggle Window Always on Top** keeps a window above those of other apps. Separate editor windows have a pin for it. Both remember it at the next start. Windows only.

Code GPUI asks before a group of folders without a workspace file is lost. **Save** writes the file and takes your tabs and unsaved text along. Turn off `window.confirmSaveUntitledWorkspace` to skip the question.

Set `window.openWithoutArgumentsInNewWindow` to `off`, and starting Code GPUI again brings the window you used last to the front.

`window.border` colors the thin line around the window on Windows 11, or hides it. By default it follows your theme.

The title bar starts with an icon on Windows and Linux. With `window.doubleClickIconToClose`, two clicks on it close the window.

**Shell Command: Install 'code-gpui' command in PATH** makes the command available in every terminal. It shows what it will change and asks first.

**Developer: Reveal User Data Folder** opens the folder with your settings.

The [guide to windows](docs/window.md) has the details.

## 0.428.0

`.ipynb` files open as notebooks. The app uses the `ipynb` extension of Code - OSS to read and save them, so ids of cells, metadata, attachments and the indentation of a file stay as they are. Set `codeGPUI.notebooks.enabled` to `false` to open them as text.

A file that can't be read shows why, with **Try Again** and **Open in Text Editor**.

Printed text and errors have their colors. Web addresses, files, and the lines in the stack of an error are links.

HTML, SVG and JavaScript outputs run in pages of their own if you trust the workspace. PNG and JPEG images can be larger than before, and a cell shows up to 500 outputs.

The **…** button beside an output, or a right-click, copies it, opens it in an editor, saves an image, or shows another form of it. **Notebook: Save Mimetype Display Order** keeps your choices for all notebooks.

`notebook.output.minimalErrorRendering` shows only the name and message of an error until you ask for more. `notebook.output.linkifyFilePaths`, `notebook.consolidatedOutputButton` and `notebook.displayOrder` are new too.

Cells show the number of their last run, and Markdown cells show attached and local images.

## 0.427.0

**Undo** after a rename, a refactoring or **Replace All** in several files asks whether to undo it in all of these files or only in this one. **Redo** makes the change again in all of them.

Files that were closed in the meantime open in a tab with the text from before, so that you can save them.

If one of the files has changed since then, only the file in front of you goes back, and a message names the others.

## 0.426.0

Open as many windows for your editors as you like. Move or copy one editor, or a whole group, from the menu of a tab or of the tab bar. A window has tabs, so several files fit into it, and unsaved and untitled documents can go there too.

Copies show the same text everywhere. Type and save in any window, and the others follow.

**New Empty Editor Window** starts with a list of your open files. The **+** button in every editor window shows the same list, with **Open File…** and **New File**.

**Compact mode** hides the tabs of a window and leaves the room to the text.

After a restart, all windows with moved editors come back. **Restore Editors into Main Window** brings everything back at once.

**Toggle Editor Type** and **Reopen Editor with Text Editor** switch a file between the text and an editor of an extension without a list.

Hold Alt and click the close button of a tab to close the others in its group. The **…** menu beside the tabs now turns preview editors on and off.

The [guide to editor windows](docs/editor-windows.md) has the details.

## 0.425.0

New files that you have not saved get the features of their language as soon as you choose one: suggestions, parameters, hovers, links, definitions, references, renaming, quick fixes, formatting, problems, semantic colors, inlay hints, code lenses, linked names, folding and **Outline**. JavaScript, TypeScript, JSON, CSS and HTML work there without an extension.

Files that an extension fetches from elsewhere, such as from a server or an archive, get the same features. Definitions and references lead from one of them to another, and the view below a line shows places in files that are not open.

Extensions see new files as documents. They can read and change them, color their text, choose their language and ask to save them.

The status bar shows the position, indentation and language of files from extensions. Their right-click menu has the commands of other files, and you can choose another language for them.

`breadcrumbs.showInUntitledFiles` shows symbols in the breadcrumbs of new files.

## 0.424.0

The Markdown preview is now the one of VS Code. The editor and the preview scroll together in both directions, code blocks have colors, and links to headings and other files work. The [Markdown guide](docs/markdown.md) lists the commands and settings.

Ctrl+Shift+V (Cmd+Shift+V on macOS) turns an editor into its preview and back. **Open Locked Preview to the Side** keeps a preview on one file, and you can have several.

A preview runs no scripts and loads only secure content. If something was blocked, the page says so, and **Change Preview Security Settings** offers other levels.

Use your own style sheets with `markdown.styles`, and choose the font, its size and the line height. Extensions can add styles, scripts and Markdown syntax to the preview.

Press Ctrl+F (Cmd+F on macOS) to find text in a preview. The same widget works in the pages of extensions that ask for it.

Links in the pages of extensions now open. A link to a web site asks before it leaves the app.

## 0.423.0

JavaScript and TypeScript now use VS Code's own extension with TypeScript 5.9.3 and its server. The [guide](docs/typescript.md) lists what you can set.
Suggestions can insert a whole call with a field for each parameter (`js/ts.suggest.completeFunctionCalls`), and write a comment with all parameters after `/**`.
Choose the quotes, paths and endings of new imports, sort them, or remove only those that aren't used.
`js/ts.format.*` decides where spaces, braces and semicolons go.
Hints show names of parameters and types in the code. Lines above functions and interfaces count references and implementations. Both are off until you choose them.
Rename or move a file in Explorer and the editor asks whether to update imports, with **Always** and **Never**. The changes stay unsaved.
Settings with the old names (`javascript.*`, `typescript.*`) still work. **Settings** lists settings that were replaced only where you have set them. That is true for all extensions.

## 0.422.0

Commit in Git as in VS Code. **Commit** offers to stage everything if nothing is staged, asks about files that are not saved, and has a menu to amend the last commit or to push or sync afterwards. **Git: Undo Last Commit** puts the message back into the field.

Stage, unstage or discard a file, a folder of the tree or a whole group with one button. Discarded untracked files go to the Recycle Bin or the Trash.

Stage, unstage or revert the selected lines of an editor with Ctrl+K Ctrl+Alt+S, Ctrl+K Ctrl+N and Ctrl+K Ctrl+R.

`git.untrackedChanges` shows new files with the others, in a group of their own or not at all. `git.countBadge` decides what counts for the number on the icon.

`git.inputValidation` shows a note below a message with lines that are too long, with a link that breaks them. A commit template of the repository waits in the field.

`git.postCommitCommand` pushes or syncs after each commit. Settings for signing, signing off, skipped hooks and a check for problems are there too, 26 in all. The new [guide to commits](docs/commits.md) lists them.

Extensions can run all these commands with their usual IDs, for a file, a change or a repository.

## 0.421.0

**Refactor Preview** shows what a rename or another refactoring will change before any file changes. Type the new name and press **Shift+Enter**, or press **Ctrl+Enter** on an entry in the list of refactorings and fixes.

Take the check off files or single changes to leave them out, and click a row to compare a file before and after. **Apply** makes the checked changes, **Discard** makes none.

Extensions can ask you to confirm some of their changes. These now appear in the preview without a check, sorted by file or by type, instead of a question for all of them together.

A refactoring that changes several files now saves them, and closes those that were not open before. Set `files.refactoring.autoSave` to `false` to keep them open and unsaved. `editor.rename.enablePreview` turns off **Shift+Enter** in a rename.

The new guide to [rename and refactor](docs/refactoring.md) lists the keys and settings.

## 0.420.0

Move through the list of color themes and the window shows each one after a moment. **Enter** keeps it and **Escape** goes back. Light, dark and high contrast themes have their own groups, and **Install Additional Color Themes...** searches Open VSX for more.

**Preferences: Toggle between Light/Dark Themes** changes between two themes that you choose in Settings. With `window.autoDetectColorScheme` the window follows the light or dark mode of the system.

**Developer: Generate Color Theme From Current Settings** opens all colors that you see now as a new theme file. **Developer: Preview Color Theme File** shows the colors of the theme file in the editor, saved or not. The [guide to color themes](docs/themes.md) has the details.

When several extensions can format a file, **Format Document** offers to choose the default for its language. **Format Document With...** and **Format Selection With...** use another one once. Without a formatter, **Format Document** offers to search Open VSX for one. The language status shows a default that is missing.

**Enter** on a setting that opens a list, such as the encoding or a theme, no longer closes the list at once.

## 0.419.0

Long lines can now wrap in every file, or only in one language: set `editor.wordWrap` to `on`. `editor.wrappingIndent` chooses where the next rows begin, and `editor.wordWrapIndicator` shows an arrow at the end of each row that goes on.

**Alt+Z** now changes only the file in front, in all its editors and in its separate window. A second press goes back to the setting. The choice ends when you close the file, and is no longer kept after a restart.

Colors like `#ff6633` or `rgb(255, 102, 51)` have their color as background in every language, not only where an extension reports them. Set `editor.defaultColorDecorators` to `never` to turn this off, or to `always` to have it next to the colors of an extension.

## 0.418.0

A very long line no longer takes the colors from the rest of a file in a language from an extension. Set `editor.maxTokenizationLineLength` to choose how long a line can be before its extension leaves it plain.

## 0.417.0

The panel has the tabs that extensions add to it, with their names, icons and badges. They are there as soon as the extension is installed, and the extension starts when you open one.

Several views in one tab stand side by side, or one above the other if the panel is at the left or right. Drag the edge between two of them to resize them, and click a header to close or open one. The workspace remembers both.

**View: Move View** and the menu of a view can move views of extensions into the panel and out of it.

Tabs of the panel without room are behind the button **Additional Views**.

Set `workbench.view.showQuietly` to `{ "workbench.panel.output": true }` to keep Output closed when an extension shows a channel. An icon in the status bar opens it.

Shortcuts can ask for `view.<id>.visible`, `activePanel`, `activeViewlet` and `activeAuxiliary`. Conditions with a dot in the name of a key now work.

## 0.416.0

The **Comments** view now groups discussions by file. Each one shows its author, age, first line and the number of replies. Filter by text, author or file name, hide resolved or unresolved discussions, and sort by position or by the last change. The arrow keys work in the list.

Expand or collapse all comments at once, only those that you see, or only those that are not resolved. **Comments: Toggle Editor Commenting** hides comments in editors. Zen Mode starts without them.

Collapsing a discussion asks before it drops text that you didn't send. Before, a new discussion without a comment stayed behind when you collapsed it.

A discussion in the editor is now only as high as its comments, up to a limit. Turn off `comments.maxHeight` to see long discussions without scrolling.

**Alt+F9** and **Shift+Alt+F9** go to the next and previous discussion of a file without test coverage.

All settings for comments are now in Settings.

## 0.415.0

Keep several sets of settings and keyboard shortcuts, and give each window its own. **Profiles: New Profile...** opens the new **Profiles** page. Start empty, or copy what another profile has. Each profile can share its settings or its shortcuts with Default.

**Profiles: Switch Profile...** changes the profile of the window and starts its extensions again with the new settings. A folder keeps the profile that it was last open with. The icon of the profile, or its first two letters, shows at the bottom of the activity bar.

**New Window with Profile...** and **New Window with Temporary Profile** open an empty window. A temporary profile is deleted along with its last window. At the start, use `code-gpui --profile NAME` or `--profile-temp`.

The page also renames, copies and deletes profiles and shows the folders that use them. Deleting there asks first. **Delete Profile...** shows a list to check.

In a window with settings of its own, **Apply to all Profiles** beside a setting shares it. `window.newWindowProfile` names the profile for new windows, and `${profileName}` stands for it in `window.title`. The [guide to profiles](docs/profiles.md) has the details.

## 0.414.0

Write your own snippets. **Snippets: Configure Snippets** opens or creates a file for one language, for all your projects or for the folder. A new file explains the format. Save it and the snippets work right away, also without any extension.

**Snippets: Surround with Snippet…** puts a snippet around the selected text. **Snippets: Fill File with Snippet** starts a file with one and sets its language. Quick Fix offers both. Turn that off with `editor.snippets.codeActions.enabled`.

**Snippets: Insert Snippet** groups the list into your snippets, those of the folder and those of each extension, and it searches descriptions too.

Snippets now use the indentation of your file. Before, a snippet written with tabs left tabs in files that use spaces.

The [snippets guide](docs/snippets.md) explains all of it.

## 0.413.0

With two or more terminals, a list beside them shows each one with its icon and name, as in VS Code. Click a row to look at a terminal and double-click to type there. Rows split and stop terminals, and the keyboard works in the list: press Ctrl+Shift+\ or ⇧⌘\ to go there.

Drag the border of the list to make it wider, or so narrow that it shows icons alone. `terminal.integrated.tabs.location` moves it to the left, and `tabs.enabled` brings back the names in the header of the panel.

A terminal is called like the program that runs in it, no longer like its profile. `terminal.integrated.tabs.title` and `tabs.description` change that with variables such as `${cwdFolder}` and `${sequence}`, the title that a program sets.

**Terminal: Change Icon…** and **Terminal: Change Color…** help to tell terminals apart. Terminal profiles can have an `icon`, a `color` and `overrideName`, and terminals of extensions show the icon and color that the extension chose. The [terminal guide](docs/terminal.md#use-the-list-of-terminals) lists everything.

## 0.412.0

The Debug Console now shows whole lines. Text that a program prints in pieces stays on one line, a line that repeats is there once with a number beside it, and groups of lines open and close. The console keeps ten thousand lines, and the view stays where you are reading while more arrive. The [guide](docs/debugging.md#debug-console) explains all of it.

Type in **Filter** or press Ctrl+F in the console to see only some lines, as in `error, !known`. What you typed yourself always stays. Press Ctrl+Alt+F to go from one place of a text to the next.

Choose lines with the mouse or the arrow keys and copy them with Ctrl+C. For a single value, the debugger can copy more than the console shows. A right-click has **Copy**, **Copy All**, **Paste**, **Collapse All** and **Clear Console**.

Expressions that you typed before are suggested after the ones of the debugger. Turn this off with `debug.console.historySuggestions`.

Enter now always evaluates what you typed, and Tab takes a suggestion, as in VS Code. Set `debug.console.acceptSuggestionOnEnter` to `on` to take it with Enter too.

Long lines wrap unless `debug.console.wordWrap` is `false`. `debug.console.collapseIdenticalLines` and `debug.console.maximumLines` choose how lines are kept.

## 0.411.0

**Test Coverage** now lists folders, files and functions instead of files only. Each row has its percentage and a bar for statements, functions and branches. Open a file to see its functions, and click one to go to it. Sort by location, coverage or name.

The line numbers of a covered file are green for code that ran and red for code that didn't, and the minimap shows the same. Before, the code itself was always colored. **Ctrl+; Ctrl+Shift+I** colors it when you want that.

Explorer shows the coverage of files and folders. An optional toolbar above the code has the totals of the file, the uncovered lines and the filter for one test.

**Alt+F9** and **Shift+Alt+F9** go through the lines that didn't run. **Ctrl+; Ctrl+Shift+L** repeats the last run with coverage.

You can close coverage and open it again from Test Results, until the next run.

Coverage works with tools that count past the end of a line. Such code was left out before.

## 0.410.0

**File > New File…** lists everything that you can create: a text file, and the kinds that extensions add. You can also type a name such as `notes.md` and choose its folder.

Set `files.simpleDialog.enable` to choose files and folders in a list inside the window instead of the dialog of the system. Type a path, go up with `..`, or hide names that start with a dot. The list asks before it replaces a file or creates a folder.

**Save As** can now replace an existing file. Before, this failed after you had confirmed it. Local History keeps the replaced text.

**File: Compare New Untitled Text Files** opens two empty documents and their comparison. Paste a text into each one, and the comparison follows. You can also compare documents without a file through their menu under Open Editors.

`files.dialog.defaultPath` is the folder where dialogs start when nothing is open.

Leave large folders out of the search for changes with `files.watcherExclude`, or add linked ones with `files.watcherInclude`.

The [guide to opening files](docs/opening.md) has the details.

## 0.409.0

You can now close a merge and go on with it later. When you close one that you have changed, choose **Save** or **Save with Conflicts**. This writes the result into the file, and Git keeps the conflict. When you open the merge editor again, it starts with that text.

Closing a merge also asks when you have changed nothing but conflicts are left. **Close and Don't Ask Again** turns this question off. **Merge Editor: Reset Choice for 'Close with Conflicts'** turns it on again.

**Open File** in the header of the result opens the conflicted file in an editor of its own. **Merge Editor: Open Base File** opens the common ancestor of both sides, which you can read but not change.

`mergeEditor.diffAlgorithm` chooses how changes are found, and `mergeEditor.showDeletionMarkers` hides the bars where a side has less text. Open merges follow both settings and keep what you have resolved.

## 0.408.0

Each branch can remember its open editors. Turn on `scm.workingSets.enabled`, and switching to another branch opens what you had there, in the same groups. It works for every switch, also in a terminal.

A branch without editors of its own keeps what is open, or starts empty with `scm.workingSets.default`. Editors with unsaved changes always stay open. The [guide to the editors of a branch](docs/branch-editors.md) tells more.

## 0.407.0

Source Control shows the commits of a Git repository as a graph below the changes. Colored lines lead from each commit to the ones it comes from, and badges name the current branch, its remote branch and the usual one. Two more rows stand for commits that you haven't pulled or pushed.

Click a commit to see its files, as a list or in folders, and a file to compare it with the version before. All of it works with the keyboard too. Right-click a commit to copy its ID or its message.

The graph starts from the current branch. Click **Auto** above it to choose other branches and tags, or all of them. A button goes to the current commit, however far down it is.

The graph notices when branches move. If you read further down, it stays where it is and says **Outdated** until you refresh it. Close it with a click on its title, or drag its edge to change its height.

New settings choose how many commits load at a time, whether more come while you scroll, which names have badges, and whether the rows for incoming and outgoing changes show. The [guide to the graph](docs/graph.md) lists them.

## 0.406.0

Press **Ctrl+Shift+F5** to start the running program again. Its tasks run once more, the console is emptied, and the other programs of a compound go on. After a change to the configuration in `launch.json` it runs the new one. The [debugging guide](docs/debugging.md#start-restart-and-leave-a-program) explains it.

An attached program now has **Disconnect** in place of **Stop** in the toolbar, and goes on without the debugger. **Disconnect and Suspend** leaves it paused, and **Terminate Thread** ends one thread, where the debugger can do so.

Changed editors are saved before a program starts, so what you see is what runs. `debug.saveBeforeStart` turns this off, also for one language.

If the task before a program fails, Code GPUI asks whether to start it anyway. `debug.onTaskErrors` answers in advance. A task that takes longer than ten seconds shows a notice in the status bar with a way to go on without it.

**Open 'launch.json'** goes to the configuration that ran last, and writes the file if there is none.

Choose whether a stop takes the focus with `debug.focusEditorOnBreak` and `debug.focusWindowOnBreak`, and what happens at the end with `debug.openExplorerOnEnd`, `debug.closeReadonlyTabsOnEnd` and `debug.confirmOnExit`.

## 0.405.0

Run **Snooze Inline Suggestions** to have no grey text from extensions for a while. Choose from 1 to 60 minutes or type a time. **Cancel Snooze Inline Suggestions** ends the break early, and **Trigger Inline Suggestion** still works in it.

Set `editor.inlineSuggest.minShowDelay` to let grey text appear later after a key. Set `editor.inlineSuggest.suppressInSnippetMode` to `false` to have it in the fields of a snippet, too. **Toggle Always Show Inline Suggestion Toolbar** keeps its buttons on the screen.

Set `editor.dropIntoEditor.showDropSelector` to `never` to insert a dropped file with Shift in the first way, without a question. Set `editor.dropIntoEditor.enabled` to `false` to always open dropped files.

## 0.404.0

You can keep tasks of your own for every folder. **Tasks: Open User Tasks** opens their file, and **Tasks: Run Task** lists them beside the ones of the project. If a project has a task with the same name, its own tasks and launch configurations use that one.

**Tasks: Run Clean Task** and **Tasks: Run Rebuild Task** run the tasks in the groups `clean` and `rebuild`.

Press **Ctrl+Shift+R** in the terminal of a task to run that task again, even if you ran others since.

**Tasks: Show Task Log** opens a log in Output. It says when tasks started, how they ended, and what is wrong with a `tasks.json`.

**Tasks: Open Workspace Tasks** goes to the tasks in a `.code-workspace` file, or helps you to add the first one.

## 0.403.0

The row above the text now also names the symbols around the cursor, such as a class and a method in it, when an extension provides symbols.

Click a folder, the file or a symbol in that row to open a list of what is beside it. Folders open in place, a click on a file opens it, and a click on a symbol goes there. While you move through the symbols with the keyboard the editor shows each one, and Escape brings you back.

**Ctrl+Shift+.** opens the list of the last part and **Ctrl+Shift+;** goes to the row without opening a list. From there the arrows go from part to part, Enter opens a list and Space goes to the symbol. As in VS Code, **Ctrl+Shift+.** no longer runs **Replace with Next Value** in files with breadcrumbs.

**View: Copy Breadcrumbs Path** copies the names of the symbols, such as `Robin.sing`. The menu of the active tab has it too.

Hide breadcrumbs with **View: Toggle Breadcrumbs**, or choose with the `breadcrumbs.*` settings whether folders, symbols and icons show, which kinds of symbols count, and how the list of symbols is sorted.

## 0.402.0

Choose where terminals start with `terminal.integrated.cwd`, for example in a folder inside the workspace. A split starts in the folder of the other shell, and `terminal.integrated.splitCwd` changes that.

With `terminal.integrated.defaultLocation` set to `editor`, new terminals open as editors.

Type `exit` in a shell and its terminal closes, as in VS Code. If the shell ended with an error, a message shows the exit code. Before, the terminal stayed and waited for Enter.

Code GPUI asks before you close an editor with a terminal only while a program runs in it. `terminal.integrated.confirmOnKill` adds the question for the panel, and `confirmOnExit` for the window.

The panel closes with its last terminal. Keep it open with `terminal.integrated.hideOnLastClosed`. The [terminal guide](docs/terminal.md#choose-where-terminals-start) lists all settings.

Fixed: Settings offered a wrong editor for `terminal.integrated.wordSeparators` and `commandsToSkipShell`.

## 0.401.0

Search Editors have more settings. A double-click on a result can open it, open it to the side or only select it. With `search.searchEditor.focusResultsOnSearch` a search ends at the first result, so Enter opens it right away. With `search.searchEditor.reusePriorSearchConfiguration` a new Search Editor starts with the files, options and flags of the last one, also after a restart.

**Search: Open Search Editor** now searches for the selected text when it returns to the last search. Results that you open from the sidebar show the lines around them, unless one of the files has unsaved changes.

Your own shortcuts can open a search that is already filled in, for example for the selected text in the folder of the open file. Extensions can do the same. The [guide to Search](docs/search.md#set-up-search-editors) has an example.

## 0.400.0

The panel has a new view, **Test Results**. It shows the output of a run with its colours and lists the tests beside it, failed ones first. Before, output and messages were one short text below the tests.

Select a test to see each of its messages. If a test expected another value, you see both compared. A call stack shows the code around each place, opens a file with a click, and can run or debug its test again. Up to 32 earlier runs stay in the list.

Click a failed test, or press **Ctrl+; Ctrl+M**, to see its message below the line in the code. **Alt+F8** and **Shift+Alt+F8** go through the messages of a run, **Alt+H** shows the list of results there, and **Escape** closes it.

Type above the tests to filter them by name, or use words such as `@failed`, `@doc` and `!exclude`. **Run All Tests** then runs only what you see.

Tests have the shortcuts of VS Code, for example **Ctrl+; A** to run all and **Ctrl+; Ctrl+E** to debug those that failed. Debugging the last run or its failed tests is new.

`testing.automaticallyOpenTestResults` decides whether a run opens the results, and `testing.automaticallyOpenPeekView` whether a failed test shows its message in the code by itself. The [testing guide](docs/testing.md) lists keys, settings and filter words.

## 0.399.0

Settings now has categories to the left of the list, like VS Code. It opens with **Commonly Used**. A search counts its matches in each category, and one of them can limit the results. Set `workbench.settings.settingsSearchTocBehavior` to `hide` to see only the list while you search.

New commands open the settings of the user, the workspace or one folder, as a page or as JSON. **Open Folder Settings** is also in the menu of a workspace folder in Explorer. **Configure Language Specific Settings...** asks for a language first, and **Open Accessibility Settings** shows what matters for accessibility. Type `@tag:accessibility` to get the same list.

**Open Default Settings (JSON)** lists every setting with its text and default value, including those of extensions. **Open Default Keyboard Shortcuts (JSON)** does the same for shortcuts and names the commands without one. Both documents are read-only.

Press Ctrl+K Ctrl+K in `keybindings.json` or click **Define Keybinding** to record a shortcut. The new rule goes next to the cursor, and Tab moves from the command to the condition.

In the list of settings, Left now goes to the categories. Use Alt+Left and Alt+Right to change the scope. The [guide to settings](docs/settings.md) lists the keys, filters and commands.

## 0.398.0

The merge editor is new. It shows the incoming and the current version next to each other, with the result below. The result starts with every change that only one side made. A border marks each conflict, and the row above it has **Accept Incoming**, **Accept Current**, **Accept Combination** and **Ignore**.

All editors of a merge scroll together, and the same lines are at the same height. Choose **Column Layout** in the **…** menu to have the result between both sides, or show the base at the top or in the center. New merges start with your last layout.

**Accept Combination** joins what both sides changed in the same lines. New commands accept all changes of one side, combine all conflicts, toggle one side of a conflict, or start the result again.

Press F7 and Shift+F7 to go to the conflicts that are left. The header counts them, and the scroll bars show them. **Show Non-Conflicting Changes** also marks changes that only one side made.

You can now complete a merge while conflicts are left. The question says so before anything is saved. Ctrl+Enter completes the merge, and Ctrl+Shift+T goes from one side to the other.

Each side has a button that compares it with the base. The headers name the commits and branches. The [guide to the merge editor](docs/merging.md) explains everything.

## 0.397.0

Output has a filter. Type words to find, separate them with commas, and put `!` before words that you do not want to see. In a log you can also hide messages by level. A window remembers its filter.

**Output: Add Compound Log…** shows several logs as one, in the order of time. **Developer: Import Log…** does the same with log files from elsewhere, and **Output: Remove Output…** takes such a channel away again.

Logs are files now. Open one in an editor, where new messages keep appearing, or in a window of its own. Save a channel, export several logs as one file, or open the folder with the logs. The logs of the last 10 starts stay.

The messages of the app are a log too, with times and levels. **Developer: Set Log Level…** sets the level of one log or of all, and **Set As Default** keeps it for the next start.

Output stops scrolling when you click a line above the last one and goes on when you click the last line. Turn this off with `output.smartScroll.enabled`.

There is a new [guide to Output](docs/output.md).

## 0.396.0

When a file can't be shown as text, its tab now says why and offers what helps. Before, you got a message and no tab.

A missing file has a **Create File** button, and the tab opens the file as soon as another program creates it. A folder can be opened in a new window or shown in Explorer. Files over the limit in `workbench.editorLargeFileConfirmation` ask first. For a binary file, choose the editor of an extension or read it as text. Set `workbench.editor.defaultBinaryEditor` to always use the same editor. The [guide to opening files](docs/opening.md) has the details.

If another program changed a file, saving now also offers **Save As…** and **Revert**. **Compare** shows both versions, and two links above the comparison settle the conflict. If the disk refuses a file, you can try again, save it somewhere else or revert it.

Choose several rows under Open Editors with Ctrl or Shift and the mouse, with Shift+Up and Shift+Down, or with Ctrl+A. Save, Revert, Copy Path and Close then work on all of them. To open an editor to the side, hold Alt instead of Ctrl.

A file that you close and open again keeps its undo steps if it is the same on disk. Set `files.restoreUndoStack` to `false` to turn this off.

`explorer.decorations.colors` and `explorer.decorations.badges` hide the colors or the letters of changed files in Explorer.

## 0.395.0

Turn on `extensions.autoCheckUpdates` to look for updates of extensions when a window opens and every 12 hours. The icon in the activity bar shows how many there are. Nothing is downloaded or installed. The setting is off at first and only counts in your user settings.

Turn on `extensions.closeExtensionDetailsOnViewChange` to close the pages of extensions when you go to another view.

A failed check for updates no longer hides the updates that an earlier check found.

## 0.394.0

The minimap shows the names of regions, such as `// #region Parser`, and of comments with a mark, such as `// MARK: Parser`. A dash in front of a mark's name draws a line above it. Set `editor.minimap.autohide` to hide the minimap until the mouse is there, or until the text scrolls.

An empty new file says how to choose its language. The hint goes when you type or press Escape. Its last link turns it off for good.

The editor asks about files with unusual line ends, which some programs treat as a new line and others do not, and can remove them. Set `editor.unusualLineTerminators` to `auto` to remove them without a question, or to `off` to keep them.

Extensions work in files with these characters. Before, each change of such a file showed an error about JSON, and extensions did not get the new text.

## 0.393.0

Source Control lists all repositories of a window with several folders. Each folder that is in Git has a row, and so has each repository that an extension provides. Folders that are not in Git are left out.

The view and the status bar show the repository of the file in the editor. Click another one in the list to see its changes. To keep one repository, give `scm.setActiveProvider` a shortcut and choose it there. A pin marks it.

Sort the list by discovery time, name or path in **View & Sort**, **Repositories** above the list. Right-click a repository to open a terminal in its folder.

The number on the Source Control icon now counts the changes in all repositories, as in VS Code.

New settings choose the usual order, how many rows the list has, and which terminal its menu offers. The [guide to several repositories](docs/repositories.md) lists them.

## 0.392.0

When you open a trusted folder that recommends extensions you don't have, Code GPUI now asks once in the corner whether to install them. **Install** first shows the IDs that go to Open VSX, then one review for all packages. Nothing is sent or installed before that. **Don't Show Again for this Repository** and `extensions.ignoreRecommendations` turn the question off.

Right-click an extension in the Extensions view to add it to the recommendations of a folder or workspace file, to remove it, or to ignore a recommendation yourself. With several folders you choose one or more of them. Comments in `.vscode/extensions.json` stay.

**Extensions: Configure Recommended Extensions** opens the file of a folder or workspace. **Extensions: Install Workspace Recommended Extensions** installs all that are missing. The list of recommendations now follows changes to these files.

## 0.391.0

The cursor of a terminal can be a block, a line or an underline, and it can blink. `terminal.integrated.cursorStyle`, `cursorWidth` and `cursorBlinking` decide. While you type somewhere else you still see it, as an outline or as `cursorStyleInactive` says. Programs such as Vim can choose their own shape.

Text that is hard to read in a terminal becomes lighter or darker, as in VS Code. Set `terminal.integrated.minimumContrastRatio` to `1` to see the exact colors of the program.

Letters in terminals stay in their columns, whatever font you use. `terminal.integrated.letterSpacing` puts more or less space between them.

A terminal keeps 1,000 lines now, like VS Code. It was 3,000. `terminal.integrated.scrollback` changes the number, also in open terminals.

With `terminal.integrated.enableVisualBell`, a bell appears beside the name of a terminal that rings, for as long as `bellDuration` says. The [terminal guide](docs/terminal.md#change-how-it-looks) has the details.

## 0.390.0

The Problems view can show a table with one row per problem. Click a column to sort by it. The button in the view changes between the tree and the table, and `problems.defaultViewMode` sets how it starts.

Long messages show all their lines, and related places in other files are listed below a problem. Click a place to go there. An underlined code opens the page that explains the problem.

The filter also finds codes and related places, and shows in bold what it found. New buttons hide the files of `files.exclude` and clear all filters. The view says how many problems it shows while some are hidden. A window remembers its filter, its order and its view.

Choose several problems with Shift or Ctrl and copy them with all details or only as messages. Related places can be copied too. A light bulb in the row offers quick fixes.

F8 goes to the next problem from the cursor and shows its message. Alt+F8 stays in the file. Set `problems.sortOrder` to `position` to go from top to bottom instead of starting with errors.

The list scrolls to the file that you open, unless `problems.autoReveal` is off. The status bar counts infos as well, and with `problems.showCurrentInStatus` it shows the problem at the cursor. Click the counts to open or close the view.

`problems.visibility` set to `false` now also removes the lines under problems in editors. The status bar reminds you of it.

There is a new [guide to Problems](docs/problems.md).

## 0.389.0

The Timeline in Explorer now lists the local history of the active file: each save, with the text from before the first one. Click an entry to compare it with the file. Changes can be taken back in this comparison, one by one.

Right-click an entry to compare it with the one before or with any other entry, to open it alone, to restore it, to show it on disk, or to rename or delete it. Hold Ctrl and click to select several. **Local History: Create Entry** keeps the saved text of a file under a name of your choice.

All of this is also in the Command Palette under **Local History**. The commands show a list of entries to choose from. Before, there was one long list of all versions, and you could only compare and restore.

Select two rows of the Timeline and choose **Compare Selected** to see what changed between them. This works for entries, for commits and for rows of extensions that have a resource.

Each file now keeps 50 entries instead of 16, and a workspace up to 2,000 instead of 128. Saves within 10 seconds become one entry. The settings `workbench.localHistory.maxFileEntries` and `workbench.localHistory.mergeWindow` change this. All five settings of local history are now in Settings. The [guide to local history](docs/local-history.md) lists them.

## 0.388.0

Use the trees of extensions with the keyboard: move, open and close rows, select several of them, scroll, or type the first letters of a name. A border shows the row that you are on.

All lists share more keys. **Ctrl+←** closes all folders, **Ctrl+Shift+Enter** adds a row to the selection, **Ctrl+↑** and **Ctrl+↓** scroll, and **Alt+↑** and **Alt+↓** also go to rows that a search in the list does not match. Extensions and your own shortcuts can use the matching `list.*` commands, such as `list.focusParent` or `list.collapseAllToFocus`.

Decide what a click does. With `workbench.list.openMode` a click selects a row and a double click opens it. `workbench.tree.expandMode` does the same for folders, while the arrow in front of a name still needs one click. `workbench.list.multiSelectModifier` makes Alt the key that selects several rows.

**Alt** and a click open a file from Explorer to the side.

## 0.387.0

Keys that a shell uses now reach it, such as Ctrl+B, Ctrl+W, Ctrl+R, Alt with a letter, and the function keys. Before, many of them ran a command of the window instead: Ctrl+W closed the editor behind the terminal. The Command Palette, Quick Open, the panel, tasks, the debugger and moving around keep their keys. `terminal.integrated.commandsToSkipShell` changes this list, `sendKeybindingsToShell` gives the shell everything, and `allowChords` decides about Ctrl+K. The [terminal guide](docs/terminal.md#keys-for-the-shell-and-keys-for-the-window) has the details.

Letters typed with Alt Gr now arrive in terminals on Windows.

Double-click selects a word and triple-click a line. Drag on to add more of them, also beyond the edge of the terminal. Shift and a click goes on with a selection, and Alt selects a rectangle.

Alt and a click moves the cursor of the shell. The right button copies or pastes on Windows and opens a menu elsewhere, as in VS Code, and Shift always opens the menu. New settings decide what the right and the middle button do, and `terminal.integrated.copyOnSelection` copies as soon as you select.

Before several lines are pasted into a shell that would run them at once, Code GPUI shows them and asks. You can paste them as one line. A single line with a break at its end waits for Enter.

## 0.386.0

Moving, renaming or copying a folder on Windows no longer fails because another program, such as a virus scanner, reads one of its files for a moment. Code GPUI now waits up to half a second. If the file stays open longer, the folder stays where it is and a message says so.

## 0.385.0

Variables and Watch work with the keyboard. Walk through the values with the arrow keys, open one with the right arrow, change it with F2, and copy it with Ctrl+C. What you opened stays open after a step. The [debugging guide](docs/debugging.md) has all keys.

Right-click a value for **Copy as Expression**, which copies how to reach it in the program, or for **Add to Watch**. **Copy Value** now has the whole value if the debugger can give it.

Select text in the editor while the program is paused, right-click it and choose **Evaluate in Debug Console** or **Add to Watch**.

**Copy Call Stack** in the menu of a row copies all lines of the call stack as text.

Turn on `debug.showVariableTypes` to see the type of each value. Values that a debugger only reads on request now show an eye, and `debug.autoExpandLazyVariables` reads them at once.

Four new commands, such as **Run and Debug: Focus on Watch View**, open a list and move the keyboard to it.

## 0.384.0

Changes can be shown as a tree. Open the **…** menu above the list and choose **View & Sort**, then **View as Tree**. A folder that holds nothing but another folder shares its row. As a list, changes can be sorted by path, name or status. The window remembers your choice.

The list works with the keys now. Arrow keys move and close or open folders, Enter opens a comparison, and typing jumps to a name. A click leaves the keys in the list. The file in the editor is selected.

The field for the commit message starts with one line and grows as you type. Ctrl+Enter commits and Escape clears it. Up at the start of the text brings back older messages, Down at the end goes on to newer ones. On macOS use Command for Ctrl. A message that you did not commit is still there after a restart.

New settings choose the usual view and order, when buttons and badges show, and how tall the message can get. The [guide to the list of changes](docs/changes.md) lists them all.

The number of changes beside each repository is hidden now, as in VS Code. Set `scm.providerCountBadge` to `auto` to see it.

## 0.383.0

Characters that control a terminal or the direction of text now have a red label, such as `␛` for Escape or `[U+202E]` for the one that turns text around. These characters no longer turn the text on the screen, so code always reads in the order that a compiler sees.

This works in files, separate windows and notebook cells. Use **View › Editor Appearance › Render Control Characters** or set `editor.renderControlCharacters` to `false` to hide the labels.

## 0.382.0

Choose what a window without files starts with. `workbench.startupEditor` can show the start page, open the README of the folder, a new file or a terminal, or show nothing. `workbench.tips.enabled` hides the list of keyboard shortcuts.

The panel and the secondary side bar can show icons in place of the names of their views. Right-click their header and choose **Show Icons**, or set `workbench.panel.showLabels` and `workbench.secondarySideBar.showLabels`.

`workbench.panel.opensMaximized` decides whether the panel opens with the room of the editors: always, never, or as it was when it closed.

Messages can appear at the bottom left or the top right with `workbench.notifications.position`.

`workbench.reduceMotion` turns off smooth scrolling and the gliding cursor. Pages of extensions see the choice too.

## 0.381.0

**Extensions: Enable All Extensions** and **Extensions: Disable All Installed Extensions** change every extension of a workspace or profile after one question, with one restart.

**Extensions: Install from VSIX…** takes several files at once and shows one review for all of them. You can also select VSIX files in Explorer, right-click them and choose **Install Extension VSIX**.

Right-click an extension in the Extensions view to install it, choose another version, enable, disable or uninstall it, or copy its details, ID or link. **Extensions: Install Specific Version of Extension…** does the same from the command palette for an installed extension.

**Developer: Restart Extension Host** and **Developer: Open Extensions Folder** are new. Extensions can run all of these commands, and can pass one or more files to `workbench.extensions.command.installFromVSIX`. You still confirm every installation.

## 0.380.0

Terminals now have the commands of VS Code, with the same keys. Scroll by line, page or command, select what a command printed, or clear the screen. Delete a word, or jump to either end of the line you type. The new [terminal guide](docs/terminal.md) lists them all.

**Run Recent Command** (Ctrl+Alt+R) lists what you ran in this terminal and in earlier sessions, and what is in your shell's own history. Enter runs a command again, and Alt+Enter lets you change it first. **Go to Recent Directory** does the same for folders.

**Run Selected Text In Active Terminal** sends the selection or the current line to the shell, and **Run Active File In Active Terminal** starts the file. With **Send Sequence**, a key of your own can send any text, including variables such as `${relativeFile}`.

You can now rename and relaunch a terminal, resize its pane by keyboard, join terminals side by side, go to one by its number, and close all at once.

Ctrl+C now reaches the shell on Windows and Linux, so it interrupts a program. On Windows it copies while text is selected.

A selection in a terminal now stays with its text while you scroll. Copied lines have no spaces at their end, and a line that went on in the next row is one line again.

## 0.379.0

Breakpoints can now wait for another one. Choose **Debug: Add Triggered Breakpoint…**, pick the breakpoint that has to be hit first, and the program runs past the new one until then. The [guide to breakpoints](docs/debugging.md) has the details.

Press Shift+F9 to stop inside a line, at the character of the cursor. While a program runs, faint circles show the other places on a line where the debugger can stop. Click one to add a breakpoint there.

One input now holds everything about a breakpoint. The list below it switches between expression, hit count, log message and the breakpoint to wait for. Alt-click beside a line opens it, Shift-click turns a breakpoint off or on, and the middle button adds a log point. Choose another action with `debug.gutterMiddleClickAction`.

Removing a breakpoint with a condition or a message by a click asks first.

The list in Run and Debug works with the keyboard. Walk through it with the arrow keys, turn a breakpoint off with Space, remove it with Delete, or open its line to the side with Ctrl+Enter. New buttons deactivate all breakpoints at once and remove them all.

**Go to Next Breakpoint** and **Go to Previous Breakpoint** visit the breakpoints of all files. Turn on `debug.showBreakpointsInOverviewRuler` to see them beside the scroll bar.

Breakpoints now need a language with a debugger, as in VS Code. Set `debug.allowBreakpointsEverywhere` to `true` to set them in any file.

## 0.378.0

Notebooks now work with the keyboard as in VS Code. Enter edits a cell, and Escape goes back to the list of cells. Up and Down move through the list, and out of a cell's text at its first and last line.

Ctrl+Enter runs a cell, Shift+Enter runs it and goes on to the next one, and Alt+Enter also inserts a new one. Y and M change a cell to code or Markdown, and D D deletes it. More commands run the cells above or below, or a whole section.

Cells can be copied, cut, pasted, moved, split and joined, also several at once. Undo takes back each of these steps, and the outputs come back with the cells.

Markdown cells show their text formatted until you edit them. A heading starts a section that you can fold.

Collapse the text or the output of a cell, clear outputs, or show line numbers. A long output shows its first and last lines, with links to scroll through it or open it as a file.

Your own keys can use the commands and conditions of VS Code, such as `notebookEditorFocused` and `notebookCellType`. The [guide to notebooks](docs/notebooks.md) lists the keys and the new `notebook.*` settings.

## 0.377.0

Several definitions, references or implementations now open below the line instead of in a list at the top of the window. The view shows a file on the left and all places on the right. Move through the list with the arrow keys, press Enter to go to a place, and Escape to close the view. Drag its edges to change its size.

Press Alt+F12, or Ctrl+Shift+F10 on Linux, to peek at a definition. Commands to peek at declarations, type definitions, implementations and references are in the Command Palette and in the menu of the editor under **Peek**. Ctrl+K F12, or Ctrl+Alt and a click, opens a definition to the side. Ctrl+click now works at once, also before the name is underlined.

F4 and Shift+F4 go to the next and previous place and take the view along. If you set `editor.gotoLocation.multipleDefinitions` to `goto`, no view opens. The status bar then says which place you are at, and F12 leads to the next one.

Go to Definition on the definition itself now shows the references, as in VS Code. You can choose another command for it, or none. The [guide to definitions and references](docs/definitions.md) lists the keys and settings.

Messages now name what was not found, such as "No definition found for 'name'". Extensions can show places of their own in the same view.

## 0.376.0

The editor now puts a box around characters that look like others, such as a Cyrillic `а` in an English word, and around characters that nobody can see, such as a zero-width space. Letters of other languages have no box if the rest of their word belongs to that language, or if they are usual in the language of your system.

Rest the mouse on a box to read which character it is. **Adjust settings** there lets you allow this character, allow the letters of a language, or turn off this kind of box.

A file with more than 1,000 such characters has a bar at the top instead of boxes. Its link turns off this kind of box.

Boxes in comments, and around everything that is not an English letter, a digit or a usual sign, appear only in Restricted Mode. The seven settings under `editor.unicodeHighlight` change that, for all files or for one language. This works in files, separate windows and notebook cells. The [guide](docs/line-display.md#characters-that-look-like-others) lists them all.

## 0.375.0

Click the mark beside a changed line to see what changed. The old and new lines open below it, without leaving the file. Alt+F3 opens the next change and Shift+Alt+F3 the previous one. On macOS use Option for Alt. Escape closes the comparison.

You can stage or undo just this change with the buttons above it. Undoing puts the old lines back and saves the file. Go on typing while the comparison is open: it stays at its change and shows your edits.

Marks look like those in VS Code. Changed lines have a striped bar, and a small triangle shows where lines are gone. Marks now move along while you type instead of waiting for the next comparison.

New settings choose the width of the marks, their stripes, whether they show only while the mouse is beside the text, and what a click does. Set `scm.diffDecorationsIgnoreTrimWhitespace` to ignore spaces at the start and end of lines. The [guide to changed lines](docs/changed-lines.md) lists them all.

`scm.diffDecorations` now also accepts `minimap`, as in VS Code.

## 0.374.0

The search field of the Extensions view now understands the filters of VS Code. Type `@` to see them, and take one with Enter, Tab or a click. `@installed`, `@enabled`, `@disabled`, `@builtin`, `@outdated` and `@updates` list extensions on your computer. `@popular`, `@recentlyPublished`, `@category:`, `@tag:`, `@ext:`, `@id:` and `@sort:` search Open VSX. You can combine filters and add words. The new [guide to extensions](docs/extensions.md) lists all of them.

A filter button next to the field has the same choices in a menu, and new commands such as **Extensions: Show Popular Extensions** and **Extensions: Sort by Rating** fill them in. Extensions can run these commands too.

**Extensions: Check for Extension Updates** looks for newer versions without downloading anything. The icon in the activity bar then shows how many there are, and each extension in the list has an **Update** link. The review before an update is the same as before.

The list of built-in extensions is new. Select one to see what it does.

Nothing is sent to Open VSX while a filter is incomplete. An unknown category or order shows the list of filters instead of a search.

## 0.373.0

You can now arrange the window. Run **View: Customize Layout…**, or click its new button in the title bar. The list shows or hides each part and chooses its place, and stays open so that you see each change at once. **Restore Defaults** goes back to the usual places. The [guide to the window](docs/window.md#arrange-the-window) has the details.

Move the primary side bar to the right with **View: Toggle Primary Side Bar Position** or `workbench.sideBar.location`. The activity bar goes with it, and the secondary side bar takes the other edge.

The icons of the activity bar can move into the side bars, at the top or at the bottom. They can also be smaller, or hidden. Right-click the activity bar to choose.

A panel above or below the editors can now go on under the side bars. **View: Set Panel Alignment to Justify** gives it the full width.

**View: Toggle Maximized Panel** gives the panel the room of the editors. The button in its header does the same. Opening a file brings the editors back.

The status bar can be hidden with **View: Toggle Status Bar Visibility**.

## 0.372.0

Finding in a file now works like in VS Code. Press Ctrl+F, or ⌘F on macOS, and the find box opens at the top right of the editor. It starts with the selected text or the word at the cursor, goes to the first match while you type, and shows which match you are at and how many there are. Before, it found plain text only.

Match case or whole words, use regular expressions, or search only in the selected lines. Each option has a button and a key, such as Alt+C, Alt+W, Alt+R and Alt+L. Ctrl+H opens the row for replacing, where `$1` stands for a group and Alt+P keeps upper and lower case. Ctrl+Alt+Enter replaces all matches, and one Undo takes that back.

F3 also works while the box is closed. Ctrl+F3 finds the text at the cursor, Alt+Enter puts a cursor at every match, and **Go to Match…** asks for a number. The up and down keys bring back earlier texts, also after a restart.

The box stays open with its text when you switch tabs. It works in files, untitled files and separate windows. Extensions can open it with a text and options.

Nine new settings under `editor.find` choose what the box starts with, whether it searches while you type, goes on at the other end or closes after a match, and what it remembers. The [guide to the find box](docs/find.md) lists them all.

## 0.371.0

Hovers now behave as in VS Code. They wait a moment, stay while the mouse is over them, and hide a moment after it leaves. Choose the times with `editor.hover.delay` and `editor.hover.hidingDelay`, or turn hovers off with `editor.hover.enabled`. The value `onKeyboardModifier` shows them only while Ctrl or ⌘ is down.

Press Ctrl+K Ctrl+I to open a hover at the cursor, and again to move into it. The arrow keys, Page Up, Page Down, Home and End scroll there, and Escape goes back to the text. **Show Definition Preview Hover** also shows the lines where a symbol is defined.

A hover over a problem now says who found it, links to its explanation and to related places, and offers **View Problem** and **Quick Fix**. Extensions that can say more get buttons for more and less.

A lightbulb appears close to the cursor when a fix or another change is waiting. It takes a place without code. Set `editor.lightbulb.enabled` to `on`, `onCode` or `off`.

**Refactor**, **Source Action**, **Organize Imports**, **Auto Fix** and **Fix All** are new commands. Your own keys can apply one kind of action with `editor.action.codeAction`.

Long inlay hints are now cut off after 43 letters on a line. Change this with `editor.inlayHints.maximumLength`, and add space around hints with `editor.inlayHints.padding`.

The [guide to hovers](docs/hovers.md) lists all keys and settings.

## 0.370.0

Comparisons now find changes the way VS Code does. They mark the words that differ, keep related lines together, and leave out changes in spaces at the start and end of lines. Click **¶** in the header, or set `diffEditor.ignoreTrimWhitespace` to `false`, to see those too.

A comparison has two columns when its editor is wider than 900 pixels, and one otherwise. Before, the limit was 619 pixels. Choose **Inline**, **Side by Side** or **Automatic** in the **…** menu of the header, or run **Compare: Toggle Inline View**.

An arrow beside each change puts the original lines back when the modified side is a file on your computer. The file becomes an edited tab. Nothing is saved, and Undo brings the change back.

Hide lines that are far from a change with the map button in the header or `diffEditor.hideUnchangedRegions.enabled`. A bar shows how many lines are missing, and its buttons bring them back.

Long lines wrap together with the other editors, or as `diffEditor.wordWrap` says. With `diffEditor.experimental.showMoves`, labels say where moved code came from and where it went.

Alt+F5 and Shift+Alt+F5 now go through the changes of a comparison, like F7 and Shift+F7. New commands swap two compared files, open the side you clicked, and show or hide all unchanged lines. The [guide to comparisons](docs/comparisons.md) lists the settings.

## 0.369.0

Empty views can now help you start. Extensions can fill them with text, buttons and links, for example a button to sign in. They can also add buttons to Explorer without a folder, to Source Control without a repository, to Run and Debug, and to Testing without tests.

## 0.368.0

Views that an extension adds to Explorer, Source Control, Run and Debug or Testing now stand there, below the built-in ones. Before, each one got an icon of its own in the activity bar after something opened it. Close or open them by their header, drag the edge between them, and hide the ones you don't need.

They go along when you move Explorer or another container to the other side bar. You can also move one of them on its own. The window remembers which ones are open and how large they are. The [guide to the window](docs/window.md#use-the-views-of-extensions) has the details.

In Quick Open, `view ` lists these views under the name of their container. The numbers they report now show on the icon of the container.

## 0.367.0

Input methods, such as those for Chinese or Japanese, now type at every cursor. Before, starting a word dropped all cursors but one. A word also replaces every selection, and one Undo takes it back everywhere.

A snippet goes on when you type into one of its fields with an input method, and linked fields change together. Before, the snippet ended there, and Tab no longer went to the next field.

If you start a word and stop, the text you had selected is back.

## 0.366.0

Rename a tag by typing in it, and its partner changes along with it. Turn on `editor.linkedEditing` to do this in HTML, JSX and TSX files. A tint marks both names, and one Undo takes back both changes. The setting is off by default, as in VS Code. The [guide to editing](docs/line-commands.md#names-that-change-together) has the details.

**Start Linked Editing** links two names once, without the setting. It used to select both and wait for Tab. Now you keep one cursor, and moving it out of the name is enough. The shortcut is Ctrl+Shift+F2, or ⇧⌘F2 on macOS.

An open list of suggestions now stays open while you type a word. Before, every letter closed it and asked the extensions again.

## 0.365.0

Extensions with their own icon in the activity bar now show it from the start, with the picture they chose. Before, the icon appeared after something opened one of their views, and every view had its own. The extension still starts only when you open a view that needs it.

Views that belong together now share one icon or one tab. They stand one above the other. Close or open them by their header, drag the edge between them, and hide the ones you don't need. The window remembers this. The [guide to the window](docs/window.md#use-the-views-of-extensions) has the details.

An extension can now have several views on the screen at once, in either side bar. A view without data says so and fills in when its extension is ready.

In Quick Open, `view ` lists the views of extensions under the name of their icon.

## 0.364.0

Tab now works in terminals. It reaches the shell, so you can complete file names and commands. Before, it moved the focus out of the terminal.

Tab can also move the focus on purpose. Press Ctrl+M, or ⌃⇧M on macOS, and Tab goes to the next control instead of indenting text. The status bar shows **Tab Moves Focus** while this is on. It works in editors, terminals, notebook cells and separate windows. Set `editor.tabFocusMode` to start this way. The [guide to the window](docs/window.md#let-tab-move-the-focus) has the details.

Lists and views such as Explorer, Outline, Problems and Search can now be reached with Tab. In a file you can't change, Tab always moves the focus.

## 0.363.0

You can now reach every part of the window by keyboard. F6 moves the focus from the editor to the panel, the side bars, the status bar and the activity bar, and Shift+F6 goes back. Ctrl+0, or ⌘0 on macOS, goes to the primary side bar and opens it if needed.

In the activity bar and the status bar, choose an item with the arrow keys and press Enter. A frame shows where you are.

New commands move the focus by direction, switch to the next or previous view of a side bar or the panel, and close a part. The [guide to the window](docs/window.md#move-between-the-parts-of-the-window) lists them all.

Escape in the Command Palette and other lists now returns to the part you came from instead of always to the editor.

F6 still pauses a program in the debugger, but only while it runs.

## 0.362.0

The cursor can now treat spaces at the start of a line as if they were tabs. Turn on `editor.stickyTabStops`, and Left and Right go to the next tab stop there instead of moving by one space. Clicks and drags land on the nearest tab stop.

This works with every cursor, with Shift to select, and with the cursor commands. It covers files, untitled files, separate windows and notebook cells. The setting is off by default, as in VS Code.

## 0.361.0

Lines no longer keep indentation that nobody typed. Press Enter twice, or leave a new line without typing there, and your next edit empties it. One Undo takes back both. Set `editor.trimAutoWhitespace` to `false` to keep the spaces.

Tab, Shift+Tab, **Indent Line** and **Outdent Line** now go to the next tab stop, so uneven lines line up. Before, Tab always added a whole step, and Shift+Tab did nothing if less than a step was left. Tab also skips blank lines in a selection. Turn off `editor.useTabStops` to move lines by a whole step.

Set `editor.trimWhitespaceOnDelete` to `true` to remove the next line's indentation when Delete joins it to a line.

This works in files, untitled files, separate windows and notebook cells. The [guide to line commands](docs/line-commands.md#indentation-and-brackets) lists all settings.

A setting that you change twice in a row no longer jumps back to the first value for a moment.

## 0.360.0

Brackets, quotes and comments now get their other half at every cursor. Before, this only worked with one. Type the closing character to move over it, or press Backspace between the two to delete both. The [guide to line commands](docs/line-commands.md#indentation-and-brackets) lists all settings.

Choose with `editor.autoClosingOvertype` and `editor.autoClosingDelete` whether this happens always, never or only for characters the editor added.

Each language now follows its own rules exactly. Typing `/**` in JavaScript or `f"` in Python adds the end, and CSS, SCSS and Less no longer share one list. The settings for brackets, quotes and comments no longer affect each other.

Notebook cells and separate windows follow the same rules. Cells also indent new lines like files do, use your tab size and support overtype mode.

Undo with several cursors now keeps folded code and decorations in place more precisely.

## 0.359.0

Every cursor and selection now stays with its text when an extension, a formatter, a suggestion or another program changes the file. Before, some of them could end up in other lines. [Details](docs/line-commands.md#when-something-else-changes-the-file) are in the guide to line commands.

Formatting keeps the line with your cursor at the same height on the screen, and so does a suggestion that adds an import. Folded code stays folded. Other panes with the same file keep showing the same lines.

Folded code also stays folded when you change a setting or when an extension updates its hints or colors. Before, it could open again.

Undo and Redo put back all of your cursors and selections after commands that change several places. Undoing a suggestion no longer selects the text between it and the import it added.

Extensions now hear about each changed place on its own. Their decorations stay on the right text, also after Undo.

## 0.358.0

Copy or cut a line without selecting it. The next paste puts it above the line with the cursor. The [guide to copy and paste](docs/copying.md) lists all settings.

Copy with several cursors, and each of them gets its own text back when you paste. Text from a column selection is pasted as columns, and short lines are filled with spaces.

Pasted code can take the indentation of the code around it. An extension can also format it, without touching the rest of the file. Turn on `editor.autoIndentOnPaste` or `editor.formatOnPaste`.

Notebook cells and separate windows copy and paste in the same way. A notebook cell now has room for all of its lines. Before, the first one scrolled out of view when you added a line.

## 0.357.0

Move selected text by dragging it, or hold Ctrl to copy it. Click or drag line numbers to select whole lines, and double-click beside a bracket or a quote to select the text inside. The [guide to selections and the mouse](docs/selecting.md) lists all settings.

Drag with the middle mouse button to select columns. Column Selection Mode does the same with the left button and with Shift and the arrow keys. The middle button can also open links or scroll towards the mouse.

Select text to see every other place that contains it, in the editor and on the scroll bar. Selections have round corners. They and the results of a search now use the colors of your theme.

Ctrl can add cursors instead of Alt, and Alt then opens links. Ctrl+D compares text like the find box does, and finds whole words if nothing is selected. A message tells you when a file reaches its limit of 10,000 cursors, which you can change.

Brackets no longer lose their colors for a moment after a command changes several places in a file.

## 0.356.0

Choose what an editor shows behind your code and beside it. Mark the current line in the text, beside it or not at all. Keep space for more line numbers, hide the number of an empty last line, and remove the column for breakpoints. The [guide to lines, numbers and cursor](docs/line-display.md) lists all settings.

Arrows to fold code can stay visible or disappear. Folded lines have a background, and dots at their end open them. Imports can fold when you open a file.

Unused code is now faded, and outdated names are struck out. JavaScript and TypeScript files do this without an extension. Problems are also marked in the other half of a split editor, in separate windows, and in languages that come from an extension. In those languages, colors no longer move to the wrong letters behind folded code.

The cursor uses the color of your theme, can glide to its new place and can be shorter than its line. Separate windows and notebook cells follow the cursor settings, too.

On Windows, saving a file no longer fails because another program is reading it at that moment. It tries again for up to a second.

## 0.355.0

Set how fast editors, lists and terminals scroll. Hold Alt to scroll five times as fast, or turn on smooth scrolling. A trackpad now scrolls editors in one direction at a time. The [scrolling guide](docs/scrolling.md) lists all settings.

The last line of a file can now move up to the top of the editor. Set `editor.scrollBeyondLastLine` to `false` to stop at the bottom. You can keep lines visible around the cursor and add space above and below the text.

Scroll bars of editors now look like those of VS Code and use the colors of the theme. They show where the cursor is. Choose their size, hide them, or let a click beside the slider scroll by a page.

## 0.354.0

Choose the font of your code. `editor.fontFamily` takes a list of names, and the first one that is installed is used. Set a weight, turn on ligatures, or give a language a font of its own. The [fonts guide](docs/fonts.md) lists all settings.

Terminals, the Debug Console, notebook output, links above code and commit messages can have their own font and size. Until you choose one, those that show code use the font of the editor.

Turn on `editor.mouseWheelZoom` to change the text size with Ctrl and the mouse wheel. Terminals have a setting for that too, and three commands to change their size.

Rows in terminals are now as high as the font, so more of them fit. Set `terminal.integrated.lineHeight` to 1.2 for about the same distance as before. On Windows, code in the Debug Console, notebook output and error details no longer has letters of different widths.

## 0.353.0

Brackets now have a color for their depth, and a bracket without a partner is red. The pair at the cursor is marked. This also works for scripts inside HTML, code blocks in Markdown, notebook cells and editors in their own window.

Set `editor.guides.bracketPairs` to `true` to connect pairs with lines, or to `active` for the one around the cursor. The [brackets guide](docs/brackets.md) lists all settings and colors.

Typing `(` no longer adds a `)` if one without a partner follows. Editors in their own window now show indentation guides, column rulers and marks for spaces, too.

## 0.352.0

The list of suggestions now works as in VS Code. It gets shorter as you type, finds words when you leave letters out, and puts the best match first. Press Ctrl+Space again to read the documentation of the selected suggestion next to the list. The [suggestions guide](docs/suggestions.md) has all keys and settings.

Set `editor.tabCompletion` to insert the best suggestion with Tab, without a list. Or see it as grey text at the cursor with `"editor.quickSuggestions": "inline"`.

Characters such as `(` insert the selected suggestion if the extension asks for it. Words of open files fill in where no extension has suggestions. Keys that you press while a suggestion is being inserted now arrive in order.

Drag the edges of the list to change its size, and choose which kinds of suggestions it has. More than 50 settings that had no effect before now work, also for a single language.

Snippets from files show up by themselves. The command ID `insertSnippet` now expands the snippet name in front of the cursor, as in VS Code. Use `editor.action.insertSnippet` for a shortcut to the list of snippets.

## 0.351.0

Press Ctrl+P for the files you opened recently, or Ctrl+Shift+P for the commands you ran before. Both open one list, and the start of the text decides what it shows. Type `?` to see all choices. The [Quick Open guide](docs/quick-open.md) lists them with their keys and settings.

Type `%` and a text to search all files from the same list. The editor shows each match, line or symbol as you move through the list, and Escape goes back to where you were.

Files are ranked as in VS Code. Folders, several words, quotes, a line and column, and whole paths outside the workspace all work. The palette no longer shows or searches command IDs, except for one that is typed in full.

## 0.350.0

See search results as a tree of folders, and open, copy, remove or replace whole files and folders from the keyboard. Choose several rows at once, search only one folder or file type, and step through earlier searches with the arrow keys. The [Search guide](docs/search.md) lists the keys.

Replacing in files now saves them, as in VS Code. Files without a tab stay closed, and [Local History](docs/search.md#take-a-replacement-back) keeps their earlier text. A replacement is no longer limited to 100 files.

Matches are marked in open editors while Search is visible. Open a match with a replacement typed in to compare the file with its new text.

Set how files are sorted, when a capital letter matters, how many matches to show and whether a search starts while you type. The guide lists [all settings](docs/search.md#settings).

## 0.349.0

Take back the last changes to files with Ctrl+Z in Explorer. This works for files and folders you created, renamed, moved, copied or deleted, even permanently. Ctrl+Y does them again. The [Explorer guide](docs/explorer.md#undo-changes-to-files) explains the limits.

Press F3 in the file tree to search for a name, also in closed folders. Matches are marked, and closed folders show how many they contain. Hide everything else with one button, or [choose that as the default](docs/explorer.md#search-for-a-name).

You can now rename a file to change only upper and lower case, such as `readme.md` to `README.md`. After a deletion, the keyboard stays in Explorer.

Set `workbench.list.typeNavigationMode` to `trigger` if typing letters should not move through the tree.

## 0.348.0

See the symbols of the active editor in the new **Outline** view of Explorer. Click a symbol to go to it, sort by position, name or category, and let the view follow the cursor. Search in it with F3. Symbols with errors or warnings are marked.

List the editors of all groups in **Open Editors**. It counts unsaved editors and can save or close a whole group. The view starts hidden. Show it from the **…** menu of the Explorer header or with Ctrl+K E.

Show, hide, close and resize the views in Explorer. Your profile and each workspace remember the arrangement. The [Explorer guide](docs/explorer.md#show-other-views) lists the keys and settings.

**Timeline** now starts closed, as in VS Code, and stays in place when a file has no history. Click its header to open it. Buttons in the header of a view appear while you use it.

Extensions can add commands to the menu of an open editor in the list.

## 0.347.0

Arrange Explorer as you like. Folders with nothing but another folder in them now share a row, as in VS Code. Choose the sort order and nest related files under one file. The [Explorer guide](docs/explorer.md) lists the settings.

Files that other programs add, rename or remove show up without a refresh, and open folders return with the workspace. Type a name to go to its row.

Right-click a file to copy its path, show it in the system's file manager, compare it, open a terminal next to it or search its folder. Tabs have some of these commands too. Extension commands stand in the same groups and order as in VS Code.

Enter a path such as `parts/button.css` to create the folders too. Clicking elsewhere now keeps a valid new name instead of dropping it.

Delete permanently with Shift+Delete, or ⌥⌘⌫ on macOS. Files with unsaved changes can now be deleted after a question.

Copies in Explorer no longer need a review. They start right away and get a free name. Paste or drop files from other programs, and drop a folder on a workspace root to copy it or add it to the workspace.

Commands that extensions run for a file now receive its path. A command that cannot run for that file reports an error.

## 0.346.0

Work without a folder. `code-gpui` without arguments now opens the windows you had last time, or an empty one, where it used to open the current directory. Use `code-gpui .` for that. Files, terminals and extensions work in an empty window, and Search covers its open files. The [window guide](docs/window.md#open-and-close-windows) lists the commands and settings.

Every window returns at the next start with its size, position, tabs and unsaved text, even after a crash. Choose with `window.restoreWindows` which ones do.

**Open Folder** now replaces the folder in the current window, as in VS Code, instead of always opening another window. Set `window.openFoldersInNewWindow` to `on` to keep the old behavior.

Add **New Window**, **Close Folder**, **Close Other Windows**, **Switch Window** and **Exit**. **Reload Window** starts a window and its extensions again and keeps unsaved text. It can also leave the extensions out.

Closing the last window keeps unsaved text without asking. Turn that off with `files.hotExit`, or have every close confirmed with `window.confirmBeforeClose`.

Extensions can open folders and windows, and can add the first folder to an empty window.

Ctrl+Q no longer closes the window on Windows. Use Alt+F4 or Ctrl+Shift+W.

## 0.345.0

Go back to where you were. **Go Back** now returns to earlier positions in the same file, not just to other files. The mouse's side buttons and new arrows in the title bar work too. Other commands visit only the places where you typed or the places you jumped to. The [window guide](docs/window.md) lists the shortcuts.

Use a menu bar on Windows and Linux, where most menus could only be reached through the Command Palette. Open menus with Alt and a letter, move with the arrow keys, or fold them into one button. The title bar has its own minimize, maximize and close buttons.

Zoom the whole window on Windows, including extension pages. Each window keeps its zoom when you reopen the workspace. Press F11 to fill the screen. While you debug, F11 still steps into a function.

Choose the window title with `window.title` and hide the buttons you don't use. Shortcuts are written as Ctrl+Shift+P instead of symbols on Windows and Linux.

Windows can now be as small as 400×270.

Fix the title bar's lower edge, which stopped before the window buttons.

## 0.344.0

Add the tab and group commands that VS Code has and this editor lacked. Close the other tabs, those on one side, those in other groups or all of them. One question covers every unsaved file, and Cancel closes nothing. The [guide to tabs and groups](docs/tabs.md) lists the commands and settings.

Pinned tabs now stay open when you press ⌘W or Ctrl+W, as in VS Code. The shortcut moves to the last tab you used that isn't pinned. **Close Pinned Editor** still closes one.

Lock a group to keep other files out of it. Groups that start with a terminal or a browser preview lock themselves. Limit how many tabs stay open, and close a tab when another program deletes its file.

Open tabs by number or recent use, join a group with its neighbor, and drag a tab or file to the edge of an editor to split it. A file that another group already shows now opens a second view in the active group. Set `workbench.editor.revealIfOpen` to go to the existing one.

Choose how the tab bar looks. Wrap tabs, shrink them, give them one width, number them, move pinned tabs to a row of their own, or hide the bar. Untitled documents take their name from the first line. Files can show their folder or a name built from your own pattern.

## 0.343.0

Add the rest of VS Code's saving options. Trim trailing whitespace, end files with one line break, and format only the lines that differ from source control. Save without formatting when a file must stay exactly as it is. The [saving guide](docs/saving.md) lists the settings and commands.

Ask what to do when another program changed the file. Compare the two versions, overwrite the one on disk or cancel. Before this, saving failed and left Save As as the only way out. Saving a write-protected file now offers to unlock it, and saving a deleted file creates it again.

Keep files read-only by pattern, by permission or for the session. A lock marks their tabs, and typing explains why nothing happens. Auto Save can skip files outside the workspace and wait until a file has no errors.

Save All asks where to put each untitled document instead of failing on the first one. Compare a file with the clipboard, save one editor group, or close an editor and drop its changes.

Fix extensions that save all files while another save is still running. The request failed at once and now waits for that save.

Fix settings of single folders in a workspace with several. Formatting, code actions on save, completions, inlay hints, code lenses and eight other language features ignored them.

## 0.342.0

Let an extension read what you type, as Vim extensions do. Keys, Enter, input methods, cut and paste go to an extension that registers those commands, and it can pass them on to the editor. It can also change the cursor to a block, an underline or an outline in any text editor of the main window. This is tested with a small modal editing extension, not yet with a published one.

Add overtype mode. Press Insert on Windows and Linux or Cmd+Option+O on macOS to replace text as you type or paste. Choose the shape, width and blinking of the cursor with `editor.cursorStyle`, `editor.overtypeCursorStyle`, `editor.cursorWidth` and `editor.cursorBlinking`.

Fix two problems the test extension ran into. `TextEditorEdit.delete` was refused, so extensions could not delete a range through `editor.edit`. When an extension sent several editor commands at once, the fourth and later ones could be dropped. They now run in order.

## 0.341.0

Indent new lines the way VS Code does. Enter, typed closing brackets, moved lines and inserted lines follow the rules in each language's configuration, including those an extension declares or registers. Pressing Enter at the start of an indented line no longer adds its indentation twice. Tab on a blank line goes to the block's indentation, and Backspace in front of the text removes one step.

Choose how much of this happens with `editor.autoIndent`. **Reindent Lines** and **Reindent Selected Lines** apply the same rules to existing text. Closing pairs now come from the language, so an apostrophe in a comment stays single. Typing a bracket or quote with text selected surrounds it. `editor.autoClosingBrackets`, `editor.autoClosingQuotes`, `editor.autoClosingComments`, `editor.autoSurround` and `editor.useTabStops` turn each part off.

The rules of the 65 languages in the pinned Code OSS release ship with the app and work without an extension host.

## 0.340.0

Add editing commands that VS Code has and this editor lacked. Undo a cursor movement, select by line, set a selection anchor, delete by word or word part, transpose letters, move selected text and step through values. Select columns from the keyboard and place cursors on every following line. Word deletion follows the stops in Code OSS’s own tests. The anchor and earlier cursor positions move with later edits.

Extensions can type, paste, scroll and undo in the active editor. Requests that cross with new typing are repeated for the current text. 69 built-in workbench commands such as Close Editor, Toggle Side Bar and Find in Files now run when an extension calls them instead of failing as not found. They keep the prompts their shortcuts show.

Compare every command and setting declared in the pinned sources with this editor. The [report](host/protocol/parity.md) lists each missing name, and the roadmap now orders the work by that gap.

## 0.339.0

Let extensions inspect the page in an approved browser tab. A debugging session can read elements, attributes, text and comments, search with CSS selectors and return HTML through nine read-only `DOM` methods. The approval names the site, and reading stops when the tab moves to another one. Reads run apart from the page's own scripts, so a page cannot alter the results by replacing built-in functions or naming form fields after DOM properties.

Report a reload to sessions that have inspected the page. Node IDs from the earlier document are refused instead of pointing at another element.

## 0.338.0

Review keyboard shortcuts alongside other preferences when importing or exporting a profile. Name the commands that already use the same keys, append selected shortcuts without touching existing entries or comments, and apply them right away. Conditions this editor cannot evaluate, private arguments and shortcuts from another operating system stay out and are counted.

Fix problems found by the first native Windows run. Configure Tasks, folder-open tasks, workspace recommendations and local README images accept paths with forward slashes. Extension downloads and the built-in Git API no longer fail when a drive letter differs in case. The Git API hides `.git` paths, and an MCP denial matches a command in any case. Reserve 8 MiB for the main thread, which previously ran out of stack while opening a window. Module workers can assign `onmessage` directly.

Match custom and extension shortcuts that combine Shift with a digit or symbol, such as Ctrl+Shift+[. The keyboard reports the shifted character, so they never ran. Recording one now saves the physical key. Built-in shortcuts get the same treatment on macOS and Linux, based on how GPUI reports keys there. On Windows, let Ctrl+K Ctrl+Right focus the next editor group when an extension is loaded instead of moving the cursor by a word.

Record the first Windows desktop result. All 183 workflows compiled for Windows passed. The two Bash workflows are skipped there. The runner finds the system `tar` and accepts fractional display scaling.

## 0.337.0

Expand the desktop checklist from 36 to all 185 native workflows. Verify each check against its own completion message, present results by area and distinguish a selection from complete coverage. Check the Seti theme from the pinned Code OSS archive and drive extension previews by their rendered controls. Exercise the packaged host’s own proxy dependencies in the offline test.

## 0.336.0

Show native webview insets below lines of the modified file in a comparison. Align split and unified views, preserve source navigation and dispose insets on a revision change. The original side has no exposed text editor.

## 0.335.0

Native webview messages carry the originating document URL. The bridge drops delayed messages after HTML replacement or panel disposal. The macOS webview test uses a dedicated Blob worker to check resource permissions, binary transfers, retained tabs and cleanup.

## 0.334.0

Local History follows eligible files and folders through extension workspace edits, including chained renames and file swaps. Record the previous disk contents of deleted or replaced text files after the batch succeeds. A folder rename can include edits to its children. Conflicting or stale changes leave the history index untouched.

## 0.333.0

Windows can route local text files to an open workbench with `--reuse-window`, `--goto` and independent `--wait` requests. The launcher checks the receiving user, session, integrity level and profile. It rejects network paths and reparse points. All platforms check file counts and sizes even when starting a new window. Windows runtime verification remains with the project owner.

## 0.332.0

Apply ordered TextMate selectors, nested and direct-parent rules, inherited colors and font decorations to contributed and built-in languages. Recompute highlighting after theme or workspace changes and preserve higher-priority semantic tokens.

## 0.331.0

Restore a detached editor from its saved session entry, including a split view, display, window position, text selection and focus. Reopen dirty text from the existing recovery draft. Keep the window attached during quit confirmation and skip invalid or stale layouts.

## 0.330.0

Move one split of a local file into a separate native window. Keep edits, saves and recovery on a single document. Preserve separate selections, guard every split during composition and handle a group join while the detached editor is open.

## 0.329.0

Expire diagnostic underlines and popovers with their document version, including same-text reloads. Check folded search results, wrapped Unicode columns, Sticky Scroll, minimap markers and a keyboard Quick Fix together, including a late provider update.

## 0.328.0

Edit typed lists, properties and exclusion maps in Settings. Stage changes, validate against the contributed schema and preserve inherited values and untouched keys. Reject stale, untrusted or conflicting edits. Keep JSON available for unsupported constraints and lists whose comments would be lost during resizing.

## 0.327.0

Add a repeatable native desktop verifier for ten workbench areas with isolated profiles, strict completion checks and a JSON report for each platform.

## 0.326.0

Group related rename conflicts using Git’s merge base and index. Confirm removal of a destination separately and stop if either file or the merge changes.

## 0.325.0

Load targeted TextMate injections using grammar data from the pinned Code OSS archive. Keep native highlighting outside the injected spans, preserve semantic token priority and ship the grammar notices with both app layouts.

## 0.324.0

Move the six main built-in side bar views between the primary and secondary bars. Preserve state, focus and layout with extension trees and webviews.

## 0.323.0

Add --new-window and local --reuse-window routing for macOS and Linux. Recheck workspace trust and extension profiles before opening files, and track each --wait caller through splits and renames.

## 0.322.0

Trace the remaining workbench methods through the bundled RPC transport and verify results. Report normal integration coverage separately from additional protocol client coverage.

## 0.321.0

Stage a portable Windows folder for x64 or ARM64 with the pinned host and Node runtime. Share the host file list with macOS, check runtime and inventory before replacing generated output, and preserve changed files.

## 0.320.0

Edit an unsaved local text file in a separate GPUI window. Keep document ownership and recovery in the main window, guard incomplete input and preserve conflicting edits as a draft.

## 0.319.0

Keep eligible local history entries when Explorer renames or moves a file or folder. Search earlier names and restore at the current path without transferring history on copies.

## 0.318.0

Restore a previously replaced extension from a bounded local cache. Verify archive contents and installed dependencies, handle cancellation and reject changed selections without contacting the registry.

## 0.317.0

Choose a named extension profile or restore workspace-only packages. Verify approved contents before each launch and require new approval for changes made in another workspace.

## 0.316.0

Review compatible Open VSX updates as a group. Preserve disabled extensions and restore installed packages when a replacement fails. Exercise the packaged TextMate worker with an injected grammar.

## 0.315.0

Edit shared language settings in the native Settings editor. Show values by language and scope, preserve existing group order and notify extensions when overlapping overrides change priority.

## 0.314.0

Dock the panel on all four edges using the header menu, native commands and keybindings. Preserve terminal focus and panel contents during moves and restore the workspace position and separate axis sizes.

## 0.313.0

Add a searchable, paginated Open VSX version picker with native and universal platform filtering. Review the exact release and require separate downgrade confirmation. Preserve the existing package on download, validation or registration failure.

## 0.312.0

Resolve modify/delete and executable-mode conflicts in the Git merge editor. Require an explicit decision, revalidate prepared files and publish the selected path without disturbing unrelated index changes.

## 0.311.0

Load contributed TextMate grammars, embedded scopes and injections through an isolated worker using vscode-textmate and Oniguruma. Merge syntax roles with semantic highlights, preserve UTF-16 ranges in extension queries and apply native theme styles.

## 0.310.0

Move extension trees and webviews between side bars, persist workspace placement and selection, and restore or reset the layout. Keep live webviews and independent tree visibility through moves.

## 0.309.0

Filter test coverage by a single test across the report or from the active editor. Request details from the owning provider and clear stale filters on rerun or disposal.

## 0.308.0

Add --merge and -m for local three-way comparisons. Review and confirm the result before saving, reject stale or aliased paths and return success to --wait only after writing the merged file.

## 0.307.0

Create and move terminal editors with live shell state, tab lifecycle, focus and split handling. Support extension terminal placement, keep local titles private and retain task and debug terminals in the panel.

## 0.306.0

Support session-specific breakpoints, conditions, hit counts and logpoints for generated debugger sources. Follow adapter updates and remove stale bindings on source unload and session stop.

## 0.305.0

Offer configured folder-open tasks for explicit review in trusted workspaces. Check the selected task again before execution. Support skipping pending tasks and suppressing prompts from user settings.

## 0.304.0

Add native task configuration and default build and test task selection for folders and saved workspaces. Preserve comments, review edits before saving and reject changed files or unsaved configurations.

## 0.303.0

Support reviewed DAP runInTerminal requests in a private integrated terminal. Pass literal arguments and environment changes, return the process ID and cancel pending approvals or running sessions on stop.

## 0.302.0

Add a local terminal profile picker, persisted user defaults and environment overrides for private shells and splits. Recheck trusted workspace context and changed profiles on restart. Preserve the extension profile picker.

## 0.301.0

Fetch coverage details from extension test providers on demand. Keep independent task reports, show statement coverage and line hit counts, navigate misses and clear stale results.

## 0.300.0

Add --wait and -w to the command line. Track requested file editors, linked splits, comparisons and folder windows. Release the calling process independently of unrelated tabs and report failed launches.

## 0.299.0

Surface extension settings in the native Settings editor. Add scope and source labels, filters, guarded JSONC writes and reset for user, workspace, folder and language-specific values.

## 0.298.0

Add a native Git merge editor with base comparisons, per-block conflict choices and a normal editable result. Confirm before discarding a draft or saving and staging one resolved file. Preserve unrelated staged and unstaged work.

## 0.297.0

Add a per-file replacement preview with match selection and keyboard navigation. Validate selected results again before applying edits. Preserve unsaved work, support cancellation and keep truncated results unchecked.

## 0.296.0

Stage, unstage or revert individual hunks and changed rows from a Git diff. Revalidate the file, branch and index before applying changes and require confirmation before reverting working content.

## 0.295.0

Add a native Keyboard Shortcuts editor with chord recording, conflict review and guarded JSONC updates. Keep the JSON editor available for custom conditions and arguments.

## 0.294.0

Add folder-aware exclusion settings to Explorer, Quick Open, Find in Files and Search Editors. Handle sibling conditions and ignore files. Keep manual filters when the user disables configured exclusions.

## 0.293.0

Add reviewed Git Fetch, fast-forward Pull, single-branch Push, Stash and Apply Stash to Source Control. Check the approved repository and branch again before execution. Exercise success, cancellation, divergence and stale state with disposable local repositories.

## 0.292.0

Add a per-pane minimap for text editors. Support click, drag, wheel and keyboard toggling, display diagnostic and Git markers, and follow wrapping and folding. Expose the command and preferences to extensions.

## 0.291.0

Add Explorer multi-selection, Cut, Copy, Paste and folder drops across workspace roots. Review conflicts before writing, publish without overwriting existing names and send extensions a single batch of file events. Preserve unsaved text buffers during moves.

## 0.290.0

Add per-pane Sticky Scroll for text editors. Follow document symbols, folding ranges and indentation, navigate by keyboard or mouse, and discard stale results when editors or providers change.

## 0.289.0

Group filtered Problems by file with counts, keyboard expansion and collapse, and navigation between visible diagnostics. Preserve selection during diagnostic updates and reject stale actions.

## 0.288.0

Compare saved text versions, recover a deleted file and clear local history for the current workspace after confirmation. Restrict capture to eligible local text files. Recheck the destination, trusted workspace and editor state before restoring.

## 0.287.0

Add one-use Kerberos approval for supported macOS extension fetch requests through a configured HTTPS proxy. Verify the challenge in the native workbench and revoke active connections on cancellation or settings changes. Reach 469 of 469 registered workbench handlers. Keep behavioral, platform and native workflow checks separate.

## 0.286.0

Review enterprise device sign-in for an MCP resource with explicit scopes. Verify the signed identity and assertion, confirm the resource client separately and avoid retaining credentials after the inspection. Add an offline desktop probe and rejection tests.

## 0.285.0

Verify an active HTTP forward through the pinned browser tunnel proxy. Review the exact destination, show its HTTP status and clean up on cancellation, loss of trust or disposal. Test the five stream methods and check that invalidated port suggestions are discarded.

## 0.284.0

Save and reopen .code-search files, retain named searches in restored sessions and protect external edits. Add context lines and filters for open editors and ignored files. Show stored results without opening paths or executing the query until the user reruns it.

## 0.283.0

Approve Basic proxy credentials for one challenged connection in a trusted workspace. Show the proxy and target, mask both fields, and discard late replies after cancellation or settings changes. Keep MCP inspection and authorization requests out of interactive proxy sign-in.

## 0.282.0

Support third-party device sign-in for HTTPS MCP inspection. Verify the resource and issuer, ask before registration or sharing access, renew an expired code once and dispose of the private provider on completion.

## 0.281.0

Report the workbench target and original baseline side by side, retain the raw inventory, list the four historical scope exceptions and refresh the roadmap test summary only after a successful protocol run. No change to runtime registration.

## 0.280.0

Add a filterable Problems panel with active-file and severity controls, source and workspace path filters, counts, mouse and keyboard navigation, copy and Quick Fix actions. Preserve scroll through diagnostic updates and reject fixes for stale document versions.

## 0.279.0

Add independent Search Editor tabs with sidebar handoff, multi-root filters, keyboard and mouse navigation, cancellation, stale result checks and in-window reopening. Keep search results read-only.

## 0.278.0

Review extension-provided MCP servers and inspect their capabilities independently of built-in Chat. Check policy and workspace trust, request separate consent for existing accounts, cancel stalled providers and verify process shutdown.

## 0.277.0

Add a native managed connection check for extension resolvers. Review the target, validate fragmented WebSocket upgrades and close the transport on failure, cancellation, replacement or completion. Remote workspace login remains open.

## 0.276.0

Connect independent speech providers to selection playback, one-shot keyword recognition, live availability checks and reviewed dictation. Require per-session approval and cancel stale or background listening sessions.

## 0.275.0

Add private, temporary loopback port forwarding through the command palette and the extension tunnel API. Review destinations and providers, apply port attributes, list or stop forwards, and close open connections when the workspace changes.

## 0.274.0

Open native integrated browser tabs with an address bar, history, reload and editor groups. Keep ordinary pages isolated from the extension webview bridge. Ask before extensions open pages or attach tab-specific debugging sessions and support a limited set of target and navigation commands.

## 0.273.0

Open multiple files at one-based UTF-16 positions with --goto or compare two local files with --diff. Preserve restored drafts and existing trust and extension settings.

## 0.272.0

Find settings and commands through approved third-party providers. Preview queries, discard stale search results and open native filters without executing suggested commands or changing settings.

## 0.271.0

Search a trusted folder through an independent extension after approval. Check exclusions and file identity, open exact match ranges and request fresh consent for suggested keywords.

## 0.270.0

Review and sign out of extension-provided accounts. Invalidate stale session choices, recheck grants and require fresh consent for broader scopes. Keep provider failures out of account notifications.

## 0.269.0

Cancel token counts when a model, account or tool invocation expires and suppress duplicate extension error notifications. Exercise clearing diagnostics, recover from failed pickers and refresh inline completions when the provider changes.

## 0.268.0

Preserve focus when revealing extension webviews, track local and virtual watchers through provider changes and handle chunked provider files. Verify cleanup of document, timeline, quick diff, link and custom editor subscriptions.

## 0.267.0

Render extension editor insets between lines of source using native webviews. Reserve rows, clip to the editor, route messages to the correct split and dispose stale views.

## 0.266.0

Expose trusted Git worktree status, HEAD and repository change events to extensions. Use the supplied Git extension when present or a read-only local provider with linked worktree support.

## 0.265.0

Support independent extension embedding providers with per-request approval, optional text preview, shape validation and cancellation. Compare two typed samples using one selected provider without collecting editor or clipboard contents.

## 0.264.0

Approve extension resource downloads from HTTPS or trusted local files, stream into bounded temporary files, cancel by progress ID and remove partial or unchanged copies on normal shutdown.

## 0.263.0

Choose, configure and persist workspace test profiles, run selected defaults together and reconcile observer changes and test retirement. Verify debug session renames and reject stale terminal profiles after disposal.

## 0.262.0

Connect extension power queries and events to native macOS and Windows workers. Track temporary sleep blockers per host, preserve the strongest active request and release assertions when the host exits.

## 0.261.0

Request canonical URIs for trusted workspace resources and compare edit session identities through extension providers. Review clipboard writes, wait for identity participants and discard stale or cancelled requests.

## 0.260.0

Resolve extension HTTP and WebSocket proxies from user settings or the environment. Respect bypass rules, load system certificate authorities and convert wildcard listener URLs to loopback addresses without launching a browser.

## 0.259.0

Review and transfer selected user settings and extension preferences through local .code-profile files or extension-provided readers and writers. Respect per-version sync keys, preview changes, reject stale destinations and refresh running extensions after import.

## 0.258.0

Change workspace roots without reopening the window. Confirm new folders, preserve dirty editors, transfer recovery state, update saved workspace files and notify extensions. Rebind settings, watchers, search and tasks to the new roots.

## 0.257.0

Apply extension-contributed resource labels to virtual editor tabs, descriptions and tooltips. Refresh open tabs on registration and disposal while preserving selections, explicit titles and unsaved text.

## 0.256.0

Create untitled notebooks from the command palette or extension API. Keep drafts editable after cancelling Save As and preserve cell identities while controllers run.

## 0.255.0

Add a roadmap for delivered features, remaining limits and upcoming work. Keep its release and registration counts in sync with the version and protocol checks, and report test reach using only in-scope methods.

## 0.254.0

Scope resource trust to the opened workspace and explicit session grants. Check canonical file identities before approval, notify extensions about new grants and reject changed targets.

## 0.253.0

Publish primary workspace folder locations on demand for single-folder and named multi-root projects, preserving folder identity and root labels.

## 0.252.0

Add extension-provided Share actions and HTTP(S) link handlers. Match the editor selection to providers, cancel stale choices and preserve explicit clipboard and browser prompts.

## 0.251.0

Show extension validation messages below the source control draft. Revalidate edits and cursor moves using UTF-16 offsets, and discard delayed results after newer input or provider disposal.

## 0.250.0

Browse source control history and artifacts from extension providers. Navigate refs, pages and merge parents, compare branches, inspect file changes and open nested artifacts. Invalidate stale choices when a provider changes.

## 0.249.0

Offer extension terminal completions at marked prompts, including trigger characters, keyboard selection, UTF-16 replacement ranges and file suggestions. Keep tasks and private shells out of provider requests and reflect process support in command contexts.

## 0.248.0

Inspect paused variables through extension-provided debugger visualizations. Choose a command or expand and edit a lazy tree, reset to the original variable and release stale trees on resume or provider disposal.

## 0.247.0

Use notebook controller affinity and discovery progress when picking a kernel. Run kernel source actions, interrupt execution, and inspect variables and their children from the notebook toolbar.

## 0.246.0

Track debugger types, descriptor factories and cached sessions. Recheck adapter availability after launch review and use session IDs only after the extension host acknowledges a session.

## 0.245.0

Accept OS file drops on extension tree rows and backgrounds. Match declared MIME types, resolve files lazily for the receiving tree only, and expire unread data when the drop finishes.

## 0.244.0

Register extension loggers by full resource URI, flush queued output in order and preserve hidden log history. Remove hidden channels from the output picker and guard stale selection and log-level actions.

## 0.243.0

Track extension activation, origin, timings and failures in Extension Info and the Running Extensions command. Show local startup marks and resolve browser entry points through the pinned URI mapper before checking the package boundary.

## 0.242.0

Apply ordered workspace edit sequences as one validated transaction. Honor undo boundaries across calls, line-ending conversions and drafts edited before their first display.

## 0.241.0

Honor execution capabilities and task system registration, complete custom tasks by execution ID, and send problem matcher start and end events with the associated execution. Keep local task approvals tied to the resolved plan.

## 0.240.0

Let extensions create and edit untitled documents before opening an editor. Keep mixed draft and file changes together, track language and encoding, and use native Save As with revision checks for the first save.

## 0.239.0

Move editor tabs through MainThreadEditorTabs, including background tabs and linked file views. Preserve pinning, focus and tab identity when reordering or moving across editor groups.

## 0.238.0

Resolve workspace text encoding and decoding through the Code OSS codecs. Respect file and language settings, byte order marks, explicit encoding requests and automatic detection with configured candidates.

## 0.237.0

Connect both syntax token queries to the editor’s Tree-sitter grammars and theme colors. Report UTF-16 token ranges and font styles, notify extensions of palette changes, and reject stale document results.

## 0.236.0

Connect custom text editor navigation to the symbol picker, breadcrumbs, cursor position and Go to Line. Capture and restore opaque panel state on preview, preserve the selection until acceptance, and cancel stale requests after edits and disposal.

## 0.235.0

Load extension translations through both MainThreadLocalization methods. Apply language-specific command and view labels, support local language packs for built-in extension messages, and fall back to source strings if no valid bundle is available.

## 0.234.0

Complete the MainThreadLanguageFeatures method table. Request multi-document highlights for visible split editors, clear stale peer decorations when files or layouts change, and keep occurrence navigation local to the active file. Make the Timeline test wait for the first refreshed page after pagination ends.

## 0.233.0

Support WebviewPanel.iconPath with live product icons, extension-local SVG and PNG images, and light and dark variants. Update ordinary, restored and custom editor tabs without reloading the page or stealing focus.

## 0.232.0

Support all nine MainThreadComments methods. Review extension threads in the Comments panel and editor gutter, create drafts on permitted ranges, reply, edit, react and resolve with extension commands. Preserve draft text on failures and share inline space with CodeLens.

## 0.231.0

Connect MainThreadDocumentDiff to the pinned advanced diff worker. Compare live files, provider documents, comparison snapshots and notebook cells with UTF-16 ranges, trim options, moves and cancellation.

## 0.230.0

Measure extHost.protocol.ts on both sides of the pinned RPC connection. Check the live method table against the TypeScript declarations, flag simple stubs separately and record method dispatches from integration tests.

## 0.229.0

Complete the MainThreadFileSystem method table. Activate providers on demand, preserve typed errors, support same-provider transfers and route local file copy, rename and Trash through checked workspace edits.

## 0.228.0

Connect terminal data and command subscriptions in both directions. Gate PTY forwarding on active listeners, preserve streaming UTF-8 and keep shell integration signatures out of data events.

## 0.227.0

Connect both data channel actors in the 1.150.0 protocol. Support proposal-gated link rules, lazy providers, shared watchers, cached presentations and opt-in document change metadata.

## 0.226.0

Handle MainThreadTextEditors.$tryShowEditor and $tryHideEditor for legacy extensions. Reopen a model in the selected group and close its exact local, comparison or provider tab through the normal workbench checks.

## 0.225.0

Add 22 word and word-part cursor commands for extensions and shortcuts. Navigate camelCase, acronyms and joined identifiers, extend reversed selections, and honor editor.wordSeparators in the active document.

## 0.224.0

Add cursorMove and 24 directional movement and selection commands for extensions and keybindings. Respect graphemes, preferred columns, wrapped rows, collapsed regions and viewport boundaries. Apply all cursors in the active pane and publish the resulting selections before completing the command.

## 0.223.0

Report mouse, keyboard and command selection changes to extensions across local files, split panes and provider documents. Keep the input source when typing and moving cursors quickly, including secondary selections and reversed UTF-16 ranges.

## 0.222.0

Expose local files opened directly in comparisons as read-only extension documents. Preserve encoding and line coordinates. Let regular editors load current disk contents, share the live buffer and restore the comparison snapshot when the last editable view closes.

## 0.221.0

Report measured visible lines on the modified side of read-only comparisons. Map extension reveal requests through deleted lines and split alignment gaps. Keep separate viewport state and original revisions for comparisons sharing a modified document, and discard requests from replaced snapshots.

## 0.220.0

Copy local text tabs between groups by dragging with Option on macOS or Ctrl on Windows, or call copyActiveEditor from an extension or keybinding. Duplicate groups in all four directions with independent cursors, shared undo, pins, preview and recent-tab order. Replace copied previews without closing their original views.

## 0.219.0

Report measured text editor visible ranges to extensions for local files, split views and provider documents. Follow scrolling, layout, folded sections and soft wraps. Suppress unchanged notifications and reject stale viewport updates.

## 0.218.0

Split local files and untitled drafts across editor groups with independent cursors, scrolling and extension decorations. Share one undo history, save operation and recovery draft. Support directional splits, Open to the Side and focused or background extension views. Protect the final dirty view when closing or merging groups.

## 0.217.0

Track local text editors separately from the files they show. Give extension views independent cursors, decorations, column changes and edit targets while sharing document versions and source control comparisons. Reject stale native view requests.

## 0.216.0

Remove built-in Chat, its toolbar button, menus, shortcut, participant support and model picker. Keep the secondary side bar for extension views and retain independent provider and tool APIs for extensions.

## 0.215.0

Return to the most recently used editor after a close or move, with an option to prefer the adjacent tab. Restore per-group visit order after reopening a workspace, even when some files are missing. Honor explicit extension requests to close groups while protecting unsaved tabs.

## 0.214.0

Move individual editors within a tab strip or between groups from View, keyboard shortcuts or extension commands. Create empty groups on all four sides, retain groups when their last tab closes, and choose where new tabs appear. Preserve dirty buffers and undo history across moves.

## 0.213.0

Navigate and move whole editor groups with directional shortcuts and extension commands. Match shared edges, prefer the most recently used neighbor and support wrap-free focus. Empty groups now accept focus without opening a document, including during background loads.

## 0.212.0

Maximize an editor group without losing its grid, expand it to the limits of neighboring panes or restore equal group sizes. Resize focused views and editor dimensions from the workbench or extensions. Preserve maximization across workspace recovery.

## 0.211.0

Add eight editor layout presets and let extensions set and inspect nested row and column layouts. Report measured group sizes, restore empty slots with the workspace and merge surplus groups without closing editors or losing pinned tabs and undo history.

## 0.210.0

Add Zen Mode with restorable sidebars, panels, centering and native fullscreen ownership. Change tabs, line numbers, bars and notification visibility while editing, exit with two Escapes and run the layout commands from extensions.

## 0.209.0

Toggle Centered Layout from View, the Command Palette or extensions. Drag either margin, hold Alt to move one side or double-click to reset. Save sizing with the workspace and automatically reclaim space for editor columns and side-by-side diffs.

## 0.208.0

Draw indentation guides and highlight the active scope in local and provider-backed text editors. Respect tab stops, per-document indentation, blank lines, folded ranges and language overrides. Read guide settings in extensions and use up to six pairs of theme colors.

## 0.207.0

Render spaces and tabs under all five whitespace modes in local and virtual text editors. Configure colored column rulers and theme overrides, toggle marks from View and run whitespace commands from extensions. Keep markers aligned with multiple selections, wrapping, zoom and scrolling.

## 0.206.0

Configure editor font size, line height and absolute, relative, interval or hidden line numbers. Zoom text editors and notebook cells from View, the Command Palette or extensions. Synchronize local line-number changes through TextEditor.options and keep breakpoint clicks available when labels are hidden.

## 0.205.0

Reference extension tools in participant chats using #name completions or the Add Context picker. Validate eligibility, ownership and UTF-16 prompt offsets, keep tool references distinct from files in typed history and resolve duplicate names through explicit choices. The offline Text Stats participant can invoke the marker scanner on typed text.

## 0.204.0

Attach local files, editor selections and the current line to explicit chat participants. Review and remove references in the composer, preserve them with drafts and reject stale ranges before dispatch. The extension host delivers typed URI and Location references. Text Stats handles attachments offline, including live unsaved edits.

## 0.203.0

Route native Chat messages to extension participants. Complete @mentions and slash commands, render streamed replies, invoke tools with the active request token, run command buttons, send feedback and follow up on prior turns.

## 0.202.0

Open a native Chat view beside the editor. Select extension models, stream Markdown, stop a response and switch between conversations with independent drafts. Try the offline text counter without a subscription.

## 0.201.0

Ask before sharing prompts or token counts with a model that requires approval. Show the requester, provider, model and account, scope decisions to this session, and report access changes to extensions.

## 0.200.0

Run extension-provided language model tools with input validation, native confirmation, progress and cancellation. Try a complete offline model and tool exchange with the marker counter example.

## 0.199.0

Support language model providers and clients in trusted extensions. Discover models by vendor, count tokens, stream text, binary data and tool calls, and cancel requests independently.

## 0.198.0

Add a Changelog tab to extension previews. Read versioned Open VSX release notes or package files on demand and follow links between the README and changelog.

## 0.197.0

Run without debugging, review duplicate launches and control when debugging opens the sidebar. Support compact child sessions, a movable toolbar, title bar and docked controls, debugger status colors and extension presentation options.

## 0.196.0

Show packaged PNG images in extension READMEs and turn standalone HTTPS images into clickable captions without automatic external requests.

## 0.195.0

Bundle the Code OSS Emmet extension for markup and stylesheet suggestions, snippet expansion, wrapping and structural edits. Add Show Emmet Commands and opt-in Tab expansion with native indentation fallback.

## 0.194.0

Add Go to Bracket, Select to Bracket and Remove Brackets with multi-cursor editing, undo, language settings and extension-provided delimiters.

## 0.193.0

Support classic and module workers created from Blob URLs in browser extensions, with immediate URL revocation, nested workers and local module imports.

## 0.192.0

Run independent tasks and debug watchers together. Review each launch separately, select its output, restart or terminate one run or all of them and configure task instance limits.

## 0.191.0

Preview Markdown in native webview tabs with live edits, source navigation, local images, locking and session restoration. Expose built-in commands and focused webview title actions through workbench menus.

## 0.190.0

Give each debug session a selectable console with independent scroll, drafts, history and output. Honor MergeWithParent, automatic opening and close-on-end preferences.

## 0.189.0

Add line and block comment actions with keyboard shortcuts, multi-cursor undo, language settings and extension-supplied comment delimiters.

## 0.188.0

Use file encoding settings for local search, replace, diffs, Git comparisons and closed-file extension edits. Keep open buffers authoritative and refuse lossy replacements.

## 0.187.0

Bundle Markdown path and heading completions, outline and workspace symbols, link validation, folding, navigation, quick fixes and cross-file heading rename.

## 0.186.0

Add Change File Encoding, Open File with Encoding and files.encoding defaults. Support 37 choices, strict conversion checks, draft recovery and extension-requested local decoding.

## 0.185.0

Make LF and CRLF selectable from the status bar and support extension line-ending edits, undo, saves and recovery.

## 0.184.0

Enable embedded CSS, JavaScript and TypeScript in HTML. Map completions, diagnostics, hover, navigation, rename, signatures and CSS color tools back to the source page.

## 0.183.0

Run independent debugging sessions and compounds together, switch the active session and stop a group. Support parent-managed lifecycles and reviewed adapter requests to start child sessions.

## 0.182.0

Add 24 line and selection commands to the editor, menus and extension host. Move and duplicate lines, join, sort, deduplicate, trim, transform case and transpose Unicode characters.

## 0.181.0

Make indentation selectable in the status bar. Detect indentation per file, convert tabs and spaces with undo, and share editor options with extensions and formatters.

## 0.180.0

Add built-in HTML completion, automatic tag closing and quotes, linked tag editing, rename, local navigation, symbols, hover, folding and formatting.

## 0.179.0

Show Git blame for the current line in the status bar and optionally in the editor. Open historical diffs through renames, distinguish staged and unsaved changes and support blame templates and whitespace settings.

## 0.178.0

Bundle CSS, SCSS and Less language services with diagnostics, completions, colors, formatting, quick fixes, symbols and same-file navigation and rename.

## 0.177.0

Show extension quick fixes in the terminal toolbar and picker after Bash or Zsh commands. Support insertion, confirmed execution, HTTPS links and extension commands.

## 0.176.0

Render inline values for the selected paused debug frame. Support extension text, variable lookups, expression evaluation, refresh events and the debug.inlineValues preference.

## 0.175.0

Bundle JSON and JSONC language features with diagnostics, completions, hovers, document symbols, formatting, folding and color previews. Resolve local and inline schemas offline.

## 0.174.0

Expose Timeline title, inline and context actions from extensions. Support multiple selections, scoped command arguments and refresh-safe menu dispatch.

## 0.173.0

Follow Git renames in Explorer Timeline. Compare each commit at its original paths, including moves with edits, and show both names in diff tabs and tooltips.

## 0.172.0

Add Explorer Timeline with extension events, workspace history, paging and pinning. Inspect local Git revisions as read-only diffs against their first parent.

## 0.171.0

Support Paste As for clipboard images and copied files with separate one-time approval, request-scoped bytes, URI lists and relative path insertion.

## 0.170.0

Show paused values in editor hovers using extension-provided evaluatable expressions and the selected debug frame. Fall back to cached locals on adapters without hover evaluation.

## 0.169.0

Carry prepared extension data between editor copy, cut and paste gestures. Keep private items in the host, match the original clipboard entry and preserve secondary selections.

## 0.168.0

Display extension-suggested names during F2 rename with automatic and manual requests, keyboard and mouse selection, cancellation and stale-result checks.

## 0.167.0

Show extension-provided notebook cell status items with left and right alignment, tooltips, refresh events, viewport tracking and commands.

## 0.166.0

Support Step Back and Reverse Continue on capable debug adapters, including per-thread controls, keybinding contexts and replay in the Counter sample.

## 0.165.0

Add session-approved automatic extension paste for local editors, provider matching, ordered kind preferences and a plain-text fallback when providers time out.

## 0.164.0

Render notebook cell title actions and overflow menus with per-cell conditions, enablement and execution state. Deliver the original NotebookCell to extension commands even when a different cell is selected. Share menu tables across cells and invalidate stale actions.

## 0.163.0

Open dropped files in the native editor or hold Shift to choose an insertion at the pointer. Support extension document drop providers, URI lists, lazy file reads, snippet text, additional edits and workspace-relative path actions. Cancel obsolete drops.

## 0.162.0

Evaluate multiline expressions directly in the Debug Console, browse history and accept adapter suggestions with a mouse or keyboard. Track UTF-16 replacement ranges, completion trigger characters and the selected stack frame. Cancel stale requests on input, frame or session changes.

## 0.161.0

Show extension-contributed notebook toolbar commands, nested menus and overflow on the active notebook. Update availability as the focused notebook, kernel and selections change. Revalidate the target before invoking a command.

## 0.160.0

Apply numbered snippet transformations when leaving a placeholder. Keep mirrored occurrences linked on reentry and validate the active document, selection and snippet session before replacing text. Bound regex work, result size and the reply wait.

## 0.159.0

Add Paste As and Paste as Text, including extension-provided text actions, command preferences, on-demand resolution, snippets and additional workspace edits. Respect clipboard consent, cancellation and changed selections.

## 0.158.0

Add Rerun Last Task and Restart Running Task to the task panel, Command Palette, user shortcuts and extension commands. Resolve tasks again in their original folders, refresh dependencies and inputs, wait for the previous execution to end, and require a fresh review before launch.

## 0.157.0

Route extension Save As requests through native destination dialogs for open text, provider, notebook and custom editors. Queue them with other modal requests, recheck the model after the prompt and wait for provider completion. Include dirty untitled drafts when requested by Save All.

## 0.156.0

Render extension editor title actions as compact toolbar icons for active text files, provider documents and diffs. Respect context and product icon themes, show submenu choices, and move excess actions into More as groups narrow. Revalidate targets before dispatch.

## 0.155.0

Run to the cursor from a launch configuration or a paused frame without changing saved breakpoints. Restore current breakpoints on stop or failure. Jump to an executable destination using the adapter’s goto targets, including generated sources, and dismiss obsolete target choices.

## 0.154.0

Expand snippet variables and bounded regular expression transforms in editor inserts, workspace edits, completions and inline suggestions. Resolve file, word, workspace, selection, time, comment and random variables. Keep generated defaults identical across linked fields and protect the selection when a transform fails.

## 0.153.0

Run approved process and shell tasks in interactive desktop terminals with terminal input, real exit codes, ANSI rendering and mirrored problem matchers. Route custom task input and resizing back to extension pseudoterminals. Honor reveal, focus, close and panel preferences while preserving task review and the combined log.

## 0.152.0

Match workspace regexes within each line unless Code - OSS detects a multiline pattern or the caller requests one. Preserve complete matches beside Unicode preview boundaries, handle zero-width matches safely, and honor case-sensitive query globs by default on all platforms.

## 0.151.0

Show matching extension language tools beside the editor language mode with severity, busy indicators, details, actions and persistent per-profile pins. Recheck selectors on file or mode changes and reject actions from stale menus. Cover command identity and the GPUI menu with host and desktop tests.

## 0.150.0

Route modal extension messages through GPUI prompts with severity, detail, mnemonic labels and explicit close actions. Preserve button identity and queue modal requests with extension file and clipboard dialogs. Cover the real host bridge and native prompt responses in an isolated desktop test.

## 0.149.0

Workspace searches use folder-specific settings, ignore files and Code - OSS glob matching. Text search for eligible extensions streams UTF-16 ranges and previews, includes unsaved text, honors cancellation and supports explicit virtual-folder queries.

## 0.148.0

Extensions can query code actions, prepare a rename, delegate recursive navigation and discover notebook serializers through VS Code commands. Registered command aliases are discoverable, and stale provider results are canceled when a document changes.

## 0.147.0

Debuggers can restart individual frames and offer a choice of step-in targets when supported by the adapter. Added navigation up, down, to the top and to the bottom of a paged call stack.

## 0.146.0

Extensions now receive window focus and activity changes independently. Keyboard, pointer and scripted webview interactions resume activity after an idle period without passing input contents to the host.

## 0.145.0

Extensions can decorate local files in Explorer and editor tabs with badges, theme colors and tooltips. Propagated changes mark containing folders, and disposed providers and late responses are cleared.

## 0.144.0

Extension trees that enable multiple selection now support Shift ranges and Command-click or Ctrl-click toggles. Menus adapt to the selected rows and multi-row drags pass original items to the provider.

## 0.143.0

Task problem matchers can find nested source files from compiler filenames or path suffixes. Searches honor workspace folders and exclusions, refresh between watch builds and finish before dependent tasks or debugging proceed.

## 0.142.0

Extensions can use window.showWorkspaceFolderPick to choose a project by name or path. Duplicate labels show full paths and the extension receives the original workspace folder object. Typing in a picker now focuses the best match even when the previous item still matches.

## 0.141.0

Select multiple notebook cells, run or cancel the selected code cells together, and delete cell ranges in one edit. Native selection ranges stay in sync with extensions and survive edits, Save As and reopening a closed tab.

## 0.140.0

The Call Stack now lists running and paused threads by session. Select a paused thread to inspect its stack and variables, pause a running thread or focus the next paused thread. Adapters can opt in to stepping and resuming one thread at a time.

## 0.139.0

Extension tree views now show title actions, inline row buttons and grouped context menus with submenus. Actions observe context changes and receive the original tree item. Stale actions are discarded after a refresh or disposal.

## 0.138.0

Extensions can update a native Quick Pick or Input Box while it is open. Added active item previews, grouped results, detail matching, multi-step prompts, toolbar and item actions, and protection against clicks on replaced items.

## 0.137.0

Extension input boxes now support default selections, masked fields and live validation. Errors stay in the input box for correction. Enter waits for validation of the latest edit.

## 0.136.0

Open VSX searches and downloads retry temporary connection failures on a fresh connection. A malformed optional extension pack list can be skipped while required dependencies still go through review.

## 0.135.0

Type @ in Extensions to filter installed, enabled, disabled or recommended extensions locally. Add search terms to match names and IDs, then press Enter to open the first result. Incomplete filters stay local.

## 0.134.0

Browse workspace extension recommendations in the Extensions sidebar. Trusted folders and saved workspaces contribute suggestions and exclusions. Only selecting a suggestion sends its ID to Open VSX.

## 0.133.0

Review optional extension pack members separately from required dependencies. Include nested packs or skip them, then approve all staged packages together. Extension Info lists related extensions and opens their local details or an exact Open VSX search.

## 0.132.0

Enable or disable installed extensions for a workspace from the Extensions list or details tab. An update keeps the extension disabled. Extensions that depend on it stop loading until you enable it again. The workbench checks for changes from other windows before saving a preference.

## 0.131.0

Extensions can inspect notebooks without opening tabs, open them in specific editor groups and reveal cells while keeping focus elsewhere. The host tracks visible notebook editors and their columns as you move and close tabs.

## 0.130.0

Inspect and copy exception messages, break modes, nested causes and stack traces while paused. The debugger keeps the current stop’s details across frame changes and discards late responses after execution resumes.

## 0.129.0

Reopen a trusted workspace to restore webview panels from extensions that register serializers. The extension receives the saved JSON and supplies fresh HTML and permissions. The page can read its state with getState after the restart.

## 0.128.0

Extensions can open documents, webviews and custom editors in columns one through nine. Empty groups accept dropped tabs and new documents. Opening beside the active editor follows the configured split direction.

## 0.127.0

Choose which exceptions pause a debug session and set conditions when the adapter supports them. The workbench remembers explicit choices for each debugger type and shows verification results from the selected session.

## 0.126.0

Switch between independent extension output channels and the workbench log. Select and copy output, clear a channel, pause automatic scrolling or change its log level. Extension requests to reveal, replace and hide a channel honor focus and preserve other channels.

## 0.125.0

Extension status items respect alignment and priority, show inline icons and follow theme colors. Clicking an item preserves its original command arguments. A stale click cannot run a replacement command.

## 0.124.0

Extensions can supply their own product icons for status items and actions. Aliases can point to built-in icons or another loaded extension’s font. Switching product themes updates the icons and choosing Default restores the original artwork.

## 0.123.0

Browse loaded scripts in the selected debug session while it runs or pauses. Open local files and generated sources from Run and Debug or the Command Palette. Refresh changed generated tabs and close unloaded ones when the adapter reports a change.

## 0.122.0

Extensions can change cells and metadata in multiple open notebooks with a single WorkspaceEdit. The workbench checks each notebook before applying the batch. Unchanged cells retain their editors and undo histories. Save writes the updated metadata and binary outputs through the serializer.

## 0.121.0

Select a product icon theme to change activity bar, toolbar, status and other native icons. Local font glyphs follow the current foreground color. The picker remembers the theme and falls back to the built-in artwork where an icon is missing.

## 0.120.0

The color picker saves the selection even when extensions are disabled. Customize workbench colors and syntax groups globally or by theme ID. User and trusted workspace overrides reload when settings change.

## 0.119.0

Color themes can style the terminal, including all 16 ANSI colors, the cursor, selections and Find matches. Switch themes without restarting a shell or losing scrollback. Bold text uses bright ANSI variants unless disabled in settings.

## 0.118.0

Save As creates a new notebook through its registered serializer and keeps the current cell selected. The original file stays untouched. If the notebook changes while saving, the original editor stays open with those edits.

## 0.117.0

Use Save As in binary custom editors to write a new file through the extension, including when the original file changed externally. The new editor takes the original tab’s position and pin. If another edit arrives while saving, the original stays open with the new changes.

## 0.116.0

Editable binary custom editors can restore unsaved work after a crash or restart. Keep and Close becomes available once the provider backup is recorded. Changed files on disk are protected, and missing local backups open the saved file with a warning.

## 0.115.0

Selecting a stack frame can open generated code from the debug adapter in a read-only tab at the paused line. Each session has its own sources, including when two adapters use the same reference. Stopping one session closes only its tabs.

## 0.114.0

Find text across terminal output and scrollback in each split. Search handles wrapped lines, wide characters, combining marks, case, whole words and regular expressions. Matches refresh as new output arrives.

## 0.113.0

Explorer renames and moves can update JavaScript and TypeScript imports and re-exports. Inspect edits before moving the file, including changes to unopened files. Each workspace folder uses its own project and language settings.

## 0.112.0

Extensions can propose edits before a file is created, renamed or deleted. Inspect the proposed changes, apply or skip them, or cancel the file operation. A changed document prevents stale edits from landing.

## 0.111.0

File icon themes can draw TrueType, OpenType and WOFF 1 glyphs in Explorer, tabs and search results. The picker resolves localized theme labels. Each icon can choose its own font, size and color.

## 0.110.0

Start several local debuggers from a compound launch configuration. Switch between their stacks and variables, step each program independently and stop one or all sessions. A failed launch cleans up its peers so the group can restart.

## 0.109.0

Split local shells or extension terminals into resizable panes. Switch focus, detach a pane into its own group or close one terminal while its neighbors keep running.

## 0.108.0

Browser extensions can load local ES modules, import the VS Code API and run classic or module workers. A word count example shows how to process a selection on a worker thread.

## 0.107.0

Extension workspace edits can create, rename and delete local files alongside text changes. Review replacements and deletions first. Renaming a file carries its open editor and unsaved changes along.

## 0.106.0

Extensions can apply snippets and plain text together across files. Fields with the same number stay linked across ranges in the active editor, and other affected tabs open with unsaved edits for review.

## 0.105.0

Select matching occurrences or add cursors above, below or at selected line ends. Extensions can read and set multiple selections and respond to cursor changes in local and provider editors.

## 0.104.0

While paused, add a data breakpoint to a variable or Watch expression. Choose a supported access type, edit conditions and hit counts, and keep persistent breakpoints for the matching debugger.

## 0.103.0

Task and debug configurations can use command variables and interactive inputs. Review a command and its arguments before it runs, cancel a pending input or stop waiting for its result. The resolved task has a separate review.

## 0.102.0

Follow underlined document links with Cmd+click or Ctrl+click. Add Alt to open files beside the current editor. Extensions can resolve the target when you click, and local file links can select a line or range.

## 0.101.0

Edit and save native tabs backed by extension filesystems. Provider writes preserve the encoding and check for external changes. Read-only snapshots stay protected, and edits made while saving remain available for the next save.

## 0.100.0

The editor marks added, modified and deleted lines in the gutter and overview ruler. Navigate between changes with Alt+F5 and Shift+Alt+F5. The editor uses the extension’s comparison when available and otherwise compares tracked files with the Git index.

## 0.99.0

Hold Ctrl and press Tab to cycle through recent tabs in the active group. Release Ctrl to switch or press Escape to cancel. Open editors can also be filtered across groups in Quick Open.

## 0.98.0

Set function breakpoints in Run and Debug or from an extension. The workbench remembers them across restarts, sends conditions and hit counts to supporting adapters, and reports rejected or unverified breakpoints.

## 0.97.0

Short-lived terminal processes can finish before the workbench starts reading. The reader now starts before the last terminal descriptor closes, preserving queued output on macOS. Recent history, session recovery and extension installation also release profile locks explicitly during concurrent process startup.

## 0.96.0

Extensions can observe source control changes on open files and read line changes from diff editors. A file and its comparison can stay open side by side with independent change ranges.

## 0.95.0

Source Control shows extension status commands and compares files with the provider’s original or staged version. Open a comparison from a resource’s context menu or choose a matching provider for the active file.

## 0.94.0

Right-click a tab to see extension commands for that resource. Menus use the clicked editor’s language, group, pin and preview state, including inactive tabs. Commands receive the resource URI and tab location.

## 0.93.0

Extensions can show virtual text documents in native, read-only editor tabs. Provider updates refresh the shared model. Tabs keep the full URI, selection and editor group separate from local files.

## 0.92.0

Open Recent lists files, folders and workspaces across windows. Use Ctrl+R to search by name or path, or choose an item from the Welcome page. Temporary previews stay out of the list until you keep them.

## 0.91.0

Extensions can run commands in interactive system Bash and Zsh terminals and follow execution events, working directory, streamed output and exit status. The native terminal streams bytes from eligible extension terminals only.

## 0.90.0

Review up to 32 completed test runs in the Testing view. Select earlier output and failures, return to live results, rerun a selection or rerun failed tests. Extensions receive aggregated results from the same runs.

## 0.89.0

The Testing view can run supported profiles continuously for an entire workspace, a suite or one test. Profiles control reruns. Stopping a single run leaves the watcher available until you stop continuous mode.

## 0.88.0

Fold and unfold code with native keyboard shortcuts, the editor menu or the Command Palette. Language extensions can supply folding regions. Navigating into a folded block reveals the target without editing the file.

## 0.87.0

Notebook outputs can load inherited renderers, resolve other renderer APIs and use static and kernel preloads. Messages stay scoped to the selected controller and renderer. A failing optional extension no longer prevents the base renderer from showing output.

## 0.86.0

Reopen Closed Editor restores the last closed file or batch with its tab position, group, pin and selection. It reads the latest file from disk and skips missing or already open files. Text and Settings history survives a restart.

## 0.85.0

Drag an extension tree row onto another row or onto empty space to drop it at the root. Hover over a compatible tree in the Activity Bar to switch destinations. Transfers respect declared types and are cancelled on refresh or disposal.

## 0.84.0

Single-click a text file in Explorer or Search to preview it. Each group reuses its own italic tab. Double-click, edit, pin, save or use Keep Open to retain the file. Extension requests can opt into previews, and the tab API reports the result.

## 0.83.0

Pin a tab from its context menu or the editor toolbar. Pins follow tabs between groups and survive text session recovery. Close Saved Editors in Group keeps pins and unsaved work. Extensions can observe pin changes through `Tab.isPinned`.

## 0.82.0

Tasks can prompt for text or offer named choices before command review. Dependencies share answers within the same configuration for a single run. Cancelling an input also cancels dependent tasks and debugger launch.

## 0.81.0

Source Control extensions can add toolbar buttons and context menus to groups and individual resources. Actions respect current context and enablement and receive the original provider object when invoked.

## 0.80.0

Browse call and type hierarchies in a persistent sidebar. Switch directions, drill into related symbols and retrace your steps without closing the results. Source links work across files and workspace folders.

## 0.79.0

Source Control now lists extension-provided repositories alongside Git. Browse collapsible groups, open resources and diffs, and submit an extension’s input command. Each provider retains its own draft and can supply a commit template.

## 0.78.0

Parse multiline compiler diagnostics in Tasks. Named and inline patterns can combine messages and locations across lines and loop over multiple findings for a single file. Matching stays separate for each output stream and build.

## 0.77.0

Add, edit and refresh Watch expressions in Run and Debug. Expressions follow the selected stack frame and persist across restarts. Use Set Value on supported variables and watches while paused. The adapter controls which entries are editable.

## 0.76.0

Background tasks can signal readiness to dependent tasks and the debugger. The task runner recognizes `$tsc-watch` and custom or extension-provided watch patterns, keeps pre-launch watchers alive while debugging and stops them when the session ends.

## 0.75.0

Display custom notebook output with standalone extension renderers in the system webview. Renderer messages are scoped to the notebook and live output. Unsupported output keeps its native fallback.

## 0.74.0

Drag tabs to reorder them or move them between editor groups. Move Editor Left and Move Editor Right are also available from the Command Palette and user keybindings.

## 0.73.0

Split any editor group right or down, resize each divider independently, and restore nested layouts with unsaved drafts. Extensions can place text editors and webviews beyond the second column.

## 0.72.0

Run the bundled TypeScript service independently for each open workspace folder. Module aliases, diagnostics, unsaved edits, rename and configuration reloads respect nested project boundaries.

## 0.71.0

Use `preLaunchTask` and `postDebugTask` in debug configurations. Each task graph is reviewed before it starts. Declining, cancelling, matcher errors and failed prerequisites stop the launch.

## 0.70.0

Stack the two editor groups with Split Editor Down. Toggle between rows and columns, drag or double-click the divider, and restore the layout with the session.

## 0.69.0

Save a workspace, add folders or remove a root from Explorer. New folder sets open separately. Extension file searches respect their base, and implicit settings updates stay in the workspace.

## 0.68.0

Open multiple private shell tabs, pick a working folder, and use workspace-aware extension terminals with folder-specific environment changes.

## 0.67.0

Select a repository in a multi-folder workspace from Source Control. Branch operations, staging and commit reviews use the selected folder. Each folder retains its own commit draft while the window stays open.

## 0.66.0

Run and Debug lists launch configurations by folder and from the workspace file. Folder-aware providers, working directories and named variables use the selected scope.

## 0.65.0

Native editor preferences now honor saved workspace settings and folder-specific overrides. Same-name tabs show their directories. Editing a workspace setting preserves the rest of the workspace file.

## 0.64.0

Discover tasks in every workspace folder and in saved workspace files. Resolve dependencies, commands and diagnostics in the correct folder, including named folder variables.

## 0.63.0

Discover extension tests in the native Testing sidebar. Run a test or suite, refresh discovery, cancel runs and inspect failure details. The palette also supports extension debug and coverage profiles.

## 0.62.0

Launch contributed terminal profiles from the palette or terminal toolbar. Follow extension-provided links in extension terminals with Command-click or Control-click.

## 0.61.0

Open local `.code-workspace` files or select multiple folders. Explorer, Quick Open, Search and extensions see the folder set. Reopening a changed set requires its own trust decision.

## 0.60.0

Edit breakpoint conditions, hit counts and log messages from the gutter, Breakpoints list or Command Palette. Debug adapters report unsupported fields. The Counter example demonstrates all three features.

## 0.59.0

Build tasks can report TypeScript, ESLint, GCC and custom single-line diagnostics directly in Problems. Rerunning a task replaces its own findings.

## 0.58.0

Extension Quick Picks support multiple selections, initially checked choices, keyboard and mouse toggles, filtering and cancellation. Duplicate labels retain their distinct identities.

## 0.57.0

Create or switch local Git branches from the status bar or Command Palette. The editor verifies that the source and destination commits still match the reviewed branches and asks Git to protect ignored files.

## 0.56.0

Choose an extension’s file icon theme, restore the built-in icons or hide them with **Preferences: File Icon Theme**. The choice persists and updates Explorer, tabs, breadcrumbs, Search and Source Control.

## 0.55.0

Open and save BOM-marked UTF-16 LE and BE files without changing their byte order. Recovery, search and replace, Git previews, extension edits and diffs recognize these files. The status bar reflects each file’s encoding and indentation settings.

## 0.54.0

Notebook cells preview PNG and JPEG images and styled Markdown alongside text output. Unsupported or oversized items fall back to text. Saving preserves original output data.

## 0.53.0

Run compound tasks with parallel or sequential dependencies. Review all commands before launch, stop the group from the Tasks panel and see the combined output. A shared dependency runs once.

## 0.52.0

New folders open in Restricted Mode pending a trust decision. Manage Workspace Trust controls extension execution, Git, tasks, debugging and workspace settings. Text editing and draft recovery work in either mode.

## 0.51.0

Bundled JavaScript and TypeScript IntelliSense starts when opening saved scripts, including JSX and TSX. It supports import-aware navigation and completion, signatures, diagnostics, rename, quick fixes and organizing imports.

## 0.50.0

Search and change user or workspace preferences with **⌘,**. Edit profile shortcuts in **⌘K then ⌘S**. Custom chords and overrides reload without restarting. Native editors follow indentation settings.

## 0.49.0

Check for updates in extension details. Install newer versions and required dependencies from Open VSX with a package review. Existing archives stay in place until the host confirms the expected extension IDs and versions.

## 0.48.0

Navigate callers, callees and type relationships with native pickers. Added linked editing, format on type and extension APIs for folding ranges and inline values.

## 0.47.0

Commit staged changes from Source Control with **⌘Enter** or the Commit button. The app confirms the repository and checks that the branch and staged changes still match the preview.

## 0.46.0

Search all matches, including unsaved text, with regex, case, word and path filters. **⇧⌘H** previews replacements. Confirmed edits open for review with per-file undo and stale-result checks.

## 0.45.0

Added delayed and focus-based Auto Save, format on save, source actions and extension save listeners for text documents. Save participants can update the target buffer before writing. Stale responses cannot overwrite new edits. Recovery releases its workspace lock explicitly on close.

## 0.44.0

Reopen a folder to restore both groups of text tabs, selections, layout and unsaved edits. **Keep and Close** preserves text drafts without writing to the source files. Recovery keeps the original disk contents for conflict checks.

## 0.43.0

Suggestion lists honor provider preselection and `editor.suggest.insertMode`. Use **Shift+Enter**, **Shift+Tab** or Shift-click to switch between insertion and replacement for one completion. Extensions can invoke the same actions.

## 0.42.0

Press **⌘→** to accept the next word of an inline suggestion or hover over it to accept a word, line or full suggestion. Partial edits preserve the remaining preview and each undo step. Extensions receive partial acceptance events and their command runs on final acceptance.

## 0.41.0

Extensions can provide inline suggestions. Type or run **Trigger Inline Suggestion**, cycle alternatives with **⌥[** and **⌥]**, then press **Tab** to accept or **Esc** to dismiss. Multiline previews, snippets and follow-up commands are supported.

## 0.40.0

Click extension CodeLens actions above the line they refer to. Commands keep their original arguments and refresh on provider changes and edits. Added `editor.codeLens` and `vscode.executeCodeLensProvider`.

## 0.39.0

Semantic highlighting layers extension-provided colors over native syntax highlighting. Full-document and range providers can update an open file without editing it. Added all four public token and legend commands.

## 0.38.0

Saved documents show color values from extension providers. Use `editor.colorDecorators` and `editor.colorDecoratorsLimit` to control the highlights. Extensions can request colors and replacement formats through both public color commands.

## 0.37.0

Language extensions can highlight reads and writes of the symbol under the caret. Use **F7** or **⇧F7** in a text editor to navigate occurrences. In a comparison the same shortcuts still navigate changes. Added `vscode.executeDocumentHighlights`.

## 0.36.0

Language extensions can show read-only type and parameter hints inside the editor. Hints respond to edits, extension refresh events and `editor.inlayHints.enabled`. Added the public `vscode.executeInlayHintProvider` command.

## 0.35.0

Expand and shrink the current selection with **⌃⌘⇧→** and **⌃⌘⇧←**. The Selection menu uses language extensions for nested expressions and supports basic expansion without a host. Extensions can request selection ranges for multiple positions.

## 0.34.0

Use **⌘K then ⌘F** to format the primary selection or current line with an extension. The selection follows the edit and **⌘Z** undoes it in one step. Document formatting can also use range providers. Multiple matches use `editor.defaultFormatter` or open a picker. Added both public formatting query commands.

## 0.33.0

Search workspace symbols with **⌘T** or `#` in Quick Open. Results include container and file names, support fuzzy matching and resolve locations on selection. Extensions can call `vscode.executeWorkspaceSymbolProvider`.

## 0.32.0

Go to Symbol in Editor opens with **⇧⌘O** or `@` in Quick Open. Filter nested symbols and jump to their name ranges. Extensions can query the document hierarchy through `vscode.executeDocumentSymbolProvider`. Open Folder moved to **⌘K then ⌘O**.

## 0.31.0

Extensions can request a typed completion list through `vscode.executeCompletionItemProvider`. The command supports lazy item resolution and background files, and leaves the editor’s current suggestion list open.

## 0.30.0

Added native parameter hints for extension-provided functions. The hint follows the active argument and selected overload while typing. Use **⇧⌘Space** to request a hint, **↑** and **↓** to cycle signatures, and **Escape** to dismiss.

## 0.29.0

Snippet choices now open beside the caret. Select an option to update every linked field and advance to the next tab stop. **Escape** closes the list, and **Control+Space** reopens it.

## 0.28.0

Extensions can now supply snippets from JSON and `.code-snippets` files. Type a prefix or run **Snippets: Insert Snippet** in the Command Palette. The `editor.action.insertSnippet` command also accepts a template or named snippet. Snippets can wrap selected text, use file and line variables, and follow the current indentation. Palette searches like `insertsnip` favor adjacent words.

## 0.27.0

Added interactive snippet fields for suggestions and extension commands. Tab and Shift+Tab navigate numbered fields, repeated placeholders update together, and the final cursor follows the snippet’s $0 marker. Escape leaves the text in place.

## 0.26.0

Suggestions now appear next to the caret while you type. Extension trigger characters request matching providers, and word suggestions use the provider’s filter and sort text. Use the arrow keys, Enter, Tab or a click to accept a suggestion. Escape cancels pending results.

## 0.25.1

Open VSX requests now retry once if the connection closes before a response arrives. The client leaves rate limits, certificate checks and interrupted downloads intact.

## 0.25.0

The Extensions sidebar now shows each installed extension once, with its display name and version when loaded. Local previews use the package’s PNG icon. README previews render common formatting tags natively and keep external image loading disabled.

## 0.24.0

Accepting a suggestion now resolves its additional edits and applies them with the insertion in one undo step. Extensions can run a command after the edit succeeds and ask for another suggestion list. Moving the caret, switching editors or pressing Escape cancels the request.

## 0.23.0

Source Control now separates staged and unstaged changes. Click a row for a native diff, open its file, or use the plus and minus buttons to stage and unstage individual paths. Staging requires saved changes and asks for confirmation on conflicts.

## 0.22.0

Added inline file and folder creation, rename, keyboard navigation and confirmed Move to Trash in Explorer. Renaming a folder keeps its open text buffers, unsaved changes and undo histories. Extensions receive file operation events after successful changes.

## 0.21.0

Added two resizable editor groups, Explorer’s **Open to the Side**, group focus and tab movement. Extensions can inspect both visible editors, show a document or panel beside the active file, and retain keyboard focus.

## 0.20.0

Added a native text diff editor with synchronized panes, a unified layout for narrow windows and change navigation. Compare unsaved edits with the file on disk. Extensions can open virtual comparisons, contribute review actions and highlight text, lines and gutters.

## 0.19.0

Extensions now see live editor tabs, unsaved changes and selection-independent range reveals. Added close requests for clean tabs, clipboard consent, native file dialogs, cancellable progress and status bar icons.

## 0.18.3

Replaced the blue command links in the secondary side bar with compact icon buttons and hover tooltips. Extra commands and actions without a supported icon are available under **More Actions**.

## 0.18.2

Fixed the missing `$setWebviewViewBadge` and `$setWebviewViewDescription` handlers. Extension views can change counts, tooltips, descriptions and titles without reloading the webview.

## 0.18.1

Removed the command links beneath each loaded extension in the Extensions sidebar. Commands remain available through the Command Palette and their assigned shortcuts.

## 0.18.0

Added a resizable secondary side bar for extension webviews. Open it with **⌥⌘B** or **Open in Side Bar** on a supported extension page. Fixed empty-window activation, multiline prompts, early webview messages and binary data transfer. Verified Claude Code 2.1.346 through its sign-in screen.

## 0.17.0

Click a search result, installed extension or loaded extension to open a native details tab. Review the README, publisher, release metadata and links before installation. Open VSX previews use the listed version. Local previews work offline.

## 0.16.0

Added Open VSX search and installation in the Extensions sidebar. Paste an extension ID or Microsoft Marketplace listing link to look up that ID on Open VSX. The installer selects the matching platform, verifies SHA-256 and available registry signatures, then asks for workspace trust.

## 0.15.0

Added explicit, workspace-specific VSIX installation and removal. The app stages a private copy, asks for trust and reloads installed packages on startup. Session-only loading remains available. Use `--disable-extensions` for recovery.

## 0.14.0

Added an application-wide color theme picker, built-in dark and light themes and local extension themes. Theme switches update GPUI editor colors, extension events and CSS in running scripted webviews. Try the [Paper theme](examples/paper-theme).

## 0.13.0

Added a Run and Debug sidebar, gutter breakpoints, stepping, stack frames, variables and Debug Console evaluation. Supports a single local session with a contributed executable or inline adapter. Try the [Counter debugger](examples/counter-debug).

## 0.12.0

Added task discovery, review, execution and cancellation for local tasks.json files and extension task providers. GPUI now renders extension-created process terminals and pseudoterminals. Running a task can start the host on demand.

## 0.11.0

Added extension-defined language matching, workspace file associations and Change Language Mode. The native status bar and extension API share the selected language. Syntax highlighting remains limited to the bundled grammars.

## 0.10.0

Added automatic reload for clean text buffers and a Revert File command. Replacements preserve the selection, reload BOM and line-ending information and notify extensions. Dirty buffers retain their edits after a conflicting external change.

## 0.9.0

Added extension keyboard shortcuts and chords, conditional Command Palette entries, and native editor, title and Explorer menus. Conditions refresh after `setContext`, active file changes and configuration updates.

## 0.8.0

Enabled bundled CommonJS browser extensions alongside desktop extensions. Added worker globals, extension-local resource fetch and classic worker messaging in Node. All extensions still require trust.

## 0.7.0

Added native notebook cells, serializer-based opening and saving, kernel selection, explicit execution and text output. Try the [sample notebook](docs/notebooks.md) with its local controller. Close notebooks before restarting the host.

## 0.6.0

Added custom text and binary editors hosted in WKWebView, file selectors and Reopen Editor With. The checklist example shares the normal text buffer and its undo history. The hex editor uses extension-managed binary edits, undo, redo and saves.

## 0.5.0

Added provider-backed hovers, navigation, references, rename and quick fixes. Text-only workspace edits validate all targets before changing buffers. Affected files open as dirty tabs and can be undone or saved individually.

## 0.4.0

Added writable JSONC settings for extensions, configuration change events and filesystem watchers. The local app profile stores global settings separately from VS Code. Workspace updates write to the project's `.vscode/settings.json`.

## 0.3.0

Added native extension trees and an Open Documents tree to the sample VSIX. Use a contributed “Show …” command to open a view, expand its branches and run item commands. Tree views currently support single selection.

## 0.2.0

Added extension authentication providers with per-host consent, account selection and silent session lookup. Extension secret storage uses macOS Keychain, shared across workspaces and local profiles for each extension ID. The consent dialog is for trusted extensions and does not sandbox Node code. No built-in accounts ship with the app.

## 0.1.0

First local macOS build with GPUI editing, search, Git status, a PTY terminal, local VSIX loading, the Code - OSS extension host, diagnostics, completion, formatting and WKWebView panels and views.
