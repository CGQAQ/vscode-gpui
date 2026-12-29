# The command line

`code-gpui` opens files, folders and comparisons, and it can manage extensions without a window. The options have the names of VS Code. `code-gpui --help` lists the most important ones in the same groups.

```sh
code-gpui .
code-gpui --goto src/main.rs:42:5
git diff | code-gpui -
code-gpui --add ../library
```

A value stands behind its option or after an equals sign, so `--profile Work` and `--profile=Work` are the same. Letters can stand together, as in `-rg`. Everything after `--` is a path. An option that Code GPUI doesn't know is a warning, and the rest goes on.

## Files and folders

| Option | What it does |
| --- | --- |
| `-g`, `--goto FILE:LINE:COLUMN` | Opens files on a line. The column can be left out |
| `-d`, `--diff LEFT RIGHT` | Compares two files |
| `-m`, `--merge A B BASE RESULT` | [Merges two versions of a file](#merge-files) |
| `-w`, `--wait` | [Comes back](#wait-for-an-editor) when these files are closed again |
| `-` | Shows what comes in on standard input |
| `--file-uri URL`, `--folder-uri URL` | Opens a `file:` address, a `vscode-remote:` one [on another computer](remote.md), or a folder [that an extension provides](virtual-folders.md). A `.code-workspace` file opens as a workspace. Give `--folder-uri` several times for a window with several folders |
| `--remote NAME` | Opens the paths behind it [on another computer](remote.md). Without a path, the window has no folder |
| `--open-url -- LINK` | Opens a [link into the app](extensions.md#links-to-files), after a question |

**A file that doesn't exist** opens as a new editor with its name. Nothing is on the disk until you save.

**Standard input** goes through a file in the folder for temporary files, and the command prints its name. The editor shows the text while more of it comes. In a Windows console, text in the code page of the console becomes UTF-8. With `--wait` the file is deleted when you close the editor. Without `--wait` it stays.

**Git** can use the app for its own files. It names the missing side of a new file `/dev/null`, or `nul` on Windows, and Code GPUI shows an empty text for it:

```sh
git config --global core.editor "code-gpui --wait"
git config --global diff.tool code-gpui
git config --global difftool.code-gpui.cmd 'code-gpui --wait --diff "$LOCAL" "$REMOTE"'
```

You can name a folder beside the two files of `--diff` or the four of `--merge`. The window then has this folder.

A terminal on another computer has [a command of its own](remote.md#the-code-command-there) for the window that shows it.

## Windows

| Option | What it does |
| --- | --- |
| `-n`, `--new-window` | Always opens a new window. Without an option, a folder gets a window of its own, and a file opens in a window that is already open |
| `-r`, `--reuse-window` | Uses a window that is open already |
| `-a`, `--add FOLDER` | Adds folders to the window that you used last |
| `--remove FOLDER` | Takes folders out of it |
| `--profile NAME`, `--profile-temp` | Opens with a [profile](profiles.md) |
| `--locale NAME` | Uses another language for this start, such as `de` |
| `--password-store basic` | Keeps secrets of extensions in files instead of the [keyring](accounts.md#where-secrets-are-on-linux). Only on Linux |

`--reuse-window` with a file looks for the window that has the folder of this file. If there is none, the file opens in the window that you used last. With a folder, that window changes to the folder. It asks first if this would lose unsaved text.

This takes 1 to 16 files of up to 50 MiB each. It doesn't work together with `--diff`, `--merge` or `--extension`, and on Windows not for files on a network drive. The window has to belong to the same user. If it can't take the files, the command says so and doesn't try again.

Without an option, a file goes to the window with its folder, or to the one that you used last. [`window.openFilesInNewWindow`](window.md#what-comes-back-at-the-next-start) changes this. Without anything behind it, `code-gpui` opens the [windows of the last time](window.md#open-and-close-windows).

`--add` and `--remove` ask before they change the folders of a window. Without an open window the folder simply opens.

## Wait for an editor

With `--wait`, the command ends when you close the files or the comparison that it opened. Saving is not enough. If a file is open twice, it waits for the last of them. Other tabs don't matter. With a folder it waits for the window. If the window can't start, the exit code is not 0.

```sh
code-gpui --wait --goto notes.txt:12
code-gpui --wait --diff before.txt after.txt
```

## Merge files

```sh
code-gpui --wait --merge current.txt incoming.txt base.txt result.txt
```

This opens the [merge editor](merging.md). Choose **Complete Merge** at the end. Only the result is written, and Git is left alone. The result can be a new file. If it exists, it keeps its line endings.

All files have to be UTF-8 text with the same kind of line ending in the whole file, up to 16 MiB and 300,000 lines. The result can't be one of the other three or a link. If a file changes while you work, start again.

With `--wait`, the exit code is 0 after you save the result, and another one if you close or abort.

## Try something without a trace

| Option | What it does |
| --- | --- |
| `--user-data-dir FOLDER` | Keeps settings, history and extensions in this folder. Two folders are two separate apps |
| `--extensions-dir FOLDER` | Keeps only the extensions there |
| `--transient` | Starts with two new empty folders, as if for the first time. The command prints how to come back to them |
| `--disable-extensions` | Starts without installed extensions |
| `--disable-updates` | Doesn't look for [new versions of the app](updates.md) until it closes |
| `--disable-extension ID` | Starts without this one. Repeat it for more |
| `--disable-workspace-trust` | Trusts every folder until the app closes, and remembers none |
| `--skip-welcome` | Shows no welcome page |
| `--skip-add-to-recently-opened` | Leaves the list of recent folders and files alone |

Only use `--disable-workspace-trust` for folders that you know. Their extensions, tasks and settings run without a question.

## Look for a problem

| Option | What it does |
| --- | --- |
| `--status` | Prints the version, the processes and the folders of the running app |
| `--log LEVEL` | Sets the level of all logs: `trace`, `debug`, `info`, `warn`, `error` or `off` |
| `--log ID:LEVEL` | Sets the level for one extension |
| `--verbose` | Also prints the log of the app in the terminal |
| `--inspect-extensions PORT` | Lets a debugger for Node.js connect to the extensions. Without a port it is 9229 |
| `--inspect-brk-extensions PORT` | The same, and the extensions wait for the debugger |
| `--locate-shell-integration-path SHELL` | Prints the script for the [terminal](terminal.md) in `bash`, `pwsh`, `zsh` or `fish` |
| `--version`, `--help` | Print the version, or all options |

If another window has the port already, the next free one is used. The output of the window says so. With the port 0, any free one is used.

To try or test an extension that you write, use [`--extensionDevelopmentPath`](extension-development.md#start-such-a-window-yourself).

## Extensions

`code-gpui` can list, install, update and remove extensions without a window. This is useful in scripts, for example to set up a new computer. The options, the messages and the exit codes are those of VS Code.

```sh
code-gpui --install-extension rust-lang.rust-analyzer --install-extension ./my-tool.vsix
code-gpui --list-extensions --show-versions
code-gpui --update-extensions
```

| Option | What it does |
| --- | --- |
| `--list-extensions` | Prints the ID of each installed extension on a line |
| `--show-versions` | Adds the versions to this list, such as `rust-lang.rust-analyzer@0.3.2700` |
| `--category NAME` | Lists only the extensions of a category. Without a name it prints all categories |
| `--install-extension ID` | Installs the newest release from [Open VSX](https://open-vsx.org/) |
| `--install-extension ID@VERSION` | Installs this version, also an older one, and stays with it |
| `--install-extension FILE.vsix` | Installs a package from your computer |
| `--pre-release` | Installs pre-releases. `ID@prerelease` does so for one extension |
| `--force` | Updates an extension that is already there, or replaces it with an older package |
| `--uninstall-extension ID` | Removes an extension. The path of a package works too |
| `--update-extensions` | Updates all extensions that have a newer version |
| `--locate-extension ID` | Prints where the package of an installed extension is |

Repeat `--install-extension`, `--uninstall-extension` and `--locate-extension` for several extensions. If you use two of these commands at once, only the first one in the order list, install, uninstall, update, locate runs.

### Whose extensions these are

In a window, extensions belong to the folder or to its [profile](profiles.md#extensions-of-a-profile). The command line has no window, so it works with the extensions [for all profiles](profiles.md#one-extension-for-all-profiles). Every folder and every profile has them.

| Add | To work with |
| --- | --- |
| `--profile NAME` | The extensions of this profile. If it shares them with Default, they are those for all profiles. The profile must exist |
| A folder or a `.code-workspace` file | The extensions of this folder, or of its profile |

An extension that every profile has is updated and removed for all of them, no matter which one you name. A folder or a profile where you had installed it yourself keeps its copy. [Extension profiles](install-extensions.md#share-an-extension-profile) that you approve by name never change, because each of their packages needs your review.

An open window shows a message after such a change. It uses the new extensions after you click **Restart Extensions**. Commands wait for each other, and for a window that is just installing something.

### What it does without asking

A window asks before it installs. A command can't ask, so it prints these things and goes on, as VS Code does:

- The extensions that this one needs. They are installed too.
- Publishers from whom you install something for the first time.
- Packages without a signature. Packages from your computer never have one.

The members of a pack are installed too, one after another. A member that isn't on Open VSX or doesn't run here is skipped with a message.

These are refused:

- A package with a wrong signature or checksum
- An extension that needs a newer version of VS Code, or that isn't made for this computer
- An extension that needs another one that can't be installed
- An extension that only has pre-releases, without `--pre-release`

Extensions still run only in [folders that you trust](extensions.md#extensions-that-need-more-than-any-folder). A window checks at the start whether they load. The command can't check that.

`--uninstall-extension` also removes the members of a pack. It refuses if an extension that stays needs one of them. Extensions that are [part of the editor](built-in-extensions.md) can't be removed.

## Exit codes

| Code | Meaning |
| --- | --- |
| 0 | It worked. For extensions this includes an extension that was already there, and an update that failed |
| 1 | Something could not be installed, removed or found. The reason is on the error output |

If one of several extensions can't be installed, the others are installed anyway. The last line names those that failed. `--uninstall-extension` stops at the first problem.

A start with `--wait` also returns 1 if the window can't open, or if a merge closes without a result.

## What VS Code has in addition

Code GPUI accepts these options of VS Code with a warning, so that scripts go on. They do nothing.

| Option | Why |
| --- | --- |
| `--telemetry`, `--disable-telemetry`, `--telemetry-level` | Code GPUI sends no usage data |
| `--disable-crash-reporter`, `--crash-reporter-directory` | It writes and sends no crash reports |
| `--disable-experiments` | It has no experiments |
| `--sync`, `--do-not-sync` | It has no Settings Sync |
| `--agents`, `--add-mcp`, `--agent-plugins-dir`, `--skip-sessions-welcome` | It has no agents and no chat |
| `--enable-proposed-api` | Extensions can always use the proposals that they name |
| `--skip-release-notes` | Release notes only open when you ask for them |
| `--disable-gpu`, `--disable-lcd-text`, `--disable-chromium-sandbox`, `--no-sandbox`, `--ozone-platform` and others | They are for Chromium, which Code GPUI doesn't have |
| `--prof-startup` | **Developer: Startup Performance** shows how long a start takes |

The commands `chat`, `agent`, `tunnel` and `serve-web` don't exist. `tunnel` and `serve-web` would make the editor reachable from other computers or a browser. If a file or folder has such a name, it opens.

`--do-not-include-pack-dependencies` and `--install-builtin-extension` are for the setup of VS Code itself.
