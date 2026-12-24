# Welcome page and walkthroughs

A window without open editors shows the start page: files and folders to open, recent projects, walkthroughs and some keyboard shortcuts. **Help: Welcome** opens the same page in a tab. The box at its end decides whether windows start with it. It changes [`workbench.startupEditor`](window.md#choose-what-a-window-starts-with).

## Walkthroughs

A walkthrough shows step by step what there is. Click one on the start page, or choose one with **Welcome: Open Walkthrough…**.

| Walkthrough | What it is about |
| --- | --- |
| Get Started with Code GPUI | Colors, languages, settings, commands and opening your code |
| Learn the Fundamentals | The terminal, debugging, Git, tasks, editors side by side and shortcuts |
| Get Started with Accessibility Features | Help, sounds, the keyboard and settings for screen readers. **Help: Get Started with Accessibility Features** opens it too |

Click a step, or press ↑ and ↓, to open it. Its buttons do what the step is about. Beside it are the commands with their keys, as they are now. Click one to run it.

A step gets a check mark when you did what it is about, or when you saw it if there is nothing to do. Click the check mark or press Space to set it or take it away. **Mark Done** finishes all steps, and **Next Section** goes to the next walkthrough that is not finished. Escape goes back to the start page, and once more closes the tab. **Alt+F2** shows the steps as [texts to read line by line](accessibility.md#read-something-line-by-line).

The start page shows five walkthroughs, and **More…** shows the others. The bar tells how much you have finished. Point at a walkthrough and click the cross to hide it, or go to the cross with Tab. **Developer: Reset Welcome Page Walkthrough Progress** takes all check marks away and shows hidden ones again.

If you open a folder from a walkthrough, it goes on in the window with that folder.

## Walkthroughs of extensions

Extensions can bring walkthroughs with pictures, drawings, texts and videos. They are in the same lists. **New** marks one that came in the last days and that you have not opened, **Updated** one that has other steps than before, and **Recommended** one that its extension made for files like yours.

After you install an extension, its walkthrough opens. If you are writing in an editor at that time, it opens behind it. Set `workbench.welcomePage.walkthroughs.openOnInstall` to `false` to keep it closed.

Pictures and videos have to be in the extension. For those on the web, you see the description instead. A video opens in a tab.

## Editor playground

**Help: Interactive Editor Playground** opens a page with pieces of code to practice on: several cursors, suggestions, whole lines, new names, formatting, folding, errors, Emmet and types in JavaScript. The text above each one says what to try, with your own keys. Click a piece of code and change it as you like. The languages work there as they do in files.

While no text on the page has the keyboard, ↑ and ↓ scroll it, and Page Up and Page Down go further.

Nothing on the page is saved. It closes without a question and starts again as new. Its errors have wavy lines, but they are not in the Problems list.
