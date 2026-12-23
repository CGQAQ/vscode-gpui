# Navigation, menus and the window

Every command here is in the Command Palette. Shortcuts are for Windows unless noted.

## Go back to where you were

**Go Back** returns to the last place you worked, including an earlier position in the same file. **Go Forward** undoes that step.

| Command | Windows | macOS | Linux |
| --- | --- | --- | --- |
| Go Back | Alt+← | ⌃- | Ctrl+Alt+- |
| Go Forward | Alt+→ | ⌃⇧- | Ctrl+Shift+- |
| Go to Last Edit Location | Ctrl+K Ctrl+Q | ⌘K ⌘Q | Ctrl+K Ctrl+Q |

The side buttons of the mouse and the arrows in the title bar do the same. Going back to a file you closed opens it again.

A move of ten lines or more counts as a new place, and so does a jump such as **Go to Definition**. Code GPUI remembers 50 places per window until you close it.

More commands work on part of the list. **Go Back in Edit Locations** visits only places where you typed. **Go Back in Navigation Locations** visits only places you jumped to. **Go Previous** switches between the last two places.

| Setting | What it does |
| --- | --- |
| `workbench.editor.navigationScope` | Keep one list for the window (`default`), for each group (`editorGroup`) or for each editor (`editor`). |
| `workbench.editor.mouseBackForwardToNavigate` | Set to `false` to free the side buttons of the mouse. |

## Use the menu bar

Windows and Linux show the menus in the title bar. macOS keeps them at the top of the screen.

Hold Alt and press a menu's first letter to open it, for example Alt+F for **File**. Press Alt alone to select the menu bar, then use the arrow keys. Escape closes the open menu, and a second Escape returns to the editor. When the window is too narrow, the menus that don't fit move into a **…** menu.

`window.menuBarVisibility` decides where the menus are:

| Value | Result |
| --- | --- |
| `classic` | In the title bar, but hidden in full screen. This is the default. |
| `visible` | In the title bar, also in full screen. |
| `toggle` | Hidden until you press Alt. |
| `compact` | Behind one button at the top of the activity bar. |
| `hidden` | Never shown. |

**View: Toggle Menu Bar** switches between `classic` and `compact`.

Alt and a letter goes to the shell while a terminal has the focus. Set `terminal.integrated.allowMnemonics` to `true` to open menus from there too. Turn off `window.enableMenuBarMnemonics` to keep the letters for other shortcuts, or `window.customMenuBarAltFocus` to stop Alt alone from selecting the menu bar.

## Zoom the window

**View: Zoom In** (Ctrl+=) and **View: Zoom Out** (Ctrl+-) resize everything in the window by 20% per step, including extension pages. The status bar shows the level while it differs from `window.zoomLevel`. Click it to reset.

Each window has its own zoom, which returns when you reopen the workspace. Turn off `window.zoomPerWindow` to change `window.zoomLevel` for all windows instead. A separate editor window follows the window it came from.

Zoom works on Windows only. On macOS and Linux, **Increase Editor Font Size** makes just the code larger.

## Fill the screen

Press F11, or ⌃⌘F on macOS. While you debug, F11 steps into a function, so use **View: Toggle Full Screen**. The title bar stays visible. Set `window.customTitleBarVisibility` to `windowed` to hide it in full screen.

## Change the title

`window.title` sets the text that the taskbar and the window list show. Turn off `window.commandCenter` to show it in the title bar too, in place of the command box.

```json
"window.title": "${dirty}${activeEditorMedium}${separator}${rootName}",
"window.titleSeparator": " | "
```

Separators disappear when there is nothing beside them. These variables have a value:

- **File** · `activeEditorShort`, `activeEditorMedium`, `activeEditorLong`, `activeEditorLanguageId`, `activeEditorState` and `dirty`
- **Folder of the file** · `activeFolderShort`, `activeFolderMedium` and `activeFolderLong`
- **Workspace** · `rootName`, `rootNameShort`, `rootPath`, `folderName` and `folderPath`
- **Git** · `activeRepositoryName` and `activeRepositoryBranchName`
- **Window** · `appName` and `focusedView`

Turn off `workbench.navigationControl.enabled` or `workbench.layoutControl.enabled` to remove those buttons from the title bar.

## Not available yet

- Zoom on macOS and Linux.
- `window.titleBarStyle`, `window.controlsStyle`, `window.border` and `window.doubleClickIconToClose`.
- Windows without a folder, **Reload Window** and restoring several windows at startup.
