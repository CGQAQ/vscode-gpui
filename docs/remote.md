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

Code GPUI asks once whether you trust the folder, as soon as the computer answers. If you do, the settings in its `.vscode/settings.json` count in this window, and all extensions run. Without trust, only the extension that finds the computer runs, and those that say that they can do without trust. Programs of the folder never run on your own computer, no matter what you answer.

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

You can install an extension there before you trust the folder. It stays off until you do.

Extensions on the other computer don't update by themselves. Use **Update** on their page.

This needs a server with the same version of VS Code that Code GPUI follows, 1.150. With another server you can still edit files, and a message says that extensions can't run there.

Settings that belong to a machine, such as the path of a compiler, come from the other computer. Its server keeps them in a file of its own.

## Terminals

A [terminal](terminal.md) of such a window runs a shell of the other computer, in the folder there. The list of profiles shows the shells of that computer, and says so. Your settings for its system count, such as `terminal.integrated.profiles.linux` for a Linux computer, no matter which system you use yourself. Without trust, only its usual shell starts.

Names of files in the output open the files over there.

If the connection is lost, the programs go on. The text that they print meanwhile appears when the connection is back, also after **Retry**. If the server was started again, its programs are gone. The terminal says so, and **Relaunch Terminal** starts a new shell.

Extensions of both sides open their terminals over there, too, once you trust the folder. An extension that asks for a terminal on your own computer gets an error. What extensions add to the variables of your shells comes on top of the variables that the other computer has.

The programs end when you close the window or load it again.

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

- Tasks, debugging, testing and Git
- Suggestions in terminals, from extensions and from the history of a shell, and terminals that go on without their window
- Search, and files by name in Quick Open
- Sound, videos, PDF files and other files that are no text
- Workspaces with several folders
- Local history
- Automatic updates of extensions on the other computer, and turning them off one by one
- Language models for extensions that run on the other computer
