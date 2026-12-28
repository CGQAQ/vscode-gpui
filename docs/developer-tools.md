# Tools for extension authors

These commands explain what the editor does. They are in the Command Palette, and their names start with **Developer**. To try, debug and test an extension of your own, see [Develop an extension](extension-development.md).

## Find out why text has its color

**Developer: Inspect Editor Tokens and Scopes** opens a card at the cursor. It moves along with the cursor. Run the command again or press Escape to close it.

| Part | What it says |
| --- | --- |
| The first lines | The language, the kind of token, both colors, their contrast and the font style |
| Semantic token | The type and modifiers that an extension gave to this word |
| TextMate | The scopes, with the innermost first, and the rule of the theme that fits them |
| Tree-sitter | The nodes of the parser around the cursor and the name of the color |

Code GPUI colors most languages with Tree-sitter. The scopes are still there for them, so you can write rules for a theme. A language without any parser only says so.

## Watch a grammar at work

**Developer: Start TextMate Syntax Grammar Logging** opens a log to the side. Change a file of the language that you want to test. For each line, the log then has the patterns that were tried, and where each matched. Press **Stop** in the message when you are done. If you closed the message, run the command again to get it back. The log is a file in the temporary folder of your system. It stops at 15 MB.

## See what conditions can ask for

**Developer: Inspect Context Keys** waits for a click. A red area shows which part of the window is under the mouse. After the click, the log lists every name that a `when` condition can use there, with its value. That includes the names that extensions set. Press Escape to leave without a choice.

## Find out what a key does

**Developer: Toggle Keyboard Shortcuts Troubleshooting** writes a few lines to the log for each key: how many shortcuts have it, which one wins, under which condition, and whether it comes from you, an extension or Code GPUI. A red frame shows what had the keyboard. Run the command again to stop.

The arrow keys in a tree or a field belong to no shortcut. The log then says that nothing was found.

**Developer: Inspect Key Mappings** opens a text about your keyboard: the name of its layout, what each shortcut is on it, and what each key types alone, with Shift and with AltGr. **Developer: Inspect Key Mappings (JSON)** has the layout and the keys only. The list of keys is only there on Windows.

## Show keys in a recording

**Developer: Toggle Screencast Mode** shows the keys you press and the names of their commands in a strip over the window. A circle marks the mouse while a button is down.

| Setting | Default | What it does |
| --- | --- | --- |
| `screencastMode.keyboardOptions` | see below | What the strip shows |
| `screencastMode.keyboardOverlayTimeout` | `800` | How long it stays, from 500 to 5000 ms |
| `screencastMode.fontSize` | `56` | The size of the text, from 20 to 100 pixels |
| `screencastMode.verticalOffset` | `20` | The space below the strip, from 0 to 90 percent of the window |
| `screencastMode.mouseIndicatorColor` | `#FF0000` | The color of the circle |
| `screencastMode.mouseIndicatorSize` | `20` | Its size, from 20 to 100 pixels |

`screencastMode.keyboardOptions` has these names:

- `showKeys` shows every key.
- `showKeybindings` shows the keys of commands, also without `showKeys`.
- `showCommands` shows the names of commands.
- `showCommandGroups` puts the group in front, as in *View: Zoom In*. It is off unless you turn it on.
- `showSingleEditorCursorMoves` shows the arrow keys in an editor.

The strip covers the main window. Editors in a window of their own have none.

## Look at stored data

**Developer: Log Storage Database Contents** lists the files in which Code GPUI keeps something for your profile, and the names under which extensions keep values. The log has the size of each value but never the value itself, because it can be private.

**Developer: Log Working Copies** lists the open files. A dot marks those with changes. Below are the files whose changes are in the recovery file.

## See what an administrator fixes

**Developer: Policy Diagnostics** opens a page that lists the [settings that your organization manages](policies.md), their values and where these come from. It also names values that are ignored, and why. The page is the preview of a Markdown text, which opens in the tab beside it.

## Measure the start

**Developer: Startup Performance** opens a report: how long the window and the extension host took to start, and how long each extension took to load and to activate. Copy it from there. It is a document that you cannot change.

## See what extensions cost

**Developer: Show Running Extensions** lists the extensions that have started, the built-in ones too. Each row says why it started, how long that kept the extension host busy, and how many errors it did not catch. Double-click a row, or press Enter, for the page of the extension. The context menu copies its ID, reports an issue, disables it, and starts or saves a profile.

An error that an extension does not catch no longer ends the extension host. It counts for that extension.

### Record a profile

**Start Profile** records what the extension host does. The status bar shows for how long. Click there to stop, and this page opens. Each row then says how much time the extension took, and the line above the rows has the time of the host itself. **Save Profile…** writes a `.cpuprofile` file, which the developer tools of a browser can read. The file has the paths of the extensions on your computer.

### When the extension host does not respond

