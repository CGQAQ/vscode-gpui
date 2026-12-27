# Virtual folders

An extension can provide a folder that isn't on a disk: files in memory, the contents of an archive, or files of a server. A window can show such a folder. Its address starts with a name that belongs to the extension, for example `memfs:/` or `zip://photos/2024`.

## Open a folder

Most of these extensions have a command that opens their folder. You can also use one of these ways:

- `code-gpui --folder-uri memfs:/`
- **Open Recent…**, if the folder was open before
- A [workspace file](#several-folders) that names the address

The extension starts by itself as soon as the window asks for its files. Each folder has its own extensions. A new window takes the extension that provides its folder from another folder where you installed it already, if the extension says in its manifest which addresses it knows (`onFileSystem:`). Otherwise install it for all profiles, or in the new window.

If no extension provides the folder, the Explorer says "No file system provider found". The files appear as soon as you install or turn on the extension.

If the extension has a name for the place, the status bar and the title of the window show it. Otherwise the status bar shows the place in the address, such as `photos` in `zip://photos/2024`. See [names for extension authors](#names-for-extension-authors).

Click the sign at the left end of the status bar to see commands for the folder. **Close Remote Workspace** leaves it and shows a window without a folder.

The window comes back at the next start, with its editors and unsaved text. What an extension keeps only in memory is gone by then.

## What works

You can open, edit and save files, and look at pictures. The window follows changes that the extension reports.

In the Explorer you can create, rename, copy, move and delete files and folders. Drag files from your computer into the folder to copy them there. **Download…** in the context menu of the Explorer, or **Explorer: Download…** in the command palette, copies a file or folder to your computer. A file that you copy into the folder can have up to 100 MB.

Undo in the Explorer takes all of this back. Deleted files don't go to the trash. A file of up to 5 MB comes back with Undo, but a folder with files in it doesn't. The question before you delete something says so.

Drag files into an editor to open them, or hold **Shift** to insert their path into the text.

**Save As…** and **Open File…** show the folders of the extension. **Show Local** switches to the files of your own computer.

The settings in `.vscode/settings.json` of the folder count, and **Preferences: Open Workspace Settings** changes them. [Snippets](snippets.md) in its `.vscode` folder count as well, and **Snippets: Configure Snippets** creates new files there.

Editors that other extensions have for some kinds of files show these files as well, and **Compare with Selected** in the Explorer compares two of them.

Source Control lists the changes that an extension keeps track of. Click a file to compare it, write a message and commit, if the extension offers that. Git itself doesn't work here.

Some extensions only let you read their files. The editor is read-only then, and commands that would change something say why. You can still copy files from there to another place.

A virtual folder can [recommend extensions](extensions.md#recommend-extensions) as well, in a `.vscode/extensions.json` of its own.

If the extension stops or takes its folder away, open files keep their text. The window reads everything again when the extension is back.

## Several folders

Extensions can add more of their folders to the window, and so can a workspace file:

```json
{
  "folders": [
    { "uri": "memfs:/" },
    { "uri": "zip://photos/2024", "name": "Photos" }
  ]
}
```

The settings of the workspace file count for all of them. Each folder can also have settings of its own, for its files. You can copy and move files from one folder to another, also if different extensions provide them.

### Together with folders of your computer

Folders of your computer can be in the same workspace. An extension adds its folder to the window that is open, or a workspace file names both:

```json
{
  "folders": [
    { "path": "app" },
    { "uri": "memfs:/", "name": "Memory" }
  ]
}
```

The first folder of your computer stands for the window. If you trust it, programs run there as usual, and nobody asks when a virtual folder comes, goes or gets another place in the list. A new terminal starts in a folder of your computer. Tasks, debugging and Git only look at those folders as well.

A search goes through both kinds of folders at once, as far as [an extension can search](#search) the virtual ones. The same is true for files by name in Quick Open.

You can copy, move and drag files between both kinds of folders. Delete them one kind after the other, because only files of your computer go to the trash.

At the next start, the editors of virtual files wait up to ten seconds for their extension. After that all editors come back, and unsaved text is there in any case.

A workspace with a folder on [another computer](remote.md) can't have virtual folders yet.

## Search

Only an extension can look through all files of its folder. If yours can, the [Search view](search.md), Search Editors, and files and text in [Quick Open](quick-open.md) work as in a folder of your computer. You can also replace what you find, unless the files are only there to read.

If it can't, a search covers the files that are open in an editor, and a line under the fields says so. Quick Open shows files that you opened before. The Explorer has all of them.

[Search for a name](explorer.md#search-for-a-name) in the Explorer finds files and folders by name. Without help from the extension it only knows the folders that you had open before, and says so.

Extension authors offer both with `workspace.registerFileSearchProvider` and `workspace.registerTextSearchProvider`. These are proposed parts of VS Code's API (`fileSearchProvider` and `textSearchProvider`). The editor itself leaves out what the settings and the fields of a search exclude.

## Tasks, debugging and tests

Programs can't start in a virtual folder, because their computer doesn't know its files. Extensions can do the work themselves, and then these parts work as in a folder of your computer:

- **[Tasks](tasks.md)** that an extension runs, also with entries in `.vscode/tasks.json` of the folder. **Tasks: Run Task** leaves out tasks that need a shell or a program. Problems that a task reports lead to the files.
- **[Debugging](debugging.md)** with a debugger that is part of an extension, with breakpoints and `.vscode/launch.json`.
- **[Tests](testing.md)** with their results and coverage.
- Terminals in which an extension writes itself.

If the workspace also has a [folder of your computer](#together-with-folders-of-your-computer), tasks and debug configurations come only from that one.

In `tasks.json` and `launch.json`, `${workspaceFolder}` and `${file}` are paths without the name of the extension, such as `/notes/today.txt`. Debuggers get the whole address of a file with a breakpoint.

## Trust

You don't have to [trust](trust.md) a virtual folder. You trusted the extension that provides it when you installed it. A question comes only for addresses with `http:`, `https:` and `vscode-vfs:`, and for a workspace file, as with any other workspace.

Programs of such a folder never run on your computer.

## Names for extension authors

An extension says in `contributes.resourceLabelFormatters` what the place of its folders is called and how their paths look:

```json
"resourceLabelFormatters": [{
  "scheme": "zip",
  "authority": "photos",
  "formatting": { "label": "Photos${path}", "separator": "/", "workspaceSuffix": "Photo Archive" }
}]
```

`authority` can have `*` in it, and without it the rule counts for all places. `label` knows `${scheme}`, `${authority}`, `${authoritySuffix}` (what follows `+`), `${path}` and `${query.name}`.

Commands in the menu `statusBar/remoteIndicator` need a group such as `virtualfs_10_zip_open`. Those for the folder of the window come first. In conditions, `virtualWorkspace` is the name in front of the address, here `zip`, and `workspaceHasVirtualContent` tells whether there is such a folder at all.

## What doesn't work yet

These parts say so in the window, or for the file. [Folders of your computer](#together-with-folders-of-your-computer) in the same workspace have all of them.

- Git and port forwarding, and terminals with a shell. **Terminal: Create New Integrated Terminal (Local)** opens a [shell of your own computer](remote.md#terminals) that doesn't know the folder.

An extension can say that it doesn't work with virtual folders. It's off in such a window, and the Extensions view says why. [You can turn it on there](extensions.md#extensions-that-need-files-on-a-disk) if you know better.
