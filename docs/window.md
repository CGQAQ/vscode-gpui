# Navigation, menus and the window

Every command here is in the Command Palette. Shortcuts are for Windows unless noted.

## Open and close windows

`code-gpui` without arguments opens the windows you had last time, or an empty one. You can edit files, use a terminal and run extensions in a window without a folder. Name a folder to open only that one, for example `code-gpui .` for the current directory.

**Open Folder…** shows the folder in the window you are in. If another window already has it, that window comes to the front. In **Open Recent…**, press Ctrl+Enter to use a new window or Alt+Enter to stay in this one.

| Command | Windows | macOS | Linux |
| --- | --- | --- | --- |
| New Window | Ctrl+Shift+N | ⇧⌘N | Ctrl+Shift+N |
| Close Folder | Ctrl+K F | ⌘K F | Ctrl+K F |
| Close Window | Ctrl+Shift+W or Alt+F4 | ⇧⌘W | Ctrl+Shift+W or Alt+F4 |
| Switch Window… | | ⌃W | |
| Exit | | ⌘Q | Ctrl+Q |

Four commands always use a new window. They are not in the Command Palette, but you can [give them shortcuts](settings.md#add-a-shortcut-in-json):

- `workbench.action.files.openFileInNewWindow`
- `workbench.action.files.openFolderInNewWindow`
- `workbench.action.files.openFileFolderInNewWindow`, which takes both. On Windows and Linux only the [list in the window](opening.md#choose-files-without-the-dialog-of-the-system) can show both at once.
- `workbench.action.openWorkspaceInNewWindow`

**Close Folder** leaves an empty window. **Close Other Windows** closes all but this one. **Exit** closes them all, and Cancel in any question keeps the rest open.

**Developer: Reload Window** starts the window and its extensions again without asking about unsaved text, which stays. **Developer: Reload with Extensions Disabled** helps to find out whether an extension causes a problem.

A window without a folder is trusted. Set `security.workspace.trust.emptyWindow` to `false` in your user settings to start it in Restricted Mode instead. [More about workspace trust](trust.md).

### Know that a window is restricted

A window in Restricted Mode has a bar below its title. **Manage** opens [the page where you trust the folder](trust.md), and **Learn More** opens a page about this. The × at the end closes the bar. It doesn't return for this folder.

**View: Focus Banner** moves the keyboard to the bar. **→** and **←** go through its links, **Enter** opens one and **Escape** leaves the bar.

Both settings go in your user settings:

| Setting | What it does |
| --- | --- |
| `security.workspace.trust.banner` | Show the bar until you close it (`untilDismissed`), again each time the folder opens (`always`), or `never` |
| `security.workspace.trust.startupPrompt` | Ask whether you trust a folder until you have answered (`once`), each time a restricted folder opens (`always`), or `never`. Without an answer, the folder stays restricted |

### What comes back at the next start

**Exit** and closing the last window remember every open window with its size, position, tabs and unsaved text. So does ending the app by force, up to the last few changes. A window you close while others stay open does not return, unless it has no folder and you keep its unsaved text.

Closing one of several windows asks what to do with unsaved text. **Keep and Close** brings it back when you open that folder again.

These settings go in your user settings:

| Setting | What it does |
| --- | --- |
| `window.restoreWindows` | Bring back `all` windows, only `folders`, only the last `one`, or `none`. With `preserve` they also return when you name a file or folder. Windows with unsaved text and no folder always return. |
| `window.restoreFullscreen` | Set to `true` to return to full screen. |
| `window.newWindowDimensions` | Center a new window (`default`), give it the size of the last one (`inherit`), move it a little (`offset`), or make it `maximized` or `fullscreen`. |
| `window.newWindowProfile` | The name of the [profile](profiles.md) for new windows. Without one they get the profile of the window you used last. |
| `window.openFoldersInNewWindow` | Set to `on` to open every folder in a new window. |
| `window.openFilesInNewWindow` | Set to `on` to open every file from a dialog, **Open Recent…**, the command line or Finder in a new window. `default` does this for **Open Recent…** and the command line only. On macOS it does this for files from Finder and the Dock instead. |
| `window.confirmBeforeClose` | Ask before a window closes: `always`, or `keyboardOnly` after a shortcut. **File: Confirm Before Close** turns the question on and off. |
| `window.closeWhenEmpty` | Set to `true` to close a window without a folder along with its last editor. |
| `window.confirmSaveUntitledWorkspace` | Set to `false` to forget groups of folders without a question. |
| `window.openWithoutArgumentsInNewWindow` | Decides what `code-gpui` without arguments does while the app runs. It opens an empty window (`on`) or brings the window you used last to the front (`off`, the default on macOS). |
| `window.doubleClickIconToClose` | Set to `true` to close the window with two clicks on the icon at the left end of the title bar. You can then no longer drag the window by its icon. Not on macOS. |
| `window.clickThroughInactive` | Set to `false` so that a click in a window behind others only brings it to the front. Only on macOS. |
| `files.hotExit` | Keep unsaved text and notebooks without asking when the app ends (`onExit`) or whenever a window with a folder closes (`onExitAndWindowClose`). With `off`, Code GPUI always asks. |

`code-gpui notes.txt` uses a window that is already open: the one whose folder has the file, or the one you used last. Add `--new-window` for a window of its own.

Each `code-gpui` command that opens a window starts a separate copy of the app. **Switch Window…**, **Exit** and the check for a folder that is already open cover the windows of one copy.

### Keep a group of folders

Several folders in one window belong together only until the window shows something else or closes. Code GPUI then asks whether to save them as a workspace file. **Save** lets you choose a place for the file. Tabs and unsaved text go along, and the workspace is in **Open Recent…** from then on. **Don't Save** forgets the group. **Always Discard** does too, and turns off `window.confirmSaveUntitledWorkspace` so the question does not return.

There is no question when the last window closes or you choose **Exit**, because the folders come back at the next start.

**Workspaces: Remove Folder from Workspace…** lists the folders and takes one out. The folder stays on disk. The command `setRootFolder` asks for folders that take the place of all others. It isn't in the Command Palette, but you can give it a shortcut. **Workspaces: Open Workspace Configuration File** opens the workspace file as text.

The text of a workspace file that isn't open has a button **Open Workspace** in its lower right corner. It opens the workspace in this window.

If the list of folders in the open workspace file changes, because you edit it or another program does, Code GPUI asks whether to show the new list. If you say no, it asks again after the next change.

If a new folder has workspace files, a message offers to open one. **Don't Show Again** is for this folder only. There is no message while you type or if the window had this folder before.

### Work on the same folders twice

**File > Duplicate Workspace** opens the folders of this window in a second one. Use it to work on two things at the same time, each with its own tabs and layout. The copy is a workspace without a name. It starts with the settings of this workspace, and changes to its settings stay in the copy. In the Command Palette, the command is **Workspaces: Duplicate As Workspace in New Window**.

The copy is not in **Open Recent…**. When you close it while another window is open, Code GPUI asks whether to save it, as for a group of folders. **Don't Save** removes the copy. Your folders are not touched.

### Use the `code-gpui` command in every terminal

On Windows, the setup program can do this for you. Leave its box **Add the command "code-gpui" to PATH** checked. The uninstaller takes the command away again.

In all other cases, use the command of the app. Run **Shell Command: Install 'code-gpui' command in PATH** once. Code GPUI first shows what it will change, and does nothing until you choose **Install**. On Windows it writes a small command file to its data folder and adds that folder to the PATH of your account. Open a new terminal afterwards. On macOS it makes a link in `/usr/local/bin`, so the system can ask for the password of an administrator. Move the app to **Applications** before. On Linux the link is in `~/.local/bin`. **Shell Command: Uninstall 'code-gpui' command from PATH** takes both away again.

The command file starts the copy of Code GPUI that installed it. Install it again after you move the app. The terminal stays busy until that copy ends.

**Developer: Reveal User Data Folder** shows the folder with your settings and sessions in the file manager.

### Open files and folders from the system

**On Windows**, the setup program has a page with these boxes:

| Box | What it does |
| --- | --- |
| Add "Open with Code GPUI" to the menu of files in Explorer | Opens the file with one click. On Windows 11 the entry is under **Show more options** |
| Add "Open with Code GPUI" to the menu of folders in Explorer | The same for a folder, for the empty space in it, and for a drive |
| Offer Code GPUI in "Open with" for the file types that it knows | Lists the app for about 140 types, such as `.js`, `.md` and `.yaml`. What opens them now stays as it is |
| Add the command "code-gpui" to PATH | See above |

The first two are off until you choose them. To change something later, run the setup program again. A box that you clear then does not take away what is there. The uninstaller removes everything that the setup program added. An update from inside the app keeps your choices. If your version is older than these boxes, it adds none of them.

**On macOS**, Finder lists Code GPUI under **Open With** for files and folders. You can also drop them on the icon of the app.

On both, [links](extensions.md#links-to-files) that start with `code-gpui:` open the app from a browser or another program. Code GPUI asks before it opens a file or an extension.

**The icon of the app** has more with a right click: **New Window** and up to seven folders and workspaces of the recent list. On Windows this is the Jump List in the taskbar and in the Start menu, for the installed app. If you remove a folder there, it also leaves **Open Recent…**. On macOS it is the menu of the icon in the Dock.

## Windows as tabs

On macOS, the windows can be tabs of one window. Set `window.nativeTabs` to `true`, quit Code GPUI and start it again. All windows then have the title bar of macOS, which shows the tabs.

| Command | What it does |
| --- | --- |
| **New Window Tab** | Open an empty window as a tab. **New Tab** in the **Window** menu and the **+** beside the tabs do the same |
| **Show Next Window Tab**, **Show Previous Window Tab** | Go through the tabs |
| **Move Window Tab to New Window** | Make a tab a window of its own. You can also drag the tab out |
| **Merge All Windows** | Make tabs of all windows |
| **Toggle Window Tabs Bar** | Show the bar with one tab too, or hide it again |

Under **System Settings > Desktop & Dock**, **Prefer tabs when opening documents** decides if each new window becomes a tab: always, never, or in full screen.

## Keep a window on top

On Windows and macOS, **View: Toggle Window Always on Top** keeps a window above those of other apps. A pin in the title bar shows that this is on. Click it to turn it off. On macOS, **Always on Top** in the **Window** menu does the same. The window is on top again at the next start, but new windows are not.

[Windows with editors](editor-windows.md) always have a pin at the right end of their tabs.

## Go back to where you were

**Go Back** returns to the last place you worked, including an earlier position in the same file. **Go Forward** undoes that step.

| Command | Windows | macOS | Linux |
| --- | --- | --- | --- |
| Go Back | Alt+← | ⌃- | Ctrl+Alt+- |
| Go Forward | Alt+→ | ⌃⇧- | Ctrl+Shift+- |
| Go to Last Edit Location | Ctrl+K Ctrl+Q | ⌘K ⌘Q | Ctrl+K Ctrl+Q |

The side buttons of the mouse and the arrows in the title bar do the same. Going back to a file you closed opens it again.

On a Mac you can swipe over the trackpad with three fingers. In the settings of macOS, **Swipe between pages** must be set to two or three fingers. If you set `workbench.editor.swipeToNavigate` to `true`, a swipe goes to the editor that you used before or after this one instead.

A move of ten lines or more counts as a new place, and so does a jump such as **Go to Definition**. Code GPUI remembers 50 places per window until you close it.

More commands work on part of the list. **Go Back in Edit Locations** visits only places where you typed. **Go Back in Navigation Locations** visits only places you jumped to. **Go Previous** switches between the last two places.

| Setting | What it does |
| --- | --- |
| `workbench.editor.navigationScope` | Keep one list for the window (`default`), for each group (`editorGroup`) or for each editor (`editor`). |
| `workbench.editor.mouseBackForwardToNavigate` | Set to `false` to free the side buttons of the mouse. |
| `workbench.editor.swipeToNavigate` | On macOS, a swipe with three fingers changes the editor. |

## Use the menu bar

Windows and Linux show the menus in the title bar. macOS keeps them at the top of the screen. There, the **Code GPUI** menu has **Hide Code GPUI** (⌘H) and **Hide Others** (⌥⌘H), and the **Window** menu has **Minimize** (⌘M), **Zoom** and the list of windows.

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

## Move between the parts of the window

Press F6 to move the keyboard focus to the next part of the window, and Shift+F6 for the previous one. The order is editor, panel, secondary side bar, status bar, activity bar, primary side bar. Hidden parts are left out. While a program runs in the debugger, F6 pauses it instead.

| Command | Shortcut |
| --- | --- |
| Focus Next Part | F6 |
| Focus Previous Part | Shift+F6 |
| Focus into Primary Side Bar | Ctrl+0, or ⌘0 on macOS |

These commands have no shortcut until you [choose one](shortcuts.md#change-a-shortcut):

- **Focus into Panel**, **Focus into Secondary Side Bar**, **Focus Activity Bar**, **Focus Status Bar** and **Focus Title Bar** go straight to one part. The first two open it if it is closed.
- **Navigate to the View on the Left**, **Right**, **Above** and **Below** move by direction. They visit every editor group on the way.
- **Next Primary Side Bar View**, **Next Panel View** and **Next Secondary Side Bar View** switch between views. Each has a **Previous** counterpart.
- **Close Primary Side Bar**, **Hide Panel** and **Hide Secondary Side Bar** close a part and never open it.

A frame shows what has the focus in the activity bar and the status bar:

| Key | Activity bar | Status bar |
| --- | --- | --- |
| Arrow keys, Home, End | Choose a view | Choose an item |
| Enter or Space | Open the view, or close it if it is open | Run the item |
| Escape | Return to the editor | Leave the item, then return to the editor |

Escape in the Command Palette and other lists returns the focus to the part you opened them from.

The names at the top of the panel and of the secondary side bar have the same keys. Press Shift+Tab in a view until a frame is around its name, then choose another name with the arrow keys. A terminal keeps Tab and Shift+Tab for its shell, unless you [let Tab move the focus](#let-tab-move-the-focus). **Additional Views** is the last item if some names have no room.

Shift+F10, or the menu key, opens the menu of an icon, a name or the header of a view.

Tab and Shift+Tab also reach the buttons at the top of a view, of the panel and of a group of editors, such as **Refresh** in Explorer, and those in the debug toolbar and for the layout in the title bar. The buttons beside each other are one stop. There, ← and → go from one to the next, and Home and End to the first and the last one. Tab comes back to the button that you used last. A frame is around the button that has the keyboard, and its name is below it. Press Enter or Space to use it. A click on such a button leaves the keyboard where it was.

Rows of lists have [buttons too](lists.md#use-the-buttons-of-a-row).

**Focus Title Bar** goes to the menus, or to the first button if there are none. From there Tab goes to the arrows and the search field in the middle, and to the buttons for the layout. A separate window has a title bar of its own, and the command goes to the one of the window that you use.

The header of a view that shares its bar with others is a stop for Tab as well: Open Editors, Outline and Timeline in Explorer, Graph in Source Control, Test Coverage, the lists of Run and Debug, and the views of extensions. With the keyboard in a header, use these keys:

| Key | What it does |
| --- | --- |
| Enter or Space | Open or close the view |
| ←, → | Close the view, or open it |
| ↑, ↓ | Go to the previous or next header |
| Shift+F10 | Open the menu of the header |

### Use the views of extensions

An extension can add its own icon to the activity bar, or its own tab to the secondary side bar or the panel. The icon or tab is there as soon as the extension is installed. The extension starts when you open a view that needs it.

Several views can share an icon. They stand one above the other, each with a header. Click a header to close or open its view, and drag the edge between two open views to resize them. The number on the icon adds up what all its views report. The headers also have [keys](#move-between-the-parts-of-the-window).

In a panel above or below the editors, the views stand side by side. A closed view there is a narrow column with an arrow and an icon. If the panel is too narrow for all of them, scroll sideways.

Right-click a header, or choose **…** at the top of the bar, to choose which views to show. At least one of them stays. The buttons of a view appear while you point at it or use it. Turn on `workbench.view.alwaysShowHeaderActions` to keep them in place.

You can [move views](#move-views-to-another-place) to the side bars, to the panel and below other views. The workspace remembers which ones are open and how large they are. Views that you hide stay hidden in every workspace.

Each view has commands in the Command Palette. **View: Show** followed by the name of the icon opens all of its views. In the panel, the same command closes the panel again if these views have the focus. A view says so if its extension provides no data for it.

Views that an extension adds to Explorer, Source Control, Run and Debug or Testing stand below the built-in ones, and most of them start closed. They work like the views above, but you can hide all of them. They go along when you move their container, and you can also move one of them on its own.

Open Editors, Outline and Timeline in Explorer, Repositories and Graph in Source Control, and the four lists of Run and Debug can leave their place too. In another place they have a header, a menu and buttons like every other view.

A view with nothing in it can show a text with buttons and links from its extension, for example a button to sign in. Extensions can also add such buttons to Explorer when no folder is open, to Source Control when there is no repository, to Run and Debug, and to Testing when there are no tests. Dimmed buttons can't be used right now. A link to a web page asks before it opens your browser.

Tab goes from button to button and from link to link. Press Enter or Space to use one.

To open a view, run its **Show** command or type `view ` and its name in [Quick Open](quick-open.md).

In your own shortcuts, `view.` followed by the ID of a view and `.visible` tells whether that view is on the screen. `activePanel`, `activeViewlet` and `activeAuxiliary` have the ID of what is open in the panel and in the two side bars.

### Move views to another place

Each part of the window can show almost every view. For example, put the terminal in a side bar, Explorer in the panel, or Problems beside the terminal.

Drag an icon, a tab or the title of a side bar to another bar. A line shows where it goes. Drag it along its own bar to change the order. You can also drag the header of a view: onto a bar to give it a place of its own, or onto another view to put it before or after that one. An icon or a tab dropped on a view brings all its views along. Wait above an icon for a moment to open it while you drag. This also works with files, tabs and terminals.

A closed side bar or panel opens if you hold a view for a moment near the edge of the editors where it belongs.

Without the mouse, right-click an icon or a tab and choose **Move To**, then **Primary Side Bar**, **Secondary Side Bar** or **Panel**. The arrow at the top of a side bar moves what is open to the other side bar.

To move one view, run **View: Move View**, or **View: Move Focused View** for the one you work with. Choose a new entry in one of the parts, or an icon or tab that takes the view in. **Move View…** in the menu of a header does the same. Extensions takes no other views. The files in Explorer and the changes in Source Control stay where they are, and all other views can move on their own.

| Command | What it does |
| --- | --- |
| **View: Reset Focused View Location** | Return the view you work with to where it belongs. **Reset Location** in the menus does this for a view, an icon or a tab. |
| **View: Reset View Locations** | Return everything to where it belongs. |
| **View: Move Panel Views To Secondary Side Bar** | Move all tabs of the panel. |
| **View: Move Secondary Side Bar Views To Panel** | Move them back, with everything else that is there. |

Moved views keep their content and their shortcuts. For example, the shortcut of the terminal opens it wherever it is. A part that has lost its last view closes.

To change the order of views that share an icon or a tab, use these keys with the keyboard in one of them. On macOS, press ⌘K instead of Ctrl+K.

| Keys | What they do |
| --- | --- |
| Ctrl+K, then Up or Left | Move the view one place towards the start |
| Ctrl+K, then Down or Right | Move the view one place towards the end |

The places and the order belong to your profile, so all its windows and folders share them. An open window follows at once.

### Hide icons and numbers

Right-click an icon or a tab and choose **Hide** to take it out of its bar. At least one stays. The views are still there: **View: Show** followed by the name opens them, and the icon is back as long as they are open. **Keep** in its menu makes it stay.

A right-click anywhere on a bar lists everything that belongs there, with a check mark for what the bar shows. Choose an entry without a check mark to bring it back.

**Hide Badge** in the same menu hides the number on an icon or a tab. **Show Badge** brings it back. **View: Reset View Locations** changes neither.

### Hide buttons

Right-click a button in the header of a view, above the editors, in the debug toolbar or among the layout buttons of the title bar. The menu lists all buttons of that place, with a check mark for those that show. **Hide** takes the button away, and a click on an entry without a check mark brings one back. With the keyboard, [go to a button](#move-between-the-parts-of-the-window) and press Shift+F10.

Hidden buttons are at the top of the **…** menu beside the others. If there was no such menu, one appears. Buttons above the editors leave their room to others that had none.

The buttons on the rows of Source Control and of its graph can hide too. Three dots then appear on the row, with what is hidden. In the results of a search, a hidden button is gone until **Reset Menu**, and one of them always stays.

**Reset Menu** brings back all buttons of one place, except on the rows of Source Control, and **View: Reset All Menus** those of every place. The choice belongs to your profile, so all its windows follow at once.

**Configure Keybinding** in the same menu shows the shortcuts of the command, where you can [change them](shortcuts.md#change-a-shortcut).

### Let Tab move the focus

Tab indents text in an editor. Press Ctrl+M, or ⌃⇧M on macOS, and it moves the focus to the next control instead. Shift+Tab goes back. This also works in terminals, notebook cells and separate editor windows. The status bar shows **Tab Moves Focus** until you press the keys again or click that text.

Tab still accepts an open suggestion and goes to the next field of a snippet. In a file you can't change, Tab always moves the focus.

Set `editor.tabFocusMode` to `true` to start each window this way. In your own shortcuts, `editorTabMovesFocus` tells whether the mode is on.

## Arrange the window

Run **View: Customize Layout…**, or click its button at the end of the layout buttons in the title bar. The list shows or hides each part, and chooses its place. It stays open, so you see each change at once. The button **Restore Defaults** at the top of the list returns to the usual places.

Most of these choices are also in **View → Appearance** and in the Command Palette. The commands below have no shortcut until you [choose one](shortcuts.md#change-a-shortcut).

### Side bars and activity bar

**View: Toggle Primary Side Bar Position** moves the primary side bar and the activity bar to the other edge of the window. The secondary side bar changes places with them.

The activity bar can also go into the side bars. Right-click it and choose **Activity Bar Position**:

| Value of `workbench.activityBar.location` | Where the icons are |
| --- | --- |
| `default` | At the edge of the window. The secondary side bar has the names of its views at the top. |
| `top` | In a row at the top of each side bar. |
| `bottom` | In a row at the bottom of each side bar. |
| `hidden` | Nowhere. **Focus Activity Bar** brings them back to their last place. |

With `top` and `bottom`, the [Accounts](accounts.md) button and the gear move to the title bar. So does the menu button if `window.menuBarVisibility` is `compact`. With `hidden`, the title bar has no button for accounts or settings. Use the Command Palette for them.

| Setting | What it does |
| --- | --- |
| `workbench.sideBar.location` | Put the primary side bar at the `left` or `right` edge. |
| `workbench.activityBar.compact` | Set to `true` for small icons and a narrow bar at the edge of the window. |
| `workbench.activityBar.autoHide` | Set to `true` to hide the icons or names in a side bar with a single view. The activity bar at the edge of the window stays. |
| `workbench.activityBar.iconClickBehavior` | A click on the icon of the open view closes the side bar (`toggle`), or goes to the view (`focus`). Icons inside a side bar always go to the view. |
| `workbench.statusBar.visible` | Set to `false` to hide the status bar. **View: Toggle Status Bar Visibility** changes it too. |
| `workbench.layoutControl.type` | Choose the buttons in the title bar: one for each part (`toggles`), one with a menu (`menu`), or one for each part and one for **Customize Layout…** (`both`). |

### Large secondary side bar

**View: Maximize Secondary Side Bar**, or the button at the top of the bar, gives the secondary side bar the room of the editors, the panel and the primary side bar. **View: Restore Secondary Side Bar** brings them back. So does Ctrl+W (⌘W on macOS), opening a file, and opening the panel or the primary side bar. The workspace remembers it.

| Setting | What it does |
| --- | --- |
| `workbench.secondarySideBar.defaultVisibility` | How the bar starts in a folder that you open for the first time, if an extension has a view for it: open (`visibleInWorkspace`), large (`maximizedInWorkspace`) or closed (`hidden`). `visible` and `maximized` also count for windows without a folder. |
| `workbench.secondarySideBar.forceMaximized` | Set to `true` to make the bar large when a window starts and when you close the last editor. |

### Cards

Set `workbench.experimental.modernUI` to `true` for the look that VS Code calls Modern UI. The side bars, the panel and the editors are cards with round corners then, with gaps between them. Drag a gap to change the sizes of the cards beside it. The active tab goes over into its editor.

For less room between the cards, choose **Layout Density → Compact** in the menu of the gear, or in **View: Customize Layout…**.

| Setting | What it does |
| --- | --- |
| `window.density.layout` | `compact` leaves only a line between the cards. |
| `workbench.experimental.modernUIEditorTabStyle` | The tabs of editors: `connected` joins the active one to its editor, and `pill` gives each tab a round background. |
| `workbench.experimental.modernUIUppercaseViewHeaders` | Set to `true` to write the titles of views and the names of the panel's tabs in capitals, as they are without cards. |
| `workbench.sizeCustomizations` | Round corners and gaps in pixels. |

```json
"workbench.sizeCustomizations": {
  "panels.cornerRadius": 4,
  "editorArea.cornerRadius": 0,
  "panels.spacing": 8
}
```

`panels.cornerRadius` is for all cards, from `0` to `8`. `primarySideBar.cornerRadius`, `secondarySideBar.cornerRadius`, `activityBar.cornerRadius`, `toolsPanel.cornerRadius` (the panel) and `editorArea.cornerRadius` are for one of them. `panels.spacing` goes from `0` to `16`. The gaps at the edges of the window stay as they are.

Menus and the Command Palette have no frosted glass. Web pages in an editor or a panel have square corners.

### Edges and tooltips

Three dots mark the edges beside the side bars and the panel. Point at an edge between two parts until it lights up, then drag it. The dots fade away while the mouse rests, and come back when it moves.

Drag the edge of a side bar or the panel far enough and it closes. As long as you hold the button, you can also drag it open again. Later, take the place where the edge went and drag it back. If a command opens the part, it has the size from before.

Where two edges meet, you can drag both at once, for example at the corner between the side bar and the panel, or in the middle of four groups of editors. Four groups in two rows and two columns keep their borders in one line: drag one, and the border opposite follows.

Double-click an edge for the usual size. For a side bar, that is 300 pixels, or more if a name in Explorer needs it. The panel gets 40% of the window. Between two views in a side bar, a double click makes both equally high. Where edges meet, it does so for all of them.

| Setting | What it does |
| --- | --- |
| `workbench.sash.size` | How many pixels wide the area is in which you can grab an edge, from 4 to 20. |
| `workbench.sash.hoverDelay` | How many milliseconds pass before an edge lights up. |
| `workbench.sash.autoHideGrippers` | Set to `false` to always show the dots. |
| `workbench.sash.autoHideGrippersDelay` | How many milliseconds the mouse rests before the dots fade away. The default is 2000. |
| `workbench.hover.delay` | How many milliseconds pass before the name of a button, a tab or another item shows. |

### Panel

A panel above or below the editors is as wide as they are. **View: Set Panel Alignment to Justify** gives it the full width below both side bars. With **Left** or **Right** it goes along the side bar on that side only. The choice applies to every workspace.

**View: Toggle Maximized Panel**, or the button in the header of the panel, gives the panel the room of the editors. Use it again to see the editors. They also return when you open a file or close the panel. This works for a panel with the alignment **Center**, and for one at the left or right. The workspace remembers it.

Tabs without room in the header are behind the button **Additional Views** at the end of the tabs. A narrow panel has one button with the name of the open view instead. Click it to choose another.

`workbench.panel.opensMaximized` decides how a closed panel opens: as you left it (`preserve`), maximized (`always`) or not (`never`).

### Names and icons of views

Right-click the header of the panel or the secondary side bar and choose **Show Icons** to save room. Point at an icon to see its name. **Show Labels** brings the names back. The settings are `workbench.panel.showLabels` and `workbench.secondarySideBar.showLabels`.

### Named layouts

Arrange the window in one way to write and in another way to debug, and switch between both. Set `workbench.namedLayouts.enabled` to `true` first.

1. Arrange the bars, the panel and the editor groups as you like them.
2. Run **View: New Layout...** and type a name. The window now uses this layout.
3. Change the window as you go on. The layout keeps every change.
4. Run **View: Switch Layout...** to choose another layout, or **View: Switch to Default Layout** to go back to how the window was before.

| Command | What it does |
| --- | --- |
| **View: Save Layout** | Store the changes now, so that other windows can use them. Without it, they are stored when you switch to another layout or close the window. |
| **View: Rename Layout...** | Give a layout another name. |
| **View: Delete Layout...** | Remove a layout, after a question. If this window uses it, the window goes back to its default layout. |

A layout has the side bars and the panel with their sizes and open views, the place of the panel, the grid of the editor groups, and which views are hidden. It has no files: your editors stay open. If the grid gets smaller, the editors of the groups that go away move to the others. Zen Mode and a maximized editor group end when you switch.

All windows share the layouts, also with other profiles. Each window remembers its own layout for the next start. Two windows can use the same layout at the same time. What one of them stores doesn't replace what the other changed elsewhere in the layout.

### Your own shortcuts

In your own shortcuts, `panelAlignment`, `panelMaximized` and `mainEditorAreaVisible` tell how the window is arranged. `activeNamedLayout` has the ID of the named layout, or `default`. `hasNamedLayouts` tells whether there are any.

## Read messages

A message of the editor or of an extension appears in a corner of the window for 10 to 15 seconds. It waits as long as the mouse is over it, and until you come back to the window. Up to three are visible at a time. Click the arrow to read a long one, or double-click it. A message with buttons shows them at once. Click a button to answer, or the cross to close the message without an answer.

Press Escape to hide messages. They stay in the list of notifications until you clear them.

### The list of notifications

Click the bell at the end of the status bar, or press ⌘K ⇧⌘N on macOS and Ctrl+K Ctrl+Shift+N on Windows. A dot on the bell tells that something is new. Point at it to see how much. The buttons at the top of the list clear all messages, choose who may disturb you, move messages to another corner, and hide the list.

| Key | What it does with a message that has the focus |
| --- | --- |
| Up, Down, Home, End | Go to another message |
| Right, Left | Show or hide the rest of the text and who sent it |
| Space, Enter | Switch between both |
| Tab | Go to the links and the buttons of the message. Enter or Space presses one |
| Shift+Tab | From the first message, go to the buttons at the top of the list |
| Delete, or ⌘Backspace on macOS | Clear the message |
| Escape | Hide the list or the messages |

**Notifications: Focus Notification Toast** gives a message in the corner the focus. With a screen reader, Ctrl+Shift+A (⌘⇧A on macOS) presses the first button of the newest message. **Notifications: Accept Notification Primary Action** does it at any time.

Right-click a message and choose **Copy Text** to copy all of it, even if the end is cut off. The gear leads to the page of the extension that sent it.

### Progress

An extension that works in the background can show a message with a bar and a **Cancel** button. If you hide it, the status bar shows how far the work is. Click there to open the list. A message stays in the list while its work goes on.

### Do not disturb

**Notifications: Toggle Do Not Disturb Mode** keeps messages out of the corner. The bell gets a line through it. Only errors still appear. Everything goes to the list.

To silence a single extension, click the gear of one of its messages and choose **Turn Off Info and Warning Notifications**. **Notifications: Toggle Do Not Disturb Mode By Source...** lists every extension that has sent a message. The choice applies to all windows.

### Choose the corner

| Setting | What it does |
| --- | --- |
| `workbench.notifications.position` | Put messages and their list at the `bottom-right`, `bottom-left` or `top-right`. The bell moves along: to the start of the status bar, or to the title bar. |
| `workbench.notifications.showInTitleBar` | Set to `false` to hide the bell in the title bar. |

In your own shortcuts, use `notificationFocus`, `notificationCenterVisible` and `notificationToastsVisible`.

## Choose what a window starts with

A window opens the editors you had last time. `workbench.startupEditor` decides what you see if there are none:

| Value | Result |
| --- | --- |
| `welcomePage` | The [start page](welcome.md). This is the default. |
| `readme` | The README of each folder, as text. The start page if there is none. |
| `newUntitledFile` | A new file, but only in a window without a folder. |
| `welcomePageInEmptyWorkbench` | The start page, but only in a window without a folder. |
| `terminal` | A terminal in the editor area. |
| `none` | Nothing. |

While no editor is open, the editor area also lists some commands with their current keys. Without a folder, these are the ways to open one. Set `workbench.tips.enabled` to `false` to hide them. **Help: Welcome** shows the start page at any time.

## Get help

The Help menu and the Command Palette lead to these pages:

| Command | What it opens |
| --- | --- |
| **Help: Documentation** | The guide of Code GPUI, in the browser |
| **Help: Keyboard Shortcuts Reference** (⌘K ⌘R on macOS, Ctrl+K Ctrl+R on Windows) | The list of all default shortcuts, in an editor. While you type in a file, these keys revert the selected lines instead |
| **Help: Video Tutorials**, **Help: Tips and Tricks** | The pages of VS Code, in the browser. Not everything in them works here |
| **Help: Search Feature Requests** | What others wish for Code GPUI, in the browser |
| **Help: View License** | The [license of Code GPUI](../LICENSE) and those of everything inside the app, in an editor |

## Edges of letters

On Windows and Linux, `workbench.fontAliasing` decides how the edges of letters are made smooth.

| Value | What you see |
| --- | --- |
| `default` | Thin colored edges, if your system uses them |
| `antialiased` | Grey edges |
| `auto` | Grey edges on a display with a scale of 200 % or more, otherwise as with `default` |

## Reduce motion

Set `workbench.reduceMotion` to `on` to turn off smooth scrolling and the gliding cursor, even if other settings turn them on. Pages of extensions hear about it too, so that they can use fewer animations.

With `auto`, the default, your system decides. These settings count:

| System | Setting |
| --- | --- |
| Windows | **Accessibility** › **Visual effects** › **Animation effects** |
| macOS | **Accessibility** › **Display** or **Motion** › **Reduce motion** |
| Linux | The one of GNOME or KDE for animations, if the desktop tells it to apps |

Set `workbench.reduceMotion` to `off` to always see animations.

## Zoom the window

**View: Zoom In** (Ctrl+=, or Cmd+= on macOS) and **View: Zoom Out** (Ctrl+- or Cmd+-) resize everything in the window by 20% per step, including extension pages. The status bar shows the level while it differs from `window.zoomLevel`. Click it to reset.

Each window has its own zoom, which returns when you reopen the workspace. Turn off `window.zoomPerWindow` to change `window.zoomLevel` for all windows instead. A separate editor window follows the window it came from.

The menus and dialogs of your system keep their size, and so do the three buttons of a window on macOS. **Increase Editor Font Size** makes just the code larger.

## Fill the screen

Press F11, or ⌃⌘F on macOS. While you debug, F11 steps into a function, so use **View: Toggle Full Screen**. The title bar stays visible as long as it has something to show. Run **Hide Custom Title Bar In Full Screen** to hide it.

On macOS, a window in full screen gets a space of its own. Set `window.nativeFullScreen` to `false` to fill the screen in the space where the window is. Such a window is not in full screen at the next start.

## Color the border

On Windows 11, `window.border` sets the color of the thin line around the window:

| Value | Result |
| --- | --- |
| `default` | The `window.activeBorder` and `window.inactiveBorder` colors of your theme. Without them, Windows decides. |
| `system` | Windows decides, whatever the theme says. |
| `off` | No border. |
| A color, for example `#ff8800` | That color. |

## Change the title

`window.title` sets the text that the taskbar and the window list show. The command box shows it as well, once you have changed it. Without `window.commandCenter`, the title bar has it in place of the command box.

```json
"window.title": "${dirty}${activeEditorMedium}${separator}${rootName}",
"window.titleSeparator": " | "
```

Separators disappear when there is nothing beside them. These variables have a value:

- **File** · `activeEditorShort`, `activeEditorMedium`, `activeEditorLong`, `activeEditorLanguageId`, `activeEditorState` and `dirty`
- **Folder of the file** · `activeFolderShort`, `activeFolderMedium` and `activeFolderLong`
- **Workspace** · `rootName`, `rootNameShort`, `rootPath`, `folderName` and `folderPath`
- **Git** · `activeRepositoryName` and `activeRepositoryBranchName`
- **Window** · `appName`, `focusedView` and `profileName`, which is empty for the Default profile

On macOS, right-click the command box or the title in the title bar, or click it while you hold ⌘. A menu lists the file and all folders above it. Choose one to see it in Finder.

The title ends with `[Administrator]` if the app runs with the rights of an administrator on Windows, and with `[Superuser]` on macOS and Linux. A window that [runs an extension you develop](extension-development.md) starts with `[Extension Development Host]`.

Extensions can add variables of their own with the command `registerWindowTitleVariable`. It takes the name for the title and the name of a context key, whose text it shows.

## Choose the title bar, menus and dialogs

Code GPUI draws its own title bar, with the menus, the command box and the buttons for the layout. If you prefer the one of your system, set `window.titleBarStyle` to `native` and start the app again. The bar of the app then stands below it.

Hide that second bar with **Hide Custom Title Bar**, and bring it back with **Show Custom Title Bar**. While it is hidden, one button at the top of the activity bar has all menus. It also goes away by itself when nothing is left in it.

| Setting | Values |
| --- | --- |
| `window.titleBarStyle` | `custom` (default) or `native`. Counts from the next start |
| `window.customTitleBarVisibility` | `auto` (default), `windowed` to hide the bar of the app in full screen, or `never` to hide it whenever the system draws one |
| `window.controlsStyle` | The buttons to minimize, enlarge and close a window. `native` (default) offers the layouts of Windows 11 when you point at the middle one, `custom` doesn't, and `hidden` removes them. Not on macOS |
| `window.menuStyle` | Who draws the menus of a right click: `custom` for the app, `native` for the system, or `inherit` for the one who draws the title bar. `inherit` is the default, and `native` on macOS. Windows and Linux use native menus only with a native title bar |
| `window.dialogStyle` | `native` (default) or `custom` for questions that look like the rest of the app |

In a menu of the app, the arrow keys, Home and End move the selection, Enter runs it, and a letter goes to the next item that starts with it. Escape or a click beside the menu closes it. A menu of the app stays inside of the window and scrolls if it is too long. Dialogs for opening and saving files are always those of the system.

Turn off `workbench.navigationControl.enabled` or `workbench.layoutControl.enabled` to remove those buttons from the title bar. With a native title bar, or in full screen, a right click on the bar of the app does it too. Its menu also has the button for browser tabs, and the bell while messages appear at the top right.

## Not available yet

- Native menus on Windows and Linux together with the title bar of the app.
- One list of windows for several running copies.
- Windows that stay on top on Linux.
- Windows as tabs after a restart. Each one opens by itself, unless macOS makes a tab of every new window.
