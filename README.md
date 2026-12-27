# Code GPUI

A native editor for exploring VS Code compatibility on macOS and Windows. Rust and GPUI own the workbench, buffers, keyboard handling and terminal. Node.js runs the Code - OSS 1.150.0 extension host on demand. Extension panels, sidebar views and custom editors use WKWebView on macOS and Microsoft Edge WebView2 on Windows.

**Status** This is a working prototype. The [roadmap](ROADMAP.md) tracks workbench methods exercised by integration tests and a direct RPC client. [Desktop workflows](ROADMAP.md#native-workbench-checklist) and [individual extension APIs](host/README.md#compatibility) still have gaps.

![GPUI workbench showing a Rust file in the native editor](docs/editor.png)

## Try the local build

On Windows, follow the [source build instructions](#build-from-source) to launch the [example extension](examples/workbench-extension). In a trusted checkout, press **Ctrl+Alt+I** in a saved file to open the Document Inspector beside it. Use **Ctrl+Shift+P** for the Command Palette, **Ctrl+Alt+B** for the secondary sidebar and **Ctrl+W** to close the active editor.

On macOS, launch the bundled app with the same example from this directory.

```sh
"dist/Code GPUI.app/Contents/MacOS/code-gpui" . src/main.rs --extension examples/workbench-extension
```

When the trust prompt appears, choose **Trust Workspace** if you trust this checkout. The example extension starts after that approval.

1. Select a word, press **⇧⌘P**, and run **GPUI: Uppercase Selection**. You can also right-click the selection to run the command. Undo with **⌘Z**.
2. Press **⌥⌘I** or choose **GPUI: Inspect Active Document** from the editor’s **…** menu. Select different text in the file, return to the inspector and press **Refresh**.
3. Run **Show Open Documents** to try a native tree view. Click a row to switch to its document. In extension trees, hover over a row for inline actions or right-click it for more commands. The header can also show extension actions and a **…** menu. In trees that support multiple selections, **⌘+click** on macOS or **Ctrl+click** on Windows toggles a row. **Shift+click** selects a range. If the extension supports drag and drop, drag a selected row to move the selection to a target or to empty space for a root drop.
4. Open a saved `.txt` file. Type `TO` and run **Trigger Suggest** to complete `TODO: `. **Format Document** trims trailing whitespace in plain text files.

## Open files from the command line

Use `--goto` (`-g`) to open one or more files at a specific line and optional column. Lines and columns start at 1. Columns count UTF-16 code units. Quote paths that contain spaces. Use `--diff` (`-d`) with exactly two existing files to open a read-only comparison.

```sh
code-gpui --goto src/main.rs:42:5 "src/other file.rs:9"
code-gpui --diff before.txt after.txt
```

A file without a folder opens in a window that is already open, or in a new one for its parent directory. [`window.openFilesInNewWindow`](docs/window.md#what-comes-back-at-the-next-start) changes this, and `--new-window` (`-n`) always opens a window. Without any arguments, the [windows of the last session](docs/window.md#open-and-close-windows) return. Use `code-gpui .` for the current directory. Comparisons use restored edits when available and otherwise decode the files on disk. Each side is limited to 16 MiB of text and 100,000 lines. Use `--` before paths that start with a dash. Run `code-gpui --help` for the options. The guide to [the command line](docs/command-line.md) explains all of them, such as `--add` for another folder in an open window, `-` for standard input, and how to install extensions without a window.

### Choose a window from the shell

Use `code-gpui --new-window .` (`-n`) to request a separate workbench. On macOS, Linux and Windows, `code-gpui --reuse-window --goto src/main.rs:42` (`-r -g`) looks for the closest open single-folder workspace containing the file. Supply an explicit folder or `.code-workspace` file for an exact match. With `--wait`, each caller waits only for its requested editors.

Reuse accepts 1–16 existing local text files of up to 16 MiB each and 32 MiB together. The receiving window must belong to the same user and data profile, with matching extension mode. Changes to trust or the selected profile can prevent reuse. Detached editors, custom editors, merge inputs, `--diff`, `--merge` and `--extension` are unsupported for reuse.

On Windows the launcher uses a local named pipe. The logon session and integrity level must match. Network shares, mapped network drives, device paths, alternate data streams and reparse points are excluded. With no matching window, Windows checks for UTF-8 or a supported byte order mark before starting a new one.

If no matching window exists, the file opens in the window that you used last. Without any window, and with `--wait`, Code GPUI starts a new one. If a recipient rejects an operation or the connection fails after sending it, the command reports an error without repeating the request.

### Merge files from the shell

Run `code-gpui --wait --merge current.txt incoming.txt base.txt result.txt` to review a three-way merge. The short form is `-w -m`. The window opens in the result’s parent folder. Resolve the conflicts and choose **Complete Merge**, then **Save Result**. Only the result file is written. The command leaves the Git index alone.

The result can be new. An existing result supplies its line endings and UTF-8 format. The draft comes from the three inputs. Each file and the draft must be UTF-8 text with consistent LF or CRLF endings, up to 4 MiB and 100,000 lines. Use a distinct output path without a symbolic link.

With `--wait`, saving the reviewed result returns success. Aborting or closing without saving returns a nonzero status. Canceling the confirmation keeps the draft and caller open. If a file changed during review, abort and reopen the merge with the current files.

### Wait for an editor from the shell

Use `--wait` or `-w` to keep the calling command open until the requested files or comparison close. For example, `code-gpui --wait --goto notes.txt:12` opens line 12. Use `code-gpui -w --diff before.txt after.txt` to wait for a comparison.

With `--wait`, each invocation starts a new workbench by default. Closing one split of a requested file keeps the caller waiting while another linked view remains. Unrelated tabs can stay open. A folder-only invocation waits for the window. Saving alone does not release the caller. A failed launch returns a nonzero status. Asynchronous custom editors have 60 seconds to open initially. There is no timeout for editing.

## Load or install an extension

1. Press **⇧⌘X** to open the [Extensions sidebar](docs/gallery.png). Search by name, type an exact ID such as `dracula-theme.theme-dracula`, or paste a Microsoft Marketplace extension link.
2. Click an extension row to preview it, or press **Enter** in the search field to preview the first result. **Details** shows the README. **Extension Info** lists the identifier, license, categories and VS Code engine requirement when available. Open **Changelog** to read release notes for the selected version. The editor keeps both documents open while you switch sections. Click another row to reuse the preview, or press **⌘W** to close it.
3. Click **Install** in the list or the preview. Check the publisher, version, source and workspace, then choose **Install for Workspace** if you trust the extension.
4. Press **Esc** in the search box to see installed extensions. Click the gear button of one, or right-click it, for actions such as **Uninstall**. To update a package, choose **Check for Updates** in the **…** menu above the view, and then **Update** on its row. You can also install a newer local VSIX directly.

Type **@** for filters. `@installed`, `@enabled`, `@disabled` and `@builtin` list extensions on your computer without using the network. `@popular`, `@recentlyPublished`, `@category:` and `@id:publisher.name` search Open VSX. Add words to narrow a list, such as `@installed clangd`. Press **Enter** to preview the first match. The [guide to extensions](docs/extensions.md) lists all filters and explains how to check for updates.

Choose **Disable** in the menu of an installed extension or on its details page to stop loading it in the selected extension profile. Confirm the extension host restart. The package and settings stay in place, including through updates. Extensions that require it are also suspended. Choose **Enable** to restore it. Other windows using a named profile must review its changed set on restart.

Required extension dependencies are resolved in batches. Approve the IDs before downloading from Open VSX, then review the full package set. The installer waits for the host to report the expected versions before replacing your old copy. This checks registration. Some features can still fail when activated.

**Extension packs** offer their missing members separately. Choose **Download for Review** to include them or **Skip Members** to continue without them. Each new batch of requirements or nested members gets its own review. If a member is unavailable, retry with **Skip Members** and use **Extension Info** to open installed members or search Open VSX for individual IDs. Each install can stage up to 12 packages totaling 1 GiB. Disabling or removing a pack leaves its optional members installed.

The catalog is [Open VSX](https://open-vsx.org/). [Microsoft limits Marketplace access to its own products](https://code.visualstudio.com/docs/supporting/faq), so some extensions will be missing. Search terms go to Open VSX as you type. For a Marketplace listing link, Code GPUI extracts the extension ID locally and sends only that ID to Open VSX. Check the publisher on Open VSX even when the ID matches.

The installer selects a package for your platform or a universal package at the listed version. It checks the archive's SHA-256 digest and manifest, verifies the registry signature when provided and identifies unsigned or pre-release packages in the prompt. A valid signature does not establish that the extension is safe.

![Preview of an extension beside the results of a search](docs/extension-details.png)

Opening a preview does not install or activate the extension. For search results, the app requests metadata, a README and a supported icon for the selected version from Open VSX. The sidebar lists installed packages once, with other loaded extensions under **Loaded for Session**. Local previews use the package’s own files and can show PNG icons up to 1 MiB and 1024 × 1024 pixels. README previews support Markdown up to 512 KiB and common HTML formatting tags. The native renderer displays relative PNG images from the selected extension folder or VSIX. It reads up to 32 sources, with limits of 1 MiB and 1024 × 1024 pixels per image, 4 MiB and 4,194,304 pixels in total. Standalone HTTPS images appear as clickable captions. External links open only on click.

**Local files** Choose **Install VSIX for Workspace…** in the **…** menu above the view to install from disk, or drop the file on the view. **Load Extension Directory…** and **Load from VSIX…** in the same menu, and each `--extension` argument load extensions for this session only.

Installed extensions live in the Code GPUI profile and load automatically when this folder reopens. Start with `--disable-extensions` to skip them. Moving a workspace or replacing its directory may require reinstalling.

Changing extensions restarts the host and closes its panels and terminals. Save binary editors or wait for their backups, and stop tasks, notebook cells and debugging before changing extensions. With no user extensions, a task or a saved JavaScript or TypeScript file starts the host on demand.

### Share an extension profile

In a trusted workspace, run **Extensions: Switch Extension Profile…**. Choose **Create Empty Extension Profile…** or **Create from Current Extensions…** and give the profile a name. Review the packages and disabled extensions, then choose **Approve and Switch**. In another trusted workspace, select the same name to use that set. Select **Workspace Only** to return to the workspace’s original installation.

Installing, updating, disabling or uninstalling in a named profile changes its shared package set. Other running hosts keep their current versions. Each workspace must approve the changed set before loading it again. Code GPUI checks IDs, versions, SHA-256 hashes and disabled IDs, including changes to an archive whose version stayed the same.

A profile shares installed VSIX packages and enablement. Session extensions, trust, history and settings stay where they are. Existing global extension storage and credential access are unchanged. Switching restarts the extension host. A newly created profile can remain available for another attempt if startup fails.

### Install another extension version

In a trusted workspace, open the extension’s details and choose **Install Another Version…**. Type a version to filter the list, or select **Load More Versions…**. The picker checks platform and VS Code engine compatibility. It labels pre-releases and identifies native or universal packages.

To roll back through Open VSX, select an older release and confirm **Downgrade for Workspace**. If the release has disappeared from Open VSX, check [cached versions](#restore-an-extension-offline). Code GPUI checks the selected version and verifies the package before replacing the installed copy. A failed download or registration leaves the existing copy in place. Disabled extensions stay disabled.

An extension stays on a version that you chose here: it doesn't [update itself](docs/extensions.md#extensions-that-update-themselves). The regular update command still offers newer versions, and local VSIX replacement still requires one.

### Restore an extension offline

Open an installed extension’s details and choose **Restore Cached Version…**. Select a previous version and review the source, hashes, dependencies and disabled status before confirming. Code GPUI checks the package in the selected profile without contacting a registry. Required dependencies must already be installed. Restoring preserves enablement and skips optional pack members.

The cache holds replaced VSIX files and verification records. Signed Open VSX packages are checked with the public key saved at download time. An offline check cannot tell whether that key has since changed. Archives without a receipt have an unknown source.

Each installation keeps up to three earlier versions per extension, with a total limit of 24 archives and 512 MiB. Older entries expire first. Uninstalling removes that extension’s history. New profiles start without cached versions, even when created from existing extensions.

### Update all extensions

In a trusted workspace, run **Extensions: Update All Extensions** or choose **Update All…** in the **…** menu above the view. Review the installed IDs before sending them to Open VSX. The check skips session overrides and selects newer compatible versions, with pre-releases only for extensions that you [switched to them](docs/extensions.md#choose-a-version). Approve any missing dependencies separately, then review the versions, package verification and disabled status together. Cancel before the final approval to keep every installed version.

Code GPUI stages up to 12 packages and 1 GiB per transaction. It checks up to 16 pages per platform for a compatible release. If the scan cannot finish within these limits, update extensions individually. Multiple replacements require hard links on the profile filesystem.

The host must accept the staged set before replacement. If a write fails, Code GPUI attempts to restore the previous files and remove newly added dependencies. If another process changes a file during recovery, Code GPUI leaves that change alone and reports the affected paths and any retained backups. An interruption such as a power loss can still leave a partial update.

### Display language

Language packs for VS Code translate menus, commands, questions and other texts that Code GPUI has in the same words. **Configure Display Language** lists the installed packs. See [Display language](docs/display-language.md) for the texts that change.

Extensions can display translated commands, views and messages, too. Code GPUI uses `CODE_GPUI_LOCALE` when set, then the chosen display language, then `LANG`, then the system locale. For example, use `CODE_GPUI_LOCALE=fr_CA cargo run --locked -- .` to try Canadian French. If a regional translation is missing, the host looks for the base language. An extension with no matching bundle uses its original strings.

### Workspace recommendations

In a trusted workspace, clear the Extensions search to see **Recommended**. Code GPUI reads `recommendations` and `unwantedRecommendations` from each folder’s `.vscode/extensions.json` and the `extensions` section of a saved `.code-workspace` file. An exclusion from any folder applies to the whole workspace. Installed packages and session extensions are hidden from this list.

Select an ID to look it up on Open VSX. Opening the list sends no IDs and installs nothing. The list follows changes to these files. A question in the corner offers to install all of them, and you can [change or hide recommendations](docs/extensions.md#recommend-extensions) from the Extensions view. The sidebar shows up to 100 suggestions from the workspace file and the first 128 folders. Linked files and folder configurations over 128 KiB are skipped.

## Multiple folders

Use **File → Open Workspace from File…** to open a local `.code-workspace` file. To group folders without a file, select several in **Open Folder…** or pass them together on the command line. For example, run `code-gpui ./api ./web`.

Use **File → Add Folder to Workspace…** or right-click a workspace root in Explorer to move it up, move it down or remove it. You can also drag a root above or below another one. Review the proposed paths before applying. Open editors and running terminals stay in this window. Removing a root leaves its files intact. A saved workspace can end up without folders. Otherwise, keep at least one. If you opened a `.code-workspace` file, the change updates its folder list in place. Use **Save Workspace As…** to make a separate copy.

In a trusted window, approval covers the new folder set for this session. In Restricted Mode, folder changes keep the window restricted. Loaded extensions continue running with their existing workspace storage until reload. The new workspace profile controls installed packages and enablement on the next host launch. If the destination already has a live or unsaved recovery session, open it separately to resolve that session first.

[Tasks](docs/tasks.md) and launch configurations can come from any folder or from a saved workspace. Press **F5** to choose a launch target. To start another program while the first is paused or running, click **+** in the Run and Debug toolbar or choose **Debug: Select and Start Debugging…** in the Command Palette. Each launch gets its own group. A compound such as **Compare counters** in the [Counter example](examples/counter-debug#run-two-sessions) starts several sessions in one group.

Press **Ctrl+F5** for **Run Without Debugging**. This asks the adapter to launch with `noDebug` and leaves editor breakpoints intact. Starting the same configuration again prompts before launching tasks or adapters. Set `suppressMultipleSessionWarning` on that configuration to skip the prompt.

The debug toolbar floats above the editor. Drag the grip to move it or double-click the grip to reset its position. Set `debug.toolBarLocation` to `docked`, `commandCenter` or `hidden` for other placements. By default, Run and Debug opens on a breakpoint. Use `debug.openDebug` to open it on the first launch, every launch or only by hand. The status bar opens the launch picker. Configure its shortcut and colors with `debug.showInStatusBar` and `debug.enableStatusBarColor`.

Use the session dropdown or **Debug: Select Debug Session…** to switch stacks, variables and console input. **F5** continues the selected paused program. **Shift+F5** stops the selected session and follows its compound’s `stopAll` setting. **Ctrl+Shift+F5** [starts it again](docs/debugging.md#start-restart-and-leave-a-program). **Debug: Stop Launch Group** ends all members of that launch. **Debug: Stop All Sessions** ends every launch in the window.

A folder launch starts in its own folder by default. A workspace launch starts next to the workspace file and uses explicit names such as `${workspaceFolder:Web}`. Explorer shows folder names in workspace order. Search, Replace and Quick Open include each nested folder once. Relative paths and local file URIs are supported. Reopen the workspace to pick up external edits to its folder list. Trust, installed extensions and recovery are separate from each individual folder.

## Workspace trust

New folders start in **Restricted Mode**. You can browse and edit files and recover drafts. Workspace settings, Git operations, tasks, debugging and the bundled script service wait for approval, and so do extensions that don't say that they [support Restricted Mode](docs/extensions.md#extensions-in-restricted-mode). A local shell you start yourself still runs as your user. Only choose **Trust Workspace** for folders whose authors you trust.

Click **Restricted Mode** in the status bar or run **Workspaces: Manage Workspace Trust** to change your choice, and to see [everything you trust](docs/trust.md). The decision belongs to the workspace and its folder identities and lives in the Code GPUI profile, outside the project. Switching back restarts the extension host and closes its panels and terminals in this window. It preserves text tabs. Other windows for this folder follow at once.

Try [the browser worker example](examples/browser-worker) with **Extensions: Load Extension Directory…**. Select some text and run **GPUI: Count Words in Browser Worker** or **GPUI: Count Words in Blob Worker**. With an empty selection the command counts the whole document.

Browser-only extensions can use ES modules, bundled CommonJS, workers launched from files or Blob URLs, and local assets. Desktop entries take precedence when available. All extensions can read files and run commands with your privileges. Only install extensions you trust. The app leaves your VS Code profile alone. Extension state lives in `~/.code-gpui` by default.

## Open an integrated browser

Run **Browser: Open Integrated Browser** from the command palette. Type an address or something to search for and press Enter. The list below the address has pages from your history and your favorites. Press Cmd+L on macOS or Ctrl+L on Windows to select the address, and Cmd+R or Ctrl+R to reload. The [guide to browser tabs](docs/browser.md) lists all keys, commands and settings, and shows how to open HTML files of your workspace.

Each tab uses a private OS webview with no extension scripts, file access bridge or editor message channel. It accepts HTTP, HTTPS and `about:blank`, opens links for a new window in a tab only after a click, asks before a page saves a file or uses the camera, and closes with the workbench. On macOS pages can't save files or use the camera or microphone. Tabs do not restore on restart.

In a trusted workspace, extensions with the browser API can see tab titles and URLs, receive navigation events and close tabs. Avoid putting secrets in URLs. An extension needs approval to open a page and separate approval to start a tab-specific debugging session. An approved session can inspect tab metadata, reload it or bring it forward.

An approved session can also read the page’s HTML on the site named in the prompt, including its elements, attributes, text and comments. It hears of changes to them and, on Windows, can measure an element. It cannot run scripts, change the page or look inside frames and shadow roots. Text typed into a form is left out unless the page writes it into its HTML. If the tab moves to another site, the extension must ask again.

## Webview workers

Extensions can run a dedicated worker inside a scripted webview. Fetch a bundled script through `asWebviewUri` from an allowed resource root. Start the worker from a Blob URL and revoke the URL after startup. The page policy must allow the resource fetch in `connect-src` and the Blob in `worker-src`. Use `retainContextWhenHidden` to keep the same worker when switching tabs.

The [test extension](host/test/serializer-fixture/worker-panel.cjs) transfers typed arrays, terminates the worker and replaces its page. Messages from an old page are discarded. Module workers and nested imports still need verification.

While you write an extension, run **Developer: Reload Webviews** to load all of its pages again. A page keeps what it saved with `setState`.

## Inline extension webviews

Extensions can place an interactive webview below a line in a text editor. The inset belongs to that pane of a split editor, scrolls with the source and closes when the editor is disposed. It uses the operating system’s webview and the extension’s script and local resource permissions. In a comparison, an inset follows the modified line. It appears in the right pane of a split diff or under the corresponding row in a unified diff. Refreshing the comparison disposes the old inset. The original side and lines outside the rendered preview are unavailable.

## Open the secondary side bar

Open the folder where you installed the extension. Press **⇧⌘X**, select an extension such as **Claude Code for VS Code** and click **Open in Side Bar**. This action appears when the extension contributes an available webview to the secondary side bar. You can keep Explorer or Extensions open on the left. [Several views can share a tab](docs/window.md#use-the-views-of-extensions).

Press **⌥⌘B** or choose **View → Appearance → Secondary Side Bar** to hide or show the right side. Drag its left edge to resize it. Hiding the bar keeps the view alive for the session. The bar can show built-in views alongside extension trees and webviews.

Claude Code may ask you to trust the folder and sign in. Review the folder before granting access. Testing with Claude Code 2.1.346 covered startup through the sign-in screen. Authenticated conversations remain unverified.

### Move a built-in view

Drag an icon in the activity bar or a tab of the panel to another place, or to another bar. You can also right-click it, choose **Move To**, then **Primary Side Bar**, **Secondary Side Bar** or **Panel**. The arrow at the top of a side bar moves what is open to the other side bar. **Hide** in the same menu takes an icon out of its bar.

For example, move Search to the right and leave Explorer on the left, or put the terminal in a side bar. The search field keeps its text and the usual shortcut focuses it at the new place. Your profile remembers the arrangement for all folders. Use **View: Reset View Locations** to restore defaults. Temporary call and type hierarchies stay on the left.

### Move an extension view

Use **View: Move View** to choose a view and its destination. It can go to a place of its own in the panel or in a side bar, or join other views. Use **View: Move Focused View** or right-click the header for one of several views. A live webview keeps its state when it moves. Both side bars can show trees at the same time.

A moved view keeps the name and picture of the place it came from. [More about moving views](docs/window.md#move-views-to-another-place).

## Run tests

Open Testing to discover profiles. With multiple profiles available, run **Test: Select Default Profile**, choose Run, Debug or Coverage, then use **Space** to select one or more profiles and **Enter** to save. The workspace remembers your choices. **Test: Configure Test Profiles** opens the selected provider’s configuration when available. Rerunning a previous run uses its original profiles.

Choose the flask in the Activity Bar or **View: Show Testing**. Expand a suite, use its play button or run **Test: Run All Tests**. Click a test with a source location to open it, or to see why it failed. **Test Results** in the panel shows the output and all messages. The [testing guide](docs/testing.md) lists keys and settings and explains the filter. Extensions can provide debug and coverage profiles. Choose **Test: Show Run History** to revisit up to 32 completed runs in this session. Select **Rerun These Tests** or **Back to Live Results**. The palette also offers **Test: Rerun Failed Tests from Last Run**.

Choose **Start Continuous Run** in Testing for extensions that support it. Use the circular arrow on a suite or test to narrow the scope. Shift-click to choose profiles. **Stop Continuous Run** ends the subscription. Cancelling an individual test run leaves the subscription active.

### Inspect test coverage

In a trusted workspace, run **Test: Run All Tests with Coverage** using an extension with a coverage profile. **Test Coverage** opens below the tests with the folders, files and functions of the report. Select a file to open it. For a saved local file matching the run, the line numbers show what ran and what didn’t. **Test: Toggle Inline Coverage** colors the code as well. Use **Test: Go to Next Uncovered Line** and **Test: Go to Previous Uncovered Line** to step through misses. The [testing guide](docs/testing.md#see-what-the-tests-ran) explains the view and its settings.

**Test: Close Test Coverage** removes the view and the colors. **Test: Open Coverage** brings them back. Detailed coverage follows the latest retained, non-continuous run. Editing a covered file, rerunning or removing the provider invalidates old results. Rerun after saving.

### Filter coverage by test

Choose **Test: Filter Coverage by Test** to see the files covered by a specific test. **Test: Filter Coverage by Test in Active Editor** lists the tests covering the current file. Confirm a test to update the highlights or choose **All Tests** to return to the full report. Escape leaves the current filter in place.

The test extension must report which tests covered each file. Individual highlights also require details for the selected test. The workbench keeps whole-run totals separate from the filtered report.

## Configure workspace tasks

Use **Tasks: Configure Task** to open a task definition or add a shell, process or detected task in a trusted folder or saved workspace. [Configure a default build or test task](docs/tasks.md#configure-tasks) and review the change before saving. Execution requires separate approval.

### Review folder-open tasks

In a trusted workspace, **Tasks: Manage Automatic Tasks** lists [folder-open tasks](docs/tasks.md#review-folder-open-tasks). Review one, skip pending tasks or disable prompts. Each run still needs approval.

## Break in generated code

Open a generated source from the current stack or **Debug: Open Loaded Script…** and press **F9** on the line to toggle a breakpoint. Set a condition, hit count or log message if the adapter supports it. The read-only tab follows locations reported by the debugger.

The adapter must supply a positive `sourceReference`. Breakpoints stay with the session when you close the tab. Unloading the source or ending the session clears them. They are never saved as file breakpoints.

## Review a debug terminal

A debugger can ask to run a program in the integrated terminal or in [the terminal of your system](docs/debugging.md#run-a-program-in-a-terminal). In a trusted workspace, review the executable, individual arguments, working directory and environment changes. Approve the launch once or decline. Each request requires its own approval. The working directory must be inside the workspace. The debugger receives the process ID, and extensions cannot read this terminal through terminal data events.

Stop the debugging session to close its debug terminals. Cleanup covers the terminal process group on Unix and the process tree on Windows. Programs that detach themselves can outlive the terminal. An external terminal stays open and gives the debugger no process ID. Shell-interpreted argument lists and removal of `SHELL` on Unix are unsupported. On Windows use an executable directly.

## Choose a terminal profile

Run **Terminal: Create New Terminal (With Profile)** or click the arrow beside the terminal’s **+** button. To change the default for future shells and splits, run **Terminal: Select Default Profile**. Existing sessions keep their original settings. Select **System Default** to return to the system shell. Extension profiles have their own picker and cannot be selected as the default.

In user settings, configure `terminal.integrated.profiles.osx`, `terminal.integrated.defaultProfile.osx` and `terminal.integrated.env.osx`. On Windows replace `osx` with `windows`. For example, on macOS you can add a login shell.

```json
{
  "terminal.integrated.profiles.osx": {
    "Login zsh": { "path": "/bin/zsh", "args": ["-l"], "env": { "PAGER": "less" } }
  },
  "terminal.integrated.defaultProfile.osx": "Login zsh"
}
```

Use an absolute executable path, a command on PATH or a list of fallback paths. Arguments are literal strings in an array. Use a string for an environment value or `null` to remove it. Paths support `${userHome}`, `${env:NAME}` and a leading `~/`. Workspace and folder settings cannot choose shell commands or environments. Restricted Mode uses the system shell without these overrides.

## Use a terminal

The [terminal guide](docs/terminal.md) lists the commands and their keys: scroll, select and copy, run a recent command again, run text and files from an editor, rename and join terminals, choose where they start, and set up the list beside them.

## Use a terminal in an editor

Run **Terminal: Create New Terminal in Editor Area** or **Terminal: Create New Terminal in Editor Area to the Side**. To keep a running process, use **Terminal: Move Terminal into Editor Area** from the panel or **Terminal: Move Terminal into Panel** from its tab. The process, scrollback and input stay with the same terminal.

If a program still runs in the terminal, Code GPUI asks before you close its editor. **Terminal: Kill the Active Terminal Editor** closes it from the keyboard. Task and debug terminals stay in the panel. Shells go on while a window reloads. After a restart, terminals [come back](docs/terminal.md#terminals-that-come-back) with their text and a new shell.

## Use an extension terminal

After a command finishes in an extension-owned Bash or Zsh session, use the lightbulb or press **Cmd+.** on macOS or **Ctrl+.** on Linux to see [terminal quick fixes](docs/terminal-fixes.md). You can insert a suggestion at the prompt. Running a suggested line or opening an HTTPS link requires confirmation.

Use **Terminal: Create New Terminal** or the **+** button to open another private shell. In multi-folder workspaces, choose the starting folder. The active file’s folder is listed first.

Use **Split Terminal** or press **Ctrl+Shift+5** with a terminal focused. On macOS, **⌘\** also splits. The new private shell starts in the folder of the other one. Drag the divider to resize, or double-click it to equalize the two panes. Move between panes with **⌘⌥←** and **⌘⌥→** on macOS or **Alt+←** and **Alt+→** on Windows. **Terminal: Unsplit Terminal** moves the active pane into its own group and keeps the process running.

Press **⌘F** on macOS or **Ctrl+F** on Windows in a terminal to search its output and scrollback. **Enter** goes to the previous match, **Shift+Enter** goes to the next and **Escape** returns focus to the shell. Each split keeps its own query and toggles for case, whole words and regular expressions. Regular expressions use Rust syntax and skip empty matches.

Choose **Extension Profiles…** in the terminal profile picker to use a profile contributed by a loaded extension. In extension-created terminals, hover over a link and press **⌘** or **Control** while clicking to follow it. The regular local shell stays separate from extension link providers.

## Extension prompts and Quick Picks

Extensions can request a modal information, warning or error dialog with additional detail. Choosing a button returns that exact action to the extension, even if two buttons share a label. Dismissing the prompt returns the designated close action when one exists. Modal messages wait their turn alongside extension file and clipboard prompts.

Extensions can update choices while you type, preview the highlighted item and show multiple steps in one prompt. Use the arrow keys to move between matches. Some extensions add a Back button, toolbar actions or buttons next to individual items.

Extension input boxes can select part of an initial value and validate edits as you type. Press **Enter** to submit or **Escape** to cancel. A validation error keeps the box open for correction. Password prompts mask the text and block copying. Only enter sensitive information when you trust the requesting extension. Its validation function can receive edits as you type.

When an extension opens a multi-select Quick Pick, click a row or use **Space** to toggle the highlighted item. Type to filter the list. Checked items stay selected while hidden. **Enter** or **OK** submits the checked items, including an empty list. **Escape** cancels.

### Extension downloads

When an extension requests a temporary download, check the HTTPS origin or local file in the prompt. **Allow Once** covers a single transfer of up to 16 MiB. Use **Cancel** in progress notifications to stop it. The workbench leaves the file closed and removes unchanged temporary copies on normal exit. A forced quit can leave a temporary file behind.

## Use a speech extension

In a trusted workspace, install an extension that supports the proposed speech API. Open the command palette and search for **Speech**. Choose the provider if several are available and review its identity before allowing a session. The extension handles audio and may send audio or selected text to another service.

- **Read Selection Aloud** sends one text selection to the approved provider.
- **Dictate into Editor** listens for up to two minutes. Choose **Finish and Review Dictation** to stop sooner. Check the final transcript and select **Insert** or **Replace Selection**. The editor discards stale results if you change the document, selection or active editor. It can also end by itself when you pause.
- **Listen for a Keyword Once** displays the recognized word. It never runs a command.
- **Check Live Voice Availability** asks the provider whether it is available without starting an audio call.

Use **Cancel Speech Session** or the progress cancel button to stop a session. Listening also stops when the window loses focus. These commands require an independent speech extension. No voice service is bundled. [Settings](docs/accessibility.md#dictate-and-let-a-selection-be-read-aloud) choose the language, the pause that ends dictation, and whether code is read.

## Inspect an MCP server

Run **MCP: List Servers and Inspect Capabilities...** with an extension that contributes a Model Context Protocol server. Select the server and a trusted local folder. If the extension needs to resolve the launch details, choose **Resolve** to see them before deciding whether to start it.

Review the executable, arguments and working directory or the HTTP endpoint. Header and environment values are hidden. A local program runs with your account permissions and can access files and the network. Choose **Start Once** only if you trust the provider and server. HTTPS servers can request a separate one-time approval to share an existing extension account with that endpoint.

The workbench lists tools, resources and prompts, then stops the inspection before showing results. No tools run and no resources or prompts are fetched. Use **MCP: Stop Server Inspection** to cancel or retry an unconfirmed shutdown. Server definitions come from extensions. Workspace `mcp.json`, automatic sign-in and OAuth callbacks are unsupported.

### Authorize an MCP inspection

A headerless HTTPS server can request device sign-in during inspection. Review the metadata address, issuer and requested permissions. Enter an existing **public client ID** or, if offered, use **Register Public Client**. Registration creates a client at the provider and may outlast the inspection. Never paste a password or secret into the public ID field.

Enter the displayed code on the verified provider page, then confirm **Allow Once** to share the access token with the selected server. You can decline at each step. An expired code or rejected client ID offers one retry. Stop the inspection to cancel pending requests. The provider and tokens are discarded when the inspection ends. No account is added to the workbench.

### Use enterprise device sign-in

If your organization provides a public device client for cross-app access, add its issuer and client ID to **User Settings (JSON)**. Use values from your administrator in place of the examples.

```json
{
  "mcp.enterpriseManagedAuth.idp": {
    "issuer": "https://login.example.org",
    "clientId": "organization-public-client"
  }
}
```

When a server requests sign-in, choose **Enterprise Device Sign-In**. Check the issuer, resource server and permissions before continuing. The identity provider must support device sign-in and signed assertions for the resource. Review the separate resource client. Choose **Use Public Client** when offered. Enter a client secret only in the masked prompt for a resource endpoint you recognize and trust. The workbench asks before sending it and does not save it. A final **Allow Once** shares the resource token for this inspection.

This flow runs in the shared extension host. Use it only with trusted extensions. Workspace settings are ignored. The server must specify scopes and one HTTPS authorization server. Standard device sign-in remains available.

## Extension accounts

The **Accounts** button above the gear lists accounts of services that extensions bring. Its menu shows which extensions wait for an account, decides which ones may use it, and signs out. See [Accounts of extensions](docs/accounts.md).

## Compare text embeddings

If an installed extension provides embeddings, run **Compare Text Embeddings...** and choose the provider. Type two short samples, then review the provider, model and amount of text. **Preview Text** shows up to 1,024 characters. **Allow Once** sends both samples to that provider, which may use an external service. Code GPUI displays their cosine similarity. A score near 1 means that the provider gave the samples very similar vectors.

The command uses only the text you type. It does not read open files or the clipboard. Code GPUI includes no model or built-in Chat.

## Workspace identity

With a matching extension installed, use **Workspace: Copy Canonical URI...** to choose the active file or a workspace folder and enter a target scheme. Review the result before approving clipboard access. The workbench leaves the link closed.

Use **Workspace: Compare Edit Session Identities...** to compare two folders or select the same folder again after changing branches. The provider reports a complete, partial, absent or unknown match. The workbench keeps the IDs in memory only for that comparison.

## Check a managed connection

With a resolver extension enabled in a trusted workspace, run **Remote: Check Managed Connection...**. Choose the resolver if prompted. Enter a single target name using letters, digits, dots, underscores or hyphens. Review the extension ID and target before choosing **Check Once**. A resolver can start a process or contact that target.

Code GPUI checks the server’s WebSocket upgrade response and closes the connection. You can cancel from progress. The check times out after 20 seconds. It does not sign in, open a remote folder or apply environment changes returned by the resolver.

## Forward a local port

In a trusted workspace, run **Ports: Forward a Port...** and enter a port such as `3000`, `localhost:3000`, `127.0.0.1:3000` or `[::1]:3000`. Review the destination and choose **Forward Locally** to give the service another address on this computer. The listener binds to `127.0.0.1`. Other apps on this computer can use it. The workbench connects to the chosen service only when a client connects to the listener.

The tab **Ports** in the panel lists your ports, and **Ports: Focus on Ports View** goes there. Its last row forwards another port. The buttons of a port name it, stop it, copy its address, open it in your browser or show it in an editor. Right-click a port to change its local port, or to use `https` for its links. Press **F2** to name the chosen port and **Delete** to stop it. On macOS these are **Enter** and **⌘⌫**.

You can also use **Ports: Copy Local Address...** and **Ports: Stop Forwarding...** from anywhere. Closing the workspace, changing workspace folders or restarting the extension host stops forwarding and closes active connections.

Extension requests show their identifier and need approval. **Use Extension Provider** delegates forwarding to the named provider. Choose it only if you trust that extension with the traffic. Local port attributes can suggest a label or action. Silent and automatic actions still require review. Remote machines, public listeners and automatic port discovery are unavailable.

## Verify a browser connection

In a trusted workspace, use **Ports: Verify Browser Connection...** and choose an active built-in HTTP forward. Check the local address and destination, then select **Verify Once**. A temporary loopback proxy sends one `HEAD /` request through that forward. The notification reports the HTTP status, including redirects and errors. No cookies are sent and redirects are never followed. A response confirms connectivity even if the server rejects HEAD.

The check times out after five seconds. Cancel from progress or stop the forward to end it sooner. HTTPS destinations, extension-managed forwards and remote browser sessions are outside this check. The command leaves browser tab settings unchanged.

## Extension networking

Search for `@id:http.*` in the settings to set `http.proxy` or an `http.noProxy` list for Node extensions. By default the host checks proxy environment variables and uses system certificates. Folder and workspace proxy settings cannot redirect this traffic. Local extension web links using `0.0.0.0` or `[::]` resolve to loopback. Resolving a link leaves it closed. Opening an external site still requires approval.

## Review proxy sign-in

When a Node extension connects through a configured proxy that requests Basic authentication, check the proxy and destination shown in the dialog. Choose **Enter Credentials** only if you trust the extensions in this window and recognize both addresses. Enter the proxy username and password in the masked fields, then choose **Send Once** to retry that connection. Cancel at any step or use the progress control. Changes to the workspace or proxy settings cancel the prompt.

This works for supported HTTPS requests and fetch through an HTTPS proxy or a numeric loopback HTTP proxy. Loopback HTTP sends the credentials unencrypted to the local proxy. Credentials pass through the shared extension host and are not saved by the prompt. A new connection can ask again. MCP inspections do not open proxy credential prompts.

## Use a Kerberos proxy on macOS

In a regular macOS build, you can opt in to a single Kerberos connection through a trusted HTTPS proxy. Edit **User Settings (JSON)** directly. Set `http.proxy` and add the identical proxy URL to `http.proxyKerberosAllowedProxies`. Use a lowercase fully qualified DNS name with an explicit port and no trailing slash or credentials. Replace the example with your administrator’s proxy.

```json
{
  "http.proxy": "https://proxy.example.org:8443",
  "http.proxyKerberosAllowedProxies": ["https://proxy.example.org:8443"]
}
```

Review the proxy, service and destination in the macOS prompt. **Use Once** identifies you to the proxy with your current system identity for this connection. Cancel to decline. Removing the proxy from the list revokes active access. Only use this in a trusted workspace with trusted extensions.

This supports anonymous HTTPS GET and HEAD requests through Node’s global fetch. The proxy must use a publicly trusted certificate and support a single Kerberos exchange. Custom request options, redirects, private certificate authorities, multi-round negotiation and NTLM are unsupported. A listed proxy cannot fall back to the Basic prompt. Verification used synthetic responses without a live Kerberos account.

## Transfer profile preferences

This moves single values. To move a whole profile, see [Take a profile to another computer](docs/profiles.md#take-a-profile-to-another-computer).

In a trusted window, run **Profiles: Export Single Preferences...** or **Profiles: Import Single Preferences...**. Choose **Local File** for a `.code-profile` file, or choose an installed profile provider. For a provider import, enter the provider’s ID for the profile or a URI without credentials, query or fragment. Review which extension will receive the reference before approving the read.

Use **Space** to select individual entries and **Enter** to review them. Nothing starts selected. Check the destination and each value before confirming. A provider may send the selected data to its own service. Imports merge the selected values into the current profile and preserve unrelated settings and comments.

This covers a subset of user settings, small preferences an extension has marked for sync and keyboard shortcuts from `keybindings.json`. Workspace data, secrets, free-form strings, tasks and extension packages stay out of the transfer. A profile file can be up to 2 MiB.

### Transfer extensions

An export lists the installed extensions of the window. The file only gets the names of those that you select, and whether they are off. VS Code uses the same format.

An import lists the extensions of the file that you don't have. If you select some, Code GPUI asks before it looks them up on Open VSX, and again before it installs them. It installs the newest stable versions, up to 12 at a time. Extensions that are off in the file are left out. An import never removes or changes the extensions that you have.

### Transfer keyboard shortcuts

Each shortcut appears as its own entry with its keys, command and condition. An import also names commands that already use the same keys, including chords that start the same way. Two overlapping shortcuts may apply in different contexts, so check the conditions before selecting one.

Selected shortcuts go at the end of `keybindings.json`, where they take precedence over earlier entries. Existing entries and comments stay as they are, and saved shortcuts work without a restart. Shortcuts already in effect are not listed again.

The picker counts the shortcuts it leaves out. These include conditions this editor cannot evaluate, scan codes and any command with arguments except `cursorMove`, since arguments can contain private data. Shortcuts do not transfer between macOS and other systems because their modifier keys differ. If `keybindings.json` is linked or malformed, the other preferences still transfer.

## Find settings and commands with an extension

Run **Search Settings and Commands with Extension...** when a provider is available. Select a provider and enter a query. Review the provider name, use **Preview Text** to check what will be shared, then choose **Allow Once**. Selecting a result filters Settings or the Command Palette. You decide whether to edit a setting or run a command. If the key has no native control, use **Open JSON** to inspect it.

## Preferences and keyboard shortcuts

Press **⌘,** on macOS or **Ctrl+,** on Windows to search built-in and extension settings. Choose **User**, **Workspace** or a folder to see the effective value and where it comes from. In a saved workspace, Workspace settings go into the `settings` block of the `.code-workspace` file. Folder overrides go into that folder’s `.vscode/settings.json`.

Filter by extension with `@ext:publisher.name`, by setting with `@id:editor.tabSize`, by language with `@lang:rust` or by changes in the selected scope with `@modified`. Use **Alt+L** and **Alt+M** to toggle language and modified filters.

With the list focused, move through settings with Up and Down. Left goes to the categories, and **Alt+Left** and **Alt+Right** switch scopes. Enter opens an editor and confirms a value. Delete starts a reset for just the selected scope and language. Escape cancels. Use **Open JSON** for complex objects, multiline values or unsupported constraints.

The [guide to settings](docs/settings.md) lists the categories, filters and commands. It also shows how to [record a shortcut in JSON](docs/settings.md#add-a-shortcut-in-json). With [profiles](docs/profiles.md) you can keep several sets of settings and shortcuts, and give each folder its own. An administrator can [fix some settings for everybody](docs/policies.md) on a computer.

### Share a setting between languages

To change tab size for Rust and Go together, select the target scope and search for `@lang:[rust][go] @id:editor.tabSize`. Press Enter to review the values and sources for each language. Add `@modified` to find overrides already set in that scope. Delete resets only this setting in the selected group.

A single-language override takes precedence over a shared one, even if the shared one is in a more specific scope. The editor keeps an existing group’s order and sorts language IDs in new groups. Use **Language groups** for shortcuts to the first 32 groups in the current scope. Search accepts up to 16 distinct IDs in a group of up to 1,024 bytes. If more than one group has the same languages in different orders, use **Open JSON** to resolve the ambiguity.

### Edit lists and maps

Select a supported list or object in Settings. Press **Enter** to edit an item, **A** to add one or **Delete** to remove a local item. Press **Enter** to apply a field to the draft and **Esc** to back out. Save the draft with **⌘+Enter** on macOS or **Ctrl+Enter** on Windows.

Saving a list replaces the inherited list. A map such as `files.exclude` or `search.exclude` saves only local overrides. Search inherits patterns from `files.exclude`. Set an inherited pattern to false to include those files in Search. Removing a local override reveals the inherited value. **Reset** asks before removing the whole setting at this scope. Use **Open JSON** to resolve duplicate keys or to remove the last entry of a commented map.

The editor supports single-line strings, numbers, booleans and enum choices in lists, declared properties and typed maps. It leaves unsupported sibling values alone and filters sensitive fields and unsafe keys. Use **Open JSON** for other schemas or when resizing a list would discard comments. The controls handle up to 128 entries and 16 KiB per value, with up to 64 declared properties or choices.

### Record a keyboard shortcut

Open **Keyboard Shortcuts** with **⌘K then ⌘S** on macOS or **Ctrl+K then Ctrl+S** on Windows. Search by title, `@command:wrap` or `@source:user`. Press **Alt+K**, or **⌥⌘K** on macOS, to search for keys that you press. Move to a command and press **Enter** to record one or two keystrokes. Press **Enter** again to review matching shortcuts, including chords that start with the same keys. Check the listed conditions. Two bindings may apply in different contexts.

Use **⌘Enter** or **Ctrl+Enter** to save to this profile, **Escape** to cancel or **F5** to reload after an external change. Delete, or ⌘Backspace on macOS, removes or restores one binding. Shift+Delete resets a command. [Keyboard shortcuts](docs/shortcuts.md) explains more keys, all searches and the commands of this page. Resolving conflicts is up to you. The review shows up to 100 conflicts and the operating system can intercept reserved shortcuts.

Use **Preferences: Open Keyboard Shortcuts (JSON)** for custom conditions or arguments. For example, add this two-step shortcut to the profile’s `keybindings.json`. Saved changes reload automatically.

```json
[
    { "key": "cmd+k cmd+u", "command": "workbench.action.files.newUntitledFile" }
]
```

Move by word with **⌥← / ⌥→** on macOS or **Ctrl+← / Ctrl+→** on Windows. Hold **Shift** to select. On macOS, **⌃⌥← / ⌃⌥→** move between parts of identifiers such as `HTTPServer` and `snake_case`. Set `editor.wordSeparators` in Settings to customize word boundaries for a folder or language.

Use `cursorMove` to navigate by logical lines, wrapped rows, visible lines across folds, blank lines or viewport positions. For example, this entry extends the selection down three wrapped rows in the focused editor.

```json
{ "key": "ctrl+shift+9", "command": "cursorMove", "when": "editorTextFocus",
  "args": { "to": "down", "by": "wrappedLine", "value": 3, "select": true } }
```

User shortcuts can override native and extension bindings. Use a leading minus on the command ID to remove a matching binding. [Conditions](docs/settings.md#conditions-for-shortcuts) in `when` can use settings and what extensions set. Scan codes are unavailable.

## Restore local file history

Each save keeps the text of the file. The **Timeline** in Explorer lists these entries. Click one to compare it with the file, or right-click it to read, restore, rename or delete it. **Local History: Find Entry to Restore...** also finds the entries of deleted files.

Entries stay on your computer as plain text. Every workspace shows them. Up to 50 for each file are kept, from files with up to 256 KB. Set `workbench.localHistory.exclude` to leave files out or `workbench.localHistory.enabled` to `false` to stop. **Local History: Delete All** deletes the entries of all workspaces. See [Local history](docs/local-history.md) for all actions, settings and what is left out.

## Save automatically

**File → Auto Save** switches delayed saves on or off in your settings. To save at another time, set `files.autoSave` to `afterDelay`, `onFocusChange`, `onWindowChange` or `off` in user or workspace settings. `files.autoSaveDelay` defaults to 1,000 ms. Automatic saves apply to existing text files and respect conflict checks. They can [skip files outside the workspace or wait until errors are fixed](docs/saving.md#save-automatically).

With matching extensions, set `"editor.formatOnSave": true` and configure `editor.codeActionsOnSave` (for example `{"source.fixAll":"explicit"}`). Manual saves run enabled actions, formatting and extension save listeners. Focus and window saves run actions marked `always`. Delayed saves run listeners only. Custom editors and notebooks keep their own save paths.

The [saving guide](docs/saving.md) covers the rest:

- [Trim whitespace and fix the last line](docs/saving.md#clean-up-text) on every save.
- [Format only modified lines](docs/saving.md#format-on-save), or save without formatting.
- [Compare or overwrite](docs/saving.md#resolve-a-conflict) when another program changed the file.
- [Keep files read-only](docs/saving.md#read-only-files) by pattern, permission or session.

Extensions can request **Save As** for an open file, notebook, custom editor or provider document. Choose a new local filename in the system dialog. A provider document remains open when you save a local copy. Extensions that include untitled files in **Save All** prompt for each unsaved draft and stop on cancellation.

## Recover a workspace

Start Code GPUI again or reopen the same folder to restore text tabs, pins, unsaved drafts, selections, nested editor groups, divider positions and sidebar widths. Closing the last window keeps unsaved text without asking. If other windows stay open, choose **Keep and Close**. **Discard Changes** forgets those drafts. If a file has changed or disappeared, review the recovered buffer and use **Save As** to keep both versions.

One window per workspace can back up edits. Code GPUI checks for text changes every 750 ms and writes a private, unencrypted session file in its profile. Changes since the last successful backup can be lost in a crash. Dirty buffers include their original bytes to prevent overwriting external changes. Sessions are limited to 256 MiB. Terminal processes and undo history are excluded. [Notebooks](docs/notebooks.md#unsaved-changes) have files of their own beside the session. Text custom editors reopen as text.

Custom text editors that support navigation can show the current heading above the editor. Click the heading or open **Go to Symbol in Editor** to preview a symbol with the arrow keys. **Enter** selects the symbol, and **Escape** restores the previous view. **Go to Line** also works in these editors.

Webview tabs and custom editors can display a product icon or an image from their extension. Light and dark variants follow the current theme. Changing the icon keeps the page running, even in a background tab.

Right-click a webview or a custom editor to cut, copy or paste. Extensions can add commands for the element under the pointer with the `webview/context` menu and `data-vscode-context`. A page without scripts keeps the menu of the browser.

In trusted workspaces, extensions that register a webview panel serializer can restore open panels. The session stores up to 16 panels with up to 1 MiB of JSON state each. Closing a panel removes it from the next backup. The extension rebuilds the page and sets its permissions when you reopen the workspace.

In trusted workspaces, editable binary custom editors can also recover unsaved work if the extension supports backups. After 250 ms without another edit, Code GPUI asks the provider to back up the document. Wait for **Keep and Close** before closing or save the file. Reopen the same workspace with the same extension to restore the draft. If the original file changed on disk, saving the draft over it is blocked. Use **File → Save As…** to keep the edited bytes in a separate file. The new file opens in the same tab with the same provider. If the provider is unavailable, the recovery record stays in your profile.

## Open recent files and workspaces

Choose **File → Open Recent**, which lists ten folders and ten files, or press **Ctrl+R** outside the terminal. Search by name or path, then press **Enter** to open the selected item. The Welcome page shows up to four recent items and skips the current project. A different folder or workspace replaces the one in this window and has its own trust check. Press **Ctrl+Enter** on Windows or **⌘+Enter** on macOS to open it in a new window.

The profile stores up to 100 entries in `recent.json`. A temporary text preview joins this list when you keep, pin, edit or save it. Choose **File → Open Recent → Clear Recently Opened…** to clear the list across windows. Your files and open tabs stay in place.

## Manage files in Explorer

Extensions can show badges, colors and tooltips on files in Explorer, on editor tabs, in lists such as Search and Source Control, and on the rows of their own views. A dot on a folder can indicate a decorated child. Set `explorer.decorations.badges`, `explorer.decorations.colors`, `workbench.editor.decorations.badges` or `workbench.editor.decorations.colors` to `false` to hide a particular indicator.

Click a file once in Explorer or Search to preview it in an italic tab. Double-click the file or its tab, edit it, or press **⌘K Enter** to keep it open. Each editor group has one preview. Use **Workbench · Enable Preview** in Settings to turn previews off. **Workbench · Preview From Quick Open** opts Quick Open into the same behavior. A file that another editor group already shows [opens a second view](docs/tabs.md#where-files-open) in the active group.

Press **Ctrl+Shift+E** on Windows or **⇧⌘E** on macOS to focus the tree. Use the arrow keys to navigate and **Enter** to open a file or expand a folder. The toolbar creates files and folders in the selected directory, or beside the selected file. Press **Enter** to finish a name or **Escape** to cancel. **Ctrl+N** or **⌘N** opens an untitled editor.

Use **F2** to rename the selected file or folder. Open text buffers and notebooks, including unsaved edits, follow the new path. Press **Delete** on Windows or **⌘Backspace** on macOS to move it to the Recycle Bin or Trash. Close any affected custom editors before changing their paths. Explorer rejects operations through linked directories.

The [guide to files in Explorer](docs/explorer.md) lists the commands, shortcuts and settings. It explains how to:

- [Sort files, join folders and nest related files](docs/explorer.md#arrange-files).
- [Find the active file](docs/explorer.md#find-a-file-in-the-tree) in the tree or type to go to a name.
- [Search for names](docs/explorer.md#search-for-a-name) in the tree and hide everything else.
- [List open editors, or the symbols of the active one](docs/explorer.md#show-other-views), next to the files.
- [Delete permanently](docs/explorer.md#delete) or skip the question before a file goes to the Recycle Bin.
- [Undo](docs/explorer.md#undo-changes-to-files) what you created, renamed, moved, copied or deleted.
- [Paste or drop files](docs/explorer.md#copy-move-and-drop) from other programs.
- [Copy paths, compare two files or open a terminal](docs/explorer.md#commands-for-a-file) in a folder.

The [guide to lists and trees](docs/lists.md) has the keys that all lists share, and settings for what a click does in them. [Lists, questions and messages of extensions](docs/extension-ui.md) work as in VS Code.

The [guide to breadcrumbs](docs/breadcrumbs.md) explains the row above the text. It leads to the folders of a file, the files beside it and the symbols in it.

An extension can suggest changes such as updating imports when you rename a file. Choose **Inspect Proposed Edits…** to see the locations and replacement text. Return to the review to apply the edits, continue without them or cancel the file operation. Accepted edits open in text tabs.

### Copy or move a selection

Use **⌘-click** on macOS or **Ctrl-click** on Windows to toggle individual rows. Shift-click or use Shift with Up or Down for a range. Use **⌘A** or **Ctrl+A** to select all visible entries and **⌘Space** or **Ctrl+Space** to toggle the focused row where the OS permits.

Choose **Cut** or **Copy**, select the destination folder in this window and choose **Paste**. The usual X, C and V shortcuts work with ⌘ or Ctrl. Dragging onto a folder moves the selection. Hold Option on macOS or Ctrl on Windows while dropping to copy. Copies start right away and get a free name. Before files move by dragging, or if a name is taken, review the proposed names. Select a row to skip it or include it again. Escape cancels.

Moves preserve unsaved text edits and require a shared filesystem. Copies use saved contents. Select up to 128 top-level items. Selecting a folder includes its children. Copying is limited to 10,000 entries, 1 GiB and 128 levels. Workspace roots, the open workspace configuration, linked paths and some open editor types are protected.

### See who changed a line

In a trusted workspace, place the caret on a tracked line. The status bar shows its author and age. Click the author or run **Git: View Commit for Current Line** to see the commit that wrote it, at this file and line, even after a rename. Changes in your buffer show **Not Committed Yet**. Staged lines show **Not Committed Yet (Staged)**.

Use **Git: Toggle Git Blame Editor Decoration** to show a summary beside the primary caret. **Git: Toggle Git Blame Status Bar Item** controls the status bar. The status item starts enabled and the inline label starts disabled. Both use local Git history. Unsaved text stays in the editor process.

Set `git.blame.ignoreWhitespace` to ignore whitespace-only edits. Customize `git.blame.statusBarItem.template` and `git.blame.editorDecoration.template` with `${authorName}`, `${authorEmail}`, `${authorDate}`, `${authorDateAgo}`, `${subject}`, `${hash}` or `${hashShort}`. Set `git.commitShortHashLength` to adjust the short hash. Very large or ambiguous comparisons can leave the line unattributed.

### Review the Timeline

In a trusted workspace, **Timeline** below the Explorer tree shows the history of the active local file. Click its header to open it. Click a Git commit to compare that file with its first parent in a read-only diff. The initial version compares against an empty file. History follows renames detected by Git under local HEAD. Hover over a move to see both paths. A rewrite that Git treats as a new file may start a fresh history. Click an extension entry to run its command, or hover for its source and date.

Right-click a file and choose **Open Timeline** to pin its history without switching editors. The pin button toggles whether Timeline follows the active editor. **Timeline: Show Workspace** pins the history supplied by workspace providers. Use **Timeline: Show Active File** to return. **View: Focus on Timeline** lets you select rows with the arrow keys and press Enter to open a change.

Use **Refresh** in the header to fetch recent changes. Scroll to the end or click **Load More** for older entries. The default page size is 50 per source. Set `timeline.pageSize` to a positive number or `timeline.pageOnScroll` to `false` to load older entries manually. History is limited to 2,000 entries per source.

## Search with an extension

When a compatible extension is installed, run **Search: Find with AI Text Provider...**. Choose one trusted folder and enter your query. Check the provider, folder and text before selecting **Allow Once**. The provider may use an external service. Ordinary searches remain local.

Choose a match to open the file at the selected range. Choosing a suggested keyword asks for separate approval. The workbench limits results to 100 matches and 10 keywords. If a file changed after the search, run it again.

## Open a Search Editor

Choose **Search: New Search Editor** to start with the selected text or **Search: Open Search Editor** to return to the last search. Text that is selected then becomes the new query. From Search in the sidebar, run **Search: Open Results in Editor** or press Cmd+Enter on macOS or Alt+Enter on Windows. The new tab copies your query and filters without applying replacements. To compare searches, use **Search: Open New Search Editor to the Side**.

Each tab searches all folders of the workspace and unsaved text in open files. Change the query, the options or the files to include and exclude to search again. Ctrl+Shift+R searches once more, on macOS ⇧⌘R. Escape stops a search. The buttons of the filters limit it to open editors or add ignored files.

The results are a text. You can put cursors into it, copy, search and fold it, and change it. Double-click a result to open its file, or press F12. F4 and Shift+F4 go to the next and the previous match. A new search writes a new text, and Undo brings the old one back.

Choose **Save** to keep the search and its text in a `.code-search` file. The text can contain unsaved text of other files. Read it before you share the file. If you changed the results and close the tab, a question asks whether to save them.

[Use a Search Editor](docs/search.md#use-a-search-editor) lists the keys and [the settings](docs/search.md#set-up-search-editors).

## Exclude files from Explorer and search

Set `files.exclude` in user, trusted workspace or folder settings. Search and Quick Open also use `search.exclude`. For example, these settings hide generated JavaScript when a sibling TypeScript source exists and omit snapshots from search.

```json
{
  "files.exclude": { "**/*.js": { "when": "$(basename).ts" } },
  "search.exclude": { "**/__snapshots__": true }
}
```

Set a pattern to `false` to override it. Use a leading `!` for exceptions. Set `explorer.excludeGitIgnore` to honor Git ignore rules in Explorer. Search also supports `search.useIgnoreFiles`, `search.useParentIgnoreFiles` and `search.useGlobalIgnoreFiles`. Refresh the tree or rerun a search after editing ignore files.

Turn off **Use Exclude Settings and Ignore Files** for a broader search. Explicit include and exclude filters still apply and version control internals stay hidden. A saved Search Editor remembers this choice.

## Go to files, commands and text

Press **⌘P** on macOS or **Ctrl+P** on Windows for Quick Open. Files that you opened recently come first. The [guide to Quick Open](docs/quick-open.md) lists the keys, prefixes and settings. It explains how to:

- [Go to a file](docs/quick-open.md#go-to-a-file) at a line, or open it to the side.
- [Run a command](docs/quick-open.md#run-a-command) that you used recently, or find one by similar words.
- [Search text](docs/quick-open.md#search-text) while the editor shows each match.
- [Go to a line, character or symbol](docs/quick-open.md#go-to-a-line-character-or-symbol).

## Find and replace in a file

Press **⌘F** on macOS or **Ctrl+F** on Windows to find, and **⌥⌘F** or **Ctrl+H** to replace. The find box counts the matches and has buttons for case, whole words, regular expressions and the selected text. The [guide to the find box](docs/find.md) lists the keys and settings.

## Search and replace across files

Press **⇧⌘F** to find or **⇧⌘H** to replace on macOS, and **Ctrl+Shift+F** or **Ctrl+Shift+H** on Windows. Searches include unsaved text in open editors.

The [guide to Search](docs/search.md) lists the keys and settings. It explains how to:

- [Read the results](docs/search.md#read-the-results) as a list or a tree, and copy, remove or filter them.
- [Replace](docs/search.md#replace) one match, a file, a folder or everything, with or without a review.
- [Take a replacement back](docs/search.md#take-a-replacement-back) in open and closed files.

Replacing saves the files. Before 0.350.0 they stayed open and unsaved.

## Follow a diagnostic through a Quick Fix

Double-click a match in a [Search Editor](#open-a-search-editor). The editor expands the fold containing the match. With Sticky Scroll enabled, enclosing symbols stay above the visible code. Open **Problems**, select a diagnostic and press **⌘+.** on macOS or **Ctrl+.** on Windows to choose an available fix.

A diagnostic tied to a specific revision loses its underline, popover and minimap mark when the document changes, even if the replacement has the same length. The provider can publish a fresh diagnostic for the edited text. Task output without a document revision can still point to a location.

## Filter Problems

Press **⇧⌘M** on macOS or **Ctrl+Shift+M** on Windows, or click the numbers in the status bar. The filter accepts text and patterns such as `*.ts, !**/generated/**` or `@source:rustc`.

The [guide to Problems](docs/problems.md) lists the keys and settings. It explains how to:

- [Read the list](docs/problems.md#read-the-list) as a tree or a table, sort it and follow related places.
- [Filter it](docs/problems.md#filter-the-list) by text, file, source and severity.
- [Go from problem to problem](docs/problems.md#go-from-problem-to-problem) with **F8**.
- [Fix or copy a problem](docs/problems.md#fix-or-copy-a-problem).

## JavaScript and TypeScript

Open a saved JS, JSX, TS or TSX file in a trusted folder to start VS Code's own language extension with the bundled TypeScript 5.9.3. Type a dot after an object or press **Control+Space** for members. Hover, signatures, definitions, references, rename, problems, quick fixes, imports and formatting work with unsaved edits. Each project uses its nearest `tsconfig.json` or `jsconfig.json`. Without one, the extension follows open files and their imports.

The [guide to JavaScript and TypeScript](docs/typescript.md) lists the settings for:

- [Suggestions](docs/typescript.md#suggestions), whole calls and comments for functions.
- [Imports](docs/typescript.md#imports): quotes, paths, order, and what happens when a file moves.
- [Formatting](docs/typescript.md#formatting).
- [Hints in the code](docs/typescript.md#hints-in-the-code): parameters, types, references and implementations.
- [Problems](docs/typescript.md#problems).
- [Projects](docs/typescript.md#projects), another [version of TypeScript](docs/typescript.md#use-another-version-of-typescript) and the [server](docs/typescript.md#settings-of-the-server).
- [Tasks](docs/typescript.md#build-a-project) that build a project or watch it.

To use a different provider, set `"codeGPUI.typescript.enabled": false` in settings and reopen the folder. `--disable-extensions` also disables this extension.

## JSON and JSON with Comments

Open a saved JSON or JSONC file in a trusted workspace to get diagnostics, **Format Document**, **Format Selection** and **Go to Symbol in Editor**. JSONC permits comments. Workspace settings, `tsconfig.json` and `jsconfig.json` use this mode automatically.

Point `"$schema"` at a JSON file or a web address, or add an association to `.vscode/settings.json`. For example, this setting enables suggestions and type checks in `config.json`.

```json
{
  "json.schemas": [{
    "fileMatch": ["config.json"],
    "schema": {
      "type": "object",
      "properties": {
        "enabled": { "type": "boolean", "default": true, "description": "Run locally." }
      }
    }
  }]
}
```

Press **Control+Space** inside the object to complete a property. Hover over its name for the description. For a separate schema, replace the `schema` object with `"url": "./config.schema.json"`. The [guide to JSON](docs/json.md) shows how schemas come from the web, and which places are asked. To turn off the built-in provider, set `"codeGPUI.json.enabled": false` and reopen the folder.

## CSS, SCSS and Less

Open a saved `.css`, `.scss` or `.less` file in a trusted workspace. Type `dis` inside a rule and press **Control+Space** to complete `display`. Accept the property to see value suggestions. Hover over a property for documentation or use **Quick Fix** on a misspelling.

Use **Go to Definition**, **Find All References** and **Rename Symbol** on a local CSS custom property, SCSS variable or Less variable. The built-in service works within the current file. It does not read the stylesheets that a file imports and does not run a compiler. Paths in `@import`, `@use`, `@forward` and `url()` are [links](docs/links.md), and **Control+Space** inside of one suggests files and folders. SCSS and Less use the CSS syntax highlighter.

**Format Document** and **Format Selection** honor indentation and language settings. For example, set `"scss.format.braceStyle": "expand"` to move opening braces to their own lines. Use `"css.lint.unknownProperties": "error"` to report unknown CSS properties as errors. To turn off the bundled service for all three languages, set `"codeGPUI.css.enabled": false` and reopen the folder.

## HTML

Open a saved `.html` or `.htm` file in a trusted workspace. Type `<arti`, press **Control+Space** and accept `article`. Type `>` to insert `</article>` with the caret between the tags. Typing `=` after an attribute name inserts matching quotes. Adjust `html.autoClosingTags`, `html.autoCreateQuotes` or `html.completion.attributeDefaultValue` to change this behavior.

Use **Go to Definition** on a tag to find its partner or on a local `#id` link to reach the target. Set `"editor.linkedEditing": true` to change both tags [while you type in one of them](docs/line-commands.md#names-that-change-together). **Rename Symbol** also updates both. Hover for HTML documentation, use **Go to Symbol in Editor** to navigate the page and run **Format Document** or **Format Selection** to indent it. Press **Control+Space** in the path of an attribute such as `src` or `href` for the names of files and folders.

Inside a `<style>` block or a `style` attribute, complete CSS properties and values, inspect colors or use **Quick Fix** on a misspelled property. **Rename Symbol** can update a CSS custom property in a stylesheet and its uses in inline styles. Inside `<script>` blocks and event handlers such as `onclick`, type `document.` for DOM completions. JavaScript also supports signature help, hover and navigation between calls and local declarations. **Go to Symbol in Editor** lists selectors and functions under their tags.

The names of jQuery are known, too. Function, variable and type names in a script get the colors of your theme, as in a file of their own.

The editor analyzes the current buffer without fetching imports, loading external scripts or running page code. Module scripts keep their own scope. Formatting the page also formats its styles and its scripts, the scripts with the settings under `javascript.format`. To leave them as they are, set `"html.format.contentUnformatted": "pre,code,textarea,style"` or `"html.format.unformatted": "wbr,script"`. To keep suggestions while hiding diagnostics, set `"html.validate.styles": false` or `"html.validate.scripts": false`. Disabling `codeGPUI.css.enabled` or `codeGPUI.typescript.enabled` also disables the corresponding embedded features. Set `"codeGPUI.html.enabled": false` and reopen the folder to disable the full HTML service.

## Emmet

Open a saved HTML file in a trusted workspace, type `ul>li.item$*2`, press **Control+Space** and accept the suggestion to create two numbered list items. Use **Tab** to move through the editable fields. In a CSS rule, `m10` expands to `margin: 10px;`.

Run **Show Emmet Commands** from the Command Palette for actions such as **Expand Abbreviation**, **Wrap with Abbreviation**, **Remove Tag** and **Go to Matching Pair**. To expand directly with **Tab**, set `"emmet.triggerExpansionOnTab": true`. Active suggestions and snippet fields take priority. When no abbreviation matches, Tab indents normally.

Use `emmet.includeLanguages` to map other file types and `emmet.excludeLanguages` to skip languages. To turn off Emmet, set `"codeGPUI.emmet.enabled": false` and reopen the workspace.

## Markdown

Open a Markdown file in a trusted workspace. Press **Cmd+K V** on macOS or **Ctrl+K V** on Windows to preview it beside the editor. **Cmd+Shift+V** or **Ctrl+Shift+V** turns the editor into its preview and back. The preview follows unsaved changes, and both sides scroll together.

A preview shows tables, task lists, images and code with colors. Links open other Markdown files in place, and **Cmd+F** or **Ctrl+F** searches the page. Scripts and insecure content stay blocked until you choose another security level. The [Markdown guide](docs/markdown.md) lists the commands, the levels and all settings.

Use **Control+Space** for path and heading suggestions, **F12** to follow a link, or **F2** on a heading to rename it and update matching links. Set `markdown.validate.enabled` to check references and broken links. To disable the bundled service, set `"codeGPUI.markdown.enabled": false` and reopen the workspace.

## Drop files into an editor

Drag files from Explorer or the system file manager into a text editor to open them, or to its edge to open them in a split. To insert content, hold **Shift** while dropping onto a saved document in a trusted workspace. A hint above the text reminds you of the key. A matching extension decides what to insert. Otherwise, the path of a file in the workspace appears at the pointer, counted from its folder. The list of other ways has the full path. For other files, you get the full path.

The first matching way is used, and a button below the text offers the others. Press **Ctrl+.** (⌘. on macOS) to open the list. `editor.dropIntoEditor.preferences` lists kinds to prefer, such as `uri.path.absolute`. Set `editor.dropIntoEditor.showDropSelector` to `never` to hide the button. Set `editor.dropIntoEditor.enabled` to `false` to open dropped files even if you hold Shift. You can choose all of these for one language.

This also works for files on [another computer](docs/remote.md). Shift-drop gives matching extensions access to the dropped files. Drop up to 64 files at a time. The workbench reads at most 16 MiB of file data per gesture for extensions. Path insertion remains available for larger files.

## Paste with an extension

Run **Paste As...** from the Command Palette in a saved text document. The one-time approval lets matching providers read text, image bytes or the paths and contents of copied files. Paste up to 64 files with a 16 MiB total read limit, or an image up to 16 MiB. Choose an extension action, insert a file path, or use **Insert Plain Text** for text. Press Escape to cancel. **Paste as Text** in the Command Palette uses the native editor directly.

Run **Toggle Automatic Extension Paste** and select **Enable for Session** to let matching extensions handle ordinary paste in trusted, saved documents. Matching providers can also prepare data for selected text you copy or cut. The system clipboard contains the text and a random reference. Prepared items stay in the current extension host and expire on the next prepared copy. If another app strips the reference, only the text remains. The permission resets when the extension host restarts. Run the command again to disable it. Plain text up to 1 MiB is eligible. Larger pastes stay native. Markdown support is part of the app and needs no permission to make [links and images](docs/markdown.md#paste-and-drop) from what you paste. Use `"editor.pasteAs.preferences": ["text.plain"]` to prefer literal text, or set `editor.pasteAs.enabled` to false for a workspace or language to skip automatic handling.

## Read hovers and fix problems

Rest the mouse on a word to read about it, or press **Cmd+K Cmd+I** on macOS or **Ctrl+K Ctrl+I** elsewhere. A lightbulb shows where a fix or another change is waiting. The [guide to hovers and quick fixes](docs/hovers.md) lists all keys and settings.

## Accept code suggestions

Suggestions open while you type in a saved file, or when you press **Control+Space**. Use **↑** and **↓** to select one and **Tab** or **Enter** to insert it. Press **Control+Space** again to read its documentation. The [suggestions guide](docs/suggestions.md) lists all keys and settings, and shows how to complete with **Tab** or see suggestions as grey text.

To try a snippet pack, choose **Extensions: Load Extension Directory…** and select [examples/javascript-snippets](examples/javascript-snippets). Open a saved JavaScript file, type `logpair`, and press **Tab** when the suggestion appears. Type a variable name to change both the label and its value in `console.log("value", value);`. You can also press **⇧⌘P** and run **Snippets: Insert Snippet** to browse snippets by name, including those without a prefix. The [snippets guide](docs/snippets.md) shows how to write your own, put one around a selection and start a file with one.

Use **Tab** and **Shift+Tab** to move between snippet fields. Typing in one field updates linked copies. To try a choice list, type `loglevel` in the same file and accept the snippet. Use **↑** and **↓**, then **Enter** or **Tab** to select a value and advance. You can also click a choice or type your own value. **Escape** closes the list and **Control+Space** reopens it. With the list closed, **Escape** ends snippet editing and keeps your text.

Snippets can transform selections, filenames and other variables while keeping fields linked. For example, `${TM_SELECTED_TEXT/(.*)/${1:/upcase}/}` uppercases a selected line. Invalid or overly expensive variable transforms cancel the edit.

Numbered fields can also transform individual copies when you leave the field. For example, `${1:user-name} → ${1/(.*)/${1:/pascalcase}/}` starts with two linked copies of `user-name`. Type `team-name` and press **Tab** to get `team-name → TeamName`. **Shift+Tab** returns to earlier fields while snippet editing is active. Nested placeholders still use their default text.

## See function parameters

With a matching language extension loaded, type a trigger such as `(` in a saved file, or press **⇧⌘Space** to run **Trigger Parameter Hints**. The popup highlights the current argument and shows its documentation. Use **↑** and **↓** or the arrow buttons to cycle overloads. With `editor.parameterHints.cycle` set to `false`, going past the last overload closes the popup. The popup updates as you edit arguments and move the caret. If a suggestion list is also open, **Escape** closes it first. Press **Escape** again to close the hint. Set `editor.parameterHints.enabled` to `false` to see hints only when you ask for them.

## Navigate and edit brackets

Brackets have a color for their depth, and the pair at the cursor is marked. A red bracket has no partner. To connect pairs with lines, set `editor.guides.bracketPairs` to `true` or `active`. The [brackets guide](docs/brackets.md) lists all settings and colors.

Place the cursor next to a bracket and press **Cmd+Shift+\\** on macOS or **Ctrl+Shift+\\** on Windows to jump to its partner. Inside a pair, this command goes to the closing bracket. Run **Select to Bracket** from the Command Palette to select a pair and its contents.

Press **Cmd+Option+Backspace** on macOS or **Ctrl+Alt+Backspace** on Windows to remove the pair and keep its contents. These commands work at multiple cursors. One undo restores all removed pairs.

## Edit lines and selections

Press **Cmd+/** on macOS or **Ctrl+/** on Windows and Linux to [toggle comments](docs/editor-comments.md) on selected lines. Use **Edit → Toggle Block Comment** to wrap just the selected text.

Use the Selection menu or the Command Palette to [move, copy, sort and join lines, transform text or transpose characters](docs/line-commands.md).

Press **⌘U** on macOS or **Ctrl+U** on Windows to undo the last cursor movement without changing the text. **⌘L** or **Ctrl+L** selects the current line, and pressing it again adds the next one.

To select a long passage, place the cursor at one end and press **⌘K ⌘B** or **Ctrl+K Ctrl+B** to set the **selection anchor**. A blue mark shows where it is. Move to the other end, then press **⌘K ⌘K** or **Ctrl+K Ctrl+K** to select everything between. **Escape** removes the anchor.

Search the Command Palette for **Delete Word**, **Move Selected Text Left** and the other [selection and cursor commands](docs/line-commands.md#cursors-and-selections).

## Indent while typing

New lines, closing brackets and moved lines take the indentation of the block they are in, following the [language's own rules](docs/line-commands.md#indentation-and-brackets). Press **Enter** inside `{}` to open the block, or inside a `/** */` comment to continue it. **Tab** on a blank line goes straight to the block's indentation, and **Backspace** in front of a line's text removes one step. If you type nothing on a new line, your next edit elsewhere removes its indentation.

An opening bracket or quote also gets its [other half](docs/line-commands.md#indentation-and-brackets) at every cursor. Select some text and type one to surround it. To indent existing lines again, run **Reindent Lines** or **Reindent Selected Lines** from the Command Palette.

Search Settings for **Auto Indent**, **Auto Closing** or **Auto Surround** to change this. Set `editor.autoIndent` to `keep` to copy the line above, or to `none` to start every line at the margin.

## Type over existing text

Press **Insert** on Windows and Linux or **⌘⌥O** on macOS to switch to overtype mode. Each character you type then replaces the next one, up to the end of the line. The status bar shows **OVR**. Click it or press the key again to go back. Pasting replaces text too, unless you set `editor.overtypeOnPaste` to `false`. **Enter** and new pairs such as `()` still insert.

The cursor becomes a block in overtype mode, also in [separate windows](#move-a-file-into-another-window) and notebook cells. Search Settings for **Cursor** to choose another shape, a wider line or a cursor that does not blink.

## Navigate with the minimap

Text editors show a minimap on the right. Click to center a section, drag the shaded viewport or scroll over the strip. Each split scrolls independently. Run **View: Toggle Minimap** or press **⌘K Shift+M** on macOS or **Ctrl+K Shift+M** on Windows.

Use `editor.minimap.enabled`, `editor.minimap.side` and `editor.minimap.size` to choose visibility, placement and sizing. Use `proportional` for a scrolling overview, `fit` to compress long files or `fill` to expand short files too. Set `editor.minimap.showSlider` to `always` to keep the viewport visible. Adjust `editor.minimap.scale`, `editor.minimap.maxColumn` or `editor.minimap.renderCharacters` to change the level of detail.

The strip marks the selection, caret, diagnostics and Git changes. Set `scm.diffDecorations` to `minimap` to show changes there alone. Miniature characters are approximate. Compressed views sample rows. Tree-sitter coloring is available for supported files up to 512 KiB, with plain text elsewhere. Comparison editors and notebooks have separate layouts.

## Sticky Scroll

When you scroll through a long block, the editor keeps the enclosing declarations at the top of the pane. Click one to go to the letter under the mouse. Hold Shift and the line shows where its block ends, and a click goes there. With **⌘** on macOS or **Ctrl** on Windows, a click on an underlined name goes to its definition. The arrow folds the block, and a right click offers to turn these lines off. Run **View: Focus Editor Sticky Scroll** and use Up and Down to select a header. Enter jumps to that line. Escape returns focus to the editor.

**View: Toggle Editor Sticky Scroll** changes `editor.stickyScroll.enabled`. Local files use document symbols first, then folding ranges and indentation. You can set `editor.stickyScroll.defaultModel` to `foldingProviderModel` or `indentationModel` to start with a different source. Untitled and provider text editors use the available folding ranges or indentation. The default limit is five lines. Set `editor.stickyScroll.maxLineCount` from 1 to 20, subject to a quarter of the visible editor height. Set `editor.stickyScroll.scrollWithEditor` to false to keep the left edge fixed during horizontal scrolling.

## Choose what editors show beside your code

An editor frames the current line and shows arrows to fold code when you move the mouse beside the text. The [guide to lines, numbers and cursor](docs/line-display.md) shows how to change both, keep space for line numbers, fold imports when a file opens, animate the cursor, and choose how problems and unused code look.

## Select, move and copy text with the mouse

Drag selected text to move it, click line numbers to select lines, or double-click beside a bracket to select what is inside. The editor marks other places that contain the selected text. The [guide to selections and the mouse](docs/selecting.md) shows how to select columns, add cursors with another key, and choose what the middle mouse button does.

## Copy lines and paste columns

Copy or cut without a selection to take the whole line. Every cursor gets its own text back when you paste, and columns stay columns. The [guide to copy and paste](docs/copying.md) shows how to change this, and how to indent or format code when you paste it.

## Choose how editors scroll

Hold Alt while you turn the mouse wheel to scroll faster. The [scrolling guide](docs/scrolling.md) shows how to change the speed, animate scrolling, keep lines visible around the cursor, and set up scroll bars. Lists and terminals have their own speed.

## Adjust editor text and line numbers

Open Settings and search for **Font Family**, **Font Size**, **Line Height**, or **Line Numbers**. The [fonts guide](docs/fonts.md) shows how to choose a font, weight and ligatures, also for terminals and notebooks. Text editors use 13 px type by default. A line height of 0 chooses automatic spacing. A value between 0 and 8 is a multiple of the font size, and 8 or more sets a pixel height. Font size and spacing also apply to notebook cell editors. In the Command Palette, use **Increase Editor Font Size**, **Decrease Editor Font Size**, or **Reset Editor Font Size** to resize only the text of this window's editors. With `editor.mouseWheelZoom` you can also hold Ctrl or Command and turn the mouse wheel. To resize everything, [zoom the window](docs/window.md#zoom-the-window).

Set `editor.lineNumbers` to `on`, `off`, `relative`, or `interval`. Relative mode counts lines from the cursor and keeps the current line’s absolute number. Interval mode labels every tenth line, the current line and the last line. The breakpoint column stays available in every mode. User, workspace, folder and language settings apply to local files. For example, put this in settings.json to change only Rust files.

```json
{
  "[rust]": {
    "editor.fontSize": 16,
    "editor.lineHeight": 1.5,
    "editor.lineNumbers": "relative"
  }
}
```

## Show whitespace and column rulers

Choose **View → Appearance → Render Whitespace** to say which spaces and tabs have marks. In Settings, **Render Whitespace** defaults to `selection` and follows every selection. Choose `all`, `none`, `trailing` for line endings, or `boundary` for tabs, indentation, repeated spaces and trailing spaces. Toggling updates the general workspace value if one exists, otherwise it changes the user setting. More specific folder and language overrides still apply.

Add `"editor.rulers": [80, {"column": 120, "color": "#ff880080"}]` in settings.json to show two vertical guides. The first uses the theme’s `editorRuler.foreground`, and the second uses translucent orange. Set `editorWhitespace.foreground` to change the marker color. These are visual aids and leave the file untouched.

## Follow indentation

Indentation guides show the nesting of each block. Move the cursor to highlight the current block. On a header or closing line the editor looks for an adjacent child block. A blank line between blocks uses the neighboring indentation, with dedent rules for Python, YAML, CoffeeScript and Pug.

Set `editor.guides.indentation` to false to hide guides, or `editor.guides.highlightActiveIndentation` to false to keep a uniform color. Both default to true. With `"always"`, the current block also stands out next to [bracket lines](docs/brackets.md#connect-a-pair-with-a-line). To color levels separately, pair `editorIndentGuide.background1` with `editorIndentGuide.activeBackground1` and repeat for levels 2 through 6 in `workbench.colorCustomizations`. Colors repeat at deeper levels.

To keep large files responsive, the editor checks up to 2,048 neighboring lines in each direction for scope and blank-line context and skips guides on lines with over 4,096 leading whitespace bytes.

## Change indentation

Click **Spaces** or **Tab Size** in the status bar to change how the current file is indented. Choose **Indent Using Spaces** or **Indent Using Tabs** and select a width. These options apply to the open document. **Convert Indentation to Spaces** and **Convert Indentation to Tabs** rewrite only leading whitespace as an undoable edit.

The editor detects indentation when opening a file. Set `editor.detectIndentation` to false to use your configured defaults. **Detect Indentation from Content** runs detection again on the current buffer.

## Write in Zen Mode

Choose **View → Appearance → Zen Mode**, or press **⌘K** then **Z** on macOS or **Ctrl+K** then **Z** on Windows. Use the same command to return, or press **Escape** twice in the text editor. The first Escape dismisses open pickers and notifications before the exit shortcut takes effect.

Zen Mode hides the sidebars and bottom panel and focuses the editor. By default it centers the editor, enters fullscreen, hides both bars and line numbers, and keeps notifications that are no errors in their list, behind the bell. Prompts and errors still appear. Exiting restores the previous layout and leaves a window that was already fullscreen in fullscreen.

Search Settings for **Zen Mode** to change these options. Choose multiple tabs, just the active tab in each group, or no tabs. Turn off **Zen Mode · Full Screen** to stay in a window, or **Zen Mode · Restore** to start outside Zen Mode next time.

## Center the editor

Choose **View → Appearance → Centered Layout** to give your editor margins. Drag either edge to resize both sides, hold **Option** on macOS or **Alt** on Windows to adjust one side, and double-click an edge to reset. The workspace remembers the layout and sizing. Sidebars and the bottom panel keep their own sizes.

Enable **Centered Layout Fixed Width** to keep a target width as the window changes. It starts at 900 pixels and shrinks to fit smaller windows. **Centered Layout Auto Resize** temporarily removes the margins for side-by-side groups and diff editors. Turn it off to keep the margins there too.

## Move the panel

Use **…** in the panel header or a **View: Move Panel** command to dock Problems, Output, Debug Console, Terminal, Comments and Tasks together on the left, right, top or bottom. Drag the divider to resize. Narrow panels use a selector for switching views.

The workspace remembers the selected panel, visibility, position and separate width and height. Set `workbench.panel.defaultLocation` to `bottom`, `top`, `left` or `right`. **View: Reset Panel Position and Size** uses that default. Moving the panel keeps live sessions running. Restoring its position after a restart leaves processes stopped.

## Move a file into another window

Right-click a text file’s tab and choose **Move into New Window** or **Copy into New Window**. The commands **Move Editor Group into New Window** and **New Empty Editor Window** open several files in one window. All windows show the same text, and you can save in each of them. Close a window to continue in the main one. See [Editors in other windows](docs/editor-windows.md) for tabs, compact mode and what returns after a restart.

## Navigate, zoom and arrange the window

The [guide to navigation, menus and the window](docs/window.md) explains how to:

- [Open and close windows](docs/window.md#open-and-close-windows), work without a folder, and choose which windows return at the next start.
- [Go back](docs/window.md#go-back-to-where-you-were) to an earlier position in the same file or another one.
- [Use the menu bar](docs/window.md#use-the-menu-bar) by keyboard, make it compact or hide it.
- [Use the views of extensions](docs/window.md#use-the-views-of-extensions) from their icons in the activity bar, with several views in one place.
- [Move between the parts of the window](docs/window.md#move-between-the-parts-of-the-window) with F6 or Tab, and reach the activity bar and status bar by keyboard.
- [Arrange the window](docs/window.md#arrange-the-window): move the side bars, the activity bar and the panel, or hide what you don't need.
- [Read messages](docs/window.md#read-messages) in the corner of the window or in their list, answer them, and choose who may disturb you.
- [Zoom the window](docs/window.md#zoom-the-window) on Windows, or [fill the screen](docs/window.md#fill-the-screen).
- [Change the window title](docs/window.md#change-the-title) and choose which buttons the title bar shows.

## Work in editor groups

The [guide to tabs and groups](docs/tabs.md) lists every command and setting. It explains how to:

- [Close other, saved or all editors](docs/tabs.md#close-tabs) after one question about unsaved changes.
- [Switch tabs](docs/tabs.md#switch-tabs) by number, by recent use or with the mouse wheel.
- [Lock a group](docs/tabs.md#lock-a-group) so other files open elsewhere, or [limit the number of open tabs](docs/tabs.md#limit-open-tabs).
- [Name tabs](docs/tabs.md#name-tabs) after their folder or with your own pattern.
- [Change the tab bar](docs/tabs.md#change-the-tab-bar), for example to wrap tabs onto several rows or hide them.

Choose **View → Editor Layout** to arrange your groups as a single column, two or three columns or rows, a 2×2 grid, two rows on the right, or two columns at the bottom. The layout reuses existing groups in order. Extra slots stay empty until you open or drop a tab there. Reducing the group count moves all remaining tabs into the last group, keeping pinned tabs at the front. The workspace remembers the grid, including intentionally empty slots.

Hold **Ctrl** and press **Tab** to move through recently used editors in the active group. **Ctrl+Shift+Tab** moves the other way. Release **Ctrl** to switch or press **Escape** to cancel. To move by tab position, use **⌘⌥←** and **⌘⌥→** on macOS or **Ctrl+Page Up** and **Ctrl+Page Down** on Windows.

In [Quick Open](docs/quick-open.md), enter `edt ` to list open editors by group, `edt mru ` to sort them by recent use or `edt active ` to search only the active group. Type a file name or path after the space. The commands that start with **View: Show** open the same lists.

Press **⌘\\** on macOS or **Ctrl+\\** on Windows to split a local text editor. You can also split an untitled draft. Both panes share edits and undo history. Each keeps its own selections, folded lines, scrolling and extension decorations. Extensions can track which lines you see in each pane as you scroll, fold code or change word wrap. Closing one view leaves unsaved changes in the others. Joining groups keeps one tab per file in the merged group.

To open a file in a neighboring group, right-click it in Explorer and choose **Open to the Side**. Set **Workbench › Editor › Open Side By Side Direction** to **down** to split below by default. **View: Split Editor Orthogonal** in the Command Palette splits on the other axis. **View → Editor Layout** splits in each direction.

Press **⇧⌘T** or choose **File → Open Recent → Reopen Closed Editor** to restore a closed editor or a batch of tabs. The last 20 entries can include Settings, extension details, notebooks and custom editors. Text files and Settings persist across restarts. Unsaved untitled tabs, webview panels and diffs are excluded.

Look beside the tabs in the active editor group for extension actions. Hover over an icon to see its command and shortcut. Open **…** for actions without icons or when the group is too narrow to show every button.

Right-click an editor tab to see extension actions for that tab. You can run a command on an inactive tab without switching editors.

Right-click an editor tab and choose **Pin** to keep it at the start of the group. Click its pin to unpin it. Commands that close several tabs leave pinned ones open. **⌘W** or **Ctrl+W** on a pinned tab moves to the last tab you used that isn’t pinned. To close a pinned tab, use its context menu or **Close Pinned Editor**.

Choose **View → Editor Layout** and split up, down, left or right to build a grid. **Toggle Editor Group Layout** (**⌥⌘0** on macOS, **Shift+Alt+0** on Windows) swaps rows and columns. Press **⌘1** through **⌘8** to focus a numbered group and **⌘9** to open the last tab of a group, or cycle with **Focus Next Editor Group**. An extension can open an editor directly in a later column. Use the intervening empty groups to open files, drop tabs or create new documents. Close an empty group with its **×** button. Drag any divider to resize its two sections and double-click it to return to equal sizes. Drag a tab onto either half of a tab to place it before or after that tab, or drop it on blank strip space to append it. Drag it to an edge of an editor to [split that group](docs/tabs.md#split-and-join-groups). The palette also offers **Move Editor Left** and **Move Editor Right**. **Split & Move** in the menu of a tab moves it to a new group. **Join All Editor Groups** is in the Command Palette. By default, closing the last tab in a group expands the remaining groups.

Hold **Option** on macOS or **Ctrl** on Windows while dropping a file tab into another editor group to copy its view. A drop in the same group reorders the tab. If the destination already shows the file, its existing view keeps its cursor.

Run **View: Duplicate Editor Group** with a direction from the Command Palette to copy a group of local files and untitled drafts. The new group retains tab order, pins, preview, active tab and recent-tab history. Webviews, comparisons and other single-instance tabs stay in their original group. A modified drag of a single-instance tab moves it.

## Navigate a grid

Focus the group on the other side of a divider with **⌘K** then **⌘** plus an arrow on macOS or **Ctrl+K** then **Ctrl** plus an arrow on Windows. The commands wrap at the edge. Search for **Without Wrap** in the Command Palette to stop at the edge instead. Where several groups meet the same edge, the editor prefers the most recently focused one.

Use **⌘K** or **Ctrl+K** followed by an arrow without modifiers to move the entire group, including its pinned and preview tabs. Click an empty group or focus it from the keyboard to make it the destination for the next file. Press **⌘N** or **Ctrl+N** to start a file there, or close the empty group with **⌘W** or **Ctrl+W**.

## Move a tab or create a group

The **View: Move Editor** commands reorder the active tab or send it to another group. On macOS, press **⌘K** then **⌘⇧←** or **⌘⇧→** to reorder tabs. Press **⌃⌘←** or **⌃⌘→** to move a tab to the previous or next group, or **⌃⌘1** or **⌃⌘9** for the first or last group. On Windows and Linux, use **Ctrl+Shift+Page Up/Down**, **Ctrl+Alt+←/→**, or **Shift+Alt+1/9** respectively. Moving a tab across the pinned boundary within a group changes its pin. Moving it between groups preserves its pin.

Extensions receive selection changes for the pane where they happened, including whether you clicked, dragged, used the keyboard or ran a selection command.

The **View: New Editor Group** commands create an empty group on any side. Moving a tab toward a missing neighbor also creates a group. Set `workbench.editor.closeEmptyGroups` to `false` to retain the source group when you move or close its last tab. Set `workbench.editor.openSideBySideDirection` to `down` to add the next group below the last one. New tabs open to the right of the active tab by default. Set `workbench.editor.openPositioning` to `left`, `first`, or `last` to change this.

## Choose which tab gets focus after closing

Closing or moving the selected tab returns to the most recently used editor in its group. Set `workbench.editor.focusRecentEditorAfterClose` to `false` to select the tab to its right, or the one to its left at the end of a group.

When the current group closes, focus returns to the most recently used surviving group. Workspace recovery remembers the visit order of groups and saved tabs and skips files that have gone missing.

## Resize the editor groups

The Command Palette has commands for the sizes of groups. Press **⌘K** then **⌘M** on macOS or **Ctrl+K** then **Ctrl+M** on Windows to maximize the current group. Use the same shortcut or the restore button beside the tabs to return to the previous grid. Switching to a different group also restores the grid.

**Expand Editor Group** keeps neighboring groups visible at their minimum sizes. **Reset Editor Group Sizes** makes rows and columns equal again. Its shortcut is **⌘K** then **=** on macOS or **Ctrl+K** then **=** on Windows. The commands that hide both sidebars leave them closed when you return to the grid.

Use **Increase Current View Size** or **Decrease Current View Size** to resize the focused editor, side bar or panel by 60 logical pixels where space allows. The width and height commands always target the active editor.

## Review changes in Git

Extensions can work with Git as in VS Code. They see your repositories, and can stage, commit, switch branches, fetch, pull and push. The guide says [what they can add](docs/git.md#extensions-that-use-git). A supplied `vscode.git` extension takes precedence. Set `git.enabled` to `false` to turn off Git in the window. Reload it to turn it off for extensions too.

To start, open a folder and click **Initialize Repository** in Source Control, or run **Git: Clone**. The [guide to Git](docs/git.md) covers both, worktrees, and the commands for the file in the editor.

In a trusted workspace, the editor marks added, modified and deleted lines beside the text, in the scroll bar and in the minimap. Press **Alt+F5** or **Shift+Alt+F5** to move to the next or previous change. On macOS use **Option** for **Alt**. Click a mark, or press **Alt+F3**, to compare the change below its line, and to stage or undo it. The [guide to changed lines](docs/changed-lines.md) lists the keys and settings.

The editor compares the current buffer, including unsaved edits, with the original supplied by a matching source control extension. Without a provider baseline it uses the Git index for tracked regular files. Staged edits are already part of that baseline.

When an extension registers a source control provider, select its row above the changes list. Click a resource to run its open or diff command. Right-click a group or resource for extension actions. Providers can also add toolbar buttons. Enter a message and press **⌘Enter** (**Ctrl+Enter** on Windows) to invoke the provider’s accept command when available. Switching providers keeps their drafts separate.

When a provider offers comparisons, hover over a resource or right-click it and choose **Open Changes**. To compare the current editor’s unsaved text with an original version, run **Source Control: Open Changes for Active File** and pick a provider. The selected provider’s commands appear in the status bar.

In a multi-folder workspace, Source Control lists the repositories in your folders and shows the repository of the file in the editor. Click another one in the list or run **Git: Select Repository…**. The [guide to repositories](docs/repositories.md) tells how to sort the list and how to keep one repository. Each repository keeps its own message until you commit it, also when you open the folder again.

Click the branch in the status bar or run **Git: Checkout to…** to see branches and tags. Type a new name and press **Enter** to create a branch. If the checkout would overwrite your changes, a question offers to stash them, to take them along or to discard them. The [guide to branches](docs/branches.md) also covers merging, rebasing and tags.

Press **⌃⇧G** to open Source Control. Click an entry under **Staged Changes** to compare HEAD with the Git index. Under **Changes**, the comparison shows the index against the working file, including unsaved text when the file is open. A partially staged file appears in both sections. Use the open-file icon on a row to edit the file. Click a row again to refresh its comparison. Right-click below the list to show folders as a tree or to sort by name or status. The [guide to the list of changes](docs/changes.md) has the keys and settings. Below the changes, the graph shows the commits of your branch and its remote one. The [guide to the graph](docs/graph.md) tells how to look into them and how to choose other branches. Each branch can also [remember its open editors](docs/branch-editors.md).

Use **+** to stage a file, **−** to unstage it and the curved arrow to discard its changes. The titles of the groups have the same buttons for all their files. Write a message and press **⌘Enter** (**Ctrl+Enter** on Windows) or click **Commit**. If nothing is staged, a question offers to commit all changes. The arrow beside the button can also amend the last commit, push or sync. Git runs its own hooks and signing tools. A commit that fails keeps your message.

The [guide to commits](docs/commits.md) covers staged lines, undoing a commit, templates, and the settings.

### Stage part of a file

In **Changes**, open a modified file. Press **F7** or **Shift+F7** to move between hunks. Click a changed row or use Up and Down to select a line. Choose **Stage Hunk** or **Stage Line** in the comparison toolbar or Command Palette. Open the file under **Staged Changes** to unstage part of it. Staging and unstaging leave the working file alone.

**Revert Hunk** and **Revert Line** require confirmation. They restore the selected change from the index and keep staged changes. In a side-by-side comparison a replacement row covers both sides. In a unified comparison a line action affects the displayed side only.

Save the file first. These actions require a tracked, modified, regular UTF-8 file with a complete preview and no unresolved conflicts or custom conversion filters. Reopen the comparison after external edits.

### Resolve a merge conflict

Open a conflicted text file in Source Control or run **Git: Open Merge Editor**. The incoming and the current version are next to each other, and the editable result is below them. It already has every change that only one side made. Use **F7** and **Shift+F7** to go to the conflicts. Click **Accept Incoming**, **Accept Current** or **Accept Combination** above one, or edit the result yourself. Undo works in the result.

The [guide to the merge editor](docs/merging.md) explains how to:

- [Resolve a conflict](docs/merging.md#resolve-a-conflict), or accept all changes of one side.
- [Choose a layout](docs/merging.md#choose-a-layout) with columns or the base.
- [Finish](docs/merging.md#finish) with or without open conflicts.
- [Close and go on later](docs/merging.md#close-and-go-on-later) with the changes you have made so far.

**Complete Merge** or **⌘S** on macOS and **Ctrl+S** on Windows opens a confirmation to save and stage this file. **Abort** discards this file’s draft after confirmation. It leaves the repository merge in progress and preserves unrelated staged and unstaged changes.

The editor handles regular UTF-8 text with consistent line endings. Each side can contain up to 4 MiB and 100,000 lines. For binary files, symlinks and texts that it can't show, choose or edit the file itself and select **Stage Changes**. **Git: Abort Merge** takes back the entire merge.

### Resolve a rename conflict

If two branches renamed the same file, open the grouped entry in Source Control. Review the original and both destinations. **Keep Both** stages both files unchanged. **Keep Current Only…** and **Keep Incoming Only…** ask again before deleting the other destination. Cancel either prompt to keep the conflict. This stages the resolution without committing.

Return detached editors first and save or close affected files. If one branch deleted the file instead, open the editable merge review to see its original path and decide whether to keep the renamed file.

If a branch also changed the file, Git puts the changes of both sides into both files, with a conflict where they don't fit. The question then has **Open Files** as well. Resolve the conflicts in the file that you want to keep, save it, open the entry again and choose. There are no actions above these conflicts, because Git marks them with eight characters instead of seven. The files are staged as they are at that time, also binary ones and those that you have edited.

Grouping requires a trusted repository, one merge head, one merge base and unambiguous rename evidence from Git. In other cases each name has an entry of its own: click it to open the file, and select **Stage Changes** to keep it. The entry of the old name has no file. Stage it too. **Stage All Merge Changes** does this for all entries.

### Resolve a deletion or file mode change

When one side deleted the file, select **Keep Result** or **Delete File**. If the file is already missing, **Create File** restores it from the editable result. When the two sides disagree about the executable bit, choose **Current** or **Incoming** for the mode separately from any text changes. Git tracks the mode on both desktops. Working file permissions follow the choice on Unix.

Review the selected action in **Complete Merge**. Saving rechecks the working file and index. You can still abort before confirming.

### Sync a branch or save work in a stash

Open the **…** menu in Source Control or use the Command Palette. **Git: Pull** brings new commits into the current branch, **Git: Push** sends yours, and **Git: Sync** does both. If the branch is not on the remote yet, a question offers to publish it. Git uses the remotes, the login and the hooks of your computer, and asks for names and passwords at the top of the window.

**Git: Stash** puts changes aside. **Git: Pop Latest Stash** brings them back. Commands that delete a stash or replace commits of the remote ask first.

The [guide to branches, remotes and stashes](docs/branches.md) lists all commands and settings.

## Review changes

With a file open, choose **… → Compare Active File with Saved** or use the Command Palette. The left pane shows the file on disk. The right pane shows the current buffer, including unsaved edits. Use **F7** and **⇧F7** to move between changes. Narrow editors switch to a unified view. Reopen the comparison to refresh it.

The [guide to comparisons](docs/comparisons.md) explains how to:

- [Choose one or two columns](docs/comparisons.md#choose-one-or-two-columns), and wrap long lines.
- [Hide unchanged lines](docs/comparisons.md#leave-out-what-does-not-matter) or show changes in whitespace.
- [Take a change back](docs/comparisons.md#take-a-change-back) with a click.
- [Choose how changes are found](docs/comparisons.md#choose-how-changes-are-found) and mark moved code.

Extensions can also open a comparison with `vscode.diff`. They can follow visible lines and scroll to changes on the modified side in either layout. You can compare a local file without opening an editable tab. Opening the file afterward uses the current buffer or reads the latest contents from disk. When the extension contributes review actions, use the icons beside **…** or choose a command from that menu. The extension decides how to apply or reject the proposal. Closing the comparison leaves the files untouched.

These comparisons are read-only text snapshots up to 16 MiB and 100,000 lines per side. The preview shortens lines longer than 4,096 UTF-8 bytes and may simplify alignment for highly repetitive files.

## Review comments

Run **View: Show Comments** to find discussions supplied by a review extension. In the active text editor, click a speech bubble in the gutter to expand or collapse a thread. Use **Comments: Go to Next Comment Thread** or **Comments: Go to Previous Comment Thread** to move between discussions.

Hover in the gutter beside a line the extension accepts and click **+** to start a thread. You can also select text and right-click **Add Comment**. **Add File Comment** appears when the extension accepts comments on the whole file. Type a reply and press **⌘Enter** on macOS or **Ctrl+Enter** on Windows to submit it. The extension supplies the available actions, such as edit, resolve and react, and decides where to publish your comments.

Inline threads appear in local files and extension-provided text documents. The [guide to comments](docs/comments.md) explains how to filter the list, how to expand, collapse or hide many threads at once, and which settings there are. To try a local discussion without a review service, [build the extension host](#build-from-source), launch the test extension below, then run **Create Review** from the Command Palette. The example keeps comments in memory.

```sh
cargo run --locked -- . src/main.rs --extension host/test/review-comments-fixture
```

## Build from source

Install Rust via rustup and Node.js 24 or later with npm. The project pins Rust 1.100.0. The first host build uses curl and tar to fetch and verify the pinned upstream sources.

- **Windows** requires the MSVC Rust toolchain, Visual Studio C++ Build Tools, the Windows SDK and the Microsoft Edge WebView2 Runtime. Use the extension development commands below in PowerShell.
- **macOS** requires Xcode and the Metal toolchain. The packaging scripts build a local macOS bundle.

```sh
# Native editor only
cargo run --locked -- . src/main.rs

# Enable extensions for development
npm ci --prefix host
npm run build --prefix host
cargo run --locked -- . src/main.rs --extension examples/workbench-extension

# Build the standalone local macOS bundle
cargo build --locked --release
scripts/package-macos.sh
node scripts/smoke-package.mjs
```

See [packaging notes](scripts/README.md) for runtime lookup and signing. The generated app is signed ad hoc for local use.

### Add it to the menu of a Linux desktop

After building the host and release editor on Linux, run `node scripts/linux-desktop.mjs`. See [what it adds](scripts/README.md#linux). There is no package for Linux yet.

### Package for Windows

After building the host and release editor on Windows, run `node scripts/package-windows.mjs` to stage the editor and Node.js in `dist\Code GPUI`. The [Windows packaging guide](scripts/README.md#windows) lists toolchain requirements and the verification command.

### Publish a release

The workflow **Release** in the **Actions** tab of the repository builds the current `main` when you start it. It publishes a disk image for macOS and a setup program for Windows. See [how to publish a release](scripts/README.md#publish-a-release).

## Choose a language

The editor knows the [languages of VS Code](docs/languages.md) with their files, comments, brackets, snippets and colors. Click the language in the status bar to choose another one or to give one to all files with the same ending.

## Use a language grammar

New files get their language [from the text](docs/language-detection.md). For more languages, install a language extension in a trusted workspace. Open a matching file or choose **Change Language Mode**. Grammar-only extensions can color local files, include another contributed grammar and inject patterns into a contributed scope. Semantic highlighting takes priority over syntax colors where both apply.

Text of such a grammar gets the colors of the active theme by its TextMate scopes. An extension can inject rules into a built-in language such as JavaScript, Rust or Python. Native colors stay visible outside the injected spans. A language without a grammar still needs a contributed base. Theme extensions and `editor.tokenColorCustomizations.textMateRules` can target nested scopes. For example, `source.js string.quoted` selects quoted strings inside JavaScript and `comment > entity.name.function` matches an immediate parent. Foregrounds and font styles inherit independently. Use an empty `fontStyle` to clear inherited decoration. [Worker limits and syntax APIs](host/README.md#compatibility) describe how oversized or invalid grammars fall back.

## Color themes

Use **Preferences: Color Theme** with **⌘K** then **⌘T** to select one of the color themes of VS Code or of a loaded extension. The window shows each theme while you move through the list. Try the included [Paper theme](examples/paper-theme) on a Rust file.

```sh
cargo run --locked -- . src/main.rs --extension examples/paper-theme
```

Select **Paper** to apply it across windows. Select **Dark 2026** to restore the default. The picker saves `workbench.colorTheme` in user settings unless a trusted workspace already overrides it. Built-in theme choices persist even with extensions disabled. Keep the theme extension loaded to use its colors across sessions. The [guide to themes and icons](docs/themes.md) lists the themes, and shows how to follow the light, dark or high contrast mode of the system, find more themes and make your own.

Use `workbench.colorCustomizations` for individual colors and `editor.tokenColorCustomizations` for syntax groups. Put overrides in a bracketed theme ID to limit them to that theme. For example, add these entries to `settings.json`.

```json
{
  "workbench.colorCustomizations": {
    "terminal.ansiGreen": "#29b782",
    "[Dark 2026]": { "editor.background": "#161a20" }
  },
  "editor.tokenColorCustomizations": {
    "[*Dark*]": { "comments": "#92ac92" }
  }
}
```

Removing an override restores the theme’s value. Set a workbench color to `"default"` to use its usual value instead.

The terminal follows theme changes without restarting the shell. Themes can set the 16 ANSI colors, foreground, background, cursor, active and inactive selections and Find highlights. Indexed colors 16–255 and true-color output keep their original values. Set `terminal.integrated.drawBoldTextInBrightColors` to `false` to keep bold text in its normal ANSI color.

![Paper color theme applied to the native editor](docs/paper.png)

## Output channels

Press **⇧⌘U** on macOS or **Ctrl+Shift+U** on Windows to toggle Output. Use the channel name in the panel header or run **Output: Show Output Channels…** to switch between Code GPUI messages and extension output.

The [guide to Output](docs/output.md) explains how to filter a channel by words and levels, show several logs as one, open and save log files, and choose how much a log tells.

## Extension status items

Hover over or click the bracket icon next to the language mode to inspect language tools for the current editor. Errors and warnings appear first. Run an action such as rebuilding an index from its row, or click the pin to keep a tool visible in the status bar whenever it matches the current file. Pins persist in your profile. Press **Escape** to dismiss the menu.

Extensions can place clickable status items on either side of the status bar. Higher priorities appear farther left on each side. An item can combine text and multiple icons and use theme colors, including warning and error backgrounds. The extension host keeps command arguments until the item is updated or hidden.

## Product icon themes

Run **Preferences: Product Icon Theme** to change the activity bar, toolbar, status bar and other workbench controls. The picker lists loaded extensions that contribute product icons. The window shows each while you move through the list. Choose **Default** to restore the built-in icons. Code GPUI saves the selection in `workbench.productIconTheme`. Missing icons keep their built-in artwork. File icons have their own picker.

Extensions can supply their own status bar and action icons or refer to icons from another loaded extension by name. Product themes can override either the alias or its target. Choosing **Default** restores the extension’s artwork.

## File icon themes

Open **Preferences: File Icon Theme** from the Command Palette and choose the [icons of VS Code](docs/themes.md#file-icons), those of a loaded extension, a few simple ones or **None** to hide icons. Code GPUI saves the choice in `workbench.iconTheme` in your user profile, or in the workspace if it already overrides that setting.

Explorer, editor tabs, breadcrumbs, Search and Source Control support local PNG and simple SVG assets and glyphs from TrueType, OpenType and WOFF 1 fonts. File icon themes can choose a font, color and size for each glyph. Shapes can take the color of the text. WOFF 2 files and complex SVGs are left out.

## Keyboard shortcuts

On Windows, use **Ctrl** for **⌘**, **Shift** for **⇧**, **Alt** for **⌥** and **Ctrl** for **⌃** in the table. Use **Alt+Shift+→** and **Alt+Shift+←** to expand and shrink selections, **Ctrl+Y** for redo, **Ctrl+Shift+H** to replace in files and **Alt+Shift+H** to show the call hierarchy.

| Action | macOS |
| --- | --- |
| Command Palette | ⇧⌘P or F1 |
| Quick Open | ⌘P |
| Split editor right | ⌘\\ |
| Focus editor group | ⌘1 through ⌘4 |
| Open a tab by its position in the group | ⌃1 through ⌃9 |
| Close all editors | ⌘K then ⌘W |
| Source Control | ⌃⇧G |
| Next / previous symbol occurrence in a text editor | F7 / ⇧F7 |
| Next / previous change in a comparison | F7 / ⇧F7, or ⌥F5 / ⇧⌥F5 |
| Preferences: Color Theme | ⌘K then ⌘T |
| Go to Line/Column | ⌃G |
| Expand / shrink selection | ⌃⌘⇧→ / ⌃⌘⇧← |
| Go to Symbol in Editor | ⇧⌘O or ⌘P then `@` |
| Focus on Open Editors | ⌘K E |
| Go to Symbol in Workspace | ⌘T or ⌘P then `#` |
| Open file / folder in a new window | ⌘O / ⌘K then ⌘O |
| New file / save / Save As | ⌘N / ⌘S / ⇧⌘S |
| Save All / Save without Formatting | ⌥⌘S / ⌘K then S (Windows: Ctrl+K then S / Ctrl+K then Ctrl+Shift+S) |
| Compare with saved / with clipboard | ⌘K then D / ⌘K then C |
| Find in editor / workspace | ⌘F / ⇧⌘F |
| Explorer / Extensions | ⇧⌘E / ⇧⌘X |
| Toggle primary side bar / secondary side bar / bottom panel | ⌘B / ⌥⌘B / ⌘J |
| Toggle integrated terminal | Control and backtick |
| Next / previous part of the window | F6 / ⇧F6 |
| Focus the primary side bar | ⌘0 |
| Let Tab move the focus | ⌃⇧M |
| Problems / Output | ⇧⌘M / ⇧⌘U |
| Format Document / Format Selection | ⇧⌥F / ⌘K then ⌘F |
| Trigger Suggest | ⌃Space |
| Show or focus a hover | ⌘K then ⌘I, or rest the pointer on a symbol |
| Go to Definition / Implementations | F12 or ⌘-click / ⌘F12 |
| Peek Definition | ⌥F12 |
| Go to References | ⇧F12 |
| Rename Symbol / Quick Fix | F2 / ⌘. |
| Change Language Mode | ⌘K then M, or click the language in the status bar |
| Run and Debug / Debug Console | ⇧⌘D / ⇧⌘Y |
| Start or continue / pause / stop | F5 / F6 / ⇧F5 |
| Run without debugging | Ctrl+F5 |
| Toggle breakpoint / step over / into / out | F9 / F10 / F11 / ⇧F11 |
| Toggle word wrap | ⌥Z |

When your language extension supplies **symbol highlights**, pause on a name to see reads and writes in the current file. **F7** and **⇧F7** move between occurrences in that file and wrap at the ends. Set `"editor.occurrencesHighlight": "multiFile"` to include other visible local files when an extension provides multi-document highlights. Use `"off"` to disable highlights or set `editor.occurrencesHighlightDelay` to wait up to 2,000 ms before showing automatic results.

A small box in front of a **color** in the text shows how it looks. Rest the mouse on it or click it to pick another color. The [guide to colors](docs/colors.md) also shows how to add a color anywhere and which files have such boxes.

**Semantic highlighting** uses language extensions to color identifiers more precisely. Standard token types map to the current theme. Set `"editor.semanticHighlighting.enabled": false` to keep syntax coloring only.

Hold **⌘** on macOS or **Ctrl** on Windows and click an underlined link. Hold **Alt** as well to open its file beside the current editor. You can also place the caret inside a link and choose **Open Link**. Local file URLs support selections such as `#L2,3-L4,5`. Set `"editor.links": false` to hide links. Before a link opens a website that you don't trust, the editor asks. See [Links to websites](docs/links.md) for trusted sites and the choice of a browser.

Use **⌘D** to add the next occurrence or **⌘⇧L** to select all occurrences. On Windows use **Ctrl** in place of **⌘**. **Alt+Shift+I** adds cursors to selected line ends. The Selection menu also offers Add Previous Occurrence, Add Cursor Above, Add Cursor Below and Remove Secondary Cursors. These commands compare text like the find box does, and whole words if nothing is selected. A file can have 10,000 cursors. The [guide to selections and the mouse](docs/selecting.md) shows how to change both.

Click **CodeLens** links above a function or declaration to run commands provided by your extensions. Multiple actions share a row. Set `"editor.codeLens": false` to hide them.

**Inline suggestions** appear as faint text after the caret when a language extension supplies them. Use **⌥]** or **⌥[** to cycle, **Tab** to accept and **Esc** to dismiss. Set `"editor.inlineSuggest.enabled": false` to turn off automatic previews. **Trigger Inline Suggestion** still works from the Command Palette. Press **⌘→** to accept the next word. Hover over a preview for controls to accept one word, one line or the full suggestion. Use `editor.inlineSuggest.showToolbar` with `onHover`, `always` or `never`. Each accepted part has its own undo step. Snippets are accepted as a whole. Previews currently require a single caret at the end of an unwrapped line or before trailing whitespace. The same text can also show [ordinary suggestions](docs/suggestions.md#see-suggestions-as-grey-text).

Extensions can display **inlay hints** such as parameter names and inferred types directly in a saved document. The labels are read-only and stay out of copied or saved text. Set `"editor.inlayHints.enabled": "off"` in settings to hide them, including per-language overrides.

Use **Selection → Expand Selection** repeatedly to select a word and its enclosing expressions. **Shrink Selection** retraces those steps to your original selection. Moving the caret or editing starts a new chain. Language extensions can supply syntax-aware ranges for saved documents. Without an extension host, word, line and document selection still work.

Use **⇧⌘O** in a saved file to browse the symbols supplied by your language extension. Type part of the name to filter, or start with `@:` to sort by kind. Select a result to jump to the name. Deleting the `@` returns to file search.

Use **⌘T** to search across files with a workspace symbol provider. Follow the symbol name with a space and part of a container or path to narrow the search. Results open local files, including files outside the current set of tabs.

With a range formatter installed, **⌘K then ⌘F** formats the primary selection, or the current line if nothing is selected. Undo with **⌘Z**. **⇧⌥F** formats the whole document and can use a range formatter when no document formatter is available. If several formatters match, [choose the default for the language](docs/saving.md#choose-a-formatter) or use **Format Document With...** for another one. The choice is saved in `editor.defaultFormatter`. Your cursors [stay with their text](docs/line-commands.md#when-something-else-changes-the-file).

Press **⌥⌘[** to fold and **⌥⌘]** to unfold on macOS, or **Ctrl+Shift+[** and **Ctrl+Shift+]** on Windows. The Command Palette has **Fold All** and **Unfold All**, and also offers recursive folds and levels 1–7. Comment, region and import commands use classified provider results, or the [markers of the language](docs/languages.md#fold-code). Set `editor.foldingStrategy` to `indentation` to use indentation or `editor.folding` to `false` to disable folding.

Use **Peek → Peek Call Hierarchy** (⌥⇧H) or **Peek Type Hierarchy** in the menu of a symbol. Choose a direction, then use **↑** and **↓** to select a symbol. **→** explores that symbol and **←** goes back. **Enter** opens its source and leaves the hierarchy available in the Activity Bar. **Escape** closes the hierarchy while it has focus. Use **Start Linked Editing** in the Command Palette to edit matching ranges together. Set `"editor.formatOnType": true` for matching providers to format on typed trigger characters.

Press **F2** on a symbol to enter a new name. If an extension offers name suggestions, choose **Suggest Names** or press **Control+Space**. Some extensions also suggest names automatically. Click a name or use **↑** and **↓** followed by **Enter**. Typing returns to your own name. **Stop** cancels generation and **Escape** closes Rename Symbol.

Language commands require a loaded extension that provides the feature for the current file. Use **Go** for declarations and type definitions. Several targets open [below the line](docs/definitions.md), with their text and a list. A rename or quick fix that changes several files leaves each changed tab open for review. For extension edits that insert snippets, type in a highlighted field to change its linked occurrences and press **Tab** to advance. Save individually with **⌘S** or use **Save All** with **⌥⌘S**.

Extensions can create, move and delete files alongside text edits. File operations take effect on disk. Text edits stay in their tabs until saved. A rename keeps your unsaved changes. Review deletion and replacement requests in **Confirm Workspace Edit**. Canceling any request leaves the batch unapplied.

![Command Palette in a GPUI window](docs/palette.png)

## Architecture and limits

- [Syntax queries](src/workbench/syntax_tokens.rs) let extensions inspect strings, comments, regular expressions and themed source colors using contributed TextMate or bundled Tree-sitter grammars.
- [Workbench](src/workbench) uses GPUI Kit's editor with Tree-sitter grammars, local file tabs, undo, search, a command palette, navigation, Git status and a PTY-backed terminal. The Source Control sidebar supports per-file staging and unstaging. A local shell and extension-created terminals share the panel.
- [Documents](src/document.rs) support 37 [file encoding choices](docs/file-encoding.md) up to 16 MiB on disk and after decoding. Use the status bar to change indentation, encoding or [line endings](docs/editor-eol.md). For files that fail to open, run **File: Open File with Encoding…**. The save path checks the original bytes before replacement, preserves byte order, a leading BOM and uniform CRLF, and normalizes mixed line endings to LF on edit. Save As creates a new file. Clean text tabs reload when a file changes on disk. Dirty tabs keep their edits and warn about conflicts. Use **Save As** to keep both versions or **File: Revert File** to reload from disk. Workspace search also reads files that are [too large for an editor](docs/search.md#read-the-results).
- [Extension host](host/README.md) runs upstream Microsoft's Node extension services and the matching RPC client together. Native adapters implement a subset of workbench services. [Rust](src/workbench/bridge.rs) owns the open files, checks document versions and converts UTF-16 coordinates. The host mirrors both editor groups and all selections of each visible text editor. Untitled tabs appear in the group while their text stays local until saved.
- [Language models](host/src/language-models.mjs) come from trusted provider extensions. Clients can select models, count tokens and stream responses with `vscode.lm`. The editor includes no model or subscription. Check the provider’s data handling and costs before sending requests. When a provider requires approval, a dialog names the requesting extension, provider and model. Choose **Allow for Session** or **Deny for Session** for both requests and token counting. **Cancel** declines this call without saving a choice.
- [Extension tools](examples/language-models) can validate arguments and request approval for each action. Review the requesting extension, tool provider and action before choosing **Allow Once**. The offline example counts TODOs and FIXMEs in an unsaved file or selection. Set `chat.extensionTools.enabled` to `false` to disable extension tools.
- [Extension menus](src/workbench/menus.rs) support the Command Palette, the editor’s context and **…** menus, tab context menus, and the Explorer context menu. Code - OSS evaluates menu conditions and parses chords. The palette shows active extension shortcuts.
- [Tasks and extension terminals](docs/tasks.md) support JSONC workspace tasks, `promptString`, `pickString` and `command` inputs, sequential and parallel dependencies, problem matchers, extension task providers, shell and process tasks, custom executions and extension-created terminals. Task and debug configurations can use `${command:…}` variables. Review each input command and its argument in the Tasks panel before it runs. **Tasks: Run Task** opens a separate review for the resolved task. **⇧⌘B** filters build tasks. Run multiple tasks together and use the Tasks panel selector to switch output or review pending commands. Type directly in a running task’s terminal. Use **Restart** in the Tasks panel to stop a standalone run and review its replacement, or **Rerun** after it finishes. Extensions can use shell integration in interactive system Bash and Zsh terminals they create.
- [Native notebooks](docs/notebooks.md) use extension serializers and controllers. Extensions can inspect a notebook without opening a tab, show it alongside another editor and follow focus across groups. They can insert, remove or replace cells and update metadata in open notebooks. Output previews support text, Markdown, PNG, JPEG and extension renderers with inheritance, messaging and preloads. Use **Notebook: Open Notebook…** or **Notebook: Reopen Active File as Notebook**, then **Shift+Enter** to run the selected cell. Use **Save As…** to create a new notebook of the same type and continue in the copy. Close notebooks before changing extensions.
- **Provider files** open in native editor tabs. Edit and save files supplied by writable filesystem extensions, use Auto Save, revert to the provider’s version or use Save As to make a local copy. Content providers and protected resources stay read-only. Unsaved provider tabs prompt on close and stay out of local file history and session recovery.
- [Custom editors](examples/custom-editors) support file selectors, Reopen Editor With, shared text documents and extension-owned binary models.
- [Webviews](src/webview/panel.rs) share script permissions, local resource roots, JSON and binary messages, session state and theme variables. The [Windows integration](src/webview/windows.rs) positions WebView2 inside the GPUI window and routes workbench shortcuts. Each panel gets its own temporary browser profile.
- [Run and Debug](examples/counter-debug) works with a trusted local debugger extension. Select a configuration with **F5** to start a session with source breakpoints, conditions, hit counts, logpoints, stepping, stack frames, variables, Watch expressions and expression evaluation. Hover over an editable variable or watch while paused and click **…** to set its value. Right-click the gutter or an entry under **Breakpoints** to change a condition, hit count or log message. Clear a field by submitting it empty. The [debugging guide](docs/debugging.md) covers breakpoints that wait for another one or stop inside a line, and what you can do with values and the call stack. Choose **Run → New Breakpoint → Function Breakpoint…** and enter a function name. In **Breakpoints**, double-click its name to rename it, click its marker to toggle it or use **…** for a condition or hit count. While paused, right-click a variable or Watch expression and choose **Add Data Breakpoint…** to stop on reads, writes or both when supported by the adapter. Debug configurations can refer to `preLaunchTask` and `postDebugTask`. Review each task in the Tasks panel. A declined task prevents the launch. After a failed one, choose whether to go on. [Background tasks](docs/tasks.md) such as `tsc --watch` can signal when the debugger should start.
- While paused, read values at the ends of source lines in the selected frame’s local file. In **Settings → Debug · Inline Values**, `auto` uses language extensions, `on` also matches local variable names in the code when there is no provider, and `off` hides debug values. These read-only labels follow the selected frame and remain available when ordinary inlay hints are disabled.
- While paused, hover over a variable or a path such as `user.name` in the selected stack frame’s source file, or place the caret on it and run **Debug: Show Hover** (**⌘K ⌘I** on Mac, **Ctrl+K Ctrl+I** on Windows). The popup shows the current value and its type when available. Other files keep their ordinary language hovers.
- Open the **Debug Console** with **⇧⌘Y** and enter an expression for the selected debugger. Use **Shift+Enter** for another line and **Enter** to evaluate. Supporting adapters offer completions as you type or on **Ctrl+Space**. Accept with **Tab**, or dismiss with **Escape**. Use **↑** and **↓** to recall expressions when suggestions are closed. [Filter, find and copy lines](docs/debugging.md#debug-console).
- Each debug session gets its own console. Switch using the console name in the panel header or **Debug: Select Debug Console**. With the input focused, use **⇧⌘[** and **⇧⌘]** on macOS or **Ctrl+Page Up** and **Ctrl+Page Down** on other platforms. Each live console remembers its draft, history and scroll position. A child session can share its parent’s console.
- Selecting an ended console shows its output without changing the live debugger. **Copy All** and **Clear Console** affect only the selected console. Clearing an ended console removes it from the list. The last 16 nonempty transcripts stay available in this window.
- Choose when to show the console in **Settings → Debug · Internal Console Options**. The default opens it for the first successful launch. Use `internalConsoleOptions` in a launch configuration to override this choice. Enable **Debug · Console · Close on End** to hide the panel after the last session finishes.
- For a session with multiple threads, expand **Run and Debug → Call Stack**. Select a paused thread or run **Debug: Focus Next Paused Thread** to inspect its frames, variables and watches. Hold the mouse over a thread for its buttons, such as **Pause** and **Continue**. When the adapter supports single-thread execution, stepping affects just that thread, and **Continue This Thread** in the menu of the row resumes it alone. **F5** and **Continue** send a normal continue request.
- For debuggers that record execution history, pause and run **Debug: Step Back** to move back one step or **Debug: Reverse Continue** to run backward to the previous stop. Both appear in the Run and Debug toolbar when supported. **Reverse Continue This Thread** in the menu of a paused thread runs just that thread backward when the debugger supports single-thread execution.
- While paused, use the Command Palette’s **Debug: Navigate** commands to move up, down, to the top or to the bottom of the call stack. **Load More Stack Frames…** retrieves the next page from debuggers that support paging. For supported frames, hover over the row or right-click it and choose **Restart Frame** to run that frame again. **Debug: Step Into Target…** lets you choose which call to enter on a line with several calls.
- **Run to Cursor** in the menu of the editor resumes the selected debugger with a temporary breakpoint. It uses the whole destination line, or the exact column on the current execution line. When idle, choose a launch configuration first. **Jump to Cursor** in the same menu asks a supporting debugger to move execution directly to a statement, skipping intervening code. Choose a destination when the adapter offers several. Both actions also appear in the editor context menu while paused when available.
- In **Run and Debug → Breakpoints**, check an exception type to pause on matching exceptions. Use **…** to edit a condition when the debugger supports it. Code GPUI remembers your choices per debugger type for this workspace. Hover over an unverified filter to see the debugger’s response. When execution pauses on an exception, expand **Exception** to review its message, break mode, cause chain and stack trace if the debugger provides them. **Copy** copies the displayed details.
- Selecting a paused stack frame can open source supplied by the debugger, including generated code with no file on disk. The read-only tab shows the execution line. It stays open after the session unless `debug.closeReadonlyTabsOnEnd` is on. Open **Loaded Scripts** in Run and Debug to browse the scripts that a running or paused program has loaded, or run **Debug: Open Loaded Script…** to find one by name. Use **F9** to [set a session breakpoint](#break-in-generated-code) in that tab.
- Full parity still requires more workbench services, including advanced debugging, advanced task features, remote workspaces, full browser worker compatibility, additional menu locations, more product icon aliases and broader language features. Large extensions may fail to activate or call unsupported services.

![Local Counter debugging session with breakpoints, stack, variables and console](docs/debug.png)

## Releases

The [roadmap](ROADMAP.md) tracks progress and priorities. The [milestone log](CHANGELOG.md) records each release. Use `node scripts/version.mjs --check` to check package and roadmap versions or `node scripts/version.mjs 0.x.0` with a numeric version to update them together. The app prints its version with `--version`. The [guide to new versions](docs/updates.md) explains how it updates itself.

## Run desktop checks

Build the host with `npm run build --prefix host` after installing its dependencies. In a macOS or Windows desktop session, run the following from this checkout.

```sh
cargo build --locked --features smoke
node scripts/desktop-checks.mjs --list
node scripts/desktop-checks.mjs --report target/desktop.json
```

**List** prints the plan without opening windows. The next command runs each selected workflow in a separate temporary profile and writes JSON to a new file. Use a fresh output name for each run. Limit the checks with `--area editor,git` or `--probe MOVE_VIEWS,DETACH`. `--jobs 6` runs six workflows at a time. One that fails then runs again by itself, and the report counts it under `repeated`. The default timeout is three minutes per workflow. Use `--verbose` for native logs. The **WORKBENCH** check walks through the whole window in one run and takes the longest. The Seti theme check extracts only the theme from the checksum-pinned Code OSS archive cached by the host build.

Use `--binary` to test a specific smoke-enabled build from this checkout, including a packaged debug binary. The verifier checks the release, executable hash, exit status and expected completion message. It reports skipped and unrun checks. The report groups results by area. `verified` covers the selection on that machine. `complete` requires every catalog entry to pass with no skipped workflows. The [catalog test](scripts/desktop-checks.test.mjs) checks the inventory against flags and completion messages in the Rust source. Windows skips the two Unix Bash workflows and makes fewer terminal process assertions.

## Verification

The [coverage report](host/protocol/coverage.md) tracks extension protocol methods. The [native workbench checklist](ROADMAP.md#native-workbench-checklist) tracks workflows that require desktop testing. Run `npm run test:protocol --prefix host` to compare the host with the checked-in inventory. For a release, `npm run record:protocol --prefix host` updates the inventory and records the test results in the roadmap.

```sh
cargo test --locked
cargo clippy --locked --all-targets --features smoke -- -D warnings
npm test --prefix host
npm run test:upstream --prefix host

# Optional live registry check in a temporary profile
cargo test --locked live_open_vsx -- --ignored --nocapture

# Requires a Windows or macOS desktop session
cargo run --locked --example webview_smoke

# Full macOS workbench suite
CODE_GPUI_DATA_DIR="$PWD/target/smoke/data" cargo run --locked --features smoke -- --smoke-test

# Full syntax colors and token information through the extension API
CODE_GPUI_DATA_DIR="$PWD/target/smoke/syntax-data" CODE_GPUI_SYNTAX_TOKENS_PROBE=1 cargo run --locked --features smoke -- --smoke-test

# Custom text editor navigation, symbol previews and view-state restoration
CODE_GPUI_DATA_DIR="$PWD/target/smoke/nav-data" CODE_GPUI_CUSTOM_NAVIGATION_PROBE=1 cargo run --locked --features smoke -- --smoke-test

# French command in the palette and translated extension messages
CODE_GPUI_DATA_DIR="$PWD/target/smoke/locale-data" CODE_GPUI_LOCALE=fr_CA CODE_GPUI_LOCALIZATION_PROBE=1 cargo run --locked --features smoke -- --smoke-test

# Multi-file highlights in split editors and cancellation on layout changes
CODE_GPUI_DATA_DIR="$PWD/target/smoke/highlight-data" CODE_GPUI_MULTI_HIGHLIGHT_PROBE=1 cargo run --locked --features smoke -- --smoke-test

# Webview tab icons, theme changes and page continuity
CODE_GPUI_DATA_DIR="$PWD/target/smoke/icon-data" CODE_GPUI_PANEL_ICON_PROBE=1 cargo run --locked --features smoke -- --smoke-test

# Review comments with a temporary project and the local test extension
CODE_GPUI_DATA_DIR="$PWD/target/smoke/review-data" CODE_GPUI_REVIEW_COMMENTS_PROBE=1 cargo run --locked --features smoke -- --smoke-test

# Connection checks, offline sign-in fixtures, Search Editors and Problems
for probe in MANAGED PORTS PROXY_AUTH MCP DEVICE ENTERPRISE_AUTH SEARCH_EDITOR SAVED_SEARCH HISTORY PROBLEMS; do
  env CODE_GPUI_DATA_DIR="$PWD/target/smoke/$probe" "CODE_GPUI_${probe}_PROBE=1" \
    cargo run --locked --features smoke -- --smoke-test || break
done
```

On Windows, build the extension host and run the full desktop suite from PowerShell with Git on PATH. Keep the window visible so Windows can render the test frames.

```powershell
$env:CODE_GPUI_DATA_DIR = Join-Path $PWD 'target/smoke/windows-data'
cargo run --locked --features smoke -- --smoke-test
Remove-Item Env:CODE_GPUI_DATA_DIR
```

For a shorter Windows check, run the following in PowerShell. The test opens a disposable workspace, resizes a split editor, activates and closes its webview, and checks that hiding and reopening a sidebar retains the page. It also checks messages from the Document Inspector and exercises undo, redo and save in the [checklist and hex editors](examples/custom-editors).

```powershell
$env:CODE_GPUI_SPLIT_PROBE = '1'
cargo run --locked --features smoke -- --smoke-test
Remove-Item Env:CODE_GPUI_SPLIT_PROBE
```

The upstream test downloads checksum-pinned Microsoft samples and runs their unchanged entry points. The full desktop smoke test creates a disposable workspace, packages the local sample as a VSIX, drives native and extension shortcuts, checks menu actions, split editor groups, diff review commands and native text decorations. It also tests theme selection and restoration, editing, formatting, saving, completion imports and follow-up commands, diagnostics, hovers, navigation, rename, multi-file edits, quick fixes, search, tasks, extension terminals, a local debugging session, notebooks, custom editors, sidebar views and a panel message round trip. It renders screenshots into `target/smoke`. Set `CODE_GPUI_TYPESCRIPT_PROBE=1` to check automatic startup and accepting completions with no user extensions. The main suite uses fixture providers for predictable results. Set `CODE_GPUI_SPLIT_PROBE=1` to run a short visible-window test that measures the embedded webview viewport before and after resizing the editor groups. Set `CODE_GPUI_LIVE_REGISTRY=1` on the smoke test to include an Open VSX search and an interactive preview of clangd. On macOS or Windows, setting `CODE_GPUI_CLAUDE_VSIX` to a trusted local Claude Code VSIX opens a temporary window to check the sidebar for a sign-in screen or composer. Use a disposable profile for this check. The extension can run its bundled executable.

The icons are unmodified [Microsoft Codicons](https://github.com/microsoft/vscode-codicons) from `@vscode/codicons@0.0.46-24` under [CC BY 4.0](assets/codicons/LICENSE). See also the [Code - OSS notice](host/CODE-OSS-LICENSE.txt). This is an independent project.
