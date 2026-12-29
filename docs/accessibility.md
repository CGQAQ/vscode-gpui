# Accessibility

Shortcuts are for Windows unless noted. On macOS use **⌘** for **Ctrl**.

**Preferences: Open Accessibility Settings** shows all settings that matter here.

## Screen readers

On Windows, Code GPUI notices when a screen reader runs. On macOS and Linux it notices when one reads the window. Sounds and announcements that are set to `auto` are then on. When it notices one for the first time, it asks whether to keep this on. **Yes** and **No** decide it for good. Without an answer it goes on as long as the screen reader runs. Press **Shift+Alt+F1**, or **Shift+Alt+F4** on Linux, to switch this on or off yourself. The choice is kept in `editor.accessibilitySupport`: `on`, `off` or `auto`.

While the window serves a screen reader, the status bar shows **Screen Reader Optimized**. Click it to get the question again.

A screen reader finds names for the tabs, the side bars, the panel, the menus, the status bar and its items, buttons, links, notifications, pictures and terminals. In lists it reads the row at the cursor, with its place, its level and whether it is open: in the menus at the top, in the views of the side bars and the panel, in views of extensions, in the list of terminals, in the notification center, in settings and keyboard shortcuts, in breadcrumbs, in the places of a peek, in the steps of a [walkthrough](welcome.md), and in the processes, instructions and bytes of the [debugger](debugging.md) and of the Process Explorer. In a notebook it reads the chosen cell with its first line, and outputs are shown in [a form that can be read](notebooks.md#outputs) if they have one. A tab also says that the file is modified, pinned or a preview, and in which group it is.

On Linux, a screen reader finds nothing in the [pages of extensions](extension-ui.md#pages-on-linux) and in the preview of Markdown.

Some lists leave the keyboard in a text: the Command Palette and other lists of choices, and suggestions, also those of a terminal, of the debug console and of the address bar of a browser tab. There the window itself says the chosen row, such as `walk, function, 1 of 2`. It does the same for the line at the cursor of a comparison, such as `let a = 2;, line 4, added`, for the chosen comment between the lines, and for the matches when you replace in files.

Rows of buttons are toolbars with a name, such as `Explorer actions`. A row of buttons is [one stop for Tab](window.md), and so are the [buttons of the chosen row](lists.md#use-the-buttons-of-a-row) of a list.

**Announce Cursor Position**, **Ctrl+Alt+Shift+G**, says the line and the column. The key works while the window serves a screen reader. A new message is told when it appears. After a search in the Extensions view it says how many extensions each section has.

A screen reader also says what changes away from the keyboard:

| When | What it says, for example |
| --- | --- |
| You search in an editor, a notebook, a terminal, the debug console, a page of a browser tab or a page of an extension | `let a = 2;, 1 of 3 found for 'a', at 4:5`, and `No results found for 'b'` |
| You type above the files or the outline | `12 results` |
| A search in all files ends | `Search returned 5 results in 2 files` |
| You ask for suggestions | `Loading...` and `No suggestions.` |
| You type the arguments of a function | The parameter that comes next and what is known about it |
| A command adds or removes cursors or sets an anchor | `Cursor added: line 2 column 5`, `Removed secondary cursors` and `Anchor set at 1:1` |
| You go to a definition, references or the next one of several places | `Found 3 symbols in 2 files` and `Symbol 2 of 3, F12 for next` |
| You go to a line or a symbol of the file from a list | `Line 2, column 1: let b = 3;` |
| You go to the next problem | `let a = b;, Error: b is not defined at 3:9` |
| You rename a symbol | How many places in how many files have changed |
| A breakpoint comes or goes | `Added breakpoint, line 3, file …` |
| A program starts, stops or ends in the debugger | `Debugging started.`, `count += 1;, debugging paused, reason breakpoint, main.js:4` and `Debugging stopped.` |
| The debug console has an answer | The answer |
| A side bar opens or closes, **Tab** gets [another meaning](window.md), the zoom of a browser tab changes, or an extension is installed, updated or removed | What is new |

| Setting | Default | What it does |
| --- | --- | --- |
| `accessibility.windowTitleOptimized` | `true` | Ends the title of the window with what Git or an extension says about the file, such as `Modified`. This only happens for a screen reader, and only if `window.title` doesn't have `${activeEditorState}` already |
| `accessibility.debugWatchVariableAnnouncements` | `true` | Says a watched expression when the program stops and its value is another one |
| `editor.ariaLabel` | empty | The name of every editor for a screen reader. Without it an editor has the name of its file. A language can have its own value |

A terminal gives a screen reader its name, not its text. Open the [Accessible View](#read-something-line-by-line) to read it.

## See where the keyboard is

| Setting | Default | What it does |
| --- | --- | --- |
| `accessibility.dimUnfocused.enabled` | `false` | Editors and terminals without the keyboard fade. Web pages and custom editors stay as they are |
| `accessibility.dimUnfocused.opacity` | `0.75` | How much is left of them, from 0.2 to 1 |
| `accessibility.underlineLinks` | `false` | Links have a line all the time, not only below the pointer. Web pages of extensions get it for links in a paragraph |

## Sounds and announcements

A signal tells about something that is easy to miss without looking. It can play a sound and it can let a screen reader say a short text.

| When | Setting after `accessibility.signals.` |
| --- | --- |
| The cursor gets to a line with an error or a warning | `lineHasError`, `lineHasWarning` |
| The cursor gets into an error or a warning | `positionHasError`, `positionHasWarning` |
| The line hides folded lines or has a breakpoint | `lineHasFoldedArea`, `lineHasBreakpoint` |
| An inline suggestion appears | `lineHasInlineSuggestion` |
| An extension suggests a [change elsewhere](suggestions.md#accept-changes-elsewhere) in the file | `nextEditSuggestion` |
| The debugger stops at a breakpoint | `onDebugBreak` |
| A task ends | `taskCompleted`, `taskFailed` |
| A command in a terminal ends, or the bell rings | `terminalCommandSucceeded`, `terminalCommandFailed`, `terminalBell` |
| A terminal has a quick fix | `terminalQuickFix` |
| A notebook cell ends | `notebookCellCompleted`, `notebookCellFailed` |
| You go to the next or previous change, or read a changed line in the Accessible Diff Viewer | `diffLineInserted`, `diffLineDeleted`, `diffLineModified` |
| A code action starts or is done | `codeActionTriggered`, `codeActionApplied` |
| Something takes longer than three seconds | `progress` |
| You empty a terminal, the output, the debug console or the search results | `clear` |
| You want to read a line with its inlay hints, but it has none | `noInlayHints` |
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

**Alt+F1**, or **Shift+Alt+F1** on Linux, opens a help for the part that has the keyboard: the text editor, a comparison, the merge editor, a notebook, a terminal, the debug console, Run and Debug, comments, Source Control, Search, Find, the filters of Problems and Output, the keyboard shortcuts, the release notes or a walkthrough. It is a text with what you can do there and the keys for it, also those that you have changed. **Escape** closes it.

In the help, **Alt+K** lists the commands that have no key, and **Alt+A** those that have one. Choose a command to go to it in the keyboard shortcuts. The help for the editor and the one for terminals have a page with more: **Alt+H** opens it in the browser.

Editors, terminals and pages each have their own help for Find.

### Help that extensions bring

A view or an editor of an extension can have a help too. **Alt+F1** opens it while the view or the editor has the keyboard. A screen reader says that it is there until you have opened it once.

An extension puts it into `package.json` as in VS Code. It names `contribAccessibilityHelpContent` in `enabledApiProposals`, and gives an entry of `contributes.views` or `contributes.customEditors` the text `accessibilityHelpContent`:

```json
{
  "id": "rows.list",
  "name": "Rows",
  "accessibilityHelpContent": "Add a row<keybinding:rows.add>."
}
```

`<keybinding:rows.add>` becomes the key of that command, for example `(Ctrl+Alt+B)`. **Alt+K** and **Alt+A** list these commands.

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
| The release notes | The whole page |
| A walkthrough | One text for each step, with its commands and their keys. **Escape** goes to the step that you read last |

If there is nothing to read, it shows the notifications of this session.

| Key in the view | What it does |
| --- | --- |
| Alt+], Alt+[ | Next and previous text. A comparison goes along |
| Ctrl+Shift+O | Go to a heading, a paragraph, an item of a list, or a command in a terminal |
| Ctrl+Alt+Page Down, Ctrl+Alt+Page Up | Next and previous piece of code, in a hover, a comment or the release notes. Cmd+Option on macOS |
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

## Read the changes of a comparison

**F7** and **Shift+F7** open the Accessible Diff Viewer in a comparison. It has the changes as a list of lines with the numbers of both texts. [Comparisons](comparisons.md#read-the-changes-line-by-line) describes its keys.

### Read a line with its inlay hints

Inlay hints are drawn between the letters of a line, but they are not part of its text. **Read Line with Inlay Hints** gives a screen reader the line of the cursor with the hints in it. Escape goes back to the text, and so does **Stop Inlay Hints Reading**. In a `when` clause, `isReadingLineWithInlayHints` is true in between.

### Use the commands above a line

**Show CodeLens Commands for Current Line** lists the links that an extension shows above the line of the cursor. Choose one to run it. Nothing happens if there are none.

## Hints for a screen reader

When you go to another part of the window, a screen reader says that there is help. It also says how to read a hover, a notification, an inline suggestion or a walkthrough as a text. Turn these hints off one by one:

| Setting after `accessibility.verbosity.` | The hint |
| --- | --- |
| `terminal`, `diffEditor`, `notebook`, `replEditor`, `comments`, `debug`, `sourceControl`, `find`, `keybindingsEditor`, `multiDiffEditorFileList`, `releaseNotes` | There is help for this part. `debug` is for the debug console and Run and Debug, `find` is also for Search and the filters of Problems and Output, and `multiDiffEditorFileList` is for the list of [changed files](comparisons.md#the-list-of-files) |
| `diffEditorActive` | The editor in front is a comparison |
| `hover`, `notification`, `inlineCompletions`, `walkthrough` | How to read it as a text |
| `emptyEditorHint` | What you can do in an empty editor |

`editor.screenReaderAnnounceInlineSuggestion` turns off that a screen reader says the inline suggestion itself.

While you type in the filter of Problems or Output, a screen reader says how many problems or lines are left. Find says which match you are at and how many there are.

## Dictate, and let a selection be read aloud

Both need [a speech extension](extension-services.md#speech). These settings are for it:

| Setting | Default | What it does |
| --- | --- | --- |
| `accessibility.voice.speechLanguage` | `auto` | The language for dictation and for reading aloud, such as `de-DE`. `auto` is the one of the window. An extension may not know all of them |
| `accessibility.voice.speechTimeout` | `0` | How many milliseconds after your last word dictation ends by itself. You see the text and can put it in or drop it. With `0` you end it with **Finish and Review Dictation** |
| `accessibility.voice.ignoreCodeBlocks` | `false` | **Read Selection Aloud** leaves out code between lines of three backticks |

## Read the results of code

REPLs and interactive windows have two settings:

| Setting | Default | What it does |
| --- | --- | --- |
| `accessibility.replEditor.readLastExecutionOutput` | `true` | A screen reader says the output when code has run |
| `accessibility.replEditor.autoFocusReplExecution` | `input` | Where the keyboard goes when code runs in a REPL that you see: `input` is the box, `lastExecution` is the cell that runs, and `none` stays. It only counts while the window serves a screen reader |
