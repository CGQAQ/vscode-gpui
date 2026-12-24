# Extensions from the command line

`code-gpui` can list, install, update and remove extensions without a window. This is useful in scripts, for example to set up a new computer. The options, the messages and the exit codes are those of VS Code. The [README](../README.md#open-files-from-the-command-line) explains how to open files.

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

## Whose extensions these are

In a window, extensions belong to the folder or to its [profile](profiles.md#extensions-of-a-profile). The command line has no window, so it works with the extensions [for all profiles](profiles.md#one-extension-for-all-profiles). Every folder and every profile has them.

| Add | To work with |
| --- | --- |
| `--profile NAME` | The extensions of this profile. If it shares them with Default, they are those for all profiles. The profile must exist |
| A folder or a `.code-workspace` file | The extensions of this folder, or of its profile |

An extension that every profile has is updated and removed for all of them, no matter which one you name. A folder or a profile where you had installed it yourself keeps its copy. [Extension profiles](../README.md#share-an-extension-profile) that you approve by name never change, because each of their packages needs your review.

An open window shows a message after such a change. It uses the new extensions after you click **Restart Extensions**. Commands wait for each other, and for a window that is just installing something.

## What it does without asking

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
| 0 | It worked. This includes an extension that was already there, and an update that failed |
| 1 | Something could not be installed, removed or found. The reason is on the error output |

If one of several extensions can't be installed, the others are installed anyway. The last line names those that failed. `--uninstall-extension` stops at the first problem.

## What VS Code has in addition

- `--do-not-sync` isn't there, because Code GPUI doesn't sync extensions.
- `--do-not-include-pack-dependencies` and `--install-builtin-extension` are for the setup of VS Code itself.