Most extensions share one process, and [some run apart](extensions.md#extensions-that-run-apart-from-the-others). When it stands still for three seconds, Code GPUI records what keeps it busy. Afterwards the extension that took most of the time is at the top of the list. If it took nearly all of five seconds or more, a message in the corner names it as well. **Open Profile** shows the record. While the host is busy, the page says so, and **Restart Extension Host** ends it.

**Developer: Measure Extension Host Latency** says how fast the host answers.

### Debug the extension host

**Developer: Debug Extension Host** makes the host wait for a debugger at an address on this computer. The page shows the address. Attach a Node.js debugger to it, for example the one of a browser. A debugger inside the same window can't do it, because it runs in the process that would stop.

## See which processes run

**Developer: Open Process Explorer**, also in the **Help** menu, shows what Code GPUI has started: the extension host, terminals, tools of extensions, and all that these started. Each row has the share of the CPU, the memory in use and the number of the process. It looks again every second while you can see it. Point at a row for the whole command.

On Windows the share is of the whole computer. On macOS and Linux it is of one core, as `ps` prints it.

Click an arrow, or press Left and Right, to close or open the part below a process. The context menu, Shift+F10 on the keyboard, has these commands:

| Command | Effect |
|---|---|
| **Kill Process…** | Stops the process after a question. Alt+E does the same. |
| **Force Kill Process…** | macOS and Linux only: gives the process no time to finish. On Windows, **Kill Process…** never does. |
| **Copy**, **Copy All** | Copies one row or the tree as text. |
| **Debug** | [Debugs](debugging-javascript.md) a Node.js process that listens for a debugger. |

Code GPUI stops only what it started itself, directly or not. If the process has ended meanwhile and another one has its number, nothing happens. To stop Code GPUI, close its window.

## Find the cause of a problem

**Help: Start Extension Bisect** finds the extension that causes a problem. It turns off all extensions first, then always a half of those that are left. A card in the corner asks if you can still reproduce the problem. In the end you can keep the extension disabled.

**Help: Troubleshoot Issue…** also looks at your settings. If the problem is gone without extensions, it goes on as a bisect. If it is still there, your own settings and keyboard shortcuts are off for the next question. The settings of the folder stay.

Only the extension host restarts for this, so your editors stay open. Nothing changes on disk until you choose to keep an extension disabled. If you close the window, everything is on again.

## Report a problem

**Help: Report Issue…** opens a form in a window of its own. Say if it is a bug, a performance issue or a feature request, and if it is about Code GPUI or about one of your extensions. Then write a title and a description. **Help: Report Performance Issue…** opens the same form for a slow Code GPUI. The context menu of a row in Running Extensions and the end of a bisect also lead there. So does `issue ` in [Quick Open](quick-open.md): choose Code GPUI or an extension, or open the page of an extension with the button in its row. Turn off `extensions.experimental.issueQuickAccess` if you don't want this list.

The form collects what helps to find the cause:

| Part | What it has | In which reports |
|---|---|---|
| System | Processor, memory, graphics card | Bugs and performance issues |
| Processes | Names, CPU and memory of the processes that Code GPUI has started, without their arguments | Performance issues |
| Files | How many files your folders have, and of which types | Performance issues |
| Extensions | Name and version of each active extension | Bugs and performance issues in Code GPUI |
| Log | The last 100 lines of the log. It is off until you tick it. | Bugs and performance issues |
| Extension info | What the extension itself adds | Reports about this extension |

Your home folder becomes `~` in the log and in what an extension adds. Names of files and projects stay, so read the text before you share it.

The whole text is below the form and changes while you type. Nothing leaves your computer until you click a button:

- **Copy Text** copies the text and does nothing else.
- **Open Page in Browser** opens the page for a new issue with your title and the text. You send it there, or not. If the text is too long for an address, or if the page is not on GitHub, Code GPUI asks whether to copy the text for you to paste.

An extension without a link to its problems or its code has no page. You can still copy the text.

You can close the form and come back later. It keeps what you wrote until you close the main window or choose **Start Over**.

### Add screenshots

On Windows and macOS, **Take Screenshot** adds a picture of the main window to the form. Go to what you want to show, leave the form open and press **Ctrl+Shift+S** (**Cmd+Shift+S** on macOS). While the form is open, this key takes a screenshot instead of saving a file under another name. **In 5 Seconds** gives you time to open a menu first. A report can have five screenshots.

The page on GitHub can't take pictures from Code GPUI. **Copy** a screenshot and paste it into the text on the page, or save it with **Save…** and drag the file there. Look at each one first: it shows everything that was in the window.

### Settings for reports

| Setting | What it does |
| --- | --- |
| `issueReporter.wizard.layout` | `detailed` is the form above. `simple` only asks for a description. It starts with a screenshot of the window as it was, makes the title from the first sentence if you leave it empty, and has one box to tick for all facts. The log is not among them. |
| `issueReporter.wizard.openLocation` | `window` opens a new report in a window of its own, and `editor` in a tab. A report that is open already stays where it is. |
| `issueReporter.additionalRepositories` | More repositories that can get a report about Code GPUI, for example `["my-team/editor-notes"]`. **Change…** in the form lists them. |
| `issueReporter.wizard.fullWorkspaceScan` | Set to `false` to stop at 20,000 files when Code GPUI counts your files for a report about performance |

Only your user settings count here. A folder can't choose where reports go. A report that you have begun keeps its layout until you choose **Start Over**.

### Reports from an extension

An extension can open the form with `workbench.action.openIssueReporter`. The argument is its ID, or an object with `extensionId`, `issueTitle`, `issueBody`, `issueType` (0 for a bug, 1 for a performance issue, 2 for a feature request) and `data`. The user still sees everything and decides. If they have begun a report already, Code GPUI asks before it replaces that one.
