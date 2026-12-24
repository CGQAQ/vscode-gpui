# Accessibility

Shortcuts are for Windows unless noted. On macOS use **⌘** for **Ctrl**.

**Preferences: Open Accessibility Settings** shows all settings that matter here.

## Screen readers

On Windows, Code GPUI notices when a screen reader runs. On macOS and Linux it notices when one reads the window. Sounds and announcements that are set to `auto` are then on. Press **Shift+Alt+F1**, or **Shift+Alt+F4** on Linux, to switch this on or off yourself. The choice is kept in `editor.accessibilitySupport`: `on`, `off` or `auto`.

## Sounds and announcements

A signal tells about something that is easy to miss without looking. It can play a sound and it can let a screen reader say a short text.

| When | Setting after `accessibility.signals.` |
| --- | --- |
| The cursor gets to a line with an error or a warning | `lineHasError`, `lineHasWarning` |
| The cursor gets into an error or a warning | `positionHasError`, `positionHasWarning` |
| The line hides folded lines or has a breakpoint | `lineHasFoldedArea`, `lineHasBreakpoint` |
| An inline suggestion appears | `lineHasInlineSuggestion` |
| The debugger stops at a breakpoint | `onDebugBreak` |
| A task ends | `taskCompleted`, `taskFailed` |
| A command in a terminal ends, or the bell rings | `terminalCommandSucceeded`, `terminalCommandFailed`, `terminalBell` |
| A terminal has a quick fix | `terminalQuickFix` |
| A notebook cell ends | `notebookCellCompleted`, `notebookCellFailed` |
| You go to the next or previous change | `diffLineInserted`, `diffLineDeleted`, `diffLineModified` |
| A code action starts or is done | `codeActionTriggered`, `codeActionApplied` |
| Something takes longer than three seconds | `progress` |
| You empty a terminal, the output, the debug console or the search results | `clear` |
| A file is saved or formatted | `save`, `format` |

`sound` is `auto`, `on` or `off`, and `announcement` is `auto` or `off`. With `auto` a signal only comes while a screen reader is in use. This plays a sound for errors at any time:

```json
"accessibility.signals.lineHasError": { "sound": "on" }
```

For `save` and `format` both are `never`, `userGesture` or `always`. With `userGesture` they only come when you save or format yourself.

Terminals know how a command went if their shell has [shell integration](terminal.md).

### Listen to the sounds

**Help: List Signal Sounds** lists all sounds. Go up and down to hear them. The boxes say which ones are on, and **OK** saves that. **Help: List Signal Announcements** does the same for the texts.

### Volume and delays

| Setting | What it does |
| --- | --- |
| `accessibility.signalOptions.volume` | How loud the sounds are, from 0 to 100. The default is 70 |
| `accessibility.signalOptions.debouncePositionChanges` | Wait until the cursor rests before telling what is on its line |
| `accessibility.signalOptions.experimental.delays.general` | How long it has to rest, in milliseconds, for `sound` and `announcement` |
| `accessibility.signalOptions.experimental.delays.errorAtPosition` | The same for an error at the cursor |
| `accessibility.signalOptions.experimental.delays.warningAtPosition` | The same for a warning at the cursor |

On Linux the sounds need one of the programs `pw-play`, `paplay` or `aplay`.

## Help for each part of the window

**Alt+F1**, or **Shift+Alt+F1** on Linux, opens a help for the part that has the keyboard: the text editor, a comparison, the merge editor, a notebook, a terminal, the debug console, Run and Debug, comments, Source Control, Search, Find or the keyboard shortcuts. It is a text with what you can do there and the keys for it, also those that you have changed. **Escape** closes it.

In the help, **Alt+K** lists the commands that have no key, and **Alt+A** those that have one. Choose a command to go to it in the keyboard shortcuts.

## Read something line by line

**Alt+F2**, or **Shift+Alt+F2** on Linux, opens the Accessible View. It shows what you are at as a plain text. Read it with the arrow keys, and select and copy from it.

| Where you are | What it shows |
| --- | --- |
| A hover is open | Its text. A problem and each other part of the hover is a text of its own |
| An inline suggestion is there | The line with the suggestion, one text for each suggestion |
| A notification is there | What it says, and older ones after it |
| A comment | The comments of the conversation, with their authors |
| A terminal | Its output. New output appears while you read |
| The debug console | Its output |
| A comparison | One text for each change, with `-` before removed lines and `+` before added ones |
| A notebook | The output of the cells |

If there is nothing to read, it shows the notifications of this session.

| Key in the view | What it does |
| --- | --- |
| Alt+], Alt+[ | Next and previous text. A comparison goes along |
| Ctrl+Shift+O | Go to a heading, a paragraph, an item of a list, or a command in a terminal |
| Alt+Down, Alt+Up | Next and previous command in a terminal |
| Ctrl+Home, Ctrl+End | First and last line. On Linux Shift+Home and Shift+End |
| Ctrl+/ | Accept the inline suggestion that you read. It is Ctrl on macOS too |
| Enter | Open the address at the cursor |
| Alt+F1 | Help for the view |
| Alt+F6 | No more hints about this kind of text |
| Escape | Close it and go back |

**Increase** and **Decrease Hover Verbosity Level From Accessible View** in the Command Palette ask an extension for more or less of a hover. They have no keys.

While the window serves a screen reader, Ctrl+Up in a terminal opens its output too.

| Setting | Default | What it does |
| --- | --- | --- |
| `accessibility.accessibleView.closeOnKeyPress` | `true` | A letter, a digit or a sign closes the view. It isn't typed |
| `accessibility.hideAccessibleView` | `false` | Keeps the view and the help out of sight. A screen reader still reads them |
| `terminal.integrated.accessibleViewPreserveCursorPosition` | `false` | `true` comes back to the line where you were until there is new output, and `always` in any case |
| `terminal.integrated.accessibleViewFocusOnCommandExecution` | `false` | Goes to the output when a command runs. The shell needs [shell integration](terminal.md) |

## Hints for a screen reader

When you go to another part of the window, a screen reader says that there is help. It also says how to read a hover, a notification or an inline suggestion as a text. Turn these hints off one by one:

| Setting after `accessibility.verbosity.` | The hint |
| --- | --- |
| `terminal`, `diffEditor`, `notebook`, `replEditor`, `comments`, `debug`, `sourceControl`, `find`, `keybindingsEditor` | There is help for this part. `debug` is for the debug console and Run and Debug, and `find` is also for Search |
| `diffEditorActive` | The editor in front is a comparison |
| `hover`, `notification`, `inlineCompletions` | How to read it as a text |
| `emptyEditorHint` | What you can do in an empty editor |

`editor.screenReaderAnnounceInlineSuggestion` turns off that a screen reader says the inline suggestion itself.

REPLs and interactive windows have two more settings:

| Setting | Default | What it does |
| --- | --- | --- |
| `accessibility.replEditor.readLastExecutionOutput` | `true` | A screen reader says the output when code has run |
| `accessibility.replEditor.autoFocusReplExecution` | `input` | Where the keyboard goes when code runs in a REPL that you see: `input` is the box, `lastExecution` is the cell that runs, and `none` stays. It only counts while the window serves a screen reader |
