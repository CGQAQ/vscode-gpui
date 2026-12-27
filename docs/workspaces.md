# Several folders in one window

A window can have several folders. A file with the ending `.code-workspace` keeps them together. The [guide to the window](window.md#keep-a-group-of-folders) tells what happens to a group without a file.

## Open folders together

- Choose several folders in **Open Folder…**.
- Name them on the command line: `code-gpui ./api ./web`.
- Open a workspace file with **File → Open Workspace from File…**.

## Change the folders

Choose **File → Add Folder to Workspace…** to add one. Right-click the name of a folder in Explorer to move it up, move it down or remove it. Code GPUI shows the new list before it changes anything. The files stay on the disk, and your editors and terminals stay open.

If you opened a workspace file, the change goes into it. **Save Workspace As…** writes another one. Only a saved workspace can be without folders.

Before the change, close other editor windows, finish saving, and stop tasks and programs. If the new group of folders is open in another window, or has unsaved text from an earlier time, open it by itself first.

## What each folder has

| Part | How it works with several folders |
| --- | --- |
| Settings | A folder keeps its own in `.vscode/settings.json`. Those for all folders are in the block `settings` of the workspace file |
| Trust | In a trusted window, a folder that you add is trusted until you close the window. A restricted window stays restricted |
| Search and Quick Open | They look through all folders. A folder inside another one counts once |
| [Tasks](tasks.md#multiple-folders) and programs | They can be in a folder or in the workspace file. They start in their folder, or beside the workspace file. `${workspaceFolder:Web}` is the folder **Web** |
| [Git](repositories.md) | Source Control lists the repositories of all folders |
| Extensions | Those of the group are separate from those of each folder |

Paths in a workspace file can be relative. If its list of folders changes, Code GPUI asks whether to show the new one. A window for [another computer](remote.md#several-folders) can only have folders of that computer. Folders [that an extension provides](virtual-folders.md#together-with-folders-of-your-computer) can be beside yours.

## Leave files out

`files.exclude` hides files in Explorer, in Search and in Quick Open. `search.exclude` hides them only in the last two. Both can be in your settings or in those of a workspace or a folder.

```json
{
  "files.exclude": { "**/*.js": { "when": "$(basename).ts" } },
  "search.exclude": { "**/__snapshots__": true }
}
```

The first line hides a JavaScript file if a TypeScript file with the same name is beside it. To search files that `files.exclude` hides, set the same pattern to `false` in `search.exclude`.
