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
