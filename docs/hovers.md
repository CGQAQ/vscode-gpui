# Hovers and quick fixes

Rest the mouse on a word to read what extensions know about it, and what is wrong with it. A lightbulb shows where a fix or another change is waiting.

## Read a hover

The hover stays while the mouse is over it, so you can scroll, select text and click links. It hides when the mouse leaves, when you press a key in the editor, and when the text scrolls or changes.

Some extensions can say more. Click **+** or **-** at the left edge of the hover for more or less.

To use the keyboard, press **⌘K** then **⌘I** on macOS or **Ctrl+K** then **Ctrl+I** elsewhere. The hover opens at the cursor. Press the keys again to move into it:

| Key in the hover | Action |
| --- | --- |
| **↑**, **↓**, **←**, **→** | Scroll |
| **Page Up**, **Page Down**, or **Alt** with **↑**, **↓** | Scroll one page |
| **Home**, **End**, or **⌘** or **Ctrl** with **↑**, **↓** | Go to the top or the bottom |
| **Esc** | Close it and go back to the text |

Hovers also open in a peek, in the output and in lists of changed files. In a Search Editor, they explain the marks of extensions, but not the code of the files.

**Show Definition Preview Hover** in the Command Palette opens a hover that also shows the lines where the symbol is defined.

## Fix a problem

A hover over an underlined word starts with its problems. Click the code of a problem to read about it on the web, or a file name to go to a related place.

**View Problem** selects the problem in the Problems panel. **Quick Fix...** lists what extensions can do about it.

## Use the lightbulb

The lightbulb appears close to the cursor a moment after the cursor stops. It takes an empty place, or the gutter if there is none. Click it, or press **⌘.** or **Ctrl+.**, and choose an action. It is blue and has a small mark if one of the fixes is the right one for sure.

| Command | Shortcut | Action |
| --- | --- | --- |
| Quick Fix… | **⌘.** or **Ctrl+.** | List fixes and other actions at the cursor |
| Auto Fix… | **⌥⌘.** or **Alt+Shift+.** | Apply the right fix without a list |
| Refactor… | **⌃⇧R** or **Ctrl+Shift+R** | List refactorings |
| Organize Imports | **⌥⇧O** or **Alt+Shift+O** | Clean up imports |
| Source Action… | | List actions for the whole file |
| Fix All | | Fix everything that can be fixed without questions |

These commands need an extension that offers such actions for the file.

### Choose from the list

The list opens at the cursor. The text that an action is about is marked while the action is selected.

| Key in the list | Action |
| --- | --- |
| **↑**, **↓** | Go to another action |
| **Enter** | Run it |
| **⌘Enter** or **Ctrl+Enter** | Show what it would change first |
| **←**, **→** | Close or open the group of the action |
| **Space** | Open a closed group, or run the action |
| **Esc** | Clear the filter, or close the list |

Type a few letters to filter the list. It then shows every action whose title has these letters, also from closed groups. A click on the title of a group closes it.

An action can have its own shortcut on the right. See [Use other keys](#use-other-keys).

The line below the actions can have links to pages about them. **Show Disabled** appears after you asked for one kind of action, such as refactorings. It adds those that can't run here. Rest the mouse on one of them to read why.

## Use inlay hints

Inlay hints are small texts between your code, such as the type of a variable or the name of a parameter. Extensions add them. Rest the mouse on one to read what it says.

| Mouse | Action |
| --- | --- |
| **⌘** or **Ctrl** and a click | Go to what the hint names, or run its command. The key is **⌥** or **Alt** if `editor.multiCursorModifier` is `ctrlCmd` |
| Double click | Write the hint into the file, if its extension allows that |
| Right click | Go to the definition, the type or the references of what the hint names |

A hint that leads somewhere gets a line below it when the mouse is over it.

## Settings

| Setting | Effect |
| --- | --- |
| `editor.hover.enabled` | `on`, `off`, or `onKeyboardModifier` to show hovers only while **⌘** or **Ctrl** is down. The key is **Alt** if `editor.multiCursorModifier` is `ctrlCmd`. The keyboard shortcut always works |
| `editor.hover.delay` | Milliseconds until a hover shows |
| `editor.hover.sticky` | Set to `false` to hide a hover as soon as the mouse leaves the word |
| `editor.hover.hidingDelay` | Milliseconds until a hover hides after the mouse left it |
| `editor.hover.above` | Set to `false` to show hovers below the line first |
| `editor.hover.showLongLineWarning` | Set to `false` to hide the note that a very long line has no colors |
| `editor.codeActionWidget.showHeaders` | Set to `false` for a list without groups |
| `editor.codeActionWidget.includeNearbyQuickFixes` | Set to `false` to leave out fixes for a problem elsewhere on the line |
| `editor.lightbulb.enabled` | `onCode` shows it only beside code, `on` everywhere, `off` never |
| `editor.inlayHints.enabled` | `on`, `off`, or `onUnlessPressed` and `offUnlessPressed` to hide or show hints for as long as you hold down **Ctrl** and **Alt**, or **⌃** and **⌥** on macOS |
| `editor.inlayHints.fontFamily`, `editor.inlayHints.fontSize` | Font and size of inlay hints. Empty and `0` mean those of the editor |
| `editor.inlayHints.maximumLength` | Letters of all inlay hints on one line before the rest is cut off. `0` never cuts |
| `editor.inlayHints.padding` | Leave a little space around inlay hints |

## Use other keys

Search for `hover` in Keyboard Shortcuts to give these commands other keys. In a `when` clause, `editorHoverVisible` is true while a hover is open and `editorHoverFocused` while it has the keyboard. `codeActionMenuVisible` is true while the list of actions is open, and `codeActionMenuFilterFocused` while you filter it. `editorHasHoverProvider` and `editorHasCodeActionsProvider` tell whether an extension has something for the file.

You can give one kind of action its own key:

```json
{
  "key": "ctrl+alt+e",
  "command": "editor.action.codeAction",
  "args": { "kind": "refactor.extract", "apply": "first" }
}
```

The list shows this key beside the actions of that kind.

With `apply`, `first` takes the first action, `ifSingle` only one that is alone, and `never` always shows the list.
