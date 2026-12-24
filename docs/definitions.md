# Definitions and references

Put the cursor on a name and go to where it is defined, or look at the places without leaving your file. A language extension has to know the language.

| Keys | Command |
| --- | --- |
| F12, or Ctrl+click | **Go to Definition** |
| Ctrl+K F12, or Ctrl+Alt+click | **Open Definition to the Side** |
| Alt+F12, or Ctrl+Shift+F10 on Linux | **Peek Definition** |
| Ctrl+F12 | **Go to Implementations** |
| Ctrl+Shift+F12 | **Peek Implementations** |
| Shift+F12 | **Go to References** |

Use Cmd instead of Ctrl on macOS. The Command Palette also has **Peek References**, and commands to go to and peek at declarations and type definitions. Right-click a name and choose **Peek** for the same view, or open **Go** › **Peek** in the menu bar.

## Look at several places

With more than one place, a view opens below the line. It shows a file on the left and all places on the right.

| Keys | What they do |
| --- | --- |
| Up, Down, Home, End, Page Up, Page Down | Select a place and show it on the left |
| Left, Right | Close or open the places of a file |
| Enter, or a double-click | Go to the place |
| Ctrl+Enter, or Ctrl+click | Open it to the side |
| F4 and Shift+F4 | Go to the next or previous place and take the view along |
| Ctrl+K F2 | Switch between the list and the text on the left |
| Esc | Close the view |

You can select and copy the text on the left, but not change it. Double-click it to open the file there. Drag the lower edge or the line in the middle to change the size.

The view belongs to a file in the main window. In a separate window, a list of the places opens instead.

## Choose what happens

| Setting | Default | What it does |
| --- | --- | --- |
| `editor.gotoLocation.multipleDefinitions` | `peek` | What to do with several definitions. `peek` opens the view. `goto` goes to the first one. `gotoAndPeek` does both. |
| `editor.gotoLocation.alternativeDefinitionCommand` | `editor.action.goToReferences` | The command that runs when the cursor is on the definition already. An empty text runs none. |
| `editor.definitionLinkOpensInPeek` | `false` | Opens the view after Ctrl+click, also for one place |
| `editor.stablePeek` | `false` | Keeps the view open after Esc and after a double-click in its text |
| `editor.peekWidgetDefaultFocus` | `tree` | Starts in the list. `editor` starts in the text. |

Declarations, type definitions, implementations and references have the first two settings as well, such as `editor.gotoLocation.multipleReferences` and `editor.gotoLocation.alternativeReferenceCommand`. All of them can be set for one language.

With `goto`, the status bar says which place you are at. Press F12 for the next one until you move the cursor or press Esc.

If an extension takes long to find a place, Esc stops it. Your own shortcuts can use `editor.cancelOperation` with `cancellableOperation` in `when`.
