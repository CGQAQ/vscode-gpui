# Debugging

- [Breakpoints](#breakpoints)
- [Variables, Watch and Call Stack](#variables-watch-and-call-stack)
- [See the instructions and the memory](#see-the-instructions-and-the-memory)
- [Start, restart and leave a program](#start-restart-and-leave-a-program)
- [Debug Console](#debug-console)
- [Open the page of a server](#open-the-page-of-a-server)

Shortcuts are for Windows unless noted. The settings below are also in Settings and can differ for each language.

[JavaScript and TypeScript](debugging-javascript.md) work at once, also [in pages](debugging-pages.md) in Chrome, Edge and browser tabs. For another language, install an extension with a debugger first.

## Breakpoints

### Set a breakpoint

Click to the left of a line number, or press **F9** for the line of the cursor. The same again removes the breakpoint. When the mouse is beside a line or over its number, a faint icon shows where the breakpoint would be.

Rest the mouse on the icon of a breakpoint to see its condition, its message, or why the debugger can't stop there. If a file is open in more than one editor, each of them shows its breakpoints, and a click beside a line works in all of them.

| Click beside a line | Without a breakpoint | With a breakpoint |
| --- | --- | --- |
| Left button | Add a breakpoint | Remove it, or turn it on again |
| Alt and left button | Add a condition | Edit it |
| Shift and left button | Add a breakpoint | Turn it off or on |
| Middle button | Add a log point | The same as the left button |
| Right button | Show a menu | Show a menu |

`debug.gutterMiddleClickAction` chooses what the middle button adds: `logpoint`, `conditionalBreakpoint`, `triggeredBreakpoint` or `none`.

A breakpoint with a condition or a message asks before it goes, so that you can turn it off instead.

A breakpoint stays with its line while you edit the file, and it is there again when you open the folder the next time.

Cells of notebooks can have breakpoints too, see [Breakpoints in cells](notebooks.md#breakpoints-in-cells).

While a program runs, the breakpoint is on the line where the debugger can stop. If you change the file, the breakpoint is shown as unverified, because the program still has the old text. Save the file and restart the program to use it again.

Breakpoints need a language that has a debugger. Set `debug.allowBreakpointsEverywhere` to `true` to set them in any other file too. Settings files and logs never have breakpoints.

### Stop only when it matters

**Debug: Edit Breakpoint** opens a small editor below the line for the breakpoint at the cursor. The list beside its input switches between four kinds. Each kind keeps what you typed.

| Kind | What it does | Command |
| --- | --- | --- |
| Expression | Stop only if the expression is true | Add Conditional Breakpoint |
| Hit count | Stop only after so many visits. The debugger decides what you can write | Add or Edit Hit Count |
| Log message | Write a text to the Debug Console and do not stop. Put expressions in braces, as in `Count {count}` | Add Logpoint |
| Wait for breakpoint | Stop only after another breakpoint was hit | Add Triggered Breakpoint |

Press Enter to keep the breakpoint, or Escape to leave it as it was. Shift+Enter starts a new line. For **Wait for breakpoint**, choose the other breakpoint in the second list and click **OK**.

You can combine an expression, a hit count and a message. A breakpoint that waits for another one has none of them. If you turn off a breakpoint, the ones that wait for it are turned off too.

### Stop inside a line

Press **Shift+F9** to add a breakpoint at the character of the cursor instead of the whole line. An icon in the text shows it.

While a program runs or is paused, some debuggers can name the places on a line where they can stop. Faint icons show them on lines that already have a breakpoint. Click one to stop there too. Set `debug.showInlineBreakpointCandidates` to `false` to hide them.

### Stop at an exception

**Breakpoints** also lists the exceptions that your debugger can stop at. Turn on the ones that you want. Some take a condition: right-click the row and choose **Edit Condition…**. After the program the rows stay, so that you can choose before the next start. **Debug: Toggle Exception Breakpoints** shows all of them to pick from.

When the program stops at an exception, a box below its line has the message and the stack trace. Click a file or a page in it to open it. The button **Copy** takes all of the text. Press Escape to close the box. It comes back when you select the first frame in **Call Stack** again.

### Stop in a function

Choose **Run → New Breakpoint → Function Breakpoint…** or run **Debug: Add Function Breakpoint…** and type the name of the function. In **Breakpoints**, double-click the name to change it, and use **…** for a condition or a hit count.

### Stop in generated code

A debugger can show source that is in no file. Press F9 in such a tab to set a breakpoint there. It lasts until the program ends.

### Stop when a value changes

Some debuggers can stop when the program reads or changes a value. While the program is paused, right-click a value in **Variables** or **Watch** and choose **Break on Value Read**, **Break on Value Change** or **Break on Value Access**. The menu has only what your debugger can do for this value.

If your debugger can watch any part of the memory, **Breakpoints** has the button **Add Data Breakpoint at Address**. Type the start and the end, such as `0x1234 - 0x1300`, or the start and the number of bytes, such as `0x1234 + 0xff`. Then choose what stops the program. **Edit Address…** in the menu of the row moves the breakpoint to another place.

### Choose how the debugger stops

Some debuggers can stop in more than one way, such as in hardware. Then **Edit Mode…** in the menu of a breakpoint or an exception lets you choose, and so does a list in the small editor for a breakpoint. The list shows the name of the mode.

### Work with all breakpoints

**Breakpoints** in Run and Debug lists them in the order of their files. Click a row to show its line. Double-click it to go on in the editor.

| Key in the list | Action |
| --- | --- |
| Space | Turn the breakpoint off or on |
| Delete, or ⌘⌫ on macOS | Remove it |
| Enter | Go to its line |
| Ctrl+Enter or Alt+Enter, ⌘Enter on macOS | Open its line to the side |

**Toggle Breakpoints View Presentation** above the list shows a row for each file, with the text of the lines below it. Close and open a file with Left and Right. Its box turns all its breakpoints on or off. You can also set `debug.breakpointsView.presentation` to `tree`.

Right-click a row for its condition and for commands that change every breakpoint. **Toggle Activate Breakpoints** above the list lets the program run past all of them without changing any. Adding a breakpoint activates them again, and so does turning one on.

These commands have no shortcut at first:

- **Debug: Go to Next Breakpoint** and **Debug: Go to Previous Breakpoint** visit the ones that are on, in all files.
- **Debug: Enable All Breakpoints**, **Disable All Breakpoints** and **Remove All Breakpoints** also change breakpoints for functions and data.
- **Debug: Reapply All Breakpoints** sends them to the debugger once more.

Set `debug.showBreakpointsInOverviewRuler` to `true` to mark their lines beside the scroll bar.

## Variables, Watch and Call Stack

They are part of Run and Debug and have values while the program is paused. What you opened stays open after a step. The variables of a notebook have [a view of their own](notebooks.md#variables) there.

| Key in Variables or Watch | Action |
| --- | --- |
| Right arrow | Open the value. Press it again for the first value inside |
| Left arrow | Close the value, or go to the one around it |
| Enter, or Space on macOS | Open or close the value |
| F2, or Enter on macOS | Change a variable, or edit a watch expression |
| Ctrl+C | Copy the value |
| Ctrl+Alt+C | Copy a watch expression |
| Delete, or ⌘⌫ on macOS | Remove a watch expression |

Press F3 in one of these lists, in **Breakpoints** or in **Loaded Scripts** to [find a row](lists.md#find-a-name-in-a-tree), or type the start of its text.

A double click also changes a value. Right-click it for **Copy as Expression**, which copies how to reach the value in the program, and for **Add to Watch**. If the debugger allows it, **Copy Value** has the whole value, even where the list shows a short form.

Drag an expression in Watch up or down to change the order.

A list with more than 100 values shows them in parts, such as `[0..99]`, if your debugger knows how long the list is. Open the part that you want to see. If a debugger sends more than 10,000 values at once, the last row says how many are left out.

After a step, values that are not the same as before have a colored background. It is bright for a moment and stays until the next step.

Hold Ctrl, or ⌘ on macOS, and click a value to open what it names: a page, a file with its line, or the code of a function if your debugger knows where it is. The Debug Console has the same links.

Names that the program doesn't have itself, such as `[[Prototype]]`, are paler than the others.

Some values run code when they are read. They show an eye. Click it to see the value.

| Setting | What it does |
| --- | --- |
| `debug.showVariableTypes` | `true` shows the type of each value |
| `debug.autoExpandLazyVariables` | `on` reads values with an eye at once and `off` never does. `auto` does so only if `editor.accessibilitySupport` is `on` |

### See values in the code

The values of variables are at the ends of the lines of the selected frame. `debug.inlineValues` chooses this: `auto` asks the language extension, `on` also looks for the names by itself, and `off` hides the values.

Rest the mouse on a variable to see its value, or press Ctrl+K Ctrl+I at the cursor. This works in the file of the selected frame.

An object shows a list of what is inside of it. Open the values there as in **Variables**, or right-click one for **Copy Value** and **Add to Watch**. Press Ctrl+K Ctrl+I once more to move the keyboard to the list, and Esc to close it.

Hold Alt, or Option on macOS, to see what the language says about the name instead, such as its type.

### Move through the program

| Command | What it does |
| --- | --- |
| **Run to Cursor** | Goes on until the line of the cursor |
| **Jump to Cursor** | Goes to that line without running what is between |
| **Debug: Step Into Target…** | Chooses which call of the line to enter |
| **Debug: Step Back**, **Debug: Reverse Continue** | Go backwards, for debuggers that record a program |
| **Restart Frame** on a row of the call stack | Runs this function again |
| **Debug: Navigate …** | Goes up, down, to the top or to the bottom of the call stack |
| **Load More Stack Frames…** | Gets the next rows of a long call stack |
| **Debug: Focus Next Paused Thread** | Goes to another thread |

Except for the first and the last three, the debugger has to support them.

### Use text from the editor

Select an expression while the program is paused and right-click it.

- **Evaluate in Debug Console** writes its value to the console. Without a selection it takes the whole line.
- **Add to Watch** adds it to Watch. Without a selection it takes the expression at the cursor if the language has one.

### Threads in the call stack

If a program has more than one thread, **Call Stack** shows them all, with the frames below the selected one. Left and Right hide and show the frames, and so does the arrow of the thread. **Collapse All** in the title hides them until the program stops again.

Hold the mouse over a thread for buttons that pause it, let it continue or take a step. Right-click it for the same commands. If the debugger can let one thread go on while the others wait, the menu also has **Continue This Thread**.

### Files in the call stack

Each frame has its file, line and column beside it. If two files have the same name, their folders tell them apart. Hold the mouse over a file to see its whole path.

A debugger can say that some frames do not matter, such as those of a library. Several of them next to each other are one row, such as **Show 5 More**. Click it to see them.

### Copy the call stack

Right-click a row in **Call Stack** and choose **Copy Call Stack** to copy all its lines as text.

### Loaded scripts

Some debuggers can tell which scripts a program has loaded. Then Run and Debug has the section **Loaded Scripts** while the program runs. Click its title to open it. The scripts are in folders, and parts of the runtime come last. With several programs each one has its own row.

Click a script to look at it, or press Space. Double-click it or press Enter to go on in the editor. Left and Right close and open a folder. The magnifying glass in the title finds a script by its name.

### Go to a list

**Run and Debug: Focus on Variables View**, **Focus on Watch View**, **Focus on Call Stack View**, **Focus on Loaded Scripts View** and **Focus on Breakpoints View** open the list and move the keyboard to it. They have no shortcut at first.

## See the instructions and the memory

These need a debugger that offers them, as most debuggers for C, C++ and Rust do.

### Disassembly

While the program is paused, run **Open Disassembly View**. You also find it in the menu of a row in **Call Stack** and in the menu of the text. The view shows the instructions of the program around the frame that you chose, with the lines of code above their instructions. Double-click a line of code to open it in an editor.

- While you look at the view, the commands for steps go from one instruction to the next.
- Click beside an instruction to set a breakpoint, or press F9 for the selected one. **Breakpoints** lists it with its address. These breakpoints are gone when you close the window.
- Right-click an instruction for **Copy Address**.
- **Toggle Source Code in Disassembly View** leaves out the lines of code. You can also set `debug.disassemblyView.showSourceCode` to `false`.

When such a breakpoint stops the program, the view opens by itself.

### Bytes of a value

Point at a value in **Variables** or **Watch** and click **View Binary Data**. A tab shows the bytes from its address on, as numbers and as text. Scroll for more. Below them are the numbers that the selected bytes stand for, with the lowest byte first.

| Key in the bytes | Action |
| --- | --- |
| Arrow keys, Home, End, Page Up, Page Down | Go to another byte. With Shift they select more than one |
| Two hexadecimal digits | Change the byte, if the debugger can write memory |
| A letter, after a click in the text on the right | Change the byte to this letter |
| Escape | Forget the first digit |
| Ctrl+C, or ⌘C on macOS | Copy the selected bytes |

**Go to Address…** shows another part of the memory. The bytes are read again when the program stops and when a value changes.

Drag the header of a list to put it in [another place](window.md#move-views-to-another-place), for example Watch in the panel.

## Start, restart and leave a program

### Keys

| Key | Action |
| --- | --- |
| F5 | Start a program, or go on when it is paused |
| Ctrl+F5 | Run without debugging. Breakpoints stay but don't stop anything |
| F6 | Pause |
| F10, F11, Shift+F11 | Step over, into and out of a function |
| Shift+F5 | Stop |
| Ctrl+Shift+F5 | [Start again](#restart) |

A configuration can name a task in `preLaunchTask` and in `postDebugTask`. The first one runs before the program starts, and the second one after the program has ended. [Tasks](tasks.md#wait-for-a-background-build) such as `tsc --watch` can say when the program should start, and go on after it.

### Choose what starts

The title of Run and Debug shows a configuration: the one that you started last, or else the first one. Press F5 or click the green arrow to start it. Click its name to choose another one. While a program runs, the arrow starts one more program beside it.

If the folder has no configurations and exactly one debugger knows the language of the open file, F5 starts the file. Otherwise it asks what to start.

**Debug: Select and Start Debugging…** lists everything that can start: first the last configuration, then the others, then the debuggers that can find something to start by themselves, and last a row for a new configuration. You can also type `debug ` in Quick Open.

The title is hidden while the debug toolbar is docked in the view and a program runs. Set `debug.hideLauncherWhileDebugging` to `true` to hide it whenever a program runs.

### Write a configuration

Without a configuration, Run and Debug has the view **Run** at the top. Its button lists what your debuggers suggest and starts what you choose. Its links open a file or create a `launch.json` file. Extensions can add buttons of their own there. The view goes away as soon as there is a configuration.

An extension can say when its debugger is of use. If it is of none now, these lists leave it out, and a configuration for it doesn't start but says so. Some debuggers only hide from the list for a new configuration. Those start as usual.

**Debug: Open 'launch.json'** opens the file with your configurations at the one that ran last. If the folder has none, it writes one with the suggestions of a debugger. The gear in the title of Run and Debug does the same.

**Debug: Add Configuration…** makes room for a new configuration at the top of the list in this file, and shows suggestions there.

A configuration or a compound can have `presentation`. It changes the lists, not the program.

| Property | What it does |
| --- | --- |
| `hidden` | `true` leaves it out. Compounds can still start it |
| `group` | Puts it beside the ones with the same group. Groups have the order of the alphabet, and come before configurations without a group |
| `order` | A number for the place in its group. Smaller ones come first |

**Debug: Install Additional Debuggers…** looks for extensions with a debugger.

### When a program doesn't start

A dialog says why, for example that a variable of the configuration has no value or what the debugger complains about. Its buttons help further:

- **Open 'launch.json'** shows the configuration.
- **Install … Extension** looks for a debugger if you have none for this kind of program.
- **More Info** opens a help page. A debugger can give this button another name.

Some debuggers write more into the Debug Console. It opens if they did. A debugger can also ask to look at `launch.json` instead of starting, and then the file opens.

### Start with a shortcut

A shortcut can start a program with other values than `launch.json` has. `config` changes the configuration that Run and Debug shows, or stands alone if there is none:

```json
{
  "key": "ctrl+alt+d",
  "command": "workbench.action.debug.start",
  "args": { "config": { "args": ["--verbose"] }, "noDebug": true }
}
```

With `noDebug` the program runs without the debugger.

### Run a program in a terminal

Many debuggers can run your program in a terminal, for example with `"console": "integratedTerminal"` in its configuration. The line for the program goes into a shell, where you see its arguments and variables.

The shell stays when the program ends or when you stop it, and the next start uses it again. If it is still busy, another shell opens. Set `debug.terminal.clearBeforeReusing` to `true` to clear the shell before each start.

It is the shell that new terminals have. If you have [another one for tasks](tasks.md#choose-the-shell-for-tasks), your programs run in that one.

With `"console": "externalTerminal"`, the terminal of your system opens in a window of its own. On Windows and Linux the window stays open when the program ends, until you press a key. On macOS, the settings of the terminal decide that. **Stop** ends what the debugger knows about, but does not close this window.

To use another terminal, set `terminal.external.windowsExec`, `terminal.external.osxExec` or `terminal.external.linuxExec` in your own settings:

| System | What you can name |
| --- | --- |
| Windows | `wt.exe` for Windows Terminal. With others, your program runs in the command prompt |
| macOS | `Terminal.app`, `iTerm.app`, `Ghostty.app`, or another app that opens `.command` files |
| Linux | `gnome-terminal`, `konsole`, `xfce4-terminal`, `ghostty`, `xterm`, or another program that takes a command after `-e` |

### Programs that start other programs

Some debuggers have a session for each part of a program. The debug toolbar only shows the session that the others belong to, and its **Stop** ends all of them. Set `debug.showSubSessionsInToolBar` to `true` to choose every session there, and to stop one alone. The list in Run and Debug always has every session.

### Long work

Some debuggers read symbols or load modules before a program runs. A line at the top of Run and Debug moves meanwhile. If it takes longer than a moment, a message says what the debugger does and how far it is. If your debugger can stop this work, the message has **Cancel**.

### Stop

Press Shift+F5 or click the square in the toolbar. If your debugger can do that, it asks the program to end, so the program can save its work or close its connections first. It goes on in the toolbar until it is done. Press Shift+F5 once more to end it at once.

### Several programs

While one program runs, click **+** in the toolbar or run **Debug: Select and Start Debugging…** to start another one. A compound starts several together. If the same configuration runs already, a question comes first. Set `suppressMultipleSessionWarning` in the configuration to skip it.

Choose the program in the list of the toolbar or with **Debug: Select Debug Session…**. Variables, the call stack and the console then belong to it. **Shift+F5** stops this one, and with `stopAll` in a compound all of its programs. A program that ends by itself leaves the others alone. **Debug: Stop Launch Group** ends what started together, and **Debug: Stop All Sessions** ends everything.

### Restart

Press Ctrl+Shift+F5 or click the round arrow in the toolbar. The program ends, with a moment to clean up, and starts again with its tasks. If you changed its configuration in `launch.json`, the new one runs. The Debug Console is empty again and keeps what you were typing. Other programs of the same compound go on.

Two more tasks of a configuration run only then: `preRestartTask` before the other ones, and `postRestartTask` after `preLaunchTask`.

A debugger can also start again by itself, for example when a tool such as `nodemon` has started your program anew. No task runs for that.

### Leave a program running

For a configuration with `"request": "attach"`, the toolbar has **Disconnect** in place of **Stop**. The program goes on without the debugger.

Some debuggers can also leave a program that they started, or end one that they are attached to. Then a small arrow beside the button opens a menu with the other way. **Disconnect and Suspend** leaves the program paused. The Command Palette has the same commands. With several sessions, hold the mouse over one in Run and Debug for its buttons, or right-click it.

### End one thread

Select a thread in **Call Stack** and run **Debug: Terminate Thread**, or right-click it. Only debuggers that can end single threads offer this.

### The debug toolbar

The toolbar floats above the editor. Drag it by its grip, and double-click the grip to bring it back.

| Setting | What it does |
| --- | --- |
| `debug.toolBarLocation` | `floating`, `docked` in Run and Debug, `commandCenter` in the title bar, or `hidden` |
| `debug.openDebug` | When Run and Debug opens by itself: at a breakpoint, at the first program, at every program or never |
| `debug.showInStatusBar` | When the status bar has a button for the configuration |
| `debug.enableStatusBarColor` | `false` keeps the color of the status bar while a program runs |

### What happens around a program

| Setting | What it does |
| --- | --- |
| `debug.saveBeforeStart` | Saves changed editors before a program starts, and an untitled one if it is active. `nonUntitledEditorsInActiveGroup` leaves out the untitled one. `none` saves nothing. It can differ for each language |
| `debug.onTaskErrors` | What to do when the task before a program fails. `prompt` asks. `debugAnyway` starts the program, `showErrors` opens Problems and `abort` does nothing |
| `debug.hideSlowPreLaunchWarning` | `true` hides the notice in the status bar for a task that takes longer than ten seconds |
| `debug.focusEditorOnBreak` | `false` leaves the keyboard where it is when the program stops |
| `debug.focusWindowOnBreak` | `false` leaves the window behind other ones when the program stops |
| `debug.openExplorerOnEnd` | `true` shows the Explorer after the last program ends, if the side bar is visible |
| `debug.closeReadonlyTabsOnEnd` | `true` closes tabs with source from the debugger when their program ends |
| `debug.confirmOnExit` | `always` asks before a window with running programs closes |

A failed task is one that ends with an exit code other than 0. For a background task, errors in its first build count. Click the button beside the notice of a slow task to start the program without waiting, to open `tasks.json` or to stop.

## Debug Console

The console shows what a program prints and the values of what you type. It follows new lines while you are at the end. Scroll up to read, and it stays where you are.

A line that a program repeats is there once, with a number beside it. Some programs print groups of lines. Click a group to open or close it, or press Enter on it.

Lines keep the colors and styles that the program gives them. If the debugger knows which line of your code wrote something, its file and number are at the right. Click them to go there. Hold Ctrl, or ⌘ on macOS, and click an address or the name of a file in the text to open it.

A value with parts has an arrow. Click it, or press Right, to see what is inside.

### Type an expression

Press Enter to evaluate and Shift+Enter for another line. With Up and Down you get back what you typed before.

Many debuggers offer suggestions while you type. Expressions that you typed before come after them, with a clock. Press Tab to take a suggestion.

### Choose and copy lines

Click a line, and Shift-click another one or drag to choose several. With the keyboard, use the arrow keys, and hold Shift for more lines. Ctrl+A chooses all of them.

Press Ctrl+C or right-click and choose **Copy**. For a single value, the debugger can copy more than the console shows. **Copy All** takes every line that you can see. **Paste** adds the text of the clipboard to what you are typing.

### Leave lines out

Press Ctrl+F in the console and type in **Filter**. Only lines with that text stay. What you typed yourself and its values always stay.

| Filter | Shows |
| --- | --- |
| `error` | Lines with this text, in small or capital letters |
| `gun` | Also lines with a name such as `getUserName`, by its first letters |
| `error, warning` | Lines with one of them |
| `!debug` | Lines without this text |
| `GET*404` | Lines with both texts in this order |
| `\!` | Lines with an exclamation mark |

Press Escape to see all lines again.

### Find text

Press Ctrl+Alt+F in the console. Enter goes to the next line with the text and Shift+Enter to the previous one. It does not look into closed groups. Escape closes the field.

### Consoles of several programs

Each program has its own console. Choose it by its name in the header of the panel or with **Debug: Select Debug Console**. In the input, Ctrl+Page Up and Ctrl+Page Down go to the others, on macOS ⇧⌘[ and ⇧⌘]. The last 16 consoles of ended programs stay until you close the window. **Clear Console** removes one of them.

### Settings of the console

| Setting | What it does |
| --- | --- |
| `debug.internalConsoleOptions` | When the console opens by itself. A configuration can have its own `internalConsoleOptions` |
| `debug.console.closeOnEnd` | `true` hides the panel after the last program |
| `debug.console.wordWrap` | `false` keeps long lines in one row. Scroll sideways to read them |
| `debug.console.collapseIdenticalLines` | `false` shows each line, also when it repeats |
| `debug.console.historySuggestions` | `false` suggests only what the debugger offers |
| `debug.console.acceptSuggestionOnEnter` | `on` takes a suggestion with Enter. Press Enter again to evaluate |
| `debug.console.maximumLines` | How many lines the console keeps, `10000` at first. The oldest ones go first |

The font has [settings of its own](fonts.md).

## Open the page of a server

A server often writes its address when it is ready, such as `listening on port 3000`. Add `serverReadyAction` to a configuration in `launch.json` to act on that line:

```json
"serverReadyAction": {
  "pattern": "listening on port ([0-9]+)",
  "uriFormat": "http://localhost:%s",
  "action": "openExternally"
}
```

The part in parentheses replaces `%s`. You are asked before a page opens without the debugger.

| `action` | What happens |
| --- | --- |
| `openExternally` | The page opens in your browser |
| `openIntegratedBrowser` | The page opens in a [browser tab](browser.md) of the editor |
| `debugWithChrome`, `debugWithEdge` | The page opens in that browser [with the debugger](debugging-pages.md). `webRoot` can name its folder |
| `startDebugging` | The configuration with the name in `name` starts |

With `"killOnServerStop": true`, the last two end together with the server.
