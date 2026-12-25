# Folders on other computers

A window can show a folder of another computer. An extension with a *resolver* finds the computer and starts a server there. Code GPUI has no such extension itself, and it doesn't install a server.

This is new and does only a part of what VS Code does. It was tested with a server on the same computer that stands for another one.

## Open a folder

Install the extension first. Then use one of these ways:

- A command of the extension. Click the name of the computer in the status bar, or run **Remote: Show Remote Menu**, to see what your extensions offer.
- `code-gpui --remote NAME /path/to/folder`, where `NAME` is how the extension calls the computer, such as `ssh-remote+box`
- `code-gpui --folder-uri vscode-remote://ssh-remote+box/path/to/folder`
- **Open Recent…**, if the folder was open before

With `--remote`, a name with a dot is a file, such as `/work/notes.txt`. A slash at the end makes it a folder: `/work/v1.2/`. A name without a path opens a window without a folder.

The status bar shows the name of the computer at its left end. The title of the window and the recent list show it too. The window comes back at the next start.

In such a window, **Open File…**, **Open Folder…** and **Save As…** show the folders of the other computer. **Show Local** switches to the files of your own computer.

Each folder has its own extensions. A new window for another computer takes the extension that finds it from a folder where you installed it already. Extensions that you turned off don't come along.

## Trust

Code GPUI asks once whether you trust the folder, as soon as the computer answers. If you do, the settings in its `.vscode/settings.json` count in this window. The extensions of the window hear your answer too. Programs of the folder never run on your own computer, no matter what you answer.

## A lost connection

If the connection is lost, the app tries to get it back by itself, at first after a few seconds and then less often. After 40 seconds without an answer, a message says when the next try comes. **Reconnect Now** doesn't wait for it. Your text stays in the editors, and a save waits for the connection.

After three hours, or if the server was started again, the old connection can't come back. The message then offers **Retry**, which opens a new one, and **Close Remote Connection**. Your text stays in the editors in the first case. Close Remote Connection keeps unsaved text of a folder for the next time that you open it, and asks first.

## Close the connection

**Close Folder** closes the folder and keeps the connection. **File → Close Remote Connection** turns the window into an empty one for your own computer.

## What works

You can open, edit and save files, look at pictures, and create, rename and delete files in the Explorer. If somebody else changed a file, saving [asks what to do](saving.md#resolve-a-conflict).

The Explorer and the editors follow changes that other programs make over there. `files.watcherExclude` and `files.watcherInclude` say which folders the other computer watches. A Linux computer can run out of watchers in a large folder. A message then leads to instructions.

Open files and unsaved text come back at the next start, as soon as the computer answers. The unsaved text waits on your own computer until then.

**Preferences: Open Workspace Settings** and its JSON file change the settings of the folder over there. This needs a [trusted folder](#trust).

These parts say in the window that they don't work there yet:

- Terminals, tasks, debugging, testing and Git
- Search, and files by name in Quick Open
- Sound, videos, PDF files and other files that are no text
- Workspaces with several folders
- Local history
- Extensions on the other computer. Only the extension that finds it runs, on your own computer.
