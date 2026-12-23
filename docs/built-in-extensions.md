# Extensions that come with the editor

Code GPUI includes some of the small extensions of VS Code. They are the same code and have the same IDs. Search for `@builtin` in the Extensions view to see them. They run in trusted folders. They load after the window is open, and most of them only when you need them.

To turn one off, right-click it in the list and choose **Disable**, or open its page and use the button there. This counts for the workspace or for your named profile. The extension stays in the list, and **Enable** brings it back.

| Extension | What it does |
| --- | --- |
| `vscode.merge-conflict` | [Actions and colors for conflicts](#conflicts-in-a-file) in an ordinary file |
| `vscode.references-view` | [A view with references and calls](#references-and-calls) |
| `vscode.extension-editing` | [Help with the files of an extension](#files-of-an-extension) |
| `vscode.git-base` | Languages for commit messages, `git-rebase-todo` and `.gitignore`, with colors and folding |
| `vscode.search-result` | Colors, links and an outline for `.code-search` files that you open as text |

Shortcuts are the same on all systems.

## Conflicts in a file

A file with conflict markers shows both sides in color. Above each conflict there are **Accept Current Change**, **Accept Incoming Change**, **Accept Both Changes** and **Compare Changes**. The [merge editor](merging.md) does more, and this works in any file, also outside of a repository.

The arrows in the title of the editor go to the next and the previous conflict. The Command Palette has these and the following under **Merge Conflict**:

- **Accept All Current**, **Accept All Incoming** and **Accept All Both** resolve all conflicts of the file.
- **Accept Selection** takes the side that the cursor is in.

| Setting | What it does |
| --- | --- |
| `merge-conflict.codeLens.enabled` | Turn off to hide the actions above conflicts |
| `merge-conflict.decorators.enabled` | Turn off to hide the colors |
| `merge-conflict.autoNavigateNextConflict.enabled` | Turn on to go to the next conflict after you resolve one |
| `merge-conflict.diffViewPosition` | Where **Compare Changes** opens: `Current` for the same group, `Beside` or `Below` |

## References and calls

| Press | To list |
| --- | --- |
| **Shift+Alt+F12** | All references to the symbol at the cursor |
| **Shift+Alt+H** | The functions that call this one |

**References: Find All Implementations** and **Types: Show Type Hierarchy** in the Command Palette do the same for implementations and types. The language needs an extension that knows these places.

A view opens in the side bar. References are listed below their files. Calls and types are a tree: open an entry to see who calls it in turn. A button in the title of the view switches between callers and calls from the function, and between supertypes and subtypes.

Click an entry to go there. **F4** and **Shift+F4** go to the next and the previous one. The cross of an entry removes it from the list. **Clear** in the title empties the view and shows your earlier searches. Click one of them to run it again.

Set `references.preferredLocation` to `view` to open this view from the actions above a function too, such as **4 references**. The default, `peek`, shows the places [below the line](definitions.md).

## Files of an extension

In the `package.json` of an extension you get suggestions, descriptions and problems for everything that VS Code allows there, such as `contributes`. Conditions in `when` are checked, and so are pictures and activation events. Color themes, icon themes and language configurations are checked by their names, for example `my-color-theme.json` and `language-configuration.json`.

Your extension can bring schemas for its own files with `contributes.jsonValidation`. Use a path that starts with `./`. Schemas from the web aren't loaded.
