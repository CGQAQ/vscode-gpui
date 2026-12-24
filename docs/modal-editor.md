# Editors above the others

Settings, Keyboard Shortcuts and some other pages open in a box above the editors. Your files stay as they are behind it. Press <kbd>Escape</kbd> or click beside the box to close it. The keyboard goes back to where it was.

`workbench.editor.useModal` decides what opens there:

| Value | What opens above the others |
| --- | --- |
| `some` | Settings, Keyboard Shortcuts, their JSON files, Profiles, Running Extensions and the images of a folder. This is the default. |
| `all` | All editors |
| `off` | Nothing. These pages open in tabs. |

Turn on `extensions.allowOpenInModalEditor` to open the page of an extension there too. If you opened it from the Extensions view, the header shows its place in the list. <kbd>Alt+Down</kbd> and <kbd>Alt+Up</kbd> go to the next and the previous extension.

## Move and resize the box

Drag its header to move it, and drag an edge or a corner to resize it. Near the middle of the window it snaps back to the middle. Double-click the header to go back to the usual size, and once more to fill the window. Double-click an edge for the usual size too.

All windows of a [profile](profiles.md) use the same size and place, also after a restart.

## Commands

| Command | Effect |
| --- | --- |
| View: Close Modal Editor | Close all editors in the box |
| View: Maximize Modal Editor | Fill the window, or go back to the size before |
| View: Open Modal Editor in Main Window | Move the editors into a tab each |
| View: Open Modal Editor in New Window | Move the editors into [another window](editor-windows.md) |

The buttons in the header do the same. Right-click the header for a menu with all of them.

If a file in the box has unsaved changes, Code GPUI asks before it closes. When you open another file while the box is open, the box closes and the file opens in a tab. With `all`, the file opens in the box, which then has a tab bar.

Escape first does what it does in the editor. It closes the search, the suggestions or additional cursors, or clears the search of the settings.

While the box has the keyboard, shortcuts for the window behind it do nothing, for example those for the side bar or the Command Palette. Shortcuts of the editor, for saving, closing and zooming still work. With `all`, every shortcut works.

## Videos

The button for the full screen in the player of a [video](sound-and-video.md) shows it in the box. It goes on playing. The same button or <kbd>Escape</kbd> brings it back to its tab. With `off` the player does not have this button.

## Extensions

The API shows the box as one more tab group after the others. Extensions can add buttons and menu entries to its header with the menu `modalEditor/editorTitle`. The conditions in your [keyboard shortcuts](../README.md#preferences-and-keyboard-shortcuts) can use `editorPartModal`, `editorPartModalVisible`, `editorPartModalMaximized` and `editorPartModalNavigation`.

## Differences from VS Code

- The title bar stays usable while the box is open.
- If one of these pages is already open in a tab, that tab is shown.
- The editor in the box can't be split.
- Notebooks, comparisons of texts and pages of extensions can't move into another window. A text file moves alone.
- There is no side bar in the box. VS Code only has one for agent sessions.
- Editors in the box don't open again after a restart. Files with unsaved changes come back in a tab.
