# Snippets

A snippet is a piece of text with fields to fill in. Many [languages](languages.md) have some, extensions bring more, and you can write your own. In Restricted Mode those of the folder don't count.

## Write your own

Run **Snippets: Configure Snippets** from the Command Palette, or choose **Snippets…** under **Preferences**. The list shows the files that exist and the ones you can create:

| File | Its snippets work in |
| --- | --- |
| A language, such as **Rust** | Files of this language |
| **New Global Snippets file...** | All your projects. `scope` can limit a snippet to some languages |
| **New Snippets file for 'folder'...** | This folder. The file is in `.vscode`, so you can share it with your team |

A new file explains the format. Here is one that logs the selected text:

```json
{
  "Log": {
    "scope": "javascript,typescript",
    "prefix": "mylog",
    "body": "console.log($TM_SELECTED_TEXT$1);",
    "description": "Log a value"
  }
}
```

Save the file and the snippet works right away. Type its `prefix` to find it in the [suggestions](suggestions.md). Indent the lines of `body` with `\t`. The snippet gets the indentation of your file, with tabs or spaces.

The fields are `$1`, `$2` and so on, and `$0` is where the cursor ends. `${1:name}` is a field with a text in it. You can also write `${name}`, if no variable has this name. The same number or name is the same field.

This works the same way for a folder on [another computer](remote.md) and for one that [an extension provides](virtual-folders.md). The files of the folder are over there, and your own ones stay on your computer.

Use `include` and `exclude` to offer a snippet only in files with certain names, for example `"include": "*.test.js"`.

A field can offer a list, as in `${1|debug,info,error|}`. Choose with Up, Down and Enter, or type something else. Escape closes the list and Ctrl+Space opens it again.

Fields and variables can change their text:

| In the body | What you get |
| --- | --- |
| `${TM_SELECTED_TEXT/(.*)/${1:/upcase}/}` | The selected line in capital letters |
| `${1:user-name} → ${1/(.*)/${1:/pascalcase}/}` | Type `team-name` and press Tab for `team-name → TeamName` |

To try some, load the [JavaScript snippets](../examples/javascript-snippets) with **Extensions: Load Extension Directory…**, and type `logpair` or `loglevel` in a saved JavaScript file.

## Insert a snippet

Run **Snippets: Insert Snippet** to see all snippets for the file. Your own come first, then those of the folder and of extensions. In each of these parts, the ones that you used last are at the top. You can search for the prefix, the name or the description.

### Hide snippets of extensions

Do you never use a snippet of an extension? Point at it in this list and click **Hide from IntelliSense** at the end of the row. From then on it is not in the suggestions any more, and neither **Tab** nor **Quick Fix** offers it. It stays in the list, so you can still insert it there. **Show in IntelliSense** brings it back. If a snippet has several prefixes, this counts for all of them. Each [profile](profiles.md) remembers it for itself.

### Go through the fields

**Tab** goes to the next field and **Shift+Tab** to the one before. A field that you have emptied is skipped. **Escape** leaves the snippet and keeps its text. You can [give these commands other keys](settings.md#add-a-shortcut-in-json):

| Command | What it does | Condition |
| --- | --- | --- |
| `jumpToNextSnippetPlaceholder` | Goes to the next field | `hasNextTabstop` |
| `jumpToPrevSnippetPlaceholder` | Goes to the field before | `hasPrevTabstop` |
| `leaveSnippet` | Leaves the snippet | `inSnippetMode` |
| `acceptSnippet` | Goes to the end of the snippet | `inSnippetMode` |

`inSnippetChoice` tells whether a field has a list of values.

You can insert another snippet in a field. **Tab** then goes through its fields first, and on to those of the outer snippet.

With several cursors, each one gets a copy. You fill in the same field of all copies at once.

## Surround a selection

Select some text and run **Snippets: Surround with Snippet…**. The list has the snippets that use `$TM_SELECTED_TEXT` or `$SELECTION`. The text you selected moves into the snippet.

**Quick Fix** (Ctrl+., on macOS ⌘.) offers the same snippets for a selection. If there are more than four, choose **More...** for the whole list.

## Start a file with a snippet

Add `"isFileTemplate": true` to a snippet to use it for whole files. **Snippets: Fill File with Snippet** replaces the text of the file with it and sets the language. A snippet for several languages is in the list once for each. **Ctrl+Z** brings the old text back. In an empty file, Quick Fix offers these snippets too.

Set `editor.snippets.codeActions.enabled` to `false` to keep snippets out of Quick Fix. The commands still work.
