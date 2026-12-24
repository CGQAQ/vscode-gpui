# Workspace trust

A folder from the internet can contain settings and tasks that run a program when you open it. Code GPUI therefore asks whether you trust a new folder. Without your trust it opens in **Restricted Mode**. You can read and edit files there, and nothing in the folder runs by itself.

In Restricted Mode these things are off:

- Extensions that don't say that they [support Restricted Mode](extensions.md#extensions-in-restricted-mode), and those that the folder brings along
- Tasks and debugging
- Git
- The settings of the folder

## Trust a folder

Choose **Trust Workspace** in the question at the start if you know who wrote the files. To change your answer, click **Manage** in the [bar below the title](window.md#know-that-a-window-is-restricted), click **Restricted Mode** in the status bar, or run **Workspaces: Manage Workspace Trust**. The page shows what works and what doesn't. Click **Trust**, or press Ctrl+Enter on Windows and Linux or ⌘Enter on macOS. The same keys take the trust away again.

Taking it away starts the extensions of the window again and closes their panels. Only those that support Restricted Mode stay. Your text stays. Other windows with this folder follow at once.

The decision belongs to the folder itself, not only to its path. If somebody puts another folder in its place, that one starts in Restricted Mode.

## Trust many folders at once

The page lists all folders and workspace files that you trust. Everything in a trusted folder is trusted too. If you keep your own projects in one folder, click **Add Folder** and choose that one. **Trust Parent** does the same for the folder around the one that is open.

| To do this | Do that |
| --- | --- |
| Choose another folder for a row | Double-click it, or press Enter |
| Remove a row | Click **×** or press Delete. On macOS press ⌘⌫ |
| Keep one folder in Restricted Mode although the folder around it is trusted | Open it and click **Don't Trust** on the page |

Bold rows are the reason why this window is trusted.

A folder that you trusted before this page existed appears in the list when you open it the next time. It only counts for itself until you click **Don't Trust** and **Trust** once.

## Files from other places

A trusted window asks before it opens a file from a folder that you don't trust. This happens with files that you choose in a dialog, drop into the window or pass on the command line. **Open in Restricted Mode** opens the file in a new window. If you choose **Open**, this window doesn't ask again.

A command that waits for its files, such as `code-gpui --wait`, opens them without a question.

## Files on other computers

On Windows, a path such as `\\server\share` leads to another computer, which learns your user name when the path opens. Code GPUI asks before it opens such a path. **Always Allow** adds the computer to `security.allowedUNCHosts`. Folders with a drive letter open without a question.

This doesn't limit extensions or programs in the terminal.

## Settings

These go in your user settings. A folder can't change them.

| Setting | Default | What it does |
| --- | --- | --- |
| `security.workspace.trust.enabled` | `true` | `false` turns Restricted Mode off. Every folder is trusted then, also one from a stranger, and its settings and tasks can run code without a question. It counts for windows that open from then on |
| `security.workspace.trust.untrustedFiles` | `prompt` | `open` files from other places without a question, or open them in a `newWindow` in Restricted Mode |
| `security.workspace.trust.emptyWindow` | `true` | Trust a window without a folder |
| `security.restrictUNCAccess` | `true` | Ask before something opens from another computer. Windows only |
| `security.allowedUNCHosts` | `[]` | Computers that need no question. Write only the name, such as `server`. Windows only |

**Workspaces: Configure Workspace Trust Settings** shows those about trust. [The question at the start and the bar](window.md#know-that-a-window-is-restricted) have settings too.
