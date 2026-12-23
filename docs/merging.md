# Resolve conflicts in the merge editor

The merge editor shows the two versions of a file next to each other and the result below them. It opens for a conflicted text file in Source Control, with **Git: Open Merge Editor**, and for `code-gpui --merge`.

Shortcuts are for Windows unless noted. On macOS use **⌘** for **Ctrl**.

## What you see

**Incoming** is on the left and **Current** on the right. During a rebase they change places. Their headers name the commit and its branches. A merge from the shell shows the names of the files, with the first one on the left.

The result starts with every change that only one side made. Where both sides changed the same lines, it has the lines of their common ancestor, the base. If the conflicted file has no conflict markers any more, the result starts with that file instead.

A border marks each conflict. It is orange until you have handled the conflict. The scroll bars mark conflicts, too. The three editors scroll together, and the same lines of both sides are at the same height.

The result is a draft. Your file changes only when you complete the merge.

## Resolve a conflict

The row above a conflict has what you can do there:

- **Accept Incoming** or **Accept Current** takes that side. Accept both to have the lines of both, in the order of your clicks.
- **Accept Combination** joins the changes of both sides in the same lines, if that is possible. If both sides added lines, you choose which ones come first.
- **Ignore** says that you don't need this side. When you have accepted or ignored both sides, the conflict is handled.
- **Remove Incoming** and **Remove Current** above the result take a side out again.

You can also type in the result. The row then says **Manual Resolution**, and **Reset to base** brings back the lines of the base. **Undo** takes back what you accepted, removed and typed.

**F7** and **Shift+F7**, or the arrows in the header of the result, go to the next and the previous conflict that is not handled. These commands work with the conflict at the cursor:

- **Merge Editor: Toggle Current Conflict from Left** and **from Right** accept a side or take it out.
- **Merge Conflict: Accept Current Change**, **Accept Incoming Change** and **Accept Both Changes** replace what the result has there.

These are for the whole file:

- **Accept All Incoming Changes from Left** and **Accept All Current Changes from Right** are also buttons in the headers of the sides.
- **Accept All Combination** combines every conflict where that is possible.
- **Reset Result** starts again, with all changes that have no conflict.

**Ctrl+Shift+T** goes from one side to the other.

## Choose a layout

The **…** menu of the editor has these choices. New merges start with your last ones.

- **Mixed Layout** has the result below both sides. **Column Layout** has it between them, with the same lines at the same height in all three.
- **Show Base Top** adds the base above both sides, and **Show Base Center** adds it between them. In columns, **Show Base** adds it at the top. While the cursor is in one side, the base marks what that side changed.
- **Show Non-Conflicting Changes** also marks changes that only one side made. You can take them out of the result like the others.

**Compare With Base** in the header of a side opens a [comparison](comparisons.md) of the base and that side.

## Finish

Click **Complete Merge**, or press **Ctrl+Enter** or **Ctrl+S**. You confirm once more. Then the result is saved, and Git stages the file. After `code-gpui --merge` only the result file is written.

If conflicts are not handled, the question says so. The result then keeps the lines of the base there. A result that still has conflict markers cannot be completed.

**Abort…** closes the draft after a question. The conflicted file and the merge in your repository stay as they are.

## Limits

- Each version can have up to 4 MiB and 100,000 lines of UTF-8 text with consistent line endings.
- **Ignore** cannot be undone with Ctrl+Z.
- Find works only in the result.
- With word wrap, long lines can move the lines of both sides apart.
- The sizes of the editors are fixed.
