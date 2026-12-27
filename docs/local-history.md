# Local history

Local history keeps the text of a file each time you save it. You can compare these entries with the file, read them and bring one back. This works without Git.

Shortcuts are for Windows. On macOS use **⌘** for **Ctrl**.

## See the entries of a file

Open Explorer and click the **Timeline** header. The Timeline lists the entries of the active file, with commits and rows of extensions in between. The newest one is on top.

| Entry | What it keeps |
| --- | --- |
| **File Saved** | The text after you saved |
| **Before Save** | The text that was replaced, when no entry had it yet |
| **Search and Replace** | The text after a replacement in all files |
| **File Restored**, **Before Restore** | The text after and before an entry was restored |
| **File Renamed**, **File Moved** | The text at that time. The tooltip has the former path |
| **Before Deletion** | The text of a deleted file, also when its folder was deleted |

Another save within 10 seconds replaces the last **File Saved** entry instead of adding one.

## Compare, read and restore

Click an entry to compare it with the file. Changes can be taken back in this comparison like in [any other](comparisons.md). When the file is gone, the entry opens alone.

Right-click an entry for the other actions:

| Action | What it does |
| --- | --- |
| **Compare with File** | Shows the entry on the left and the file on the right |
| **Compare with Previous** | Shows what changed since the entry before |
| **Select for Compare**, then **Compare with Selected** | Compares two entries of any files |
| **Show Contents** | Opens the entry alone |
| **Restore Contents** | Writes the entry to the file, after a question. Unsaved changes are lost |
| **Reveal in File Explorer** | Shows the stored file on disk. On other systems it has another name |
| **Rename** | Gives the entry another name. Press **Enter** to keep it or **Escape** to leave the old one |
| **Delete** | Deletes the entry for good, after a question |

Hold **Ctrl** and click to select several entries. **Delete** then deletes all of them. With two entries, **Compare Selected** shows the older one on the left. This also works with commits and with rows of extensions that have a resource.

## Use commands

The same actions are in the Command Palette under **Local History**. They work with the entry that is selected when the keyboard is in the Timeline. Otherwise they show the entries of the active file, or the files to choose from.

**Local History: Find Entry to Restore...** starts with a list of all files that have entries, also of deleted ones. It is in the **…** menu of the Timeline as well. Use it for a deleted file when **Undo** in Explorer does not know it any more, such as after a restart. If the folder of the file is gone too, it is made again.

**Local History: Create Entry** keeps the saved text of the active file under a name of your choice.

**Local History: Delete All** deletes the entries of all files, after a question. This includes the files of other workspaces. The files stay as they are. It also works when local history is off.

## Choose what is kept

| Setting | Default | What it does |
| --- | --- | --- |
| `workbench.localHistory.enabled` | `true` | Keeps the text of files that are saved. Existing entries stay when you turn it off |
| `workbench.localHistory.maxFileSize` | `256` | Leaves out files with more kilobytes |
| `workbench.localHistory.maxFileEntries` | `50` | Entries for each file. The oldest ones are deleted when there are more |
| `workbench.localHistory.exclude` | `{}` | Leaves out files that match a pattern, for example `{"**/private/**": true}`. A pattern can begin with a drive or, on macOS and Linux, be a whole path |
| `workbench.localHistory.mergeWindow` | `10` | Seconds in which another save replaces the last entry |

A workspace or a folder can have its own values, which count more than those in your user settings. The patterns of all of them count together.

Entries are plain text files in the folder `local-history` of the data directory. All windows and workspaces share them, so a file has its entries wherever you open it. Entries of a workspace from an older version are moved there when you open that workspace.

These files are left out:

- Hidden files and files with common names for secrets. These rules cannot recognize every secret.
- Linked files, binary files and text that is not UTF-8.
- Files in folders called `node_modules` or `target` in the workspace.
- Files outside of the workspace when one of the folders around them is hidden. Open the folder itself to keep them.

A deleted folder keeps up to 1,000 of its files. It keeps none when it is too large for **Undo** in Explorer, or when `explorer.enableUndo` is off.

## Files that change their name

Entries follow a file that you rename or move in Explorer, also with its folder and between folders of a workspace on the same drive. They follow edits of extensions that rename files, too. The former names are in the list of entries.

They also follow a file that another program renames or moves within the workspace, as long as it is certain which file it is now:

- It is the same file for the system, even if its text has changed since. A new name in a file manager or a terminal is of this kind.
- Or a new file has exactly the text of the last entry, such as after Git changes the branch. If there are two of these files, or if the file is empty, the entries stay under the old name.

Code GPUI finds this out when you open the file or the list of files. If another file has the old name by then, the entries stay there.

A file that you rename in Explorer keeps its entries under the old name when its text does not match any entry. The same goes when one of the two places is excluded. Copies and **Save As** do not take entries along.

## Files on other computers

Files that you save on [another computer](remote.md) have entries too. They work the same way, with these differences:

- The entries are on your own computer, in the same folder as all others. They stay when the other computer is gone.
- You see them in windows of that computer. **Local History: Delete All** in any window deletes them as well.
- **Restore Contents** needs the connection. If somebody else changed the file since you compared it, nothing is written and you can compare again.
- Entries follow files and folders that you or an extension rename in the window. They don't follow files that another program moves over there.
- A file that you delete in Explorer keeps its last entries. The files of a deleted folder get no **Before Deletion** entry.
- A pattern with a whole path in `workbench.localHistory.exclude` means a path over there.

Files in [folders of extensions](virtual-folders.md) have entries in the same way. You see them in windows that have a folder of the same kind. A pattern with a whole path means a path in that folder.

## Differences from VS Code

- **Before Save**, **Before Restore** and **Before Deletion** are additional entries.
- VS Code also keeps hidden files and files whose names look like a secret.
- VS Code keeps the entries of files on another computer over there.
- Pictures that extensions show in the Timeline can only be compared with each other.
