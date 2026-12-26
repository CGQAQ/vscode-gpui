# Save files

Search the Command Palette for **File** to find every command on this page. Shortcuts are for macOS. On Windows and Linux, use Ctrl in place of ⌘ unless noted.

## Clean up text

These settings run on every save of a text file, including automatic saves. Each works per language and per workspace folder.

| Setting | What it does |
| --- | --- |
| `files.trimTrailingWhitespace` | Removes spaces and tabs at the ends of lines. |
| `files.trimTrailingWhitespaceInRegexAndStrings` | On by default. Set it to `false` to keep whitespace at the end of lines inside a multi-line string or regular expression. |
| `files.insertFinalNewline` | Adds a line break at the end of the file. |
| `files.trimFinalNewlines` | Removes extra empty lines at the end of the file. |

Delayed saves leave the line with the cursor alone, so a space you just typed does not disappear.

Whitespace is trimmed first. Code actions and the formatter follow. The end of the file is fixed after them, and extensions that listen for saves run last.

## Format on save

Set `editor.formatOnSave` to `true` to format with the language's formatter. `editor.formatOnSaveMode` decides how much:

- `file` formats the whole file.
- `modifications` formats only the lines that differ from source control. Nothing is formatted when source control has no earlier version.
- `modificationsIfAvailable` formats modified lines, or the whole file when there is no earlier version.

Formatting modified lines needs a formatter that accepts ranges. **Format Modified Lines** does the same without saving.

If several extensions can format the file and none of them is the default, the save doesn't format and tells you so.

Configure `editor.codeActionsOnSave`, for example `{"source.fixAll": "explicit"}`, to run fixes from extensions. Manual saves run actions marked `explicit` or `always`. Saves caused by leaving the editor or window run those marked `always`. Delayed saves run neither, and they do not format. Turn on `editor.codeActions.triggerOnFocusChange` to run the `always` actions when you leave the editor or window anyway.

**Save without Formatting** writes the text exactly as it is. Press ⌘K S, or Ctrl+K Ctrl+Shift+S on Windows.

**Save As** formats the new file once it exists, because its name and folder can select another language or other settings. If you choose a file that exists, the dialog asks before it replaces that file. Local History keeps the replaced text.

### When this takes long

A save waits until the extensions are done. If that takes a few seconds, two things appear:

- A message says which extension works, for example **Running 'Prettier' Formatter**. **Skip** saves the file at once, without the rest of the changes. The word **configure** in it leads to the setting that asked for this work.
- The status bar shows **Saving** and the name of the file. The × beside it cancels the save. Nothing is written then, and your text stays as it is.

You can go on typing while the extensions work. The file is then saved with what you typed, but not formatted. If an extension fails, the save goes on without it.

Files that an extension provides, for example on a server, are saved the same way.

## Choose a formatter

When several extensions can format a file, **Format Document** offers to choose the default for its language. The choice goes into `editor.defaultFormatter` for this language, for example:

```json
{
  "[javascript]": { "editor.defaultFormatter": "esbenp.prettier-vscode" }
}
```

**Format Document With...** and **Format Selection With...** use a formatter once. The last entry of their list, **Configure Default Formatter...**, changes the default. Both are in the Command Palette and in the menu of the editor while more than one formatter fits.

Without any formatter, **Format Document** offers to search Open VSX for one.

While several extensions fit and none is the default, or the default one is not installed, the language status in the status bar shows this. Click **Configure...** there to choose one.

## Save automatically

Set `files.autoSave` to `afterDelay`, `onFocusChange` or `onWindowChange`. `files.autoSaveDelay` is the delay in milliseconds, 1,000 by default. **File → Auto Save** changes this setting: from `off` to `afterDelay`, and from every other value to `off`. If the workspace has the setting, it changes there, otherwise in your user settings. Files that already have changes follow a new setting at once. When a window closes or loads again, files with unsaved changes are saved first in each of these modes, without waiting for the delay.

- `files.autoSaveWorkspaceFilesOnly` skips files outside the open folders.
- `files.autoSaveWhenNoErrors` waits while the file has an error in Problems and saves once the last one is gone.

Notebooks and the editors of extensions are saved automatically too. After a delay, the lines with your cursor keep their trailing whitespace, and formatters and code actions don't run.

Read-only files and files that another program changed are never saved automatically. A notebook that could not be saved waits until you save it yourself.

## Resolve a conflict

If another program changed the file since you opened it, saving changes nothing. A [message](window.md#read-messages) appears instead and stays until you save, revert or close the file. You can go on editing.

| Button | What it does |
| --- | --- |
| **Compare** | Opens the version in the file next to yours. **Overwrite File** and **Discard My Changes** above the comparison settle the conflict and go back to the file. |
| **Overwrite** | Replaces the file. The replaced version goes into [local history](../README.md#restore-local-file-history) when history covers that file. |

To keep both versions, use **Save As…**. To give up your changes, use **Revert File**.

Set `files.saveConflictResolution` to `overwriteFileOnDisk` to replace the file without asking. This also applies to Auto Save. **Configure** in the menu of the gear leads to this setting.

Saving a file that was deleted on disk creates it again, along with missing folders.

## When a file can't be written

The message tells why, and its first button depends on that. **Save As…** and **Revert** are always there.

| Reason | Button |
| --- | --- |
| The file is write-protected. | **Overwrite** makes it writeable and saves. |
| You may not change it, or may not make files in its folder. | **Retry as Admin…** saves with the rights of an administrator. On macOS and Linux it is **Retry as Sudo…**. The system asks you for permission. |
| Something else, for example a full disk. | **Retry** |

With the rights of an administrator, only this one file is written. The editor itself does not get them. On Linux this needs `pkexec`.

## Read-only files

A lock on the tab marks a file that you can read but not change.

- `files.readonlyInclude` takes glob patterns such as `{"generated/**": true}`. Patterns are relative to the workspace folder unless they are absolute. `files.readonlyExclude` lists exceptions.
- `files.readonlyFromPermissions` covers files whose permissions do not allow writing.
- **Set Active Editor Read-only in Session** and **Set Active Editor Writeable in Session** override both for one file until you close the window. **Reset Active Editor Read-only in Session** goes back to the settings.

Settings files and the workspace file always stay writeable. If a rename or another edit from an extension reaches a read-only file, none of its changes are applied and a message names the file.

## Save several files

| Command | What it saves |
| --- | --- |
| **Save All** (⌥⌘S, or Ctrl+K S on Windows) | Every changed editor. It asks where to save each untitled document in turn and stops when you cancel. |
| **Save All Files** | Changed files, without untitled documents. |
| **Save All in Group** | The changed editors in the focused group. |

To save only some, choose them under [Open Editors](explorer.md#open-editors) in Explorer and press Ctrl+S. **Revert File** works there too. It asks once for all of them.

## Compare before saving

**Compare Active File with Saved** (⌘K D) shows your unsaved changes. **Compare Active File with Clipboard** (⌘K C) compares the file with copied text. Both work in a [notebook](notebooks.md#compare-notebooks) too. **Revert File** goes back to the version on disk. **Revert and Close Editor** closes a text file without asking and without keeping your changes.

## Create, rename and delete files

Extensions can change other files along with such a step, for example the imports of a file that you rename. They get 60 seconds for that. Change this with `files.participants.timeout`, in milliseconds. With 0 they are not asked. If they take more than a few seconds, a message says so. **Cancel** goes on without them.

If an extension wants to make changes, a question lists them. **Always Apply Additional Edits** stops the question in all folders. **File: Reset choice for 'File operation needs preview'** brings it back.
