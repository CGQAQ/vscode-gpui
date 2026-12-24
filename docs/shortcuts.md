# Keyboard shortcuts

Press Ctrl+K Ctrl+S on Windows and Linux or ⌘K ⌘S on macOS to open **Keyboard Shortcuts**. The page lists every command with its key, its condition and where the shortcut comes from. Commands without a key are at the end.

## Find a command

Type into the field at the top. All words must be there, in any order: in the title, the command, the key or the condition.

| Search | What it finds |
| --- | --- |
| `"ctrl+k"` | Shortcuts that begin with these keys |
| `@command:workbench.action.files.save` | One command |
| `@command:tab+when:editorTextFocus` | One command with one condition. Without a match, the condition doesn't count |
| `@keybinding:ctrl+s` | The same as `"ctrl+s"`, and other words can follow |
| `@source:user`, `@source:extension`, `@source:system` | Your own shortcuts, those of extensions, or the defaults |
| `@ext:publisher.name`, `@ext:"Title"` | Shortcuts and commands of one extension |

Press Alt+K, or ⌥⌘K on macOS, to search for keys that you press. The field takes up to two of them, and the list follows. Escape ends this. A second Escape empties the field.

Up and Down in the field go through earlier searches. After the newest one, Down goes to the list. **Preferences: Clear Keyboard Shortcuts Search History** in the command palette forgets them.

Press Alt+P, or ⌥⌘P on macOS, to sort by precedence. If several shortcuts have the same keys, the first one whose condition is true runs.

## Change a shortcut

| Key | What it does with the selected row |
| --- | --- |
| Enter | Records another key. A double click does the same |
| Ctrl+K Ctrl+A | Records one more key for the command |
| Ctrl+K Ctrl+E | Changes the condition in the row |
| Delete | Takes the shortcut away, or brings it back. On macOS: ⌘Backspace |
| Shift+Delete | Removes all your changes for the command |
| Ctrl+C | Copies the shortcut in the way of `keybindings.json` |

On macOS, use ⌘ instead of Ctrl. A right click on a row, or Shift+F10, shows a menu with all of this. It also copies the ID or the title of the command and shows other shortcuts with the same keys.

Before a key is saved, you see which other shortcuts it may collide with. Press Ctrl+Enter or ⌘Enter to save, or Escape to leave everything as it was.

While you write a condition, the names that it can use are offered below the field. Enter or Tab takes one, and Ctrl+Space shows all of them. Then press Enter to save the condition or Escape to keep the old one. An empty condition means that the shortcut always works.

The **…** button shows the shortcuts of the system, of extensions, or your own.

## Commands

Every key above belongs to a command. You can give it another key in `keybindings.json`, and extensions can run it. The commands work while the page is open in front.

| Command | What it does |
| --- | --- |
| `keybindings.editor.defineKeybinding` | Changes the key |
| `keybindings.editor.addKeybinding` | Adds a key |
| `keybindings.editor.defineWhenExpression` | Changes the condition |
| `keybindings.editor.acceptWhenExpression`, `keybindings.editor.rejectWhenExpression` | Save or cancel the condition |
| `keybindings.editor.removeKeybinding`, `keybindings.editor.resetKeybinding` | Take a shortcut away, or go back to the default |
| `keybindings.editor.searchKeybindings`, `keybindings.editor.focusKeybindings` | Go to the field or to the list |
| `keybindings.editor.clearSearchResults` | Empties the field |
| `keybindings.editor.clearSearchHistory` | Forgets earlier searches |
| `keybindings.editor.recordSearchKeys` | Searches for keys that you press |
| `keybindings.editor.toggleSortByPrecedence` | Sorts by precedence or by title |
| `keybindings.editor.showConflicts` | Shows shortcuts with the same keys |
| `keybindings.editor.copyKeybindingEntry` | Copies the shortcut |
| `keybindings.editor.copyCommandKeybindingEntry`, `keybindings.editor.copyCommandTitle` | Copy the ID or the title of the command |
| `keybindings.editor.showDefaultKeybindings`, `keybindings.editor.showExtensionKeybindings`, `keybindings.editor.showUserKeybindings` | Show one source |

`workbench.action.openGlobalKeybindings` opens the page. Its argument is a text to search for:

```json
{ "key": "ctrl+k ctrl+u", "command": "workbench.action.openGlobalKeybindings", "args": "@source:user" }
```

These names work in conditions: `inKeybindings`, `inKeybindingsSearch`, `keybindingsSearchHasValue`, `keybindingFocus` and `whenFocus`.

You can also [write shortcuts in JSON](settings.md#add-a-shortcut-in-json).
