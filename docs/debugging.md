# Breakpoints

Shortcuts are for Windows unless noted. The settings below are also in Settings and can differ for each language.

Install an extension with a debugger for your language first. The [README](../README.md) explains how to start a program with F5.

## Set a breakpoint

Click to the left of a line number, or press **F9** for the line of the cursor. The same again removes the breakpoint.

| Click beside a line | Without a breakpoint | With a breakpoint |
| --- | --- | --- |
| Left button | Add a breakpoint | Remove it, or turn it on again |
| Alt and left button | Add a condition | Edit it |
| Shift and left button | Add a breakpoint | Turn it off or on |
| Middle button | Add a log point | The same as the left button |
| Right button | Show a menu | Show a menu |

`debug.gutterMiddleClickAction` chooses what the middle button adds: `logpoint`, `conditionalBreakpoint`, `triggeredBreakpoint` or `none`.

A breakpoint with a condition or a message asks before it goes, so that you can turn it off instead.

Breakpoints need a language that has a debugger. Set `debug.allowBreakpointsEverywhere` to `true` to set them in any other file too. Settings files and logs never have breakpoints.

## Stop only when it matters

**Debug: Edit Breakpoint** opens an input for the breakpoint at the cursor. The list below the input switches between four kinds.

| Kind | What it does | Command |
| --- | --- | --- |
| Expression | Stop only if the expression is true | Add Conditional Breakpoint |
| Hit count | Stop only after so many visits. The debugger decides what you can write | Add or Edit Hit Count |
| Log message | Write a text to the Debug Console and do not stop. Put expressions in braces, as in `Count {count}` | Add Logpoint |
| Wait for breakpoint | Stop only after another breakpoint was hit | Add Triggered Breakpoint |

You can combine an expression, a hit count and a message. A breakpoint that waits for another one has none of them. If you turn off a breakpoint, the ones that wait for it are turned off too.

## Stop inside a line

Press **Shift+F9** to add a breakpoint at the character of the cursor instead of the whole line. An icon in the text shows it.

While a program runs or is paused, some debuggers can name the places on a line where they can stop. Faint icons show them on lines that already have a breakpoint. Click one to stop there too. Set `debug.showInlineBreakpointCandidates` to `false` to hide them.

## Work with all breakpoints

**Breakpoints** in Run and Debug lists them in the order of their files. Click a row to show its line. Double-click it to go on in the editor.

| Key in the list | Action |
| --- | --- |
| Space | Turn the breakpoint off or on |
| Delete, or ⌘⌫ on macOS | Remove it |
| Enter | Go to its line |
| Ctrl+Enter or Alt+Enter, ⌘Enter on macOS | Open its line to the side |

Right-click a row for its condition and for commands that change every breakpoint. **Toggle Activate Breakpoints** above the list lets the program run past all of them without changing any. Adding a breakpoint activates them again, and so does turning one on.

These commands have no shortcut at first:

- **Debug: Go to Next Breakpoint** and **Debug: Go to Previous Breakpoint** visit the ones that are on, in all files.
- **Debug: Enable All Breakpoints**, **Disable All Breakpoints** and **Remove All Breakpoints** also change breakpoints for functions and data.
- **Debug: Reapply All Breakpoints** sends them to the debugger once more.

Set `debug.showBreakpointsInOverviewRuler` to `true` to mark their lines beside the scroll bar.
