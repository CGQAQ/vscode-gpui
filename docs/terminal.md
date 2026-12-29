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

## See how commands ended

These signs need a shell with [shell integration](#shells-that-tell-about-their-commands).

- A dot is beside each command: blue if it went well, a red cross if it failed. The open circle belongs to the prompt or to a command that still runs. Rest the mouse on a sign to see when the command ran, how long it took and its exit code.
- Click the sign to run the command again, or to copy the command, its output, or both. A program can invent a command line in its output. So Code GPUI asks before it runs one again that the shell didn't sign. A right click has **Toggle Visibility** for a list where you turn off the signs beside the text or those at the scroll bar.
- Marks at the scroll bar show the same for all lines of the terminal. Those of failed commands are at its right side.
- A bar is beside the command under the mouse and all it printed.
- While you read long output, its command stays at the top. Click it to go there. **Toggle Sticky Scroll** or a right click turns this off. With `clear` and with programs that use the whole screen it is never there.

After some commands that failed, a light bulb shows what may help: the Git command that you meant, two dashes in front of a long option, `git push` with its upstream branch, a fast-forward pull, or the page for a new pull request. Click it or press Ctrl+. (⌘. on macOS). PowerShell 7 suggests commands too.

These settings start with `terminal.integrated`:

| Setting | Default | What it does |
| --- | --- | --- |
| `shellIntegration.decorationsEnabled` | `both` | Where signs are: beside the text (`gutter`), at the scroll bar (`overviewRuler`), or `never` |
| `shellIntegration.showCommandGuide` | `true` | The bar beside the command under the mouse |
| `shellIntegration.quickFixEnabled` | `true` | The light bulb |
| `stickyScroll.enabled` | `true` | The command above its output |
| `stickyScroll.maxLineCount` | `5` | How many of its rows stay, up to 10 |
| `stickyScroll.ignoredCommands` | `clear`, `cls` and some assistants | Commands that never stay |

## Open links

Hold Ctrl (⌘ on macOS) and click a link in the output. If `editor.multiCursorModifier` is `ctrlCmd`, hold Alt instead.

- **Files** open in an editor, at the line and column behind their name. Code GPUI knows the forms of many programs, such as `src/a.rs:3:12`, `a.cs(3,12)` and `"a.py", line 3`. Below a file name, lines that begin with a number open it at that line. Only files that exist are links. A path counts from the folder where its command ran, or else from the folder where the terminal started.
- **Folders** of the workspace are shown in the Explorer. Others open in a new window.
- **Addresses** open in your browser.
- Programs can put an address behind other text, which has a dashed line. Rest the mouse on it to see the address. For anything but the usual kinds of addresses, Code GPUI asks before it opens them the first time.
- All other **words** open the file with that name if there is only one. Otherwise the word goes to the search for files.

**Terminal: Open Detected Link...** (Ctrl+Shift+O, ⇧⌘O on macOS) lists all links, and the terminal shows each one as you go through the list. **Open Last URL Link** and **Open Last Local File Link** open the lowest one. These three look at the last 3,000 lines.

These settings start with `terminal.integrated`:

| Setting | Default | What it does |
| --- | --- | --- |
| `enableFileLinks` | `on` | `off` leaves paths alone, which helps if they are on a slow network drive |
| `allowedLinkSchemes` | `file`, `http`, `https`, `mailto`, `vscode`, `vscode-insiders` | What an address behind other text can begin with to open without a question |

With `showLinkHover` off, no text appears when the mouse rests on a link.

On Windows, paths of other computers such as `\\server\share` are never links, because looking them up would sign you in there.

## Select, copy and paste

| Command | Windows | Linux | macOS |
| --- | --- | --- | --- |
| Copy Selection | Ctrl+Shift+C | the same | ⌘C |
| Copy and Clear Selection | Ctrl+C | | |
| Copy Selection as HTML | | | |
| Paste into Active Terminal | Ctrl+V, Ctrl+Shift+V | Ctrl+Shift+V | ⌘V |
| Paste Selection into Active Terminal | | Shift+Insert | |
| Select All | | | ⌘A |
| Clear Selection | Escape | the same | the same |
| Select to Previous Command, Select to Next Command | Ctrl+Shift+Up, Ctrl+Shift+Down | the same | ⇧⌘↑, ⇧⌘↓ |
| Search Workspace | Ctrl+Shift+F | the same | ⇧⌘F |
| Clear | | | ⌘K |

On Windows, Ctrl+C copies only while something is selected. Otherwise it interrupts the program. In PowerShell, Ctrl+V goes to the shell, which then pastes by itself. If you copied a file and no text, you get the path of the file.

A selection stays with its text while you scroll. Copied lines have no spaces at their end, and a line that went on in the next row is one line again. **Select to Previous Line** and **Select to Next Line** have no keys.

**Copy Selection as HTML** keeps the colors, for a program that can show them, such as a mail or a text document. Other programs get the plain text. The menu of the [mark beside a command](#see-how-commands-ended) has **Copy Output as HTML**. On Linux, both copy the source of the page instead.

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

## Suggestions while you type

Press Ctrl+Space at a prompt to see what can follow: commands, their subcommands and flags, files and folders. On macOS this is ⌃Space. The list needs PowerShell, Bash, Zsh or Fish with [shell integration](#shells-that-tell-about-their-commands). The Command Prompt of Windows has none, so choose another profile with **Terminal: Select Default Profile**.

| Key | What it does |
| --- | --- |
| Up, Down | Go to another row. Up in the first row shows the last command of the shell |
| PageUp, PageDown | Go by a page |
| Tab | Insert the row |
| Enter | Insert the row, if you pressed Ctrl+Space or went down. Otherwise run what you typed |
| Ctrl+Space | Show or hide the details of the row |
| Escape | Close the list |

Drag an edge to make the list larger. It keeps the size, and **Reset Suggest Widget Size** takes it back. The buttons below the list change the most important settings.

**Suggest Toggle Explain Modes** (`terminalSuggestToggleExplainMode`) shows in the details where a row comes from, its score and what it replaces. Its key is Ctrl+/, which goes to the shell until you add the command to [the list of commands that keep their keys](#keys-for-the-shell-and-keys-for-the-window). On macOS it is ⌘/, which never goes to the shell.

To see suggestions without a key, turn them on for the first word of a line, for the rest, or for both:

```json
"terminal.integrated.suggest.quickSuggestions": { "commands": "on", "arguments": "on" }
```

The suggestions come from [an extension of VS Code](built-in-extensions.md). It knows the commands on your path, the aliases and functions of your shell, and the arguments of `cd`, `code`, `git`, `npm` and some more. Other extensions can add their own. The first list can take some seconds, because the extension asks your shell for all commands. It remembers them for a week.

These settings start with `terminal.integrated.suggest`:

| Setting | Default | What it does |
| --- | --- | --- |
| `enabled` | `true` | Without it, Ctrl+Space goes to the shell |
| `quickSuggestions` | both `off` | Open the list while you type `commands` or `arguments` |
| `suggestOnTriggerCharacters` | `false` | Open it after a dash behind a blank, or a character that an extension waits for. The slash of a folder is one if the list shows folders |
| `selectionMode` | `partial` | How the first row is selected if the list opened by itself: only for Tab, `always` also for Enter, or `never` |
| `runOnEnter` | `never` | Enter also runs the command: `always`, or if you typed all of it (`exactMatch`), also without the end of a file name (`exactMatchIgnoreExtension`) |
| `insertTrailingSpace` | `false` | Type a blank after a suggestion |
| `upArrowNavigatesHistory` | `true` | Turn it off to go to the last row with Up |
| `inlineSuggestion` | `alwaysOnTop` | Where the grey text of the shell is in the list. `alwaysOnTopExceptExactMatch` lets an exact match come first, `off` leaves it out |
| `cdPath` | `absolute` | Suggest the folders in the variable `CDPATH` of the shell too, as whole or `relative` paths, or not at all with `off` |
| `providers` | none | Turn extensions off by their ID, such as `"vscode.terminal-suggest": false` |
| `windowsExecutableExtensions` | none | Other ends of file names that are programs on Windows, such as `".rb": true` |
| `showStatusBar` | `true` | The buttons below the list |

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

A theme can set the 16 basic colors, and those of the text, the background, the cursor, selections and matches. `terminal.integrated.drawBoldTextInBrightColors` at `false` shows bold text in its usual color, not in the brighter one.

Code GPUI draws lines, blocks, dots of Braille and the arrows of prompts itself, so that they join without gaps and need no special font. Turn off `terminal.integrated.customGlyphs` to take them from your font. Letters of other fonts that are too wide for their cell get smaller, unless you turn off `terminal.integrated.rescaleOverlappingGlyphs`. Emoji and icons keep their size.

While the size of a terminal changes, a label shows its columns and rows. `terminal.integrated.resizeDimensionsOverlay.enabled` hides it.

`terminal.integrated.tabStopWidth` sets how far a tab goes. The console of Windows turns tabs into blanks itself, so on Windows this only changes terminals of extensions.

`terminal.integrated.letterSpacing` adds pixels between letters, and takes some away below 0. The font, its size and the height of rows are in the [guide to fonts](fonts.md).

A terminal keeps 1,000 lines above its screen. Change that with `terminal.integrated.scrollback`, to a number from 2 to 100,000. It takes effect in open terminals as well.

With `terminal.integrated.enableVisualBell` a bell appears beside the name of a terminal when a program rings it. It stays for `bellDuration` milliseconds. `accessibility.signals.terminalBell` decides about the sound. The old setting `enableBell` turns on both.

## See at once what you type

On a slow line to another computer, letters appear late. With `terminal.integrated.localEchoEnabled` at `auto`, terminals of [other computers](remote.md#terminals) show your letters at once, and dimmed until the program prints them. Backspace and the arrow keys work the same way. `on` does this in every terminal, and `off` is the default.

This starts after a few keys, when the usual answer takes 30 milliseconds or more. `terminal.integrated.localEchoLatencyThreshold` changes that number, and `0` doesn't wait at all. The first letter of a line always waits for the program. So if nothing appears while you type a password, the letters stay hidden here, too.

- `terminal.integrated.localEchoStyle` can be `bold`, `dim`, `italic`, `underlined`, `inverted` or a color such as `#ff0000`.
- `terminal.integrated.localEchoExcludePrograms` has the names of programs that are left alone, such as `vim`. Programs that fill the whole screen always are.
- If the program prints something else than expected, its own text counts, and the letters go.

## Messages of programs

A program can show a message when it is done, also while you do something else. Code GPUI understands the way of Kitty for this (OSC 99) and shows a notification with the title, the text and the buttons that the program gave. Try it in Bash:

```sh
printf '\e]99;;The build is done\e\\'
```

- A program can ask that its message only appears while Code GPUI is in the background, or while you don't see its terminal.
- If the program wants to know, it hears which button you clicked and when the message is gone. A message can also bring you to its terminal.
- Sounds and pictures are left out.
- **Disable Terminal Notifications** in the menu of the gear turns all of them off. That is the setting `terminal.integrated.enableNotifications`.

## Show pictures

Turn on `terminal.integrated.enableImages`, and programs can show pictures between the text of a terminal. They scroll with it, and **Terminal: Clear** removes them. Three forms are known: Sixel, the files of iTerm, and those of Kitty without animations.

On Windows, the console only lets the form of iTerm through. So use a program that can write it. A picture on the screen goes away there when the size of the terminal changes. Terminals of extensions show all three forms.

## Tell more keys apart

In most terminals, Shift+Enter is the same as Enter for a program. Programs that know the keyboard protocol of Kitty can ask for the difference, and also when a key comes up. Code GPUI tells them. If one gets confused by this, turn off `terminal.integrated.enableKittyKeyboardProtocol`.

Programs for the console of Windows, such as PowerShell, don't know that protocol. For them, turn on `terminal.integrated.enableWin32InputMode`. They then see each key with all that is held, also when it comes up. For example, you can give Shift+Enter a use of its own in PowerShell.

## Read lines that are too long

**Terminal: Toggle Size to Content Width** (Alt+Z) makes the terminal as wide as the longest line that you see. Do it again to go back. Move the columns with the bar below them, or with Shift and the wheel. As soon as you type, the cursor comes back into view.

On Windows, the lines on the screen become one line again. Lines above the screen stay as they are. On macOS and Linux, only new output is wider.

**Terminal: Set Fixed Dimensions** asks for a number of columns and rows, for a program that needs a certain size. Leave a number empty to take as much as there is room for.

## Choose the shell and its environment

**Terminal: Select Default Profile** chooses the shell for new terminals, and **New Terminal With Profile...** opens one with another shell. Press **Alt+Enter** in the list, or hold Alt and click, to put it beside the terminal in use. Code GPUI finds the shells of your computer by itself:

- On macOS and Linux it offers all shells of `/etc/shells`, and Bash, Zsh, Fish, tmux and PowerShell if they are in your `PATH`. A second Bash, for example of Homebrew, is called `bash (2)`. On macOS, the profiles for Bash, Zsh and Fish start a login shell.
- On Windows it offers PowerShell, the Command Prompt, Git Bash, Cygwin, MSYS2, Cmder and each Linux system of WSL.

If you choose no profile, new terminals start the shell of your account, or the newest PowerShell on Windows. The menu beside **New Terminal** has only the common shells and your own profiles. **Terminal: Create New Terminal (With Profile)** lists all, in up to three sections: **profiles** has the common shells and your own profiles, **contributed** those of extensions, and **detected** the other shells of your computer. The usual one is the first of its section.

The terminal of an extension can be your usual one too. If the extension is gone, or a profile no longer exists, new terminals start the shell of the system.

To make a profile of your own from a shell in the list, press the gear beside it and enter a name. Code GPUI writes its path, arguments and variables into your user settings, where you can change them.

Cygwin, MSYS2 and Cmder are usually in folders that everybody who uses the computer can change. Code GPUI asks before it starts something from there.

Your own profiles belong into your user settings, never into those of a folder:

```json
"terminal.integrated.profiles.windows": {
  "Quiet PowerShell": { "path": "pwsh.exe", "args": ["-NoLogo"], "env": { "EDITOR": "code" } }
}
```

Extensions can add variables to your shells, such as a folder with their tools to `PATH`. **Terminal: Show Environment Contributions** shows all of them. A shell only gets them when it starts. If they change later, a shell that you haven't used yet starts again by itself. All others get a warning sign in the list of terminals. Rest the mouse on it to see which extension wants what, and choose **Relaunch Terminal** in its menu when you are done there.

On macOS and Linux, programs that start from the desktop don't get the variables that the files of your shell set, such as a longer `PATH`. So Code GPUI asks your shell for them once when it starts. Extensions, Git, tasks and terminals use the answer. Extensions wait for it, 10 seconds at most. Change `application.shellEnvironmentResolutionTimeout` if your shell needs longer. If you start Code GPUI from a terminal, it uses the variables of that terminal. Files of a shell can leave out slow parts while `VSCODE_RESOLVING_ENVIRONMENT` is set.

With `terminal.integrated.inheritEnv` off, your shells get only what Code GPUI itself got when it started. Tasks and debugging still get the variables of your shell. Windows has no such files, so the setting does nothing there. It has to be in your user settings.

Variables in `terminal.integrated.env.windows`, `terminal.integrated.env.osx` and `terminal.integrated.env.linux` go to every new terminal of that system, also to those of extensions and tasks. An extension, a task or a profile can set another value. The settings have to be in your user settings.

Terminals only show UTF-8. If the variable `LANG` doesn't say so, Code GPUI sets it to the language of its own texts, such as `en_US.UTF-8` or `de_DE.UTF-8`.

In Restricted Mode, terminals start the usual shell and ignore your profiles.

These settings start with `terminal.integrated`:

| Setting | Default | What it does |
| --- | --- | --- |
| `environmentChangesRelaunch` | `true` | Start unused shells again when extensions change their environment |
| `detectLocale` | `auto` | Set `LANG` if needed, always (`on`) or never (`off`) |
| `useWslProfiles` | `true` | Offer the Linux systems of WSL |
| `allowInUntrustedWorkspace` | `false` | Use your profiles in Restricted Mode too. A shell or its startup files can run something from a folder that you don't trust |

Tasks run in this shell too. [Another setting](tasks.md#choose-the-shell-for-tasks) chooses one just for them.

## Answer programs that always ask the same

Some programs ask a question that you always answer in the same way. Give the text and the answer to `terminal.integrated.autoReplies`, with `\r` for Enter:

```json
"terminal.integrated.autoReplies": {
  "Terminate batch job (Y/N)": "Y\r"
}
```

The terminal types the answer as soon as the text appears, at most once in a second. Be careful with short texts, because they count wherever they appear.

## Choose where terminals start

A new terminal starts in the workspace folder. With several folders you choose one, and that of the active file comes first. `terminal.integrated.cwd` names another place, such as `packages/web` or `${fileDirname}`. Text without a drive or a slash at its start is a path inside the workspace folder. If the folder does not exist, no terminal opens and a message says so.

A split starts where the other shell is now. Linux and macOS know that folder. On Windows the shell has to tell it, as [described below](#shells-that-tell-about-their-commands), or else the split starts where the first shell did.

| Setting | Default | What it does |
| --- | --- | --- |
| `terminal.integrated.cwd` | empty | The folder where terminals start |
| `terminal.integrated.splitCwd` | `inherited` | Where a split starts. `initial` is where the other shell started, `workspaceRoot` the workspace folder |
| `terminal.integrated.defaultLocation` | `view` | `editor` opens new terminals as editors, not in the panel |
| `terminal.integrated.hideOnStartup` | `never` | Whether the panel stays closed when a window opens again and showed terminals before: `always`, or `whenEmpty` if none of them [comes back](#terminals-that-come-back) |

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

## Terminals that come back

Your shells and the programs in them go on while a window reloads, when you save it as a workspace, and when an empty window gets its first folder. They keep their places in the panel, beside each other and as editors. `terminal.integrated.confirmOnExit` does not ask about them then.

When you close the last window, quit the app or open another folder in a window, the shells end. The next time that the window shows this folder, each terminal has its text again, with colors, and a new shell below it that starts where the old one was. A line says **History restored** in between. The name, icon and color come back too.

- The programs that ran do not start again.
- The new shell belongs to the profile with the same name, with the settings that it has now. If there is no such profile, it is your usual one. If the folder is gone, the shell starts in the usual place.
- Signs, links to commands and pictures of the old text are gone.
- If you typed nothing in a terminal since it came back, its text stays as it was.
- In Restricted Mode, nothing comes back, unless you turned on `terminal.integrated.allowInUntrustedWorkspace`.
- Terminals of extensions, tasks and debugging end with their window.

The text is in a file of your user data until the window opens again, also what a program printed that you want to keep to yourself. With `never` for `terminal.integrated.persistentSessionReviveProcess`, nothing is written.

| Setting | Default | What it does |
| --- | --- | --- |
| `terminal.integrated.enablePersistentSessions` | `true` | Without it, all terminals end when a window reloads, and none comes back |
| `terminal.integrated.persistentSessionReviveProcess` | `onExit` | `onExitAndWindowClose` also brings back the terminals of a window that you closed while others were open. `never` brings back none after their shells ended |
| `terminal.integrated.persistentSessionScrollback` | `100` | How many lines above the screen come back |

## Give a terminal its own window

**New Terminal Window** (Ctrl+Shift+Alt+`) in the **Terminal** menu opens a window with nothing but a new shell. Move the mouse to its upper right corner for two pale buttons: one brings the tabs, the other keeps the window above all others on Windows.

**Move Terminal into New Window** does this for a terminal that you have, with everything that runs in it. It is also in the menu of the list of terminals. Or drag the tab of a terminal in the editor area out of the window.

Such a window can have several terminals:

- Split the terminal, or drag another one onto the window. At an edge it goes beside the others, and on the tabs it becomes one of them.
- The commands for tabs and editor groups work there as in the main window.
- Drag a tab back into the main window to have it there again as an editor. **Move Terminal into Panel** puts it into the panel.

Closing the window stops its shells. A terminal in which a program still runs goes to the main window instead. After a restart, the window is there again with its groups, and [each terminal has its text](#terminals-that-come-back).

Links to files open in the window of the terminal, and the views in the main window.

### Take a shell to a window of another folder

**Terminal: Detach Session** takes the terminal out of its window. The shell goes on, with the program in it. **Terminal: Attach to Session** shows a list of such shells in any window and puts the chosen one there. Shells that nobody takes back end with the app.

## Run text and files from an editor

**Run Selected Text In Active Terminal** runs the selection, or the line of the cursor. **Run Active File In Active Terminal** starts the file, with its path written the way your shell needs it. The editor keeps the keyboard, unless you set `terminal.integrated.focusAfterRun` to `terminal`. With `accessible-buffer`, the text of the terminal opens for a screen reader. If there is no terminal, a new one opens.

## Run a command again

**Run Recent Command** (Ctrl+Alt+R) lists the commands of this terminal, then those of earlier sessions, then the history of the shell itself. Enter runs one again. With Alt+Enter you can change it first. **Go to Recent Directory** (Ctrl+G on Windows and Linux) does the same for folders.

While you move through the list, the terminal shows the command of the row with a frame around it. Escape brings you back to where you were. The buttons of a row do more:

- **Pin command** keeps it on top of the list, for this folder and this shell. Folders have pins, too.
- **View Command Output** opens what the command printed as a text. The list stays open.
- **Remove from Command History** forgets a command or a folder of earlier sessions.
- **Open File** shows the history file of the shell.

A command has to contain what you type. With **Fuzzy search** in the box, the first letters of its words are enough: `gc` finds `git checkout`.

**Copy Last Command**, **Copy Last Command Output** and **Copy Last Command and Output** put them on the clipboard. **Clear Previous Session History** forgets the commands and folders of earlier sessions. It leaves the history of the shell alone, and what you pinned.

Code GPUI keeps the last 100 commands and folders in your user data, and the folders of [other computers](remote.md#terminals) apart from yours. `terminal.integrated.shellIntegration.history` sets another number, up to 10000. With `0` it keeps none.

### Shells that tell about their commands

These lists need to know which commands ran. A shell can tell with shell integration, which writes hidden marks around each prompt. Code GPUI loads the script of VS Code for this into new PowerShell, Bash, Zsh and Fish terminals. It changes no file of yours.

A new shell needs a moment for its first prompt. **Run Active File In Active Terminal** and commands of that kind wait for it, up to five seconds if the shell gets the script. `terminal.integrated.shellIntegration.timeout` sets another time in milliseconds.

With `terminal.integrated.shellIntegration.environmentReporting`, new shells also tell some of their variables at each prompt, such as `PATH`. The [suggestions](#suggestions-while-you-type) and extensions then know what you set in the shell. Prompts can take longer. Git Bash doesn't do it.

The script is left out if the profile starts the shell with arguments of its own. Arguments for a login shell, `-NoLogo` and `-NoProfile` are fine. On Windows, PowerShell loads scripts only if its execution policy allows them. You can also add a script to the start file of your shell: the marks of VS Code (`OSC 633`), the older `OSC 133` and the folder in `OSC 7`, `OSC 9;9` or `OSC 1337;CurrentDir=` work. Set `terminal.integrated.shellIntegration.enabled` to `false` to start shells without the script. Without the marks, **Run Recent Command** still shows the history file of Bash, Zsh, Fish and PowerShell.

## What extensions do in terminals

Extensions see all terminals of the window, as in VS Code, not only their own. They know the name, the shell, the size and the folder that you gave the shell, and whether you typed something, but not what. They can type into a terminal, show it and close it.

With [shell integration](#shells-that-tell-about-their-commands), an extension also hears which commands you run, where, what they print and their exit code. It can run commands itself and wait for their end. If `environmentReporting` is on, it knows these variables of the shell too: `PATH`, `VIRTUAL_ENV`, `HOME`, `SHELL` and `PWD`. The Command Prompt of Windows has no shell integration.

A terminal of an extension can have an icon of its own, stand beside one of yours, or want a smaller size than there is room for. Some work in the background and appear only when the extension shows them. Extensions also know which program new terminals have, and hear when you choose another default profile. If an extension adds [variables to your shells](#choose-the-shell-and-its-environment), Code GPUI remembers them, so that they are there in the first terminal of the next start.

## Send a signal

On macOS and Linux, **Terminal: Send Signal** sends a signal to the shell of the active terminal. Windows has no signals. For a key of your own, use `workbench.action.terminal.sendSignal` with `"args": { "signal": "SIGTERM" }`.

## Record a terminal

**Developer: Record Terminal Session** opens a new terminal and records it, for a report about a fault. The recording ends after five seconds in which nothing happens, and is on the clipboard then. It is JSON with the output, the commands of Code GPUI and all that you type, so don't type a password.

## Try out what a program could print

**Developer: Write Data to Terminal** asks for a text and shows it in the active terminal as if a program had printed it. The shell knows nothing of it. Write `\x1b` for Escape.

## Use the list of terminals

With two or more terminals, a list at their right shows each one with its icon and name. Lines in front join terminals that are beside each other. A single terminal has its name in the header of the panel. Click the name for the menu that a row has.

- Click a row to look at its terminal, and double-click to type there.
- Alt+click splits a terminal, and a middle click stops it. Two buttons at the end of a row do the same. The row of a task has a third one that runs the task again.
- Press F2 (Enter on macOS) or right-click a row to rename the terminal. Type the name in the row: Enter or a click elsewhere takes it, and Escape keeps the old one. An empty name brings back the usual one.
- Right-click a row to change its icon or color, move it into the editor area, or take it out of a split.
- Ctrl+click (⌘+click on macOS) more rows to choose them too, or Shift+click for all rows up to there. Stopping, splitting, an icon, a color and the width of the content then go to all of them. **Join Terminals** in their menu puts them beside each other.
- Double-click the empty part of the list for a new terminal. Right-click it to move the list to the other side or to hide it.
- Drag the border of the list. If it gets too narrow for names, it shows icons alone. Double-click the border to fit the longest name, and again for icons alone. The next start keeps the width. In a panel at the side, the list has a width of its own and starts with icons alone.

Rest the mouse on a row to see the process, the command line and what else there is to know. **Focus Hover** (Ctrl+K Ctrl+I, or ⌘K ⌘I) shows the same without the mouse, and the next key takes it away.

The terminal of a [task](tasks.md) has a sign beside its name: one that turns while the task runs, then a check mark, or a sign for errors, warnings or infos if a problem matcher found some. A task that watches files gets a new sign after each round.

**Focus Terminal Tabs View** goes to the list from a terminal, with Ctrl+Shift+\ or ⇧⌘\. The keys there are:

| Key | What it does |
| --- | --- |
| Up, Down, Home, End, PageUp, PageDown | Go to another row |
| Letters | Go to a name |
| Shift+Up, Shift+Down, Ctrl+A or ⌘A | Choose several rows, Escape goes back to one |
| Space | Show the terminal and stay in the list |
| Enter, or ⌘↓ on macOS | Type in the terminal |
| F2, or Enter on macOS | Rename |
| Delete, or also ⌘Backspace on macOS | Stop the terminal |
| Ctrl+Shift+5, or also ⌘\ on macOS | Split |

### Use the buttons for terminals

The plus in the header of the panel makes a new terminal. With Alt it splits the active one. The arrow beside it opens a menu with all your profiles. Choose one for a new terminal, or under **Split Terminal with Profile** for one beside the active terminal. The menu also opens a terminal in a window of its own, and leads to the settings of the terminal, to the choice of the default profile and to tasks.

Behind the three dots are more buttons: **Scroll to Previous Command**, **Scroll to Next Command**, **Clear Terminal**, **Run Active File**, **Run Selected Text** and **Move Terminal into Editor Area**. To have one of them in the header, right-click a button there and check its name. The dots also open the recent folders and commands.

Above a terminal in the editor area are the same plus and arrow. The plus and the profiles there open new terminals as editors.

### Move terminals with the mouse

Drag a row of the list, or the name in the header of the panel if there is only one. Several chosen rows go together. Drop them

- on another row to take its place. Terminals that are beside each other move together, unless you drop one on a row of its own group.
- below the rows to put them at the end.
- on the left or right half of a terminal to put them beside it. In a panel at the side, these are its upper and lower half.
- on the editor area to open them there, also on that of [another window](editor-windows.md). Near an edge they get a group of their own, and between tabs they stay where you drop them. The terminals of tasks and debugging can't leave the panel.

The tab of a terminal in the editor area goes back in the same way: drop it on a row or on a terminal of the panel. Hold what you drag over a row for half a second to see its terminal.

### Drop files on a terminal

Drop a file on a terminal or on its row to type its path. The path is written the way the shell reads it, with quotes if it has spaces. Nothing runs until you press Enter. This works for files of the Explorer, for tabs of editors and for files from other programs. If you drop several files, only the first one counts.

On a terminal in the editor area, a file opens as an editor. Hold **Shift** to type its path instead.

### Change names, icons and colors

A terminal is called like the program that runs in it. On Windows this is the shell, or another shell that you started in it. Behind the name is the folder, unless the terminal is in the workspace folder itself. A name that you choose stays.

`terminal.integrated.tabs.title` and `tabs.description` are templates for both texts. These variables work:

| Variable | What it stands for |
| --- | --- |
| `${process}` | The program |
| `${sequence}` | The title that the program sets |
| `${cwd}`, `${cwdFolder}` | The current folder, as a path or as a name. The name is empty in the workspace folder, unless there are several |
| `${workspaceFolder}`, `${workspaceFolderName}` | The name of the workspace folder on disk, and the one in the workspace |
| `${task}` | `Task` for the terminal of a task |
| `${shellType}`, `${shellCommand}` | The kind of shell, and the command that runs if the shell [tells about it](#shells-that-tell-about-their-commands) |
| `${separator}` | The text of `tabs.separator`, only between variables that are not empty |

On Windows, the current folder is where the shell started, until the shell tells another one.

**Change Icon…** and **Change Color…** change the active terminal. For all terminals of a profile, set `icon` and `color` in the profile. With `"overrideName": true`, they also get its name:

```json
"terminal.integrated.profiles.windows": {
  "Server": { "path": "cmd.exe", "icon": "rocket", "color": "terminal.ansiGreen", "overrideName": true }
}
```

### Settings for the list

All of them start with `terminal.integrated.tabs`.

| Setting | Default | What it does |
| --- | --- | --- |
| `enabled` | `true` | Without the list, the header of the panel has a menu with all terminals. **Show Tabs** in it brings the list back |
| `hideCondition` | `singleTerminal` | When to hide the list. `singleGroup` also hides it while all terminals are beside each other, `never` always shows it |
| `location` | `right` | The side of the list, also `left` |
| `focusMode` | `doubleClick` | With `singleClick`, one click lets you type in the terminal |
| `showActiveTerminal` | `singleTerminalOrNarrow` | When the header names the active terminal: with one group or a list of icons, only with one group (`singleTerminal`), `always` or `never` |
| `showActions` | `singleTerminalOrNarrow` | The same for the buttons that split and stop the active terminal. They are never there if `hideCondition` is `never` |
| `enableAnimation` | `true` | Without it, the sign of a task that runs stands still |
| `defaultIcon`, `defaultColor` | `terminal`, none | The icon and color of terminals without their own |

## Names, groups and panes

- **Rename** gives the terminal another name. For a key of your own, use `workbench.action.terminal.renameWithArg` with `"args": { "name": "Server" }`.
- **Focus Next Terminal Group** and **Focus Previous Terminal Group** are Ctrl+PageDown and Ctrl+PageUp, or ⇧⌘] and ⇧⌘[. The commands `workbench.action.terminal.focusAtIndex1` to `focusAtIndex9` go to one by its number.
- **Join Terminals** puts another terminal next to this one.
- Terminals of a group are beside each other. In a panel at the left or right side they are below each other. Drag the line between two of them, or double-click it to give all of them the same room.
- **Resize Terminal Left, Right, Up** and **Down** move the edge of a pane or of the panel. The keys are ⌃⌘ with an arrow key on macOS, and Ctrl+Shift+Left and Ctrl+Shift+Right on Linux.
- **Relaunch Active Terminal** stops the shell and starts it again with your current settings. **Kill All Terminals** closes every terminal, also those in editors.
- **Create New Terminal Starting in a Custom Working Directory** takes the folder from a key: `"args": { "cwd": "${fileDirname}" }`.
- **Create New Integrated Terminal (Local)** is for windows with a [folder on another computer](remote.md#terminals). It opens a shell of your own computer.
