# Use the terminal

These commands are in the Command Palette under **Terminal**. The keys work while a terminal has the keyboard. You can change or remove each key in the keyboard shortcuts editor. A key that you remove goes to the shell.

## Move through the output

| Command | Windows | Linux | macOS |
| --- | --- | --- | --- |
| Scroll Up (Line), Scroll Down (Line) | Ctrl+Alt+PageUp, Ctrl+Alt+PageDown | | ⌥⌘PageUp, ⌥⌘PageDown |
| Scroll Up (Page), Scroll Down (Page) | Shift+PageUp, Shift+PageDown | the same | PageUp, PageDown |
| Scroll to Top, Scroll to Bottom | Ctrl+Home, Ctrl+End | Shift+Home, Shift+End | ⌘Home, ⌘End |
| Scroll to Previous Command, Scroll to Next Command | Ctrl+Up, Ctrl+Down | the same | ⌘↑, ⌘↓ |

What you look at stays in place while new output arrives. A program that uses the whole screen, such as an editor, gets the scroll keys itself.

A bar marks the command you went to. Shells with [shell integration](#shells-that-tell-about-their-commands) tell where their commands are. In all others, the lines where you pressed Enter count.

## Select, copy and paste

| Command | Windows | Linux | macOS |
| --- | --- | --- | --- |
| Copy Selection | Ctrl+Shift+C | the same | ⌘C |
| Copy and Clear Selection | Ctrl+C | | |
| Paste into Active Terminal | Ctrl+V, Ctrl+Shift+V | Ctrl+Shift+V | ⌘V |
| Paste Selection into Active Terminal | | Shift+Insert | |
| Select All | | | ⌘A |
| Clear Selection | Escape | the same | the same |
| Select to Previous Command, Select to Next Command | Ctrl+Shift+Up, Ctrl+Shift+Down | the same | ⇧⌘↑, ⇧⌘↓ |
| Search Workspace | Ctrl+Shift+F | the same | ⇧⌘F |
| Clear | | | ⌘K |

On Windows, Ctrl+C copies only while something is selected. Otherwise it interrupts the program. In PowerShell, Ctrl+V goes to the shell, which then pastes by itself.

A selection stays with its text while you scroll. Copied lines have no spaces at their end, and a line that went on in the next row is one line again. **Select to Previous Line** and **Select to Next Line** have no keys.

**Clear** removes everything but the prompt. On Windows, the prompt stays in its row.

### Use the mouse

Double-click a word or triple-click a line to select it. Keep the button down to add more words or lines, also those above and below the terminal. Shift and a click selects up to there. Drag with Alt to select a rectangle.

Alt and a click moves the cursor of the shell. It works by sending arrow keys, so some shells and programs ignore it.

A right click copies the selection on Windows, or pastes if there is none. On Linux it opens a menu, and on macOS it selects the word first. With Shift it always opens the menu. A middle click pastes the selection on Linux.

| Setting | Default | What it does |
| --- | --- | --- |
| `terminal.integrated.copyOnSelection` | `false` | Copies text as soon as you select it |
| `terminal.integrated.rightClickBehavior` | `copyPaste` on Windows, `selectWord` on macOS, `default` on Linux | Also `paste` and `nothing`. `default` opens the menu |
| `terminal.integrated.middleClickBehavior` | `default` | `paste` pastes from the clipboard |
| `terminal.integrated.altClickMovesCursor` | `true` | Works while `editor.multiCursorModifier` is `alt` |
| `terminal.integrated.wordSeparators` | brackets, quotes, comma, bar, space | The characters around a word |
| `terminal.integrated.macOptionClickForcesSelection` | `false` | Dragging with Option selects lines, not a rectangle |

### Paste several lines

A shell runs each line that it gets. Before you paste several, Code GPUI shows how many there are and the first three. You can paste them as they are, join them to one line, or cancel. If the clipboard has one line and a line break, only the line is pasted, and you press Enter yourself.

Many shells mark pasted text and wait for Enter (bracketed paste). There is no question for them. Set `terminal.integrated.enableMultiLinePasteWarning` to `always` or `never` to change this. If a program shows `[200~` around pasted text, turn on `terminal.integrated.ignoreBracketedPasteMode`.

## Keys for the shell and keys for the window

A shell uses many keys that also mean something to the window, such as Ctrl+B, Ctrl+W and Ctrl+R. In a terminal they go to the shell. Some commands keep their keys: those on this page, the Command Palette, Quick Open, the panel, moving between editors and parts of the window, tasks, the debugger and zoom. Keys that a shell can't know, such as Ctrl+Shift+E, always reach the window.

`terminal.integrated.commandsToSkipShell` changes the list. A minus takes a command off it:

```json
"terminal.integrated.commandsToSkipShell": [
  "workbench.action.toggleSidebarVisibility",
  "-workbench.action.quickOpen"
]
```

| Setting | Default | What it does |
| --- | --- | --- |
| `terminal.integrated.sendKeybindingsToShell` | `false` | The shell gets every key it knows, whatever the list says |
| `terminal.integrated.allowChords` | `true` | Shortcuts of two keys can begin in a terminal. Turn it off to give the shell Ctrl+K |
| `terminal.integrated.allowMnemonics` | `false` | Alt and a letter opens a menu instead of going to the shell |
| `terminal.integrated.macOptionIsMeta` | `false` | Option works as Alt instead of typing other characters |

## Edit the command line

Ctrl+Backspace and Ctrl+Delete remove a word, and Alt with an arrow key moves by word in many shells. On macOS these are ⌥⌫, ⌥⌦ and ⌥←, ⌥→. There, ⌘⌫ removes everything before the cursor, and ⌘← and ⌘→ go to both ends of the line. In a split terminal on Windows and Linux, Alt with an arrow key goes to the next pane instead.

**Send Sequence** sends any text to the shell. Write `\n`, `\r`, or `\x1b` for a character by its number. For a key of your own, add the text to `keybindings.json`:

```json
{
  "key": "ctrl+shift+t",
  "command": "workbench.action.terminal.sendSequence",
  "args": { "text": "npm test -- ${relativeFile}\u000d" },
  "when": "terminalFocus"
}
```

Variables such as `${file}`, `${workspaceFolder}`, `${selectedText}` and `${env:NAME}` work here.

## Change how it looks

The cursor is a block. `terminal.integrated.cursorStyle` makes it a line or an underline, `cursorWidth` sets the width of the line, and with `cursorBlinking` it blinks. While you type somewhere else, the cursor is an outline, or what `cursorStyleInactive` says. Programs such as editors can choose another shape as long as they run.

Colors that are hard to read on their background become lighter or darker. With `terminal.integrated.minimumContrastRatio` at `1` they stay as the program or the theme wants them. Lines, blocks and the arrows of prompts always keep their colors.

`terminal.integrated.letterSpacing` adds pixels between letters, and takes some away below 0. The font, its size and the height of rows are in the [guide to fonts](fonts.md).

A terminal keeps 1,000 lines above its screen. Change that with `terminal.integrated.scrollback`, to a number from 2 to 100,000. It takes effect in open terminals as well.

With `terminal.integrated.enableVisualBell` a bell appears beside the name of a terminal when a program rings it. It stays for `bellDuration` milliseconds. Code GPUI makes no sound.

## Choose where terminals start

A new terminal starts in the workspace folder. With several folders you choose one, and that of the active file comes first. `terminal.integrated.cwd` names another place, such as `packages/web` or `${fileDirname}`. Text without a drive or a slash at its start is a path inside the workspace folder. If the folder does not exist, no terminal opens and a message says so.

A split starts where the other shell is now. Linux and macOS know that folder. On Windows the shell has to tell it, as [described below](#shells-that-tell-about-their-commands), or else the split starts where the first shell did.

| Setting | Default | What it does |
| --- | --- | --- |
| `terminal.integrated.cwd` | empty | The folder where terminals start |
| `terminal.integrated.splitCwd` | `inherited` | Where a split starts. `initial` is where the other shell started, `workspaceRoot` the workspace folder |
| `terminal.integrated.defaultLocation` | `view` | `editor` opens new terminals as editors, not in the panel |
| `terminal.integrated.hideOnStartup` | `never` | With `whenEmpty` or `always`, the panel stays closed at the next start if it showed terminals |

## Close a terminal

Type `exit` in the shell or click the bin. A shell that ends by itself closes its terminal. If it ends with an error, a message shows the exit code. The panel closes with its last terminal.

Code GPUI asks before you close an editor with a terminal in which a program still runs. For terminals in the panel and for the whole window you can turn on the same question.

| Setting | Default | What it does |
| --- | --- | --- |
| `terminal.integrated.confirmOnKill` | `editor` | Where to ask before a running program is stopped: also `panel`, `always` and `never` |
| `terminal.integrated.confirmOnExit` | `never` | Ask before the window closes: `always` if there is a terminal, or only if one `hasChildProcesses` |
| `terminal.integrated.ignoreProcessNames` | `starship`, `oh-my-posh`, `bash`, `zsh` | Programs that belong to the shell and don't count as running |
| `terminal.integrated.showExitAlert` | `true` | Show the message about an exit code. A shell that can't start always shows one |
| `terminal.integrated.hideOnLastClosed` | `true` | Close the panel with its last terminal |

## Run text and files from an editor

**Run Selected Text In Active Terminal** runs the selection, or the line of the cursor. **Run Active File In Active Terminal** starts the file, with its path written the way your shell needs it. The editor keeps the keyboard. If there is no terminal, a new one opens.

## Run a command again

**Run Recent Command** (Ctrl+Alt+R) lists the commands of this terminal, then those of earlier sessions, then the history of the shell itself. Enter runs one again. With Alt+Enter you can change it first. **Go to Recent Directory** (Ctrl+G on Windows and Linux) does the same for folders.

**Copy Last Command**, **Copy Last Command Output** and **Copy Last Command and Output** put them on the clipboard. **Clear Previous Session History** forgets the commands and folders of earlier sessions. It leaves the history of the shell alone.

Code GPUI keeps the last 100 commands and folders in your user data.

### Shells that tell about their commands

These lists need to know which commands ran. A shell can tell with shell integration, which writes hidden marks around each prompt. Code GPUI reads the marks of VS Code (`OSC 633`), the older `OSC 133` and the folder in `OSC 9;9`. It does not set this up in your own shells. Add the integration script of VS Code or one like it to your shell's start file. Without the marks, **Run Recent Command** still shows the history file of Bash, Zsh, Fish and PowerShell.

## Names, groups and panes

- **Rename** gives the terminal another name. For a key of your own, use `workbench.action.terminal.renameWithArg` with `"args": { "name": "Server" }`.
- **Focus Next Terminal Group** and **Focus Previous Terminal Group** are Ctrl+PageDown and Ctrl+PageUp, or ⇧⌘] and ⇧⌘[. The commands `workbench.action.terminal.focusAtIndex1` to `focusAtIndex9` go to one by its number.
- **Join Terminals** puts another terminal next to this one.
- **Resize Terminal Left, Right, Up** and **Down** move the edge of a pane or of the panel. The keys are ⌃⌘ with an arrow key on macOS, and Ctrl+Shift+Left and Ctrl+Shift+Right on Linux.
- **Relaunch Active Terminal** stops the shell and starts it again with your current settings. **Kill All Terminals** closes every terminal, also those in editors.
- **Create New Terminal Starting in a Custom Working Directory** takes the folder from a key: `"args": { "cwd": "${fileDirname}" }`.
