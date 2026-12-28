# Review comments

Shortcuts are for Windows unless noted. On macOS use **⌘** for **Ctrl** and **⌥** for **Alt**.

Comments come from extensions, for example for pull requests. To try them without a service, [build the app](../README.md#build-from-source), start it with the test extension and run **Create Review** from the Command Palette. Its comments are gone when you close the window.

```sh
cargo run --locked -- . src/main.rs --extension host/test/review-comments-fixture
```

## Find a comment

**View: Show Comments** opens the list in the panel. It groups the discussions by file. Each one shows its author, age, first line and place, and below that the number of replies. A filled dot on the icon means that it is not resolved.

Click a discussion to open it in its file. Click a file to close or open its group. **Reply** in the menu of a right click opens a discussion and goes to the field for your answer. Extensions can add more to this menu, and buttons to the row.

| Key | Action |
| --- | --- |
| ↑, ↓, Home, End | Select a file or a discussion |
| ←, → | Close or open a file |
| Enter, Space | Open the selected discussion |
| Menu key or Shift+F10 | Open its menu |
| Ctrl+F | Go to the filter |
| Escape | Clear the filter, then go back to the list, then to the editor |

Type in the filter to find text, authors or file names. `*` stands for any text, and `!` in front hides what matches. The button beside it hides resolved or unresolved discussions and sorts by position or by the time of the last comment. The filter and the order stay with the window.

## Write and answer in the editor

Every file that you see has its discussions, also when several editors are open beside each other. A **+** beside a line starts a new one there, and the icon beside a discussion opens or closes it. You can also select text, right-click it and choose **Add Comment**. **Add File Comment** is for the whole file. Ctrl+Enter sends what you typed. The extension decides where comments go, and brings actions such as edit or resolve. Those with an icon show only that: point at it to read its name. The arrow at the end of the heading closes the discussion. A file that is open in two editors shows a discussion in the one you used last. Its icon in the other editor brings it there.

In a comparison, the original has discussions too while both texts are beside each other. In one column, only the changed text has them. The same goes for each file in a list of changed files. A click in the list of comments goes to the side with the discussion if the comparison is in front, or if its file has the cursor in a list of changed files.

A discussion about a cell of a notebook is below the output of the cell. It is always open.

Comments have the picture of their author if the extension gives one. Reactions show their picture or name and how many people chose them. Hold the mouse over a reaction to see who. Click it to add yours or take it back. **Pick Reactions…** also shows those that nobody has chosen.

## Show and hide comments

| Command | Effect |
| --- | --- |
| **Comments: Collapse All Comments** | Collapse the discussions in all files |
| **Comments: Collapse Visible Comments** | Collapse those that you see in the editor: Alt+Backspace, on macOS ⌘Escape, on Linux Ctrl+Escape |
| **Comments: Expand All Comments** | Expand the discussions in all files |
| **Comments: Expand Unresolved Comments** | Expand those that are not resolved and collapse the others |
| **Comments: Toggle Editor Commenting** | Hide comments and their icons in editors, or show them again |

The list has all comments even if editors hide them. Opening one from there shows them again. Zen Mode starts without comments.

**Alt+F9** and **Shift+Alt+F9** go to the next and the previous discussion of a file. In a file with [test coverage](testing.md#see-what-the-tests-ran) they go to lines that no test ran.

| Command | Effect |
| --- | --- |
| **Comments: Go to Next Commented Range**, **Comments: Go to Previous Commented Range** | Select the lines of the next or the previous discussion and expand it: Alt+F10 and Shift+Alt+F10 |
| **Comments: Go to Next Commenting Range**, **Comments: Go to Previous Commenting Range** | Go to the next or the previous lines that can have a comment. With a screen reader: Ctrl+K Ctrl+Alt+Down and Ctrl+K Ctrl+Alt+Up |

**Ctrl+K Ctrl+Alt+C** adds a comment at the cursor.

## Discussions in windows

Set `comments.thread.experimental.style` to `floating`, and open discussions no longer push the lines apart. Each has a small window beside its line, with a line that leads to the code. Drag its title to move it, and its edges to resize it. The next windows get the same width. Two clicks on the title put it back.

The windows scroll along with the text. In a narrow editor and in a text of a comparison that you can't change, discussions stay between the lines.

## Text that you did not send

Collapsing a discussion with an unsent reply, or with a comment that you are changing, asks first. **Discard** drops the text. **Cancel** leaves the discussion open. After **Discard and Don’t Ask Again** nothing asks, and the text is there again when you expand the discussion. A new discussion that you never sent goes away when you collapse it.

## Settings

| Setting | Effect |
| --- | --- |
| `comments.visible` | Show comments in editors. On by default |
| `comments.openView` | When the list opens by itself: with the first file that has comments (`firstFile`, the default), with the first one that has unresolved comments (`firstFileUnresolved`), with every such file (`file`) or `never` |
| `comments.openPanel` | An older setting that counts if `comments.openView` is not set: `openOnSessionStartWithComments`, which is the default, `openOnSessionStart` or `neverOpen` |
| `comments.maxHeight` | Scroll long discussions. When off, a discussion is as high as its comments. On by default |
| `comments.thread.experimental.style` | Where discussions are: between the lines (`inline`, the default), or in windows over the text (`floating`) |
| `comments.collapseOnResolve` | Collapse a discussion when it is resolved. On by default |
| `comments.thread.confirmOnCollapse` | Ask before unsent text is lost with `whenHasUnsubmittedComments`, which is the default, or `never` |
| `comments.useRelativeTime` | Show “2 days ago” instead of the date. On by default |
