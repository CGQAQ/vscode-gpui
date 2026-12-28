# Folders on other computers

A window can show a folder of another computer. An extension with a *resolver* finds the computer and starts a server there. Code GPUI has no such extension itself, and it doesn't install a server.

This is new. It was only tested with a server on the same computer that stands for another one.

## Open a folder

Install the extension first. Then use one of these ways:

- A command of the extension. Click the name of the computer in the status bar, or run **Remote: Show Remote Menu**, to see what your extensions offer.
- `code-gpui --remote NAME /path/to/folder`, where `NAME` is how the extension calls the computer, such as `ssh-remote+box`
- `code-gpui --folder-uri vscode-remote://ssh-remote+box/path/to/folder`
- **Open Recent…**, if the folder was open before
- A [link](extensions.md#links-to-files) such as `code-gpui://vscode-remote/ssh-remote+box/path/to/folder`

With `--remote`, a name with a dot is a file, such as `/work/notes.txt`. A slash at the end makes it a folder: `/work/v1.2/`. A name without a path opens a window without a folder.

The status bar shows the name of the computer at its left end. The title of the window and the recent list show it too. The window comes back at the next start.

In such a window, **Open File…**, **Open Folder…** and **Save As…** show the folders of the other computer. **Show Local** switches to the files of your own computer.

There are commands for these files, too: **Open Local File…**, **Open Local Folder…** and **Save Local File…**. While a dialog for the other computer is open, their keys switch to your own computer:

| Windows and Linux | macOS | |
| --- | --- | --- |
| `Ctrl+O` | `Cmd+O` | Open a file of your own computer |
| `Ctrl+K Ctrl+O` | `Cmd+O` | Open a folder of your own computer |
| `Ctrl+Shift+S` | `Cmd+Shift+S` | Save on your own computer |

### Several folders

A window can show several folders of one other computer. Use **File → Add Folder to Workspace…**, choose more than one in **Open Folder…**, or name each of them at the start:

```sh
code-gpui --folder-uri vscode-remote://ssh-remote+box/work/api --folder-uri vscode-remote://ssh-remote+box/work/web
```

Each folder brings its own settings, tasks, debug configurations and repository, as folders of your own computer do. You can change their order and take them out again. After every change of the list, Code GPUI asks whether you trust it.

### Workspace files

**File → Save Workspace As…** keeps the list of folders in a `.code-workspace` file. It can have settings, tasks and debug configurations for all folders. VS Code reads such a file too. The dialog begins on the other computer. There, the file names each folder by the way that leads to it:

```json
{
  "folders": [
    { "path": "api" },
    { "path": "../shared", "name": "Shared" }
  ]
}
```

**File → Open Workspace from File…** opens such a file. You can also open the file as a text and click **Open Workspace** in its lower right corner. At the start, give its address to `--file-uri`. If somebody changes the list of folders in the file, Code GPUI asks whether you want to follow.

**Show Local** in the dialog saves the file on your own computer instead. The line `remoteAuthority` in it names the other computer:

```json
{
  "folders": [
    { "uri": "vscode-remote://ssh-remote%2Bbox/work/api" },
    { "uri": "vscode-remote://ssh-remote%2Bbox/work/web" }
  ],
  "remoteAuthority": "ssh-remote+box"
}
```

All folders of a window have to be on the same computer.

### Remote Explorer

Extensions can show the computers that they know in **Remote Explorer**. Its icon is in the activity bar as soon as an installed extension has something for it. **View: Show Remote Explorer** opens it too.

If there are several kinds of computers, such as SSH hosts and containers, the list at the top says which kind you see. A window for another computer starts with its own kind, and other windows with your last choice. A view of another kind that you open from the Command Palette switches to that kind.

**Help and feedback** at the bottom leads to the guides, the documentation and the issues of these extensions. If several of them have a page, Code GPUI asks which one you want.

You can hide and reorder the views, but not move them to another place.

### Extensions of a new window

Each folder has its own extensions. A new window for another computer takes the extension that finds it from a folder where you installed it already. Extensions that you turned off don't come along.

## Trust

Code GPUI asks once whether you trust the folder, as soon as the computer answers. If you do, the settings in its `.vscode/settings.json` count in this window, and all extensions run. Without trust, only the extension that finds the computer runs, and those that say that they can do without trust. Git over there needs your trust, too. Programs of the folder never run on your own computer, no matter what you answer.

The extensions start again after your answer. If one of them carries the connection, it's gone for a moment.

## Extensions on the other computer

An extension runs where the folder is if it's installed there, and on your computer if it only changes the window, like a theme. Its author decides that. `remote.extensionKind` in your settings changes it for one extension:

```json
"remote.extensionKind": {
  "publisher.name": ["workspace"]
}
```

`workspace` means the other computer and `ui` means yours. The Extensions view says why an extension is off, for example because it isn't installed where the folder is.

The Extensions view has two lists in such a window, one for each computer. **Install** puts an extension where it runs, and what it needs goes along. The question before that names the computer. Language packs go to both.

If an extension is missing on one side, its row and its page have a button for that: **Install in** with the name of the computer, or **Install Locally**. **Uninstall** in the list of the other computer removes it there, also for other windows with folders of that computer.

For several extensions at once, use **Remote: Install Local Extensions in** with the name of the computer. The button beside the title of its list does the same. You get a list of the extensions that are only on your own computer, and choose some of them. **Remote: Install Remote Extensions Locally…** goes the other way.

If you trust the folder, the window also offers what its `.vscode/extensions.json` [recommends](extensions.md#recommend-extensions), and lists extensions that suit its files. Changes of the recommendations go into the file over there.

`remote.defaultExtensionsIfInstalledLocally` in your settings is a list of extensions that you want on every computer. If one is installed here and missing there, the window offers to install it. VS Code installs them without a question.

```json
"remote.defaultExtensionsIfInstalledLocally": ["publisher.name"]
```

You can install an extension there before you trust the folder. It stays off until you do.

If you write an extension there, choose **Load Extension Directory…** in the **…** menu of the Extensions view and select its folder. It runs from that folder on the other computer, also after a restart. **Uninstall** ends that and leaves the folder alone. **Show Local** in the dialog brings the folders of your own computer, whose extensions run there for this session only.

[Updates](extensions.md#check-for-updates) work as they do for your own extensions, and one check looks at both computers. If you let extensions update themselves, those over there do that too. **Restart Extensions** then installs what is ready on both. Every window with a folder of that computer gets the new version.

**Disable** turns an extension off for this folder. It stays on the other computer, and other folders there can go on with it.

This needs a server with the same version of VS Code that Code GPUI follows, 1.150. With another server you can still edit files, and a message says that extensions can't run there.

Settings that belong to a machine, such as the path of a compiler, come from the [settings of the other computer](#settings).

## Terminals

A [terminal](terminal.md) of such a window runs a shell of the other computer, in the folder there. The list of profiles shows the shells of that computer, and says so. Your settings for its system count, such as `terminal.integrated.profiles.linux` for a Linux computer, no matter which system you use yourself. Without trust, only its usual shell starts.

[Suggestions](terminal.md#suggestions-while-you-type) come from extensions of the other computer, with the names of its files and folders. VS Code's extension for them is part of the server over there. **Run Recent Command** also lists what the shell has in its history file over there, and **Go to Recent Directory** lists only folders of that computer.

Names of files in the output open the files over there. If the line is slow, the terminal can [show what you type at once](terminal.md#see-at-once-what-you-type).

If the connection is lost, the programs go on. The text that they print meanwhile appears when the connection is back, also after **Retry**. If the server was started again, its programs are gone. The terminal says so, and **Relaunch Terminal** starts a new shell.

Extensions of both sides open their terminals over there, too, once you trust the folder. An extension that asks for a terminal on your own computer gets an error. What extensions add to the variables of your shells comes on top of the variables that the other computer has.

**Terminal: Create New Integrated Terminal (Local)** opens a shell of your own computer in such a window, in your home folder. It is the usual shell of the system, without your profiles. Its first line says that it runs here, and the list calls it **Local**. Extensions can't see it or type into it, and it doesn't come back after a restart.

### The `code` command there

The server brings a command for its terminals. Its name comes from the server, such as `code` or `codium`. It works with the window that shows the terminal:

- `code notes.txt` opens a file, and `code -g notes.txt:12:3` opens it at a line. A file that doesn't exist yet is made when you save it.
- `code --wait notes.txt` waits until you close the file. So `git config --global core.editor "code --wait"` works over there.
- `code --diff old.txt new.txt` compares two files, and `code --merge` with four files opens the merge editor and writes the result over there.
- `code .` opens a folder, and `code --add web` adds one to the window. A folder that already has a window gets that one. `-n` and `-r` choose a new window or this one, and otherwise `window.openFoldersInNewWindow` decides.
- `code --install-extension publisher.name` installs an extension there. A `.vsix` file over there works too. `--list-extensions` and `--uninstall-extension` do what they say.
- `code --status` tells about the app and its windows.

As in VS Code, these commands don't ask before they install or remove an extension. One that only runs on your own computer is refused. Links that a program opens this way [ask first](links.md) unless you trust the site.

A program that waits goes on when the window leaves the folder or closes.

### Terminals that come back

As [on your own computer](terminal.md#terminals-that-come-back), your shells and their programs go on while the window reloads. What they print meanwhile is there afterwards. When you close the last window or quit the app, they end. The next start shows their text again, with new shells below it.

The server of the other computer keeps the programs, so more is possible there:

- If the app stops without a word, for example after a crash, the next window of the folder finds the shells again with their programs, names and places.
- If the connection is lost when you quit, nobody can end the programs. The next start goes on with them.
- If you close a terminal while the connection is lost, its program ends as soon as there is a connection again. This works until you quit the app.

**Terminal: Detach Session** leaves a shell to the server. **Terminal: Attach to Session** in any window for the same computer lists such shells, also after a restart of the app. The server ends a shell that nobody takes back, mostly after three hours. As soon as a window asks for them, five minutes are left.

## Search

The [Search view](search.md), Search Editors, and files and text in [Quick Open](quick-open.md) look through the folder on the other computer. The search itself runs there, so the files don't have to come here first. That needs a server that runs extensions. Trust isn't needed. **Save** in a Search Editor puts the [file of the search](search.md#use-a-search-editor) into a folder over there.

Replacing loads the files, changes them and saves them over there. If a file has changed since the search, nothing is replaced and a message says so.

Files that you have open count with the text of their editor.

[Search for a name](explorer.md#search-for-a-name) in the Explorer finds files and folders over there too, also in closed folders. A folder without any files in it is missing.

In the settings and shortcuts of Search Editors, `${userHome}` means your home folder over there. `${env:NAME}` stays a variable of your own computer.

## Tasks

[Tasks](tasks.md) of such a folder run on the other computer, also your own ones and those of extensions. The review before a task names the computer. Values such as `${env:PATH}` and the parts for `linux`, `osx` or `windows` are those of that computer, and the errors in **Problems** open the files there. Tasks need a server that runs extensions, because it knows these values.

A shell task runs in the usual shell of the other computer, or in the one that `terminal.integrated.automationProfile` names for its system.

**Tasks: Configure Task** and the dialogs for the [default build and test task](tasks.md#configure-tasks) change `.vscode/tasks.json` over there, or create it.

Tasks that [run when a folder opens](tasks.md#review-folder-open-tasks) wait for you once the window is connected and you trust the folder. As on your own computer, each of them starts only after you have seen its command.

## Debugging

[Run and Debug](debugging.md) starts your program on the other computer, with a debugger that is installed there. The configurations come from `.vscode/launch.json` and the settings over there, and values such as `${workspaceFolder}` and `${env:PATH}` are those of that computer. Tasks before and after a program run there, too.

Breakpoints, the call stack, loaded scripts and links in the Debug Console open the files over there. A link such as `http://localhost:3000` forwards its port first.

With `"console": "integratedTerminal"`, the program runs in a terminal of the other computer. The review before that names the computer. `"externalTerminal"` doesn't work there, because no window can open over there. The debugger gets an error then.

A debugger of your own computer only runs if its author allows that for its extension.

If the connection is lost for good, or if the extensions over there end, your programs stop being debugged. A start then says that the window isn't connected.

## Testing

[Tests](testing.md) run on the other computer, with the extensions there. Messages, call stacks and coverage belong to the files over there. **Debug Tests** works as well.

## Ports

A program of the other computer that listens on a port, such as a development server, can be reached at an address of your own computer. The **Ports** view in the panel lists these addresses, and the status bar counts them. **Forward a Port** adds one: a number such as `3000`, or an address that the other computer can reach, such as `10.10.10.10:2000`. If the number is free here, the address has the same one.

Ports come by themselves, too, once you trust the folder:

- If a program prints an address such as `http://localhost:3000` in a terminal, its port is forwarded, and a message offers to open it. If you have several windows, it appears in the one that you used last.
- On Linux, a server that runs extensions also finds the programs that listen on a port and print nothing. Their ports go when the programs end. That hasn't been tested with a real server yet.
- If you open a link such as `http://localhost:3000` in a terminal, its port is forwarded first. `remote.forwardOnOpen` turns this off, and the link then means your own computer.

`remote.autoForwardPorts` turns the first two off, and `remote.autoForwardPortsSource` chooses between them. `remote.portsAttributes` says what happens with a port:

```json
"remote.portsAttributes": {
  "3000": { "label": "Site", "onAutoForward": "openBrowser" },
  "9229": { "onAutoForward": "ignore" }
}
```

`remote.localPortHost` decides who can reach the addresses: `localhost` is only your own computer, and `allInterfaces` is everybody in your network. The ports that you have forwarded come back with the folder, unless `remote.restoreForwardedPorts` is off.

**Remote: Close Unused Forwarded Ports** closes all ports that no program listens on. The other computer has to say which programs have a port, so this works with Linux only.

## Git

Source Control shows the repositories over there, and Git runs next to them. This works as in a folder of your own: [commits](commits.md), [branches](branches.md), the [graph](graph.md), [conflicts](merging.md), the [Timeline](timeline.md) and the [changed lines](changed-lines.md) in the editor.

It needs Git on the other computer, and a server on which [extensions can run](#extensions-on-the-other-computer). If Git is missing, Source Control says so.

The name in new commits, the login, the hooks and the keys are those of the other computer. If Git asks for a password there, [this window shows the question](git.md#names-and-passwords). A commit without a message opens its editor here.

`git.path` and `git.defaultCloneDirectory` come from the [settings of that computer](#settings), not from yours. The other settings for Git are yours, or those of the folder.

The lists follow changes that other programs make. Each command waits for the connection, so a slow one makes Git slower. While the connection is lost, Source Control keeps what it knew, and commands say that they wait for Git. If the connection breaks off during a command, look at the repository afterwards: Git may have ended early or finished its work.

There is no Trash over there. A new file that you discard is deleted for good, and the question says so.

Extensions that run on the other computer can use Git there through the API of VS Code's Git extension. Those that run on your own computer can't. Extensions that come with VS Code's server for GitHub aren't used yet.

## A lost connection

If the connection is lost, the app tries to get it back by itself, at first after a few seconds and then less often. After 40 seconds without an answer, a message says when the next try comes. **Reconnect Now** doesn't wait for it. Your text stays in the editors, and a save waits for the connection.

After three hours, or if the server was started again, the old connection can't come back. The message then offers **Retry**, which opens a new one, and **Close Remote Connection**. Your text stays in the editors in the first case. Close Remote Connection keeps unsaved text of a folder for the next time that you open it, and asks first.

## Close the connection

**Close Folder** closes the folder and keeps the connection. **File → Close Remote Connection** turns the window into an empty one for your own computer.

## Settings

Besides the settings on your own computer, you can have some on each other computer. Its server keeps them in a file, and they count in every window for that computer. They win over your own settings, and those of the workspace win over both.

**Preferences: Open Remote Settings** shows them in the Settings page, on the tab with the name of the computer. **Preferences: Open Remote Settings (JSON)** opens the file. They count without trust, because they are yours.

- Settings about the programs and files of a computer, such as `git.path` or the path of a compiler, only count from here. The tab **User** leaves them out in such a window.
- Settings that belong to the whole app, such as `update.mode`, are only on the tab **User**.
- If a command of the app changes a setting that has a value here, it changes that value.
- `http.proxy` and the settings beside it can be in both files. If the other computer has another way to the internet, write its proxy into its own file, together with `"http.useLocalProxyConfiguration": false`. Extensions over there then use that one. If it wants a [sign-in](network.md#extensions-on-another-computer), a question says for which computer.

They count as soon as the window is connected. Until then you see your own settings.

**Preferences: Open Workspace Settings** and its JSON file change the settings of the folder over there. This needs a [trusted folder](#trust).

## For extension authors

Views in `contributes.views.remote` need the proposed API `contribViewsRemote`, as in VS Code. `group` puts them in order (`targets@1`, `details@1`, `help@1`), and `remoteName` or `virtualWorkspace` says which kind they belong to. The first view of a kind with a `targets` group gives the kind its name in the list. `selectedRemoteInExplorer` in a `when` clause is the present kind.

`contributes.remoteHelp` adds entries to **Help and feedback** and needs `contribRemoteHelp`. `getStarted`, `documentation` and `issues` are addresses or commands that return one. `getStarted` can also name a walkthrough of the extension: `{ "id": "start" }`.

## What works

You can open, edit and save files, look at pictures and PDF files, play sounds and videos, and create, rename and delete files in the Explorer. If somebody else changed a file, saving [asks what to do](saving.md#resolve-a-conflict).

A player reads only what it needs, so a long video starts before all of it is here. Codecs that your computer can't play don't play for these files either, and there is no **Open File** for another program. **Save As** in a picture, a sound or a video makes a copy, over there or, with **Show Local**, on your own computer.

Editors of extensions, such as one for bytes or tables, show these files as well. Changes that you haven't saved come back at the next start, and **Reopen Editor With…**, **Save As** and comparisons work as they do for your own files. If somebody else changed the file, saving says so and keeps your changes in the editor.

[Notebooks](notebooks.md) open once you trust the folder. Extensions that run over there can read them, run their cells and save them, and two notebooks can be [compared](comparisons.md). Pictures beside a notebook show in its Markdown cells, and paths in its outputs lead to files over there. Extensions that run over there can also [draw outputs](notebooks.md#extension-renderers), such as charts. In Restricted Mode a notebook opens as text. **File → New File…** also makes new ones, which you save over there.

Definitions, references, problems, breakpoints and messages of tests lead into files over there, also into those that aren't open yet. **Go Back** and **Go Forward** open them again. If you go on to something else while such a file is still on its way, it stays closed.

Drag files from the Explorer into an editor, a group or the row of tabs to open them there. With **Shift** they are [inserted into the text](../README.md#drop-files-into-an-editor) instead. Pasting links, files and pictures works too. In a Markdown file, a picture from your own computer is copied next to the document over there. Extensions on both sides can take dropped files and give you files from their views.

With `files.autoGuessEncoding` the letters of a file over there [tell its encoding](file-encoding.md) too.

Your own [snippets](snippets.md) count for these files, and so do those in the `.vscode` folder over there. **Snippets: Configure Snippets** lists both and creates new files in either place. Variables such as `$TM_FILEPATH` give the path as it is written over there.

[Local history](local-history.md#files-on-other-computers) keeps the text of files that you save over there. You can compare the entries, bring one back and find those of a deleted file.

The Explorer and the editors follow changes that other programs make over there. `files.watcherExclude` and `files.watcherInclude` say which folders the other computer watches. A Linux computer can run out of watchers in a large folder. A message then leads to instructions.

Open files and unsaved text come back at the next start, as soon as the computer answers. The unsaved text waits on your own computer until then.

These parts say in the window that they don't work there yet:

- Language models for extensions that run on the other computer
