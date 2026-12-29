# Keyboard shortcuts

Press Ctrl+K Ctrl+S on Windows and Linux or ⌘K ⌘S on macOS to open **Keyboard Shortcuts**. The page lists every command with its key, its condition and where the shortcut comes from. Commands without a key are at the end.

## Find a command

Type into the field at the top. One column of a row must have all words, in any order. The first letters of words are enough: `sa al` finds **File: Save All**, and in commands and conditions `fsa` finds `files.saveAll`. Words can also name keys, as in `ctrl shift f`.

| Search | What it finds |
| --- | --- |
| `"ctrl+k"` | Shortcuts that begin with these keys |
| `@command:workbench.action.files.save` | One command |
| `@command:tab+when:editorTextFocus` | One command with one condition. Without a match, the condition doesn't count |
| `@keybinding:ctrl+s` | The same as `"ctrl+s"`. Other words beside it don't count |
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

A change stays where the shortcut is in `keybindings.json`, with your comments around it. Changing a default shortcut adds one rule for the new key and one that takes the old key away.

If `keybindings.json` has a mistake, a message names it. All rules around the mistake still apply, but the page can only write to the file again after you correct it.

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

## Tell a command what to do

Many commands take `args` in a shortcut. They get the same as from an extension:

```json
{ "key": "ctrl+alt+j", "command": "workbench.action.files.newUntitledFile", "args": { "languageId": "json" } }
```

| Command | `args` |
| --- | --- |
| `workbench.action.quickOpen` | A text to start with, such as `"@"` or `">git"` |
| `workbench.action.openSettings`, `workbench.action.openGlobalKeybindings` | A text to search for |
| `workbench.action.findInFiles`, `search.action.openNewEditor` | [Fields of the search](search.md) |
| `workbench.action.files.newUntitledFile` | `languageId` is the language of the new file. `viewType` opens it in an editor of an extension, or makes a notebook |
| `workbench.action.editor.changeLanguageMode` | The name or the ID of a language |
| `workbench.action.reopenWithEditor` | The ID of an editor |
| `workbench.action.terminal.newWithProfile` | `profileName` is the profile, also one of an extension. `location` is `view` or `editor` |
| `workbench.action.debug.start` | `config` and `noDebug`. See [Debugging](debugging.md#start-with-a-shortcut) |
| `list.focusDown`, `list.focusUp`, `list.focusAnyDown`, `list.focusAnyUp`, `list.expandSelectionDown`, `list.expandSelectionUp` | The number of rows |
| Commands that end in `.focus` or `.open` and show a view, `workbench.actions.view.problems`, `workbench.action.output.toggleOutput`, `workbench.debug.action.toggleRepl`, `workbench.action.terminal.toggleTerminal` | `{ "preserveFocus": true }` shows the view and leaves the keyboard where it is |

Other pages describe the `args` of their own commands, for example [Tasks](tasks.md) and [Terminal](terminal.md).

## Move the cursor with keys of your own

`cursorMove` goes by lines, wrapped lines, characters, words of a line, empty lines or places on the screen. This one selects three wrapped lines down:

```json
{ "key": "ctrl+shift+9", "command": "cursorMove", "when": "editorTextFocus",
  "args": { "to": "down", "by": "wrappedLine", "value": 3, "select": true } }
```

Ctrl with Left or Right (⌥ on macOS) goes to the next word, and Shift selects. On macOS, ⌃⌥ with an arrow goes through the parts of names such as `HTTPServer`. `editor.wordSeparators` says where a word ends.

The system can keep some keys for itself.

## Name a key by its place

Another keyboard has other letters on its keys. Write a key in brackets to use the one at that place, whatever is on it:

```json
{ "key": "ctrl+alt+[KeyQ]", "command": "workbench.action.toggleZenMode" }
```

`[KeyQ]` is the key that is a Q in the United States. With a French keyboard, this is Ctrl+Alt+A, and menus and lists show it that way. If you change the layout, the shortcut stays at the same place.

- The names are `[KeyA]` to `[KeyZ]`, `[Digit0]` to `[Digit9]`, `[Backquote]`, `[Minus]`, `[Equal]`, `[BracketLeft]`, `[BracketRight]`, `[Backslash]`, `[IntlBackslash]`, `[Semicolon]`, `[Quote]`, `[Comma]`, `[Period]` and `[Slash]`. Keys such as `[F5]`, `[ArrowLeft]`, `[Enter]` and `[Numpad1]` work too.
- Shortcuts of extensions can name keys this way.
- **Developer: Inspect Key Mappings** lists what each of these keys writes on your computer. This table is complete on Windows only.
- On Linux, the names always stand for the keys of the United States.

## Several commands with one key

`runCommands` runs a list of commands. Write it in `keybindings.json`:

```json
{
  "key": "ctrl+alt+c",
  "command": "runCommands",
  "args": {
    "commands": [
      "editor.action.copyLinesDownAction",
      "cursorUp",
      { "command": "editor.action.addCommentLine" }
    ]
  }
}
```

An entry is the ID of a command, or an object with `command` and `args`. A list in `args` stands for several arguments. Each command starts when the one before it is done. If one fails, you see its message and the rest doesn't run. Extensions can use `runCommands` too.

## Keys in fields and views

| Key | Command | What it does |
| --- | --- | --- |
| Up, Alt+Up | `history.showPrevious` | Brings back an earlier text of the field |
| Down, Alt+Down | `history.showNext` | Goes to the next text |
| Ctrl+Up | `widgetNavigation.focusPrevious` | Goes from a list to the field above it |
| Ctrl+Down | `widgetNavigation.focusNext` | Goes from the field to the list |

On macOS, use ⌘ instead of Ctrl.

These fields remember their texts: the search in files and in an editor or notebook, the filters of Problems, Output, Comments, Testing and the debug console, the input of the debug console, and the searches in Settings and Keyboard Shortcuts. In a field with several lines, Up works from the first line and Down from the last one. If a filter has no newer text, Down goes to the list.

Ctrl+Up and Ctrl+Down work in Problems, Comments, Testing, Extensions, Settings, Keyboard Shortcuts and the debug console, which also has its input below the list. In a list that has more rows above, Ctrl+Up scrolls first.

Views, lists and boxes have more keys. They are in Keyboard Shortcuts as well, and you can give each one to another command or take it away:

```json
[
  { "key": "ctrl+f", "command": "-problems.action.focusFilter" },
  { "key": "ctrl+f", "command": "workbench.action.findInFiles", "when": "problemFocus" }
]
```

## Keys in pages

Your shortcuts also work while you are in a browser tab, a Markdown preview or another page of an extension. The page sees a key first and can use it for itself:

- A page of the web keeps a key if it prevents what the key would do.
- A page of an extension keeps a key only if it stops the key on its way.
- The keys that edit text stay with the page, for example Ctrl+C, Ctrl+V, Ctrl+Z and Ctrl with an arrow key.
- Letters and other keys without Ctrl or Alt stay there too, except Escape and F1 to F12. They reach Code GPUI as the second key of a shortcut.

On Windows and Linux no page can keep Ctrl+W, Ctrl+Tab, Ctrl+Shift+Tab, Ctrl+Shift+T, Ctrl+Shift+P and F1, so you can always leave it. In a browser tab this also counts for Ctrl+T.

## AltGr

On Windows, the right Alt key of many keyboards types characters such as @ or €. Set `keyboard.mapAltGrToCtrlAlt` to `true` if it should also run shortcuts with Ctrl+Alt. A key without a shortcut still types its character.
