# Install extensions

Extensions come from [Open VSX](https://open-vsx.org/) or from a file on your computer. The [guide to the Extensions view](extensions.md) has the filters, commands and settings. This page tells what happens when you install, update or go back to another version.

An extension can read your files and run programs, like any other program that you start. Only install extensions that you trust.

## Install from Open VSX

1. Open Extensions with Ctrl+Shift+X (⇧⌘X on macOS). Type a name or an ID such as `dracula-theme.theme-dracula`. You can also paste the link of a page in the Marketplace of VS Code. Only the ID in it goes to Open VSX.
2. Click a row to read about the extension. This installs nothing.
3. Click **Install**. Check the publisher, the version and the place where it will be installed, then confirm.

[Microsoft lets only its own products use its Marketplace](https://code.visualstudio.com/docs/supporting/faq), so some extensions are missing here. The same ID on Open VSX can belong to another publisher. Check the name.

Code GPUI takes the package for your system, or the one for all systems. It checks the SHA-256 sum and the manifest, and the signature if Open VSX has one. The question names packages without a signature and pre-releases. A valid signature doesn't say that an extension is safe.

If the extension needs others, a question lists them before they are downloaded. The members of a pack are a choice: **Download for Review** takes them along and **Skip Members** doesn't. One installation can have up to 12 packages with 1 GiB together.

The new package replaces the old one only after the extension host has loaded it. If that fails, the old one stays.

## When extensions restart

A new extension starts at once, and so does one that you turn on. The others keep running, with their pages and terminals, and your tasks, tests and programs that you debug go on too.

In these cases, all extensions restart. This closes their pages and terminals. Save custom editors, and stop tasks, notebook cells and programs that you debug first.

- You update, disable or uninstall an extension.
- The new extension adds something that Code GPUI reads only at a start. This is rare. Examples are a language for the app, models, and items in the status bar that its manifest describes. Extensions for the web need this too.
- The folder is on another computer, is virtual, or is in Restricted Mode, or you use an [extension profile](#share-an-extension-profile).

The question before an installation says which case it is. **Code GPUI** in Output names the reason if a new extension needs the restart.

## Install from a file

Choose **Install VSIX for Workspace…** in the **…** menu above the view, or drop a `.vsix` file on it. Such a package has no signature.

**Load Extension Directory…** and **Load from VSIX…** in the same menu, and `--extension PATH` on the command line, load an extension only until the window closes. Use them for an extension that you are writing. The view lists these under **Loaded for Session**.

To install without a window, see [the command line](command-line.md#extensions).

## Where an extension is installed

At first, an extension belongs to the folder where you install it. Open the folder again and it is there. If you move the folder, install it again. A [profile](profiles.md#extensions-of-a-profile) can have extensions for all its folders, and one extension can be [in every profile](profiles.md#one-extension-for-all-profiles).

**Disable** keeps the package and its settings but doesn't load it. Extensions that need it stop too. Removing a pack leaves its members.

## Install another version

Open the page of an extension and choose **Install Another Version…**. Type a version to filter the list. **Load More Versions…** gets older ones. The list has only versions that run here, and marks pre-releases.

The extension then stays on this version and doesn't [update itself](extensions.md#extensions-that-update-themselves). An extension that is off stays off.

## Where the files of an extension are

Code GPUI unpacks a package once, into the folder `unpacked` of its data folder, and the extension runs from there in every window. So it starts faster the next time, and it finds what it downloaded into its own folder, such as a language server. Packages with the same content share a folder.

A folder that nobody has used for 30 days goes away, and comes back when you need it. If you uninstall an extension and install it again, it starts with fresh files. If the data folder can't be written, the extension runs from a temporary folder until the window closes, and **Code GPUI** in Output says why.

## Go back without a network

**Restore Cached Version…** on the page of an installed extension brings back a version that you had before. Code GPUI checks the package again without asking a server. For a signed package it uses the key from the time of the download, so it can't know whether the key has changed since. The other extensions that it needs have to be installed.

Code GPUI keeps up to three earlier versions of an extension, and 24 packages with 512 MiB in all. The oldest go first. Uninstalling an extension removes its versions. A new extension profile starts without any.

## Update all extensions

**Extensions: Update All Extensions** first shows which IDs it sends to Open VSX, then the new versions. Nothing changes before you confirm the second list. It can update 12 packages with 1 GiB at a time. It takes pre-releases only for extensions that you [switched to them](extensions.md#choose-a-version).

If a file can't be written, Code GPUI brings the old packages back. If another program changed one of the files meanwhile, that file stays and a message names it. A power cut can leave a part of the update. Updating several extensions at once needs a disk that knows hard links.

## Recommended extensions

With an empty search, the view shows what the folder recommends. This comes from `recommendations` in `.vscode/extensions.json` of each folder and from `extensions` in the workspace file. `unwantedRecommendations` in one of them takes an extension off the list for all folders. The list alone sends nothing to Open VSX.

The view reads the first 128 folders and shows up to 100 extensions. It leaves out links and files over 128 KiB. See [Recommend extensions](extensions.md#recommend-extensions) to change the list.

## Share an extension profile

An extension profile is a named set of packages for several folders. You approve each change to it in every folder. It is older than the [profiles](profiles.md) with settings and shortcuts, and works in the Default profile and in those that share its extensions.

1. In a trusted folder, run **Extensions: Switch Extension Profile…**.
2. Choose **Create Empty Extension Profile…** or **Create from Current Extensions…** and type a name.
3. Check the packages and choose **Approve and Switch**.

Choose the same name in another trusted folder to use the set there. **Workspace Only** goes back to the extensions of the folder.

What you install, update, turn off or remove changes the set for all folders. Another folder asks you to approve the change before it loads the set again. Code GPUI compares the IDs, the versions, the SHA-256 sums and which extensions are off. Extensions for the session, trust and settings are not part of the set.
