# Debugging

- [Breakpoints](#breakpoints)
- [Variables, Watch and Call Stack](#variables-watch-and-call-stack)

Shortcuts are for Windows unless noted. The settings below are also in Settings and can differ for each language.

Install an extension with a debugger for your language first. The [README](../README.md) explains how to start a program with F5.

## Breakpoints

### Set a breakpoint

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

### Stop only when it matters

**Debug: Edit Breakpoint** opens an input for the breakpoint at the cursor. The list below the input switches between four kinds.

| Kind | What it does | Command |
| --- | --- | --- |
| Expression | Stop only if the expression is true | Add Conditional Breakpoint |
| Hit count | Stop only after so many visits. The debugger decides what you can write | Add or Edit Hit Count |
| Log message | Write a text to the Debug Console and do not stop. Put expressions in braces, as in `Count {count}` | Add Logpoint |
| Wait for breakpoint | Stop only after another breakpoint was hit | Add Triggered Breakpoint |

You can combine an expression, a hit count and a message. A breakpoint that waits for another one has none of them. If you turn off a breakpoint, the ones that wait for it are turned off too.

### Stop inside a line

Press **Shift+F9** to add a breakpoint at the character of the cursor instead of the whole line. An icon in the text shows it.

While a program runs or is paused, some debuggers can name the places on a line where they can stop. Faint icons show them on lines that already have a breakpoint. Click one to stop there too. Set `debug.showInlineBreakpointCandidates` to `false` to hide them.

### Work with all breakpoints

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

## Variables, Watch and Call Stack

They are part of Run and Debug and have values while the program is paused. What you opened stays open after a step.

| Key in Variables or Watch | Action |
| --- | --- |
| Right arrow | Open the value. Press it again for the first value inside |
| Left arrow | Close the value, or go to the one around it |
| Enter, or Space on macOS | Open or close the value |
| F2, or Enter on macOS | Change a variable, or edit a watch expression |
| Ctrl+C | Copy the value |
| Ctrl+Alt+C | Copy a watch expression |
| Delete, or ⌘⌫ on macOS | Remove a watch expression |

A double click also changes a value. Right-click it for **Copy as Expression**, which copies how to reach the value in the program, and for **Add to Watch**. If the debugger allows it, **Copy Value** has the whole value, even where the list shows a short form.

Some values run code when they are read. They show an eye. Click it to see the value.

| Setting | What it does |
| --- | --- |
| `debug.showVariableTypes` | `true` shows the type of each value |
| `debug.autoExpandLazyVariables` | `on` reads values with an eye at once and `off` never does. `auto` does so only if `editor.accessibilitySupport` is `on` |

### Use text from the editor

Select an expression while the program is paused and right-click it.

- **Evaluate in Debug Console** writes its value to the console. Without a selection it takes the whole line.
- **Add to Watch** adds it to Watch. Without a selection it takes the expression at the cursor if the language has one.

### Copy the call stack

Right-click a row in **Call Stack** and choose **Copy Call Stack** to copy all its lines as text.

### Go to a list

**Run and Debug: Focus on Variables View**, **Focus on Watch View**, **Focus on Call Stack View** and **Focus on Breakpoints View** open the list and move the keyboard to it. They have no shortcut at first.
