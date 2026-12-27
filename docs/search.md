# Search in files

Shortcuts are for Windows unless noted. On macOS use **⌘** for **Ctrl**. The settings below are also in Settings. Search for **Search** there. The open file alone has a [find box](find.md).

Press **Ctrl+Shift+F** to find or **Ctrl+Shift+H** to replace. The search uses the selected text and starts while you type. It covers all folders of the workspace and unsaved text in open editors. In regular expressions, use `\n` for a line break. In the replacement, `$1` stands for the first captured group and `$0` for the whole match. `\u$1` and `\U$1` make the first or all letters of a group large, `\l$1` and `\L$1` small.

The **…** button under the fields shows two more, for files to include and exclude. Separate patterns with commas, for example `**/*.{ts,tsx}, *.js`. A name such as `src` counts at any depth, and `.js` means the same as `*.js`. `./src` is only the folder `src` at the top of the workspace. With several folders, begin with the name of one of them, as in `./web/src`. You can also name a place outside of the workspace, for example `../lib`, `~/notes` or a full path. The button in the first one limits the search to open editors. The button in the second one turns [excluded and ignored files](workspaces.md#leave-files-out) off and on.

| Key in a field | Action |
| --- | --- |
| ↑ and ↓ | Go through earlier texts |
| Ctrl+↓ and Ctrl+↑ | Go to the next field or the results, or back |
| Alt+C, Alt+W, Alt+R | Match case, whole words or a regular expression |
| Alt+P | Keep the case of the replaced text |
| Ctrl+Shift+J | Show or hide the files to include and exclude |
| Escape | Stop the search |

On macOS hold **⌘⌥** instead of **Alt** for the letter keys.

## Read the results

Results start as a list of files. Choose **View as Tree** in the header to group them by folder. A window remembers the choice. `search.defaultViewMode` decides how a new workspace starts.

A click on a match opens its file in a preview tab and marks all matches in it, also in the overview ruler and the minimap. A double-click keeps the tab open. Hold **Ctrl** to open it to the side.

| Key in the results | Action |
| --- | --- |
| ↑ ↓ ← → | Move, close and open rows |
| Enter | Open the match |
| F4 and Shift+F4 | Go to the next or previous match from anywhere |
| Delete | Remove a match, file or folder from the results |
| Ctrl+Shift+1 | Replace a match, file or folder |
| Ctrl+C | Copy a match, or a file with its matches |
| Shift+Alt+C | Copy the path |
| Ctrl+Shift+L | Open the chosen matches with a cursor at each one |
| Shift+Alt+F | Search only in this folder |
| Alt+Enter | Show the results in a [Search Editor](#use-a-search-editor) |

Hold **Shift** or **Ctrl** while you click to choose several rows. Right-click a row for more, such as leaving out a folder or searching only one type of file.

Results follow your edits. Text that you type in an open editor is searched again right away. Refresh the search after another program changed files.

The search reads files of any size, also logs that are too large for an editor, and files with letters that don't fit their [encoding](file-encoding.md). Their matches are in the results. A replacement leaves these files as they are and says so. Programs, pictures and other files that aren't text are passed over.

## Search in notebooks

An open [notebook](notebooks.md) is searched cell by cell, not as the text of its file. The results have the source of the cells, formatted Markdown, and what the cells have printed. A click selects the cell and goes to the match there. The marks are in the notebook too, also in outputs.

While a notebook is open, a button in the search field chooses where to look: **Markdown Source**, **Rendered Markdown**, **Code Cell Source** and **Code Cell Output**. The first two work as in the [find box of a notebook](notebooks.md#find-and-replace).

A replacement changes the source of cells and saves the notebook. Matches in formatted Markdown and in outputs stay as they are.

A closed notebook is searched as a file. When you open a match, the notebook opens and shows the match in its cell. To have the results of cells for closed notebooks as well, set `search.experimental.closedNotebookRichContentResults` to `true`. Extensions then read each notebook that the search covers, which takes longer. Open one of them to replace something in it.

A Search Editor shows the source of the cells. The numbers of the lines begin anew in each cell.

## Replace

Open a match while the replacement field is visible to compare the file with its new text. Replace a match, a file or a folder with the button in its row. **Ctrl+Alt+Enter** replaces everything after a question.

Files are saved when their matches are replaced. Files without a tab stay closed. Extensions and [format on save](saving.md#format-on-save) take part as in any other save. If a file cannot be saved, it stays open with its changes. Unsaved text that was in a file before is saved with it.

To check a large change first, run **Search: Review Replacements…**. It lists every match with a checkbox. Use **Space** to turn a row off, **Alt+F5** to go to the next change and **Ctrl+Enter** to apply the rest.

### Take a replacement back

Press **Ctrl+Z** in one of the files and choose **Undo in … Files**. Files without a tab open, so that you can look at them and save them. [Rename and refactor](refactoring.md#undo) says when this is not possible.

[Local History](local-history.md) keeps the text from before under **Search and Replace**, also for files without a tab.

If a file changes on disk before the replacement starts, nothing is replaced. If it happens later, the message says how many files are done. One replacement can cover 64 MiB of text.

## Use a Search Editor

A Search Editor shows its results as a text in a tab. **Search: New Search Editor** opens one, with the selected text as its query. **Search: Open Search Editor** goes back to the last one. **Search: Open Results in Editor** takes the query of the Search view along, and **Search: Open New Search Editor to the Side** opens one beside it.

The text has the same form as in VS Code:

```text
2 results - 1 file

src/main.rs:
  11  fn main() {
  12:     let total = count(total);
  13  }
```

A line with `:` after its number has a match. The others are lines around it. In a workspace with several folders, the name of the folder is in front of the path, like `api • src/main.rs:`. Of very long lines you see the part around the match, and `⟪ 1300 characters skipped ⟫` for the rest.

| Key | Action |
| --- | --- |
| Double-click a result | Open the file at this letter |
| F12 or Ctrl+click on a result | Go to its line. Alt+F12 shows it in place |
| Ctrl+click on the name of a file | Open the file |
| F4 and Shift+F4 | Go to the next or previous match in the results |
| Ctrl+Shift+L | Select all matches |
| Ctrl+Shift+Backspace | Take all results of a file out of the text |
| Escape | Go from the results to the query, or stop a search |
| Ctrl+↓ and Ctrl+↑ in a field | Go to the next field or the results, or back |
| ↑ and ↓ in a field | Go to the previous or next match |
| Alt+L | Show or hide the lines around the matches |
| Alt+= and Alt+- | Show more or fewer of them |
| Ctrl+Shift+R | Search again |

On macOS press **⌥⌘L** instead of Alt+L, and hold **⌘** instead of **Ctrl**.

All keys and commands of the text editor work in the results too. Find looks only at this text, and every file folds with its lines. If you change the text, the files themselves stay as they are. Results do not follow later edits of the files. Search again to see them.

Save a search to keep it in a `.code-search` file. The results can have text of other files that isn't saved, so read them before you share the file. Such a file has the query and its options in the first lines, then an empty line and the text. You can also change it in another program. If that happens while it is open, choose **Revert File** to read it again, or **Save As** to keep both.

You don't have to save a search. If you changed its results, they come back at the next start of the window. Of other searches without a file, only the fields come back. Search again to fill in the results. [Auto Save](saving.md) writes a search that has a file, also after a new search. If another program has changed this file, Auto Save waits until you save it yourself.

When you split a search without a file, the other group gets a copy with a text of its own.

One search shows up to 16 MiB of text and 250,000 lines. After that, a line at the top says that this is only a part.

## Set up Search Editors

The settings of Search Editors begin with `search.searchEditor`.

| Setting | Effect |
| --- | --- |
| `singleClickBehaviour` | `peekDefinition` shows the file of a result, or all results of a file name, below the line you click |
| `doubleClickBehaviour` | Open a result, open it to the side with `openLocationToSide`, or only select the word with `selectWord` |
| `focusResultsOnSearch` | Go to the results after a search. Without results, you stay in the field |
| `reusePriorSearchConfiguration` | Start a new Search Editor with the files, options and flags of the last search in one |
| `defaultNumberOfContextLines` | Lines around each result in a new Search Editor. With `null` it is the number of the last search if the setting above is on, otherwise zero |

Extensions and your own shortcuts can fill in the fields of `search.action.openNewEditor`, `search.action.openNewEditorToSide` and `search.action.openEditor`. This one searches for the selected text next to the open file:

```json
{
  "key": "ctrl+alt+f",
  "command": "search.action.openNewEditor",
  "args": { "query": "${selectedText}", "filesToInclude": "${relativeFileDirname}" }
}
```

The fields are `query`, `filesToInclude`, `filesToExclude`, `contextLines`, `isRegexp`, `isCaseSensitive`, `matchWholeWord`, `onlyOpenEditors`, `useExcludeSettingsAndIgnoreFiles`, `showIncludesExcludes`, `triggerSearch` and `focusResults`. Texts can use the variables of VS Code for the open file, its folder, the workspace folder, the selection and the line. If nothing is open that a variable needs, a message says so. The same variables work with `workbench.action.findInFiles`.

Extensions get the results of the Search view as text with `search.action.getSearchResults`, as long as the view is open.

## Settings

| Setting | Effect |
| --- | --- |
| `search.mode` | Open the Search view, a new Search Editor or the last one |
| `search.searchOnType` | Set to `false` to start a search only with Enter |
| `search.searchOnTypeDebouncePeriod` | Wait this many milliseconds after the last character |
| `search.smartCase` | Match the case only when the text has a capital letter |
| `search.maxResults` | Show up to this many matches, or all with `null` |
| `search.sortOrder` | Sort files by path, name, type, last change or number of matches |
| `search.collapseResults` | Start with closed files, or only those with more than ten matches |
| `search.showLineNumbers` | Show the line of each match |
| `search.useReplacePreview` | Set to `false` to replace and open matches without a comparison |
| `search.actionsPosition` | Place the buttons of a row behind its text in a wide view |
| `search.decorations.colors`, `search.decorations.badges` | Show the colors and the letters of files in the results, for changes, problems and marks of extensions |
| `search.seedWithNearestWord` | Search for the word at the cursor when nothing is selected |
| `search.seedOnFocus` | Use the selected text whenever the view opens |
| `search.ripgrep.maxThreads` | Limit the threads that read files. Zero chooses a number |
| `search.globalFindClipboard` | Share the text with other apps on macOS |
| `search.experimental.closedNotebookRichContentResults` | Set to `true` to find the cells of [notebooks](#search-in-notebooks) that are not open |
| `search.experimental.useIgnoreFilesInFindFiles` | Set to `true` to keep files that `.gitignore` names from extensions that look for files by name |

Searching with Copilot is not part of this editor.
