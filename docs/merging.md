# Resolve conflicts in the merge editor

The merge editor shows the two versions of a file next to each other and the result below them. It opens for a conflicted text file in Source Control, with **Git: Open Merge Editor**, and for `code-gpui --merge`. If you open the file itself, **Resolve in Merge Editor** in its lower right corner opens the merge editor. A file with conflict markers also has [actions of its own](built-in-extensions.md#conflicts-in-a-file).

Shortcuts are for Windows unless noted. On macOS use **⌘** for **Ctrl**.

## What you see

**Incoming** is on the left and **Current** on the right. During a rebase they change places. Their headers name the commit and its branches. A merge from the shell shows the names of the files, with the first one on the left.

The result starts with every change that only one side made. Where both sides changed the same lines, it has the lines of their common ancestor, the base. If the conflicted file has no conflict markers any more, the result starts with that file instead.

A border marks each conflict. It is orange until you have handled the conflict. The scroll bars mark conflicts, too. The three editors scroll together, and the same lines of both sides are at the same height.

Both sides and the base have hovers, [color boxes](colors.md), inlay hints and the marks of extensions if the language or the extension knows their text. The result has all of this after you save it and open the file.

The result is a draft. Your file changes only when you complete the merge, or when you close it and choose to save.

## Resolve a conflict

The row above a conflict has what you can do there:

- **Accept Incoming** or **Accept Current** takes that side. Accept both to have the lines of both, in the order of your clicks.
- **Accept Combination** joins the changes of both sides in the same lines, if that is possible. If both sides added lines, you choose which ones come first.
- **Ignore** says that you don't need this side. When you have accepted or ignored both sides, the conflict is handled.
- **Remove Incoming** and **Remove Current** above the result take a side out again.

You can also type in the result. The row then says **Manual Resolution**, and **Reset to base** brings back the lines of the base. **Undo** takes back what you accepted, removed, ignored and typed, also while the cursor is in one of the sides.

**F7** and **Shift+F7**, or the arrows in the header of the result, go to the next and the previous conflict that is not handled. These commands work with the conflict at the cursor:

- **Merge Editor: Toggle Current Conflict from Left** and **from Right** accept a side or take it out.
- **Merge Conflict: Accept Current Change**, **Accept Incoming Change** and **Accept Both Changes** replace what the result has there.

These are for the whole file:

- **Accept All Incoming Changes from Left** and **Accept All Current Changes from Right** are also buttons in the headers of the sides.
- **Accept All Combination** combines every conflict where that is possible.
- **Reset Result** starts again, with all changes that have no conflict.

**Ctrl+Shift+T** goes from one side to the other.

**Ctrl+F** looks through the text with the cursor: the result, a side or the base. Only the result can be changed, so there is no Replace in the others.

## Choose a layout

The **…** menu of the editor has these choices. New merges start with your last ones.

- **Mixed Layout** has the result below both sides. **Column Layout** has it between them, with the same lines at the same height in all three.
- **Show Base Top** adds the base above both sides, and **Show Base Center** adds it between them. In columns, **Show Base** adds it at the top. While the cursor is in one side, the base marks what that side changed.
- **Show Non-Conflicting Changes** also marks changes that only one side made. You can take them out of the result like the others.

Drag the edges between the editors to give one of them more room. A double click on an edge makes the editors beside it equal. The sizes stay for other merges and after a restart, until you choose another layout.

**View: Toggle Word Wrap** wraps long lines in all editors. The lines stay beside each other.

**Compare With Base** in the header of a side opens a [comparison](comparisons.md) of the base and that side.

**Open File** in the header of the result, or in the **…** menu, opens the conflicted file in an editor of its own. **Merge Editor: Open Base File** opens the base there. You cannot change the base.

## Finish

Click **Complete Merge**, or press **Ctrl+Enter** or **Ctrl+S**. You confirm once more. Then the result is saved, and Git stages the file. After `code-gpui --merge` only the result file is written.

If conflicts are not handled, the question says so. The result then keeps the lines of the base there. A result that still has conflict markers cannot be completed.

**Abort…** closes the draft after a question. The conflicted file and the merge in your repository stay as they are.

## Close and go on later

If you close a merge that you have changed, you can save it first. **Save** or **Save with Conflicts** writes the result into the file and stages nothing. Git still has the conflict, so you can open the merge editor again. It then starts with the text that you saved. If you had chosen to delete the file, or its file mode, choose that again. After `code-gpui --merge`, saving finishes the merge like **Complete Merge**.

If you have changed nothing but conflicts are left, you are asked before the merge closes. **Close and Don't Ask Again** turns this question off for your profile. **Merge Editor: Reset Choice for 'Close with Conflicts'** turns it on again.

If you close the window or the app, there is no question. The merge opens again with the folder, with your result and with the conflicts that you have handled. If Git has no conflict in the file any more, you get the result as an untitled text. A merge of `code-gpui --merge` does not come back.

## Files that both sides renamed

If both branches gave a file a new name, Source Control has one entry for it. Click it and choose **Keep Both**, **Keep Current Only…** or **Keep Incoming Only…**. The last two ask before they delete the other file. The choice is staged and not committed.

If one side also changed the text, Git writes the changes of both into both files. Then choose **Open Files** first, solve the conflicts in the file that you want to keep, save it and choose again.

Close other editor windows with these files first. During a rebase, or if Git isn't sure about the names, each name has an entry of its own. Open the file that you want, and choose **Stage Changes** for it and for the entry with the old name. **Stage All Merge Changes** does this for all.

## Files that one side deleted

Choose **Keep Result** or **Delete File** in the merge editor. If the file is gone from the disk, **Create File** writes it again. If the sides only differ in whether the file can be run as a program, choose **Current** or **Incoming** for that.

## Settings

| Setting | Default | What it does |
| --- | --- | --- |
| `git.mergeEditor` | `true` | A click on a file with conflicts in Source Control opens the merge editor. Otherwise it opens the file. VS Code has this off at first. |
| `mergeEditor.diffAlgorithm` | `advanced` | `advanced` marks whole words and keeps related lines together. `legacy` looks for the fewest changed lines, so one conflict can become several. |
| `mergeEditor.showDeletionMarkers` | `true` | Shows a bar where the base or one of the sides has less text. |

Open merges follow a change of these settings. Conflicts that you have handled stay handled. `advanced-external` and `advanced-wasm` do the same as `advanced`.

The settings of editors count here too, such as those for [space and scroll bars](scrolling.md) and for [selections](selecting.md).

## Limits

- Each version can have up to 16 MiB and 300,000 lines of UTF-8 text with consistent line endings.
- You see the base and the sides, but you cannot change them.
- Pictures, links and other files without text have no merge editor. Put the right file in place and choose **Stage Changes**. **Git: Abort Merge** takes back the whole merge.
